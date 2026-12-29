import Testing
import Foundation
@testable import JasLib

/// A stable stand-in for "the one model these tests are talking about", so the
/// generation-epoch tests below exercise the GENERATION half of the epoch with
/// the owner held fixed. The owner half has its own test
/// (`twoOwnersAtTheSameGenerationDoNotShareCacheEntries`).
private let testCacheOwner: UInt64 = 900_001

private func setTestRecomputeEpoch(_ generation: UInt64) {
    setRecomputeCacheEpoch(owner: testCacheOwner, generation: generation)
}

/// Tests for the LiveElement framework — mirror jas_dioxus live.rs
/// tests.

private func rectAt(_ x: Double, _ y: Double) -> Element {
    .rect(Rect(x: x, y: y, width: 10, height: 10))
}

private func bboxOfRing(_ ring: BoolRing) -> (Double, Double, Double, Double) {
    let xs = ring.map { $0.0 }
    let ys = ring.map { $0.1 }
    return (xs.min()!, ys.min()!, xs.max()!, ys.max()!)
}

@Test func elementToPolygonSetRect() {
    let ps = elementToPolygonSet(rectAt(0, 0), precision: DEFAULT_PRECISION)
    #expect(ps.count == 1)
}

/// ROW 346 (spec's S4 §1), twin of Rust's
/// `a_containers_region_is_the_union_of_its_members_at_every_depth`.
/// A CONTAINER'S REGION IS THE UNION OF ITS MEMBERS' REGIONS, AT EVERY DEPTH.
/// A bare polygon set is read even-odd, so concatenating two overlapping
/// members' rings CANCELS their overlap: a group {[0,100], [50,150]} read
/// that way leaves [50,100] uncovered, and every boolean over it inherits the
/// hole (S4's C2). The probe x = 75 sits in exactly that overlap; x = 25 and
/// x = 125 are the control cells each covered by one member only, and x = 175
/// lies outside both.
@Test func aContainersRegionIsTheUnionOfItsMembersAtEveryDepth() {
    func box(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 100, height: 100)) }
    let pair = [box(0), box(50)]
    let group = Element.group(Group(children: pair))
    let layer = Element.layer(Layer(name: "L", children: pair))
    // Depth two: the overlapping pair one level down, plus a sibling.
    let nested = Element.group(Group(children: [.group(Group(children: pair)), box(150)]))
    let cases: [(String, Element, [Double], [Double])] = [
        ("group", group, [25, 75, 125], [175, -5]),
        ("layer", layer, [25, 75, 125], [175, -5]),
        ("nested group", nested, [25, 75, 125, 200], [255, -5]),
    ]
    for (label, elem, covered, uncovered) in cases {
        let ps = elementToPolygonSet(elem, precision: DEFAULT_PRECISION)
        for x in covered {
            #expect(pointInPolygonSet(ps, (x, 50)),
                    "\(label): x = \(x) is inside a member and must be covered; rings = \(ps)")
        }
        for x in uncovered {
            #expect(!pointInPolygonSet(ps, (x, 50)),
                    "\(label): x = \(x) is outside every member; rings = \(ps)")
        }
    }
}

@Test func compoundShapeUnionOfTwoRects() {
    let cs = CompoundShape(
        operation: .union,
        operands: [rectAt(0, 0), rectAt(5, 0)], name: nil
    )
    let polygons = cs.evaluate(precision: DEFAULT_PRECISION)
    #expect(polygons.count == 1)
    let (minX, _, maxX, _) = bboxOfRing(polygons[0])
    #expect(abs(minX - 0) < 1e-6)
    #expect(abs(maxX - 15) < 1e-6)
}

@Test func compoundShapeIntersection() {
    let cs = CompoundShape(
        operation: .intersection,
        operands: [rectAt(0, 0), rectAt(5, 0)], name: nil
    )
    let polygons = cs.evaluate(precision: DEFAULT_PRECISION)
    #expect(polygons.count == 1)
    let (minX, _, maxX, _) = bboxOfRing(polygons[0])
    #expect(abs(minX - 5) < 1e-6)
    #expect(abs(maxX - 10) < 1e-6)
}

@Test func compoundShapeExclude() {
    let cs = CompoundShape(
        operation: .exclude,
        operands: [rectAt(0, 0), rectAt(5, 0)], name: nil
    )
    let polygons = cs.evaluate(precision: DEFAULT_PRECISION)
    #expect(polygons.count == 2)
}

@Test func compoundShapeSubtractFront() {
    let cs = CompoundShape(
        operation: .subtractFront,
        operands: [rectAt(0, 0), rectAt(5, 0)], name: nil
    )
    let polygons = cs.evaluate(precision: DEFAULT_PRECISION)
    #expect(polygons.count == 1)
    let (minX, _, maxX, _) = bboxOfRing(polygons[0])
    #expect(abs(minX - 0) < 1e-6)
    #expect(abs(maxX - 5) < 1e-6)
}

@Test func compoundShapeBoundsReflectEvaluation() {
    let cs = CompoundShape(
        operation: .union,
        operands: [rectAt(0, 0), rectAt(5, 0)], name: nil
    )
    let (bx, by, bw, bh) = cs.bounds
    #expect(abs(bx - 0) < 1e-6)
    #expect(abs(by - 0) < 1e-6)
    #expect(abs(bw - 15) < 1e-6)
    #expect(abs(bh - 10) < 1e-6)
}

@Test func emptyCompoundHasEmptyBounds() {
    let cs = CompoundShape(operation: .union, operands: [], name: nil)
    let (bx, by, bw, bh) = cs.bounds
    #expect(bx == 0 && by == 0 && bw == 0 && bh == 0)
}

/// A small square taken out of a big one: Expand writes a ring and its hole as
/// ONE even-odd path in the compound's paint, so it draws what the live shape
/// drew. Twin of Rust `expand_of_two_rings_is_one_even_odd_path_...`.
@Test func expandOfTwoRingsIsOneEvenOddPathInTheCompoundsPaint() {
    let red = Fill(color: Color(r: 1, g: 0, b: 0))
    let big = Element.rect(Rect(x: 0, y: 0, width: 30, height: 30))
    let cs = CompoundShape(operation: .subtractFront, operands: [big, rectAt(10, 10)], name: nil, fill: red)
    let expanded = cs.expand(precision: DEFAULT_PRECISION)
    guard expanded.count == 1, case .path(let p) = expanded[0] else {
        Issue.record("expected one path, got \(expanded)"); return
    }
    #expect(p.fill == red)
    #expect(p.fillRule == .evenodd)
    let drawn = elementToPolygonSet(expanded[0], precision: DEFAULT_PRECISION).map { bboxOfRing($0) }
    let live = cs.evaluate(precision: DEFAULT_PRECISION).map { bboxOfRing($0) }
    #expect(drawn.count == 2)
    #expect(drawn.elementsEqual(live, by: ==), "\(drawn) is not \(live)")
}

@Test func expandOfAnEmptyCompoundGivesNothing() {
    #expect(CompoundShape(operation: .union, operands: [], name: nil).expand(precision: DEFAULT_PRECISION).isEmpty)
}

@Test func releaseReturnsOperandsVerbatim() {
    let r1 = rectAt(0, 0)
    let r2 = rectAt(5, 0)
    let cs = CompoundShape(operation: .union, operands: [r1, r2], name: nil)
    let released = cs.release()
    #expect(released.count == 2)
}

@Test func pathFlattensIntoPolygonSet() {
    let path = Element.path(Path(d: [
        .moveTo(0, 0),
        .lineTo(10, 0),
        .lineTo(10, 10),
        .lineTo(0, 10),
        .closePath,
    ], fillRule: .nonzero))
    let ps = elementToPolygonSet(path, precision: DEFAULT_PRECISION)
    #expect(ps.count == 1)
}

// MARK: - ReferenceElem (REFERENCE_GRAPH.md Phase 1a)

/// A test resolver backed by an id→element map. Mirrors Rust `MapResolver`.
private struct MapResolver: ElementResolver {
    let map: [String: Element]
    func resolve(_ id: ElementRef) -> Element? { map[id.id] }
}

/// A resolver where id "a" resolves to a reference back to "a" — a
/// self-cycle. Mirrors Rust `CycleResolver`.
private struct CycleResolver: ElementResolver {
    func resolve(_ id: ElementRef) -> Element? {
        id.id == "a"
            ? .live(.reference(ReferenceElem(target: ElementRef("a"), name: nil)))
            : nil
    }
}

@Test func referenceEvaluatesToTargetGeometry() {
    let resolver = MapResolver(map: ["r1": rectAt(0, 0)])
    let reference = ReferenceElem(target: ElementRef("r1"), name: nil)
    var visiting = VisitSet()
    let ps = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    #expect(ps.count == 1)  // resolves to the target rect's ring
    let (minX, _, maxX, _) = bboxOfRing(ps[0])
    #expect(abs(minX - 0) < 1e-6)
    #expect(abs(maxX - 10) < 1e-6)
    // The cycle-guard set is left clean after a successful resolve.
    #expect(visiting.isEmpty)
}

@Test func danglingReferenceEvaluatesEmpty() {
    let reference = ReferenceElem(target: ElementRef("missing"), name: nil)
    var visiting = VisitSet()
    let ps = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: NullResolver(), visiting: &visiting)
    #expect(ps.isEmpty)  // dangling reference evaluates to empty, never traps
}

@Test func referenceCycleBreaksToEmpty() {
    let reference = ReferenceElem(target: ElementRef("a"), name: nil)
    var visiting = VisitSet()
    let ps = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: CycleResolver(), visiting: &visiting)
    #expect(ps.isEmpty)  // cycle breaks to empty, no infinite recursion
    #expect(visiting.isEmpty)  // cycle-guard set is restored after evaluation
}

@Test func referenceReportsItsTargetAsDependency() {
    let reference = ReferenceElem(target: ElementRef("t"), name: nil)
    #expect(reference.dependencies == [ElementRef("t")])
    let lv = LiveVariant.reference(reference)
    #expect(lv.dependencies == [ElementRef("t")])
    #expect(lv.operands.isEmpty)
}

@Test func referenceRoundTripsThroughElementToPolygonSet() {
    // elementToPolygonSetWith resolves a reference nested in a layer.
    let resolver = MapResolver(map: ["r1": rectAt(0, 0)])
    let reference = Element.live(.reference(ReferenceElem(target: ElementRef("r1"), name: nil)))
    var visiting = VisitSet()
    let ps = elementToPolygonSetWith(
        reference, precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    #expect(ps.count == 1)
}

// MARK: - RebuildResolver (REFERENCE_GRAPH.md Phase 1b render wiring)

@Test func renderRefIndexResolvesReferenceToTarget() {
    // RebuildResolver builds the per-paint id→element index from the
    // document; the canvas reads it, so a reference resolves and evaluates
    // to its target's geometry (Phase 1b render wiring). Mirrors Rust
    // `render_ref_index_resolves_reference_to_target`.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "r1"))
    let doc = Document(layers: [Layer(name: "Layer", children: [rect])])
    let resolver = RebuildResolver(document: doc)
    // The index has the rect by its id.
    #expect(resolver.resolve(ElementRef("r1")) != nil)
    // A reference targeting "r1" evaluates to the rect's single ring.
    let reference = ReferenceElem(target: ElementRef("r1"), name: nil)
    var visiting = VisitSet()
    let ps = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    #expect(ps.count == 1)
    // An unindexed id resolves to nil (dangling).
    #expect(resolver.resolve(ElementRef("missing")) == nil)
}

@Test func rebuildIdIndexIndexesDescendantsAndSortedMasters() {
    // The pure builder (REFERENCE_GRAPH.md §2.3) indexes id-bearing layer
    // descendants and doc.symbols masters; top-level layers are skipped. This
    // is the single canonical walk shared by paint and the gate, so its result
    // must match what IdIndexResolver reads. Mirrors Rust
    // `rebuild_id_index_indexes_descendants_and_sorted_masters`.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "r1"))
    // The layer carries an id; it must NOT be a resolution target.
    let layer = Layer(name: "layer0", children: [rect], id: "layer0")
    let master = Element.rect(Rect(x: 1, y: 2, width: 3, height: 4, id: "m1"))
    let doc = Document(layers: [layer], symbols: [master])

    let index = rebuildIdIndex(doc)
    #expect(index["r1"] != nil, "descendant rect is indexed by id")
    #expect(index["m1"] != nil, "master is indexed from doc.symbols")
    #expect(index["layer0"] == nil,
        "a top-level layer's own id is not a resolution target")
    // The persistent map equals itself rebuilt (the gate's equality used by the
    // Model) — and an IdIndexResolver over it resolves identically.
    #expect(index == rebuildIdIndex(doc), "rebuild is deterministic")
    let resolver = IdIndexResolver(index: index)
    #expect(resolver.resolve(ElementRef("r1")) != nil)
    #expect(resolver.resolve(ElementRef("m1")) != nil)
    // RebuildResolver delegates to the same walk, so its results match.
    let rebuild = RebuildResolver(document: doc)
    #expect(rebuild.resolve(ElementRef("r1")) == resolver.resolve(ElementRef("r1")))
    #expect(rebuild.resolve(ElementRef("m1")) == resolver.resolve(ElementRef("m1")))
}

// MARK: - Symbols P1: an instance resolves a master from doc.symbols

@Test func instanceResolvesToMasterGeometryFromSymbols() {
    // SYMBOLS.md §10 RESOLVE gate: the symbols_basic doc — ONE master rect
    // (id "m1") in doc.symbols and ONE instance (a ReferenceElem id "i1"
    // targeting "m1") in a layer. A resolver that indexes doc.symbols (as
    // RebuildResolver does) makes the instance evaluate to the master's
    // geometry — non-empty and equal to the rect's polygon set. This is the
    // whole point of the off-canvas store: masters are resolvable but never in
    // `layers`. Mirrors Rust `instance_resolves_to_master_geometry_from_symbols`.
    let masterRect = Rect(x: 9, y: 18, width: 27, height: 36, id: "m1")
    let instance = Element.live(.reference(ReferenceElem(target: ElementRef("m1"), name: nil, id: "i1")))
    let doc = Document(
        layers: [Layer(name: "Layer", children: [instance])],
        symbols: [.rect(masterRect)])

    // RebuildResolver indexes doc.symbols (the symbols half): a master's OWN
    // id is the target. The master (off-canvas) resolves by its own id.
    let resolver = RebuildResolver(document: doc)
    #expect(resolver.resolve(ElementRef("m1")) != nil,
        "RebuildResolver must index masters from doc.symbols")

    // The instance evaluates to the master rect's single ring.
    var visiting = VisitSet()
    let resolved = elementToPolygonSetWith(
        instance, precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    #expect(!resolved.isEmpty, "instance must resolve to the master geometry")
    // Equal to evaluating the master rect directly. BoolPolygonSet is
    // [[(Double, Double)]] (tuples are not Equatable), so compare the rings
    // coordinate-by-coordinate.
    let masterPs = elementToPolygonSet(.rect(masterRect), precision: DEFAULT_PRECISION)
    #expect(resolved.count == masterPs.count,
        "instance resolves to the master rect's single ring")
    if resolved.count == masterPs.count {
        for (rr, mr) in zip(resolved, masterPs) {
            #expect(rr.count == mr.count)
            for (rp, mp) in zip(rr, mr) {
                #expect(rp.0 == mp.0 && rp.1 == mp.1,
                    "resolved instance geometry must equal the master rect's polygon set")
            }
        }
    }
    #expect(visiting.isEmpty, "cycle-guard set restored after resolve")

    // Masters are never painted: the master appears only in doc.symbols, never
    // in the layer tree (the off-canvas guarantee).
    #expect(doc.layers[0].children.count == 1, "layer holds only the instance")
    #expect(doc.symbols.count == 1, "the master lives only in doc.symbols")
}

// MARK: - Moving a reference (Make Instance; mirrors Rust element.rs
// move_reference_* / translate_reference_* tests).
//
// A reference has no geometry of its own; a whole-element move rides on
// its transform (the live render seam applies it). Swift's ReferenceElem
// carries a single `transform` field that plays the role of Rust's
// `common.transform`.

/// Build a bare reference to `target` with no transform.
private func bareReference(_ target: String) -> Element {
    .live(.reference(ReferenceElem(target: ElementRef(target), name: nil)))
}

@Test func moveReferenceAllSetsTransform() {
    let r = bareReference("tgt")
    let moved = r.moveControlPoints(.all, dx: 24, dy: 24)
    guard case .live(.reference(let re)) = moved else {
        Issue.record("expected a Reference")
        return
    }
    let t = re.transform
    #expect(t != nil)
    #expect((t!.a, t!.b, t!.c, t!.d, t!.e, t!.f) == (1, 0, 0, 1, 24, 24))
}

@Test func moveReferenceComposesOntoExistingTransform() {
    // A second move composes onto the existing transform: the two
    // translations sum (translated() only touches e/f).
    let r = bareReference("tgt")
    let once = r.moveControlPoints(.all, dx: 10, dy: 5)
    let twice = once.moveControlPoints(.all, dx: 4, dy: 7)
    guard case .live(.reference(let re)) = twice else {
        Issue.record("expected a Reference")
        return
    }
    #expect((re.transform!.e, re.transform!.f) == (14, 12))
}

@Test func translateReferenceSetsTransform() {
    // translated() mirrors moveControlPoints for references: it rides on
    // the reference's transform too (used by paste / copy / group paths).
    let r = bareReference("tgt")
    let moved = r.translated(dx: 24, dy: 24)
    guard case .live(.reference(let re)) = moved else {
        Issue.record("expected a Reference")
        return
    }
    #expect((re.transform!.e, re.transform!.f) == (24, 24))
}

// MARK: - Symbols P4: the instance `transform` field (SYMBOLS.md §4 / Fork F2)
//
// Swift's ReferenceElem carries TWO transforms: `transform` plays Rust's
// render-only `common.transform` (the CTM), and `instanceTransform` plays
// Rust's instance `transform` field — the affine applied to the resolved
// geometry at eval time, so an instance can be mirrored/scaled relative to
// its master. Mirrors Rust live.rs reference_instance_transform_* tests.

@Test func referenceInstanceTransformScalesTargetGeometry() {
    // A reference whose instance `transform` is scale(2,2), targeting a 10x10
    // rect at the origin, evaluates to the rect geometry scaled 2x (a 20x20
    // ring). The instance transform is applied to every point of the resolved
    // PolygonSet (composition: instanceTransform ∘ geometry). Mirrors Rust
    // `reference_instance_transform_scales_target_geometry`.
    let resolver = MapResolver(map: ["r1": rectAt(0, 0)])
    var reference = ReferenceElem(target: ElementRef("r1"), name: nil)
    reference.instanceTransform = Transform.scale(2, 2)
    var visiting = VisitSet()
    let scaled = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)

    // Unscaled reference for comparison.
    let plain = ReferenceElem(target: ElementRef("r1"), name: nil)
    let resolver2 = MapResolver(map: ["r1": rectAt(0, 0)])
    var visiting2 = VisitSet()
    let unscaled = plain.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver2, visiting: &visiting2)

    #expect(scaled.count == unscaled.count)  // same ring count, just scaled
    let (sminx, sminy, smaxx, smaxy) = bboxOfRing(scaled[0])
    let (uminx, uminy, umaxx, umaxy) = bboxOfRing(unscaled[0])
    #expect(abs(sminx - uminx * 2) < 1e-6)
    #expect(abs(sminy - uminy * 2) < 1e-6)
    #expect(abs(smaxx - umaxx * 2) < 1e-6)
    #expect(abs(smaxy - umaxy * 2) < 1e-6)
    // Concretely: the 10x10 rect at origin scales to a 20x20 box.
    #expect(abs(sminx - 0) < 1e-6 && abs(sminy - 0) < 1e-6)
    #expect(abs(smaxx - 20) < 1e-6 && abs(smaxy - 20) < 1e-6)
    #expect(visiting.isEmpty)
}

@Test func referenceNoneInstanceTransformLeavesEvalUnchanged() {
    // The default instance transform is nil; eval is identical to the resolved
    // target geometry (no transform applied, no double-apply). Mirrors Rust
    // `reference_none_instance_transform_leaves_eval_unchanged`.
    let resolver = MapResolver(map: ["r1": rectAt(0, 0)])
    let reference = ReferenceElem(target: ElementRef("r1"), name: nil)
    #expect(reference.instanceTransform == nil, "instance transform defaults to nil")
    var visiting = VisitSet()
    let viaRef = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    // Equal to evaluating the target rect directly, coordinate-by-coordinate
    // (BoolPolygonSet tuples are not Equatable).
    let direct = elementToPolygonSet(rectAt(0, 0), precision: DEFAULT_PRECISION)
    #expect(viaRef.count == direct.count,
        "nil instance transform leaves the resolved geometry unchanged")
    for (rr, dr) in zip(viaRef, direct) {
        #expect(rr.count == dr.count)
        for (rp, dp) in zip(rr, dr) {
            #expect(rp.0 == dp.0 && rp.1 == dp.1)
        }
    }
}

// MARK: - Phase 4c: reference-geometry recompute cache
//
// PER-APP perf cache (REFERENCE_GRAPH.md §2.3). No behavior change: every
// assertion pins eval RESULTS against a fresh eval, while additionally checking
// the cache STATE (.pure / .hasRefs / nil). The `assert(cached == fresh)` gate
// inside the lookup also fires on every pure hit here. The cache is
// thread-local, so these tests are isolated from the parallel test runner;
// each clears first, and they use `p4c_`-prefixed ids so a shared thread never
// collides with the other reference tests above.

/// A resolver whose backing map can be mutated between evaluations so a test
/// can simulate an edit to the target. Mirrors Rust `CellResolver`.
private final class CellResolver: ElementResolver {
    var map: [String: Element] = [:]
    /// Each CellResolver names its own document state, so these tests exercise
    /// the CACHING path rather than silently falling through to fresh
    /// evaluation. Minted never-reused, exactly as production identities are.
    let evaluationIdentity: UInt64 = nextAdHocEpochOwner()
    func resolve(_ id: ElementRef) -> Element? { map[id.id] }
    func set(_ id: String, _ elem: Element) { map[id] = elem }
}

private func bigRect(_ w: Double, _ h: Double) -> Element {
    .rect(Rect(x: 0, y: 0, width: w, height: h))
}

@Test func subtreeHasReferenceDetectsNestedReference() {
    // A bare rect has no reference.
    #expect(subtreeHasReference(rectAt(0, 0)) == false)
    // A group of rects has no reference.
    let group = Element.group(Group(children: [rectAt(0, 0), rectAt(5, 0)]))
    #expect(subtreeHasReference(group) == false)
    // A group containing a reference DOES have one (the stale hazard).
    let groupWithRef = Element.group(Group(children: [
        rectAt(0, 0),
        .live(.reference(ReferenceElem(target: ElementRef("x"), name: nil))),
    ]))
    #expect(subtreeHasReference(groupWithRef) == true)
    // A compound shape whose operand is a reference also has one.
    let compoundWithRef = Element.live(.compoundShape(CompoundShape(
        operation: .union,
        operands: [rectAt(0, 0), .live(.reference(ReferenceElem(target: ElementRef("x"), name: nil)))], name: nil
    )))
    #expect(subtreeHasReference(compoundWithRef) == true)
}

@Test func pureTargetReferenceIsCachedAndSecondEvalHits() {
    // A pure-geometry target referenced by an instance: first eval populates a
    // .pure entry; a second eval at the same generation reuses it (the gate
    // confirms cached == fresh) and the RESULT equals a fresh eval.
    clearRecomputeCacheForTest()
    setTestRecomputeEpoch(7)
    let resolver = CellResolver()
    resolver.set("p4c_r1", rectAt(0, 0))
    let reference = ReferenceElem(target: ElementRef("p4c_r1"), name: nil)
    #expect(recomputeCacheStateForTest("p4c_r1", DEFAULT_PRECISION) == nil)

    var v1 = VisitSet()
    let first = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v1)
    #expect(recomputeCacheStateForTest("p4c_r1", DEFAULT_PRECISION) == .pure)

    var fv = VisitSet()
    let fresh = elementToPolygonSetWith(
        resolver.resolve(ElementRef("p4c_r1"))!, precision: DEFAULT_PRECISION,
        resolver: resolver, visiting: &fv)
    #expect(boolPolygonSetsEqual(first, fresh))

    var v2 = VisitSet()
    let second = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v2)
    #expect(boolPolygonSetsEqual(first, second))
    #expect(recomputeCacheStateForTest("p4c_r1", DEFAULT_PRECISION) == .pure)
}

@Test func editingTargetNewGenerationReEvaluatesNoStale() {
    // Editing the target bumps the generation; the epoch clears the cache so
    // the next eval recomputes against the NEW target. No stale geometry.
    clearRecomputeCacheForTest()
    setTestRecomputeEpoch(1)
    let resolver = CellResolver()
    resolver.set("p4c_r1", rectAt(0, 0))           // 10x10
    let reference = ReferenceElem(target: ElementRef("p4c_r1"), name: nil)

    var v1 = VisitSet()
    let before = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v1)
    let (_, _, bmaxx, _) = bboxOfRing(before[0])
    #expect(abs(bmaxx - 10) < 1e-6)
    #expect(recomputeCacheStateForTest("p4c_r1", DEFAULT_PRECISION) == .pure)

    // Edit: a larger rect, AND advance the generation, as a real edit would.
    resolver.set("p4c_r1", bigRect(40, 40))
    setTestRecomputeEpoch(2)
    #expect(recomputeCacheStateForTest("p4c_r1", DEFAULT_PRECISION) == nil)

    var v2 = VisitSet()
    let after = reference.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v2)
    let (_, _, amaxx, _) = bboxOfRing(after[0])
    #expect(abs(amaxx - 40) < 1e-6)
    var fv = VisitSet()
    let fresh = elementToPolygonSetWith(
        resolver.resolve(ElementRef("p4c_r1"))!, precision: DEFAULT_PRECISION,
        resolver: resolver, visiting: &fv)
    #expect(boolPolygonSetsEqual(after, fresh))
}

@Test func refContainingTargetIsNotCachedAndTracksNestedEdits() {
    // A target that CONTAINS a nested reference must NOT be cached as .pure: its
    // resolved geometry depends on the nested target AND on the ambient
    // cycle-guard (visiting) state, so it is never safe to share. It is
    // recorded .hasRefs and re-resolved fresh on every lookup.
    //
    // OPTION-B DIVERGENCE FROM RUST (REFERENCE_GRAPH.md §2.3): the Rust test
    // mutates the nested target WITHOUT bumping the generation, relying on
    // Rust's per-entry Rc::as_ptr check to invalidate. This app rebuilds the
    // index at the mutation chokepoint, so every edit bumps the generation and
    // a pure target never goes stale within a generation — there is no
    // mutate-without-bump scenario and no pointer check (Element is a value
    // type). The meaningful pin here is the real edit path: the ref-containing
    // target is .hasRefs (so it re-resolves), and a nested edit, which bumps
    // the generation, is reflected.
    clearRecomputeCacheForTest()
    setTestRecomputeEpoch(5)
    let resolver = CellResolver()
    resolver.set("p4c_x", rectAt(0, 0))            // nested leaf, 10x10
    let g = Element.group(Group(children: [
        .live(.reference(ReferenceElem(target: ElementRef("p4c_x"), name: nil))),
    ]))
    resolver.set("p4c_g", g)                        // outer = group referencing x
    let outer = ReferenceElem(target: ElementRef("p4c_g"), name: nil)

    var v1 = VisitSet()
    let first = outer.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v1)
    #expect(recomputeCacheStateForTest("p4c_g", DEFAULT_PRECISION) == .hasRefs)
    let (_, _, fmaxx, _) = bboxOfRing(first[0])
    #expect(abs(fmaxx - 10) < 1e-6)

    // A no-edit repaint (same generation) re-resolves "g" fresh because it is
    // .hasRefs — the cache never serves a ref-containing target's geometry.
    var v1b = VisitSet()
    let again = outer.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v1b)
    #expect(boolPolygonSetsEqual(again, first))

    // Edit the NESTED target — a real edit, which bumps the generation. The
    // epoch clears the cache; the next eval reflects the new nested geometry.
    resolver.set("p4c_x", bigRect(30, 30))
    setTestRecomputeEpoch(6)
    var v2 = VisitSet()
    let second = outer.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v2)
    let (_, _, smaxx, _) = bboxOfRing(second[0])
    #expect(abs(smaxx - 30) < 1e-6)
    #expect(recomputeCacheStateForTest("p4c_g", DEFAULT_PRECISION) == .hasRefs)
}

@Test func instanceTransformComposesOnCachedPureGeometry() {
    // The per-reference instance transform is applied AFTER the (shared,
    // cached) target geometry. A plain instance caches the untransformed
    // target; a scaled instance of the SAME target reuses that cache and
    // applies its own transform on top.
    clearRecomputeCacheForTest()
    setTestRecomputeEpoch(9)
    let resolver = CellResolver()
    resolver.set("p4c_r1", rectAt(0, 0))

    let plain = ReferenceElem(target: ElementRef("p4c_r1"), name: nil)
    var v1 = VisitSet()
    let plainPs = plain.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v1)
    #expect(recomputeCacheStateForTest("p4c_r1", DEFAULT_PRECISION) == .pure)
    let (_, _, pmaxx, pmaxy) = bboxOfRing(plainPs[0])
    #expect(abs(pmaxx - 10) < 1e-6 && abs(pmaxy - 10) < 1e-6)

    let scaled = ReferenceElem(
        target: ElementRef("p4c_r1"), name: nil, instanceTransform: Transform.scale(2, 2))
    var v2 = VisitSet()
    let scaledPs = scaled.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &v2)
    let (sminx, sminy, smaxx, smaxy) = bboxOfRing(scaledPs[0])
    #expect(abs(sminx - 0) < 1e-6 && abs(sminy - 0) < 1e-6)
    #expect(abs(smaxx - 20) < 1e-6 && abs(smaxy - 20) < 1e-6)
    // The cache still holds the UNTRANSFORMED geometry (.pure), shared.
    #expect(recomputeCacheStateForTest("p4c_r1", DEFAULT_PRECISION) == .pure)
}

@Test func cacheKeysOnPrecisionSoTwoRenderPassesDontCollide() {
    // The two render passes use different precision. The cache key includes
    // precision, so a circle tessellated at one precision never serves a
    // request at another (which would be a wrong-detail result).
    clearRecomputeCacheForTest()
    setTestRecomputeEpoch(3)
    let resolver = CellResolver()
    resolver.set("p4c_c1", .ellipse(Ellipse(cx: 0, cy: 0, rx: 100, ry: 100)))
    let reference = ReferenceElem(target: ElementRef("p4c_c1"), name: nil)

    let coarse = 1.0
    let fine = 0.01
    var v1 = VisitSet()
    let psCoarse = reference.evaluateWith(precision: coarse, resolver: resolver, visiting: &v1)
    var v2 = VisitSet()
    let psFine = reference.evaluateWith(precision: fine, resolver: resolver, visiting: &v2)

    #expect(psCoarse[0].count != psFine[0].count)
    #expect(recomputeCacheStateForTest("p4c_c1", coarse) == .pure)
    #expect(recomputeCacheStateForTest("p4c_c1", fine) == .pure)
}

// MARK: - RecordedElem (RECORDED_ELEMENTS.md — history-based provenance)

private func recordedOp(_ op: String, _ params: [String: Any]) -> PrimitiveOp {
    PrimitiveOp(op: op, params: params, targets: [])
}

@Test func recordedReplaysCopyTranslateAndReDerivesWhenInputChanges() {
    // Recipe: copy the input "eye", then translate that derived copy +50x.
    // The derived copy is the recorded element's output; editing the source
    // eye must re-derive it live. Mirrors the Rust unit test.
    let recipe = [
        recordedOp("copy", ["from": ["eye"], "dx": 0.0, "dy": 0.0]),
        recordedOp("translate", ["ids": ["$0"], "dx": 50.0, "dy": 0.0]),
    ]
    let recorded = RecordedElem(ops: recipe, inputs: [ElementRef("eye")], name: nil, id: "rec")

    // Source eye at (0,0,10,10) → derived copy translated +50 → bbox [50,60].
    let resolver = MapResolver(map: ["eye": rectAt(0, 0)])
    var visiting = VisitSet()
    let ps = recorded.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    #expect(ps.count == 1)  // one derived output element
    let (minX, _, maxX, _) = bboxOfRing(ps[0])
    #expect(abs(minX - 50.0) < 1e-6 && abs(maxX - 60.0) < 1e-6)

    // Edit the source eye (move to x=100) → the derived copy follows.
    let resolver2 = MapResolver(map: ["eye": rectAt(100, 0)])
    var visiting2 = VisitSet()
    let ps2 = recorded.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver2, visiting: &visiting2)
    let (minX2, _, maxX2, _) = bboxOfRing(ps2[0])
    #expect(abs(minX2 - 150.0) < 1e-6 && abs(maxX2 - 160.0) < 1e-6,
            "derived copy re-derived against the edited source")
}

/// ROW 349, row 346's sibling; twin of Rust's
/// `a_recorded_elements_region_is_the_union_of_its_outputs`. A recorded
/// element's region is the UNION of its derived outputs. Two copies of a
/// 10-wide rect, the second shifted +5, overlap on [5,10]. Concatenating
/// their rings under the bare even-odd reading cancels that band, so the live
/// element would render a hole that its two expanded elements do not have.
/// x = 7.5 is the overlap; x = 2.5 and x = 12.5 are the cells one copy covers
/// alone; x = 17.5 is outside both.
@Test func aRecordedElementsRegionIsTheUnionOfItsOutputs() {
    let recipe = [
        recordedOp("copy", ["from": ["eye"], "dx": 0.0, "dy": 0.0]),
        recordedOp("copy", ["from": ["eye"], "dx": 5.0, "dy": 0.0]),
    ]
    let recorded = RecordedElem(ops: recipe, inputs: [ElementRef("eye")], name: nil)
    let resolver = MapResolver(map: ["eye": rectAt(0, 0)])
    var visiting = VisitSet()
    let ps = recorded.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    for x in [2.5, 7.5, 12.5] {
        #expect(pointInPolygonSet(ps, (x, 5)),
                "x = \(x) is inside a derived copy and must be covered; rings = \(ps)")
    }
    #expect(!pointInPolygonSet(ps, (17.5, 5)), "x = 17.5 is outside both copies")
}

@Test func recordedDanglingInputEvaluatesEmpty() {
    let recipe = [recordedOp("copy", ["from": ["x"], "dx": 0.0, "dy": 0.0])]
    let recorded = RecordedElem(ops: recipe, inputs: [ElementRef("x")], name: nil)
    var visiting = VisitSet()
    let ps = recorded.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: NullResolver(), visiting: &visiting)
    #expect(ps.isEmpty)  // dangling input evaluates empty, never traps
}

@Test func recordedReportsItsInputsAsDependencies() {
    let recorded = RecordedElem(ops: [], inputs: [ElementRef("eye")], name: nil, id: "rec")
    #expect(recorded.dependencies == [ElementRef("eye")])
    let lv = LiveVariant.recorded(recorded)
    #expect(lv.dependencies == [ElementRef("eye")])
    #expect(lv.operands.isEmpty)
}

@Test func recordedLiveVariantRoundTripsAndSerializes() {
    // RecordedElem as a real LiveVariant in a document: it survives the binary
    // codec round-trip and serializes the recorded kind + recipe via test_json.
    // Mirrors the Rust unit test (Document not comparable by value here either,
    // so compare the canonical JSON).
    let recipe = [
        recordedOp("copy", ["from": ["eye"], "dx": 0.0, "dy": 0.0]),
        recordedOp("translate", ["ids": ["$0"], "dx": 50.0, "dy": 0.0]),
    ]
    let rec = RecordedElem(ops: recipe, inputs: [ElementRef("eye")], name: nil, id: "rec")
    let layer = Layer(children: [.live(.recorded(rec))])
    // No artboards, so the round-trip comparison isolates the recorded element.
    let doc = Document(layers: [layer], selectedLayer: 0, selection: [], artboards: [])

    let json = documentToTestJson(doc)
    #expect(json.contains("\"kind\":\"recorded\""), "serializes kind=recorded")
    #expect(json.contains("\"inputs\":[\"eye\"]"), "serializes the input ids")
    #expect(json.contains("\"op\":\"copy\""), "serializes the recipe ops")

    let bytes = documentToBinary(doc)
    let back = try! binaryToDocument(bytes)
    #expect(documentToTestJson(back) == json,
            "recorded element survives the binary round-trip")
}

@Test func captureRecipeNormalizesSelectCopyMoveToInputAddressed() {
    // A captured journal segment ("watch what I did"): select the eye, copy it,
    // move the copy. select_rect carries its resolved targets (the selected
    // ids), as the op-capture path will populate. Mirrors the Rust unit test.
    let segment = [
        PrimitiveOp(op: "select_rect", params: [:], targets: ["eye"]),
        recordedOp("copy_selection", ["dx": 0.0, "dy": 0.0]),
        recordedOp("move_selection", ["dx": 50.0, "dy": 0.0]),
    ]
    let (recipe, inputs) = captureRecipe(segment)

    // Normalized to the input-addressed recipe; the read element is the input.
    #expect(inputs == ["eye"])
    #expect(recipe.count == 2)
    #expect(recipe[0].op == "copy")
    #expect(recordedStrIds(recipe[0].params, "from") == ["eye"])
    #expect(recipe[1].op == "translate")
    #expect(recordedStrIds(recipe[1].params, "ids") == ["$0"],
            "the move targets the produced copy, not the input")

    // The captured recipe replays + re-derives like the hand-built one.
    let recorded = RecordedElem(
        ops: recipe, inputs: inputs.map { ElementRef($0) }, name: nil, id: "rec")
    let resolver = MapResolver(map: ["eye": rectAt(0, 0)])
    var visiting = VisitSet()
    let ps = recorded.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    #expect(ps.count == 1)
    let (minX, _, maxX, _) = bboxOfRing(ps[0])
    #expect(abs(minX - 50.0) < 1e-6 && abs(maxX - 60.0) < 1e-6,
            "the captured recipe replays to the demonstrated output")
}

@Test func captureRecipePassesThroughIdPrimarySegmentNoSelectionDep() {
    // OP_LOG.md §5 Fork 4 / 3c-1: an id-primary journal segment captures as a
    // PASS-THROUGH — every operand id is read from the op PARAMS, never from a
    // select op's selection-resolved `targets` (note targets is EMPTY here, so a
    // capture that read targets would produce an empty recipe). select_by_ids
    // sets the working set; copy_by_ids → copy{from}; move_by_ids → translate on
    // the produced $0 handle. Mirrors the Rust unit test.
    let segment = [
        PrimitiveOp(op: "select_by_ids", params: ["ids": ["eye"]], targets: []),
        recordedOp("copy_by_ids", ["from": ["eye"], "dx": 0.0, "dy": 0.0]),
        recordedOp("move_by_ids", ["ids": [String](), "dx": 50.0, "dy": 0.0]),
    ]
    let (recipe, inputs) = captureRecipe(segment)

    // Operands came from params (targets was empty), so the recipe is non-empty.
    #expect(inputs == ["eye"])
    #expect(recipe.count == 2)
    #expect(recipe[0].op == "copy")
    #expect(recordedStrIds(recipe[0].params, "from") == ["eye"])
    #expect(recipe[1].op == "translate")
    #expect(recordedStrIds(recipe[1].params, "ids") == ["$0"],
            "the move targets the produced copy handle, not the id-less copy")

    // The captured recipe replays + re-derives identically to the
    // selection-relative capture (proving the two capture forms agree).
    let recorded = RecordedElem(
        ops: recipe, inputs: inputs.map { ElementRef($0) }, name: nil, id: "rec")
    let resolver = MapResolver(map: ["eye": rectAt(0, 0)])
    var visiting = VisitSet()
    let ps = recorded.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: resolver, visiting: &visiting)
    #expect(ps.count == 1)
    let (minX, _, maxX, _) = bboxOfRing(ps[0])
    #expect(abs(minX - 50.0) < 1e-6 && abs(maxX - 60.0) < 1e-6,
            "the id-primary captured recipe replays to the demonstrated output")
}

@Test func captureRecipeIdPrimaryBareMoveReadsIdsFromParams() {
    // A bare id-primary move (no preceding copy): the working set is the op's own
    // `ids` PARAM, so translate operates on the named input directly. Mirrors the
    // Rust unit test.
    let segment = [
        PrimitiveOp(op: "select_by_ids", params: ["ids": ["eye"]], targets: []),
        recordedOp("move_by_ids", ["ids": ["eye"], "dx": 50.0, "dy": 0.0]),
    ]
    let (recipe, inputs) = captureRecipe(segment)
    #expect(inputs == ["eye"])
    #expect(recipe.count == 1)
    #expect(recipe[0].op == "translate")
    #expect(recordedStrIds(recipe[0].params, "ids") == ["eye"],
            "a bare id-primary move translates the named input directly")
}


// MARK: - The carried rule at the document boundary (BOOLEAN.md)
//
// Twins of `path_operand_honours_its_declared_fill_rule` and
// `svg_round_trip_keeps_a_declared_rule_through_a_boolean` in
// jas_dioxus/src/geometry/live.rs.

/// Two nested CCW subpaths in one path: [0,20]^2 and [5,15]^2, carrying
/// `rule`. This is the shape whose meaning the two fill rules disagree
/// about - donut under even-odd, solid under non-zero - so it is the
/// operand that proves the rule crossed the boundary.
private func nestedSubpathPath(_ rule: FillRule) -> Element {
    func ring(_ x0: Double, _ y0: Double, _ x1: Double, _ y1: Double) -> [PathCommand] {
        [.moveTo(x0, y0), .lineTo(x1, y0), .lineTo(x1, y1), .lineTo(x0, y1), .closePath]
    }
    var d = ring(0, 0, 20, 20)
    d.append(contentsOf: ring(5, 5, 15, 15))
    return .path(Path(d: d, fillRule: rule))
}

private func ringAreaAbs(_ ring: BoolRing) -> Double {
    if ring.count < 3 { return 0 }
    var sum = 0.0
    let n = ring.count
    for i in 0..<n {
        let (x1, y1) = ring[i]
        let (x2, y2) = ring[(i + 1) % n]
        sum += x1 * y2 - x2 * y1
    }
    return abs(sum / 2.0)
}

@Test func pathOperandHonoursItsDeclaredFillRule() {
    // Even-odd: a ray from inside the inner subpath crosses two edges,
    // so the middle is a HOLE. Both rings survive; net filled area
    // 400 - 100 = 300.
    let eo = elementToPolygonSet(nestedSubpathPath(.evenodd), precision: DEFAULT_PRECISION)
    #expect(eo.count == 2)
    #expect(abs(ringAreaAbs(eo[0]) - 400.0) < 1e-9)
    #expect(abs(ringAreaAbs(eo[1]) - 100.0) < 1e-9)

    // Non-zero (the SVG default, so what most imported artwork carries):
    // inside the inner subpath the winding is 1 + 1 = 2, so the middle
    // is FILLED and the operand is a solid square of 400. Before the
    // carried-rule ruling this document was silently reinterpreted as
    // the donut above.
    let nz = elementToPolygonSet(nestedSubpathPath(.nonzero), precision: DEFAULT_PRECISION)
    #expect(nz.count == 1)
    #expect(abs(ringAreaAbs(nz[0]) - 400.0) < 1e-9)
}

@Test func svgRoundTripKeepsADeclaredRuleThroughABoolean() {
    // THE CORRECTNESS ARGUMENT THAT DECIDED THE RULING, gated end to
    // end: a path that declares its fill rule in SVG must come back out
    // of a boolean operation with that rule respected.
    //
    // SVG user units are px and the document works in points, so the
    // importer scales everything by 72/96 = 0.75: the outer subpath
    // lands as [0,15]^2 and the inner as [3.75,11.25]^2. Every number
    // below is in POINTS for that reason, written as (px value) * S.
    let S = 0.75
    func docSvg(_ rule: String) -> String {
        """
        <svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 40 40">
        <path d="M0 0 L20 0 L20 20 L0 20 Z M5 5 L15 5 L15 15 L5 15 Z" fill-rule="\(rule)"/>
        </svg>
        """
    }

    // Areas, derived in px then converted (area scales by S^2):
    //   nonzero: solid 400 px^2 minus the 20x3 strip (60) = 340 px^2,
    //            one ring.
    //   evenodd: donut 400 - 100 = 300 px^2; the strip sits below the
    //            hole so it cuts only the outer ring, leaving
    //            340 - 100 = 240 px^2 net over two rings.
    let cases: [(String, FillRule, Int, Double)] = [
        ("nonzero", .nonzero, 1, 340.0 * S * S),
        ("evenodd", .evenodd, 2, 240.0 * S * S),
    ]
    for (attr, wantRule, wantRings, wantArea) in cases {
        let doc = svgToDocument(docSvg(attr))
        let elem = doc.layers[0].children[0]
        guard case .path(let p) = elem else {
            Issue.record("expected a Path, got \(elem)")
            return
        }
        #expect(p.fillRule == wantRule, "import lost fill-rule=\(attr)")

        // The operand the boolean layer sees must mean what the document
        // said. Subtract the strip [0,20]x[0,3] px, which sits below the
        // hole (which starts at y=5 px) and inside the outer subpath.
        let operand = elementToPolygonSet(elem, precision: DEFAULT_PRECISION)
        let strip: BoolPolygonSet = [[
            (0.0, 0.0), (20.0 * S, 0.0), (20.0 * S, 3.0 * S), (0.0, 3.0 * S),
        ]]
        let cut = booleanSubtract(operand, strip)
        #expect(cut.count == wantRings, "fill-rule=\(attr) produced \(cut.count) rings")
        let net: Double
        if wantRings == 1 {
            net = ringAreaAbs(cut[0])
        } else {
            let areas = cut.map { ringAreaAbs($0) }.sorted()
            net = areas[1] - areas[0]
        }
        #expect(abs(net - wantArea) < 1e-9, "fill-rule=\(attr) net area \(net) != \(wantArea)")

        // And the rule survives export, so the round trip is closed.
        // `nonzero` is the SVG default and is written by omission;
        // `evenodd` must appear explicitly.
        let out = documentToSvg(doc)
        if wantRule == .evenodd {
            #expect(out.contains("fill-rule=\"evenodd\""), "export dropped evenodd")
        } else {
            #expect(!out.contains("fill-rule="), "export wrote a redundant default")
        }
        guard case .path(let reimported) = svgToDocument(out).layers[0].children[0] else {
            Issue.record("re-import lost the path")
            return
        }
        #expect(reimported.fillRule == wantRule, "re-import lost the rule")
        #expect(reimported.d == p.d, "re-import changed the geometry")
    }
}

@Test func documentAndAlgorithmFillRulesBridgeLosslessly() {
    // Twin of Rust's `generated_results_declare_even_odd` bridge half.
    #expect(FillRule(boolResultFillRule) == .evenodd)
    #expect(BoolFillRule(FillRule.nonzero) == .nonzero)
    #expect(BoolFillRule(FillRule.evenodd) == .evenodd)
    #expect(FillRule(BoolFillRule.nonzero) == .nonzero)
    #expect(FillRule(BoolFillRule.evenodd) == .evenodd)
}

/// RESOLVEDHIT flank: the epoch's OWNER half.
///
/// Two documents open at the same generation, each holding a symbol master
/// under the same id — ordinary, because ids are per-document — must not serve
/// each other's geometry. Before the owner was part of the epoch, the second
/// reader got the first's rings and the per-hit `cached == fresh` assert fired.
/// `CanvasRenderSignature` already carried this exact distinction for repaint
/// ("two tabs whose independent generation counters could otherwise collide at
/// the same value"); the recompute cache did not.
@Test func twoOwnersAtTheSameGenerationDoNotShareCacheEntries() {
    // Distinct never-reused identities, as `Model.recomputeIdentity` mints.
    let tabA: UInt64 = 900_100, tabB: UInt64 = 900_101
    clearRecomputeCacheForTest()

    // Tab A: "shared-id" is a 10x10 at the origin. Populate the cache.
    setRecomputeCacheEpoch(owner: tabA, generation: 4)
    let resolverA = CellResolver()
    resolverA.set("shared-id", rectAt(0, 0))
    var vA = VisitSet()
    let a = ReferenceElem(target: ElementRef("shared-id"), name: nil)
        .evaluateWith(precision: DEFAULT_PRECISION, resolver: resolverA, visiting: &vA)
    #expect(recomputeCacheStateForTest("shared-id", DEFAULT_PRECISION) == .pure)

    // Tab B: SAME id, SAME generation, DIFFERENT geometry.
    setRecomputeCacheEpoch(owner: tabB, generation: 4)
    #expect(recomputeCacheStateForTest("shared-id", DEFAULT_PRECISION) == nil,
            "a different owner at the same generation must not inherit the entry")
    let resolverB = CellResolver()
    resolverB.set("shared-id", rectAt(500, 500))
    var vB = VisitSet()
    let b = ReferenceElem(target: ElementRef("shared-id"), name: nil)
        .evaluateWith(precision: DEFAULT_PRECISION, resolver: resolverB, visiting: &vB)

    #expect(!boolPolygonSetsEqual(a, b),
            "tab B must get its own master's geometry, not tab A's")
}

/// HANDLEPHANTOM'S TWIN, and the fourth sighting of one class.
///
/// The `cached == fresh` assertion fired on three recorded occasions and was
/// carried as a flake for two weeks. It is not a flake: serialized, the suite
/// trapped on the same test every run, at the 616th of 616. The diagnostic
/// message added with this test named the collision in one line -- id `m1`,
/// epoch `(owner: 275, generation: 1)`, cached bbox (200,200)-(210,220) against
/// a fresh (5,7)-(15,27) -- and disabling one predecessor turned the whole
/// serial suite green, which is the proof that it is CONTAMINATION and not a
/// defect in the failing test.
///
/// The shape, stated once so the next reader does not re-derive it:
///
///   1. A caller that DECLARES an epoch evaluates a reference and leaves a
///      `.pure` entry keyed on (id, precision) in this thread's box.
///   2. A later caller on the same thread that declares NO epoch inherits the
///      first one's epoch -- `guard box.owner != nil` is satisfied by somebody
///      else's declaration -- and is served that entry for the same id.
///
/// Step 2 is the hole. `setRecomputeCacheEpoch`'s own comment names it: "A
/// caller that does not epoch inherits whatever epoch the last caller on this
/// thread left live." Three repairs have been made to this class already (a
/// never-reused owner; opt-in caching; an ad-hoc epoch minted in
/// `RebuildResolver.init`). Each closed a caller. None closed the class.
///
/// This test forces the two steps directly, so the proof costs milliseconds
/// instead of a 616-test serial run.
@Test func aReaderThatDeclaresNoEpochIsNotServedAnotherCallersGeometry() {
    clearRecomputeCacheForTest()

    // 1. A caller with a document context: master "m1" is a 10x20 at (200,200).
    setRecomputeCacheEpoch(owner: 900_200, generation: 1)
    let seeded = CellResolver()
    seeded.set("m1", .rect(Rect(x: 200, y: 200, width: 10, height: 20, id: "m1")))
    var seedVisit = VisitSet()
    _ = ReferenceElem(target: ElementRef("m1"), name: nil)
        .evaluateWith(precision: DEFAULT_PRECISION, resolver: seeded, visiting: &seedVisit)
    #expect(recomputeCacheStateForTest("m1", DEFAULT_PRECISION) == .pure,
            "the seeding caller must actually populate the entry")

    // 2. A DIFFERENT document, same id, different geometry -- and a reader that
    //    declares no epoch of its own, exactly as `controlPointPositions`
    //    reached through a hand-built IdIndexResolver does.
    let other = CellResolver()
    other.set("m1", .rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1")))
    var visit = VisitSet()
    let got = ReferenceElem(target: ElementRef("m1"), name: nil)
        .evaluateWith(precision: DEFAULT_PRECISION, resolver: other, visiting: &visit)

    var freshVisit = VisitSet()
    let fresh = elementToPolygonSetWith(
        .rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1")),
        precision: DEFAULT_PRECISION, resolver: other, visiting: &freshVisit)

    #expect(boolPolygonSetsEqual(got, fresh),
            "a reader that declared no epoch was served the seeding caller's geometry for id m1")
}

// MARK: - Row 512: every live region is read where its parts are SEEN

/// (x, y) -> (50 - y, x).
private let quarterTurn = Transform(a: 0, b: 1, c: -1, d: 0, e: 50, f: 0)

/// 10 wide and 20 high as stored; seen at 30..50 by 0..10.
private let turnedRect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 20, transform: quarterTurn))

private func corners(_ ps: BoolPolygonSet) -> [Double] {
    let b = boundsOfPolygonSet(ps)
    return [b.x, b.y, b.x + b.width, b.y + b.height]
}

@Test func aCompoundReadsEachOperandThroughItsOwnTransform() {
    let flat = Element.rect(Rect(x: 35, y: -5, width: 10, height: 10))
    let cs = CompoundShape(operation: .intersection, operands: [flat, turnedRect], name: nil)
    #expect(corners(cs.evaluate(precision: DEFAULT_PRECISION)) == [35, 0, 45, 5])
}

@Test func aContainersOwnRegionHoldsItsMembersWhereItShowsThem() {
    let group = Element.group(Group(children: [turnedRect], transform: quarterTurn))
    #expect(corners(elementToPolygonSet(group, precision: DEFAULT_PRECISION)) == [30, 0, 50, 10])
    #expect(corners(elementToPlacedPolygonSet(group, precision: DEFAULT_PRECISION)) == [40, 30, 50, 50])
}

@Test func aRecordingReplaysATurnedInputWhereItIsSeen() {
    let rec = RecordedElem(
        ops: [PrimitiveOp(op: "copy", params: ["from": ["eye"], "dx": 100.0, "dy": 0.0], targets: []),
              PrimitiveOp(op: "translate", params: ["ids": ["$0"], "dx": 0.0, "dy": 7.0], targets: [])],
        inputs: [ElementRef("eye")], name: nil)
    var visiting = VisitSet()
    let ps = rec.evaluateWith(
        precision: DEFAULT_PRECISION, resolver: MapResolver(map: ["eye": turnedRect]), visiting: &visiting)
    #expect(corners(ps) == [130, 7, 150, 17])
}

@Test func theCarriedTransformComesOffOnlyWhereItCanBeTold() {
    let q = quarterTurn, moved = Transform(a: 1, b: 0, c: 0, d: 1, e: 12, f: 0)
    let flat = Transform(a: 0, b: 0, c: 0, d: 1, e: 0, f: 0)  // no inverse
    #expect(withoutCarriedTransform(nil, operandsWorn: [q, q]) == nil)
    #expect(withoutCarriedTransform(q, operandsWorn: []) == q)
    #expect(withoutCarriedTransform(q, operandsWorn: [q, nil]) == q, "the front wears none")
    #expect(withoutCarriedTransform(q, operandsWorn: [q, q]) == nil)
    #expect(withoutCarriedTransform(q, operandsWorn: [nil, q]) == nil, "the front one was elected")
    #expect(withoutCarriedTransform(moved.multiply(q), operandsWorn: [q, q]) == moved)
    #expect(withoutCarriedTransform(moved.multiply(q), operandsWorn: [nil, q]) == moved.multiply(q))
    #expect(withoutCarriedTransform(moved, operandsWorn: [flat, flat]) == moved)
}
