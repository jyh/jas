import Foundation

// LiveElement framework: shared infrastructure for non-destructive
// element kinds that store source inputs and evaluate them on demand.
//
// CompoundShape is the first conformer (non-destructive boolean over
// an operand tree). Future Live Effects (drop shadow, blend, ...) add
// a case to `LiveVariant`; the top-level `Element` enum only ever
// grows one `.live(LiveVariant)` case.
//
// See `transcripts/BOOLEAN.md` § Live element framework.

// MARK: - Reference resolution seam (REFERENCE_GRAPH.md §2.1)

/// A by-id reference to another element's stable id. Stable across
/// insert/delete (unlike a tree path); resolved through an
/// `ElementResolver`, never stored as a strong reference. `Comparable` is
/// load-bearing: deterministic recompute order derives from sorted ids,
/// never dictionary iteration order. Mirrors Rust `ElementRef`.
public struct ElementRef: Hashable, Comparable {
    public let id: String
    public init(_ id: String) { self.id = id }
    public static func < (lhs: ElementRef, rhs: ElementRef) -> Bool {
        lhs.id < rhs.id
    }
}

/// Resolves a stable element id to the element it currently names. Lets the
/// geometry layer evaluate by-id references without depending on
/// Model/Document. Phase 1 backs this with a rebuild-on-demand resolver; the
/// persistent-incremental index is Phase 4 (REFERENCE_GRAPH.md §2.4).
/// A resolved concept definition the geometry layer needs to evaluate a
/// `Generated` element: the generator expression and whether its point list
/// closes into a polygon (CONCEPTS.md). Mirrors Rust `ConceptDef`.
public struct ConceptDef {
    public let generator: String
    public let closed: Bool
    public init(generator: String, closed: Bool) {
        self.generator = generator
        self.closed = closed
    }
}

public protocol ElementResolver {
    func resolve(_ id: ElementRef) -> Element?
    /// Never-reused identity of the DOCUMENT STATE this resolver resolves
    /// against, or 0 for "I am not naming one".
    ///
    /// THE RECOMPUTE CACHE IS OPT-IN PER RESOLVER, and this is the opt-in.
    /// It used to be opt-in per THREAD -- a caller declared an epoch and every
    /// later caller on that thread inherited it, including callers that had
    /// never named a document state at all. That is the hole three previous
    /// repairs each closed one caller of; see
    /// ``setRecomputeCacheEpoch(owner:generation:)``.
    ///
    /// A resolver IS a document context: it is the thing that answers "what is
    /// behind this id". Asking it, rather than the thread, is what makes the
    /// question answerable at the point the cache is read.
    ///
    /// Defaulted to 0 so every existing conformer keeps compiling and FAILS
    /// CLOSED -- an unidentified resolver is never served a cached answer and
    /// never writes one. Correct, and slower, is the right default here.
    var evaluationIdentity: UInt64 { get }
    /// Resolve a concept pack by id from the workspace registry (CONCEPTS.md).
    /// Defaulted to nil so resolver-unaware paths (and tests with no concept
    /// registry) treat a `Generated` element as empty, never a trap.
    func resolveConcept(_ conceptId: String) -> ConceptDef?
}

public extension ElementResolver {
    func resolveConcept(_ conceptId: String) -> ConceptDef? { nil }
    /// See ``ElementResolver/evaluationIdentity``. Fail-closed default.
    var evaluationIdentity: UInt64 { 0 }
}

/// A resolver that resolves nothing. Used on the resolver-unaware call paths
/// (and wherever no live references are present) so existing geometry
/// behavior is unchanged: a reference resolved through it is treated as
/// dangling. Mirrors Rust `NullResolver`.
public struct NullResolver: ElementResolver {
    public init() {}
    public func resolve(_ id: ElementRef) -> Element? { nil }
}

/// The resolver inside an original: everything `outside` resolves, but for the
/// original being read, so one that draws itself stops there. Mirrors Rust
/// `Within`.
struct Within: ElementResolver {
    let outside: ElementResolver
    let original: ElementRef
    func resolve(_ id: ElementRef) -> Element? { id == original ? nil : outside.resolve(id) }
    func resolveConcept(_ conceptId: String) -> ConceptDef? { outside.resolveConcept(conceptId) }
}

/// The outline of any live kind as it is shown, in its own coordinates, or
/// `nil` for the other elements.
///
/// An empty outline and `nil` mean DIFFERENT things and callers must not
/// conflate them: `nil` is "this kind carries its own coordinates, ask it"; an
/// empty one is "this kind's geometry is resolved, and it resolved to nothing",
/// a dangling target, an unknown concept, or a cycle, each of which evaluates
/// to empty rather than trapping (REFERENCE_GRAPH.md §3).
///
/// THE ONE definition, shared by hit-testing and bounds. Both need the same
/// answer to "where is this instance", and a second copy is how they would come
/// to disagree. Mirrors Rust `resolved_outline` (geometry/live.rs).
func resolvedOutline(_ elem: Element, _ resolver: ElementResolver) -> Outline? {
    guard case .live(let v) = elem else { return nil }
    var visiting = VisitSet()
    return v.outlineWith(resolver, &visiting)
}

/// How far the corners that a hit test asks may lie from the curve.
private let hitCorners = 1e-3

/// ``resolvedOutline(_:_:)`` as rings of corners close by the curves: for hit
/// tests, never for a picture or a result. Mirrors Rust `resolved_rings`.
public func resolvedRings(_ elem: Element, _ resolver: ElementResolver) -> BoolPolygonSet? {
    resolvedOutline(elem, resolver)?.corners(hitCorners)
}

/// The box of an outline, `nil` when it holds nothing. Mirrors Rust
/// `outline_box`.
func outlineBBox(_ o: Outline) -> BBox? {
    o.bounds.map { ($0.x0, $0.y0, $0.x1 - $0.x0, $0.y1 - $0.y0) }
}

/// The cycle-guard set threaded through evaluation. Carried as an explicit
/// parameter (never instance state) so all five apps break reference cycles
/// identically (REFERENCE_GRAPH.md §3). Mirrors Rust `VisitSet`.
public typealias VisitSet = Set<ElementRef>

// MARK: - CompoundShape

/// Which boolean operation a compound shape evaluates to. Only the
/// four Shape Mode operations can be compound.
public enum CompoundOperation: String, Equatable {
    case union
    case subtractFront = "subtract_front"
    case intersection
    case exclude
}

/// A live, non-destructive boolean element: stores the operation and
/// its operand tree; evaluates to an outline on demand.
/// See `transcripts/BOOLEAN.md` § Compound shape data model.
public struct CompoundShape: Equatable {
    public var operation: CompoundOperation
    public var operands: [Element]
    /// This compound's own stable id (the lazy assign-on-create slot).
    /// Mirrors Rust `CompoundShape.common.id` and Python's
    /// `CompoundShape.id`: `nil` until stamped by `Controller.assignId`.
    /// A compound is a first-class element that can be a reference target
    /// (REFERENCE_GRAPH.md §4); like `.reference`, `.live` has no flat
    /// `Element.id` slot, so the compound carries its identity here inline.
    public var id: String?
    /// This compound's user-visible name (`common.name` in jas_dioxus, SVG
    /// `inkscape:label`). ANY ELEMENT CARRIES A NAME — live kinds included.
    ///
    /// This slot did not exist until 2026-07-27, and the comment that used to
    /// sit here asserted the opposite ("No name field is intended for live
    /// elements") while jas_dioxus's `CompoundShape` held a full `CommonProps`
    /// with a `name` in it. Measured consequence: feeding both roundtrip
    /// binaries a compound carrying `"name": "hull"`, Rust returned
    /// `"name":"hull"` and this port returned `"name":null`.
    ///
    /// `name` has NO DEFAULT on the initializer, and that is deliberate. Rust
    /// rebuilds elements with `..clone()` so a new field rides along; Swift
    /// rebuilds field by field, so every construction site silently drops what
    /// it does not name. A defaulted parameter would have reproduced the very
    /// omission class this field was added under. Required, the compiler
    /// enumerates the sites.
    public var name: String?
    public var fill: Fill?
    public var stroke: Stroke?
    public var opacity: Double
    public var transform: Transform?
    public var locked: Bool
    public var visibility: Visibility
    public var blendMode: BlendMode
    public var mask: Mask?

    public init(
        operation: CompoundOperation,
        operands: [Element],
        name: String?,
        id: String? = nil,
        fill: Fill? = nil,
        stroke: Stroke? = nil,
        opacity: Double = 1.0,
        transform: Transform? = nil,
        locked: Bool = false,
        visibility: Visibility = .preview,
        blendMode: BlendMode = .normal,
        mask: Mask? = nil
    ) {
        self.operation = operation
        self.operands = operands
        self.name = name
        self.id = id
        self.fill = fill
        self.stroke = stroke
        self.opacity = opacity
        self.transform = transform
        self.locked = locked
        self.visibility = visibility
        self.blendMode = blendMode
        self.mask = mask
    }

    /// What the compound shape shows, resolving no references (LIVE.md,
    /// *Compound shapes*); see ``evaluateWith(_:_:)`` for the form used when an
    /// operand may contain by-id references.
    func evaluate() -> Outline {
        var visiting = VisitSet()
        return evaluateWith(NullResolver(), &visiting)
    }

    /// Each operand gives its outline, put under its own transform; then the
    /// operation is made of them all at once. Mirrors Rust
    /// `CompoundShape::evaluate_with`.
    func evaluateWith(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> Outline {
        applyOperation(operation, operandLeaves(resolver, &visiting)).1
    }

    /// The shape under the cutter, where Subtract Front takes nothing of it and
    /// the cutter has no anchor on its outline: it stays as it is, also when it
    /// crosses itself. `shown` is what the compound shows.
    private func wholeLeaf(_ operands: [[Leaf]], _ shown: ResultRegion) -> Leaf? {
        guard operation == .subtractFront, operands.count == 2, operands[0].count == 1 else { return nil }
        let outlines = operands.map { $0.map(\.outline) }
        guard let lost = withNet(outlines, { $0.region({ $0[0] && $0[1] }, .all) }),
              let alone = withNet([outlines[0]], { $0.region({ $0[0] }, .all) }) else { return nil }
        func anchors(_ r: ResultRegion) -> Int { r.rings.reduce(0) { $0 + $1.count } }
        return lost.isEmpty && !shown.isEmpty && anchors(alone) == anchors(shown) ? operands[0][0] : nil
    }

    /// The leaves of each operand, the undermost first.
    func operandLeaves(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> [[Leaf]] {
        operands.map { leaves($0, nil, resolver, &visiting) }
    }

    /// Bounding box of the evaluated geometry.
    public var bounds: BBox {
        outlineBBox(evaluate()) ?? (0, 0, 0, 0)
    }

    /// ONE element that looks the same (LIVE.md, *Expand*): what the operation
    /// itself would have made of the operands, of the type that
    /// BooleanResult.swift tells. It is 1 -> 1, so the compound's own fill,
    /// stroke and all that it wears, the id included, go to it. An empty result
    /// gives nothing. Mirrors Rust `CompoundShape::expand`.
    public func expand(_ resolver: ElementResolver) -> [Element] {
        var visiting = VisitSet()
        let operands = operandLeaves(resolver, &visiting)
        let region = applyOperation(operation, operands).0
        guard let made = wholeLeaf(operands, region).flatMap(resultOfLeaf)
            ?? resultOfSeveral(region, operands, wears: nil, removeIdle: false) else { return [] }
        let worn = CommonWorn(of: .live(.compoundShape(self)))
        return [withStroke(withFill(worn.on(made), fill: fill), stroke: stroke)]
    }

    /// Inverse of Make: each operand where the compound showed it, the
    /// compound's own transform composed onto the operand's
    /// (EDIT_SEMANTICS_FREEZE.md §3.4, COMPOSE). Each keeps its own paint,
    /// compound-shape paint is discarded.
    public func release() -> [Element] {
        guard let w = transform else { return operands }
        return operands.map { $0.withTransformPremultiplied(w) }
    }
}

// MARK: - ReferenceElem — by-id reference (REFERENCE_GRAPH.md §1.1)

/// A live element that evaluates to another element's geometry, resolved by
/// stable id at evaluate time — the "instance of" primitive (mirrored eyes,
/// connector-follows-block). Its target is named by id, not embedded, so it
/// is a `dependencies()` edge rather than a `children()`/operands input.
/// Mirrors Rust `ReferenceElem`.
public struct ReferenceElem: Equatable {
    /// Stable id of the referenced element.
    public var target: ElementRef
    /// This reference's own stable id (the lazy assign-on-create slot).
    /// Mirrors Rust `ReferenceElem.common.id`: `nil` until the reference is
    /// created with an explicit id by `Controller.createReference`. Unlike
    /// the other element kinds, `.live` has no flat `Element.id` slot, so a
    /// reference carries its identity here inline (matching how it carries
    /// the rest of its common props).
    public var id: String?
    /// This reference's user-visible name (`common.name`, SVG
    /// `inkscape:label`). See ``CompoundShape/name`` for why this slot exists
    /// and why the initializer parameter carries no default.
    public var name: String?
    /// The render CTM (Rust's `common.transform`): a whole-element move /
    /// rotate / scale that rides the render layer only. Set by moveSelection /
    /// translated; serialized as the `transform` key. Distinct from
    /// `instanceTransform`.
    public var transform: Transform?
    /// The instance `transform` field (Symbols P4, SYMBOLS.md §4 / Fork F2):
    /// an affine applied to the RESOLVED geometry at eval time, so an instance
    /// can be mirrored/scaled relative to its shared master. Distinct from the
    /// render CTM (`transform`); the render composition is
    /// `transform` (CTM) ∘ `instanceTransform` (eval) ∘ target. Serialized as
    /// the separate `instance_transform` key. `nil` ⇒ geometry unchanged.
    public var instanceTransform: Transform?
    /// Own paint; `nil` inherits the resolved target's paint (Fork F3).
    public var fill: Fill?
    public var stroke: Stroke?
    // Common props carried inline, mirroring CompoundShape's layout.
    public var opacity: Double
    public var locked: Bool
    public var visibility: Visibility
    public var blendMode: BlendMode
    public var mask: Mask?

    public init(
        target: ElementRef,
        name: String?,
        id: String? = nil,
        transform: Transform? = nil,
        instanceTransform: Transform? = nil,
        fill: Fill? = nil,
        stroke: Stroke? = nil,
        opacity: Double = 1.0,
        locked: Bool = false,
        visibility: Visibility = .preview,
        blendMode: BlendMode = .normal,
        mask: Mask? = nil
    ) {
        self.target = target
        self.name = name
        self.id = id
        self.transform = transform
        self.instanceTransform = instanceTransform
        self.fill = fill
        self.stroke = stroke
        self.opacity = opacity
        self.locked = locked
        self.visibility = visibility
        self.blendMode = blendMode
        self.mask = mask
    }

    /// Stable-id inputs reached by reference rather than containment. A
    /// reference's only dependency is its target. Mirrors Rust
    /// `dependencies()`.
    public var dependencies: [ElementRef] { [target] }

    /// What the copy draws: its original, standing in the copy's own frame.
    /// Every reader of a live copy reads this in its place, so a copy is drawn,
    /// measured, hit and printed as the original itself is (SYMBOLS.md §3). Read
    /// it through ``Within``. Mirrors Rust `ReferenceElem::drawn`, which says
    /// what is kept and what is not.
    public func drawn(_ resolver: ElementResolver) -> Element? {
        guard var original = resolver.resolve(target) else { return nil }
        if fill != nil || stroke != nil { original = painted(original) }
        if original.isLocked { original = original.withLocked(false) }
        if original.visibility != .preview { original = original.withVisibility(.preview) }
        if let instanceTransform { original = original.withTransformPremultiplied(instanceTransform) }
        return original
    }

    /// `elem` in the copy's own paint, down to every shape in it: a group's
    /// members, and what a scale of its own stands over.
    private func painted(_ elem: Element) -> Element {
        elem.mapPaintable { leaf in
            if case .live(.transformed(var t)) = leaf {
                t.child = painted(t.child)
                return .live(.transformed(t))
            }
            var leaf = leaf
            if fill != nil { leaf = withFill(withFillGradient(leaf, fillGradient: nil), fill: fill) }
            if stroke != nil { leaf = withStroke(withStrokeGradient(leaf, strokeGradient: nil), stroke: stroke) }
            return leaf
        }
    }

    /// What Detach leaves in the copy's place (SYMBOLS.md §7): what the copy
    /// draws, wearing what the copy wore, so that nothing on the page moves.
    /// The original wears it itself, or, where it cannot, a group round it does.
    /// The ids are the caller's to clear. Mirrors Rust `ReferenceElem::detached`,
    /// which says why.
    public func detached(_ resolver: ElementResolver) -> Element? {
        guard var plain = drawn(resolver) else { return nil }
        let blends = plain.blendMode != .normal
        if blends && (blendMode != .normal || opacity < 1)
            || mask != nil && (blends || plain.mask != nil || plain.transform != nil) {
            return .group(Group(children: [plain], opacity: opacity, transform: transform, locked: locked,
                                visibility: visibility, blendMode: blendMode, mask: mask, name: name))
        }
        plain = plain.withCommon(opacity: plain.opacity * opacity, blendMode: blendMode == .normal ? nil : blendMode)
            .withLocked(locked).withVisibility(visibility)
        if let mask { plain = withMask(plain, mask: mask) }
        if let name { plain = plain.withName(name) }
        if let transform { plain = plain.withTransformPremultiplied(transform) }
        return plain
    }

    /// What the copy shows, in its own coordinates: the original's leaves,
    /// the original under its own transform and that under the copy's
    /// instance transform (distinct from `transform`, which is the caller's).
    /// A cycle (target already being visited) or a dangling reference yields
    /// nothing, never a trap (REFERENCE_GRAPH.md §3). Mirrors Rust
    /// `ReferenceElem::leaves`.
    func shownLeaves(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> [Leaf] {
        if visiting.contains(target) { return [] }  // cycle: break at the re-entry edge
        guard let resolved = resolver.resolve(target) else { return [] }  // dangling
        visiting.insert(target)
        let found = cachedTargetGeometry(targetId: target.id, target: resolved,
                                         resolver: resolver, visiting: &visiting)
        visiting.remove(target)
        guard let t = instanceTransform else { return found }
        return found.map { $0.under(t) }
    }

    /// The outline of what the copy shows, in its own coordinates.
    func evaluateWith(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> Outline {
        unitedLeaves(shownLeaves(resolver, &visiting))
    }
}

// MARK: - RecordedElem — history-based (recorded) LiveKind (RECORDED_ELEMENTS.md)

/// A recorded (history-based) live element (RECORDED_ELEMENTS.md): a normalized,
/// input-addressed op-segment captured from the journal, replayed against the
/// *current* inputs to produce derived geometry. Edit a source input and the
/// derivative re-derives live. Output ids are derived deterministically from
/// (this element's own id + a position-in-trace counter), never minted, so
/// replay keeps stable output identity (OP_LOG.md §7 / RECORDED_ELEMENTS.md §5).
/// Mirrors Rust `RecordedElem`.
///
/// The recipe draws from a replay-safe subset of the op vocabulary (input-
/// addressed, side-effect-free). 3b-A.1 supports `copy` (clone inputs at an
/// offset, producing the output) and `translate` (move named working elements);
/// further verbs (reflect/transform) extend the same replay.
///
/// Common props are carried inline (id/opacity/transform/locked/visibility/...),
/// matching ``ReferenceElem``'s layout, since `.live` has no flat `Element.id`
/// slot.
public struct RecordedElem: Equatable {
    /// The normalized, input-addressed recipe ops, replayed verbatim in order.
    public var ops: [PrimitiveOp]
    /// Source element ids the recipe rebinds against (by stable id).
    public var inputs: [ElementRef]
    /// Own paint; `nil` inherits nothing (a recorded element derives its own
    /// geometry, so paint is its own — like a compound, not a reference).
    public var fill: Fill?
    public var stroke: Stroke?
    // Common props carried inline, mirroring ReferenceElem's layout.
    public var id: String?
    /// This recorded element's user-visible name (`common.name`, SVG
    /// `inkscape:label`). See ``CompoundShape/name`` for why this slot exists
    /// and why the initializer parameter carries no default.
    public var name: String?
    public var transform: Transform?
    public var opacity: Double
    public var locked: Bool
    public var visibility: Visibility
    public var blendMode: BlendMode
    public var mask: Mask?

    public init(
        ops: [PrimitiveOp],
        inputs: [ElementRef],
        name: String?,
        fill: Fill? = nil,
        stroke: Stroke? = nil,
        id: String? = nil,
        transform: Transform? = nil,
        opacity: Double = 1.0,
        locked: Bool = false,
        visibility: Visibility = .preview,
        blendMode: BlendMode = .normal,
        mask: Mask? = nil
    ) {
        self.ops = ops
        self.inputs = inputs
        self.name = name
        self.fill = fill
        self.stroke = stroke
        self.id = id
        self.transform = transform
        self.opacity = opacity
        self.locked = locked
        self.visibility = visibility
        self.blendMode = blendMode
        self.mask = mask
    }

    /// Stable-id inputs reached by reference rather than containment, in
    /// deterministic order — the recipe's input ids (by-id edges), like a
    /// reference's target. Mirrors Rust `dependencies()`.
    public var dependencies: [ElementRef] { inputs }

    /// Manual `Equatable`: `PrimitiveOp.params` is `[String: Any]` (not
    /// `Equatable`), so the recipe ops are compared by their canonical JSON
    /// (the same deterministic serialization the test_json codec emits), and
    /// every other field structurally. Lets `RecordedElem` / `LiveVariant` /
    /// `Element` stay `Equatable` like the other live kinds.
    public static func == (lhs: RecordedElem, rhs: RecordedElem) -> Bool {
        lhs.inputs == rhs.inputs
            && lhs.fill == rhs.fill
            && lhs.stroke == rhs.stroke
            && lhs.id == rhs.id
            && lhs.name == rhs.name
            && lhs.transform == rhs.transform
            && lhs.opacity == rhs.opacity
            && lhs.locked == rhs.locked
            && lhs.visibility == rhs.visibility
            && lhs.blendMode == rhs.blendMode
            && lhs.mask == rhs.mask
            && recordedOpsCanonical(lhs.ops) == recordedOpsCanonical(rhs.ops)
    }

    /// Replay the recipe against the resolved inputs and return the derived
    /// output geometry. A dangling input or a cycle (an input already being
    /// visited) yields an empty set — never a trap (REFERENCE_GRAPH.md §3).
    /// Replay is a pure, deterministic function of the inputs (OP_LOG.md §7).
    /// Mirrors Rust `RecordedElem::evaluate_with`.
    func evaluateWith(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> Outline {
        // Resolve inputs into a working set keyed by stable id. A cycle breaks
        // to empty at the re-entry edge; a dangling input yields empty.
        var working: [String: Element] = [:]
        for input in inputs {
            if visiting.contains(input) {
                return Outline()
            }
            guard let el = resolver.resolve(input) else {
                return Outline()  // dangling: input not found
            }
            working[input.id] = el
        }
        // Replay. Derived (produced) elements are keyed by a capture-stable
        // production-index handle `$n`, so the recipe is independent of this
        // element's own id (the recipe is portable across re-id). Geometry
        // replay here needs only the internal handle.
        var outputIds: [String] = []
        var counter = 0
        for op in ops {
            switch op.op {
            case "copy":
                let dx = recordedNum(op.params, "dx")
                let dy = recordedNum(op.params, "dy")
                for src in recordedStrIds(op.params, "from") {
                    if let el = working[src] {
                        let derivedId = "$\(counter)"
                        counter += 1
                        let copy = el.translated(dx: dx, dy: dy)
                        working[derivedId] = copy
                        outputIds.append(derivedId)
                    }
                }
            case "translate":
                let dx = recordedNum(op.params, "dx")
                let dy = recordedNum(op.params, "dy")
                for elemId in recordedStrIds(op.params, "ids") {
                    if let el = working[elemId] {
                        working[elemId] = el.translated(dx: dx, dy: dy)
                    }
                }
            default:
                break  // outside the replay-safe subset: skip
            }
        }
        // Output = the UNION of the derived elements' regions, each where it is
        // seen (rows 349 and 512): two outputs that overlap cut no hole.
        let copies = outputIds.compactMap { working[$0] }.map { el -> [Leaf] in
            var own = VisitSet()
            return leaves(el, nil, NullResolver(), &own)
        }
        return applyOperation(.union, copies).1
    }
}

/// Read a numeric recipe-param value (`dx` / `dy`) from a `[String: Any]`
/// op-params dict, defaulting to 0. Mirrors the Rust `num` closure in
/// `evaluate_with` / `capture_recipe`.
func recordedNum(_ params: [String: Any], _ key: String) -> Double {
    jsonNumber(params[key]) ?? 0.0
}

/// Read a string-id array recipe-param (`from` / `ids`) from a `[String: Any]`
/// op-params dict. Mirrors the Rust `str_ids` closure in `evaluate_with`.
func recordedStrIds(_ params: [String: Any], _ key: String) -> [String] {
    guard let arr = params[key] as? [Any] else { return [] }
    return arr.compactMap { $0 as? String }
}

/// Canonical-JSON float formatting for recorded recipes: 6-decimal rounding,
/// always a decimal point, trailing zeros stripped. Mirrors the `fmt` used by
/// the test_json codec so a recorded element's recipe `params` serialize
/// byte-identically (RECORDED_ELEMENTS.md §8 / OP_LOG.md §5 canonicalization).
private func recordedFmt(_ v: Double) -> String {
    let rounded = (v * 1000000.0).rounded() / 1000000.0 + 0.0
    if rounded == rounded.rounded(.towardZero) && rounded.truncatingRemainder(dividingBy: 1) == 0 {
        return String(format: "%.1f", rounded)
    }
    var s = String(format: "%.6f", rounded)
    while s.hasSuffix("0") && !s.hasSuffix(".0") {
        s.removeLast()
    }
    return s
}

/// Canonical JSON of an arbitrary recipe-param value (sorted object keys, fixed
/// floats, quoted strings), so a recorded element's recipe `params` serialize
/// byte-identically across the four native apps. Mirrors Rust `canonical_value`
/// in `test_json.rs`. `[String: Any]` params come from the harness / fixtures;
/// the value subset is null / bool / number / string / array / object.
func canonicalRecordedValue(_ v: Any) -> String {
    switch v {
    case is NSNull:
        return "null"
    case let b as Bool where (v as? NSNumber)?.isBool == true:
        return b ? "true" : "false"
    case let n as NSNumber:
        // NSNumber backs Bool, Int, and Double from JSONSerialization /
        // dictionary literals; route booleans first (above), the rest as floats.
        if n.isBool { return n.boolValue ? "true" : "false" }
        return recordedFmt(n.doubleValue)
    case let d as Double:
        return recordedFmt(d)
    case let i as Int:
        return recordedFmt(Double(i))
    case let s as String:
        return jsonEscapeString(s)
    case let arr as [Any]:
        return "[\(arr.map(canonicalRecordedValue).joined(separator: ","))]"
    case let obj as [String: Any]:
        let keys = obj.keys.sorted()
        let entries = keys.map { k -> String in
            "\(jsonEscapeString(k)):\(canonicalRecordedValue(obj[k]!))"
        }
        return "{\(entries.joined(separator: ","))}"
    default:
        return "null"
    }
}

/// Canonical JSON of a single recipe op: `{op, params, targets}` with sorted
/// params keys. Mirrors the Rust op emitter in `element_json`.
func canonicalRecordedOp(_ op: PrimitiveOp) -> String {
    let targets = op.targets.map { jsonEscapeString($0) }.joined(separator: ",")
    return "{\"op\":\(jsonEscapeString(op.op))," +
        "\"params\":\(canonicalRecordedValue(op.params))," +
        "\"targets\":[\(targets)]}"
}

/// Canonical JSON array of a recipe op list (used by serialization + the
/// `RecordedElem` `==`).
func recordedOpsCanonical(_ ops: [PrimitiveOp]) -> String {
    "[\(ops.map(canonicalRecordedOp).joined(separator: ","))]"
}

/// True iff this `NSNumber` actually backs a `Bool` (so `1` is not mistaken for
/// `true`). `JSONSerialization` boxes JSON booleans as the tagged
/// `__NSCFBoolean`, whose `objCType` is `c`; numeric values use other tags.
extension NSNumber {
    var isBool: Bool {
        CFGetTypeID(self) == CFBooleanGetTypeID()
    }
}

/// Normalize a captured journal op-segment into a recorded recipe
/// (RECORDED_ELEMENTS.md §1/§4): rewrite the captured ops into the
/// input-addressed `copy`/`translate` form `evaluateWith` consumes, tracking the
/// working set as recipe refs. Mirrors Rust `capture_recipe`.
///
/// Two captured shapes are accepted:
///
/// **The id-primary family (OP_LOG.md §5 Fork 4 — the 3c-1 form, NO selection
/// dependency).** When the segment is already id-primary, this is a PASS-THROUGH:
/// every operand id is read DIRECTLY from the op's OWN PARAMS, never from a
/// select op's selection-resolved `targets`, so the recipe is independent of any
/// document selection.
///   - `select_by_ids{ids}` establishes the working set from its `ids` PARAM; it
///     is NOT emitted (id-addressing replaces selection).
///   - `copy_by_ids{from, dx, dy}` emits `copy{from, dx, dy}` (source = its
///     `from` PARAM) and rebinds the working set to the produced `$n` handles.
///   - `move_by_ids{ids, dx, dy}` emits `translate{ids, dx, dy}` on the working
///     set (which, after a copy, is the produced `$n` handles — so a "copy then
///     move the copy" demonstration replays without ever naming the id-less
///     copy); a bare id-primary move reads its own `ids` PARAM directly.
///
/// **The legacy selection-relative family (OP_LOG.md §7 — kept verbatim).** A
/// `select_rect`/`select` op establishes the working set from its resolved
/// `targets`; `copy_selection`→`copy`, `move_selection`→`translate`. This bridge
/// stays for the selection-relative corpus; the id-primary path does NOT route
/// through it.
///
/// Ops outside the replay-safe subset are dropped. The recipe's non-`$` refs are
/// the **inputs** — the elements it rebinds by stable id (the deterministic MVP
/// rule; no AI fitter). Returns `(recipe, inputIds)`; the caller wraps them in a
/// ``RecordedElem``.
public func captureRecipe(_ segment: [PrimitiveOp]) -> (recipe: [PrimitiveOp], inputs: [String]) {
    var working: [String] = []
    var recipe: [PrimitiveOp] = []
    var counter = 0
    for op in segment {
        switch op.op {
        // id-primary family: operands from PARAMS (no selection dep). When the
        // segment is already id-primary this is a PASS-THROUGH — every operand
        // id is read DIRECTLY from the op's OWN PARAMS, never from a select op's
        // selection-resolved `targets`, so the recipe is independent of any
        // document selection (OP_LOG.md §5 Fork 4 — the 3c-1 form).
        case "select_by_ids":
            // Establishes the working set from its `ids` PARAM; not emitted
            // (id-addressing replaces selection).
            working = recordedStrIds(op.params, "ids")
        case "copy_by_ids":
            // Emits `copy{from, dx, dy}` (source = its `from` PARAM) and rebinds
            // the working set to the produced `$n` handles.
            let dx = recordedNum(op.params, "dx")
            let dy = recordedNum(op.params, "dy")
            let from = recordedStrIds(op.params, "from")
            recipe.append(PrimitiveOp(
                op: "copy",
                params: ["from": from, "dx": dx, "dy": dy],
                targets: []))
            var produced: [String] = []
            for _ in from {
                produced.append("$\(counter)")
                counter += 1
            }
            working = produced
        case "move_by_ids":
            // Emits `translate{ids, dx, dy}` on the working set (which, after a
            // copy, is the produced `$n` handles — so a "copy then move the
            // copy" demonstration replays without ever naming the id-less copy).
            // A bare id-primary move (no preceding copy) reads its own `ids`
            // PARAM directly.
            let dx = recordedNum(op.params, "dx")
            let dy = recordedNum(op.params, "dy")
            if working.isEmpty {
                working = recordedStrIds(op.params, "ids")
            }
            recipe.append(PrimitiveOp(
                op: "translate",
                params: ["ids": working, "dx": dx, "dy": dy],
                targets: []))
        // legacy selection-relative family (kept verbatim).
        case "select_rect", "select":
            working = op.targets
        case "copy_selection":
            let dx = recordedNum(op.params, "dx")
            let dy = recordedNum(op.params, "dy")
            recipe.append(PrimitiveOp(
                op: "copy",
                params: ["from": working, "dx": dx, "dy": dy],
                targets: []))
            var produced: [String] = []
            for _ in working {
                produced.append("$\(counter)")
                counter += 1
            }
            working = produced
        case "move_selection":
            let dx = recordedNum(op.params, "dx")
            let dy = recordedNum(op.params, "dy")
            recipe.append(PrimitiveOp(
                op: "translate",
                params: ["ids": working, "dx": dx, "dy": dy],
                targets: []))
        default:
            break
        }
    }
    // Inputs = the distinct non-`$` refs the recipe rebinds, in first-seen order.
    var inputs: [String] = []
    for op in recipe {
        for key in ["from", "ids"] {
            for r in recordedStrIds(op.params, key) {
                if !r.hasPrefix("$") && !inputs.contains(r) {
                    inputs.append(r)
                }
            }
        }
    }
    return (recipe, inputs)
}

// MARK: - Reference-geometry recompute cache (REFERENCE_GRAPH.md §2.4 Phase 4c)
//
// PER-APP PERF CACHE. §2.3 lets the cache strategy differ per app; equivalence
// is pinned on resolve() RESULTS, which this never alters (gated by `assert` on
// every pure hit). Mirrors the Rust Phase-4c cache in `live.rs`, adapted to
// this app's Option-B index strategy.
//
// What is cached: the RESOLVED TARGET's geometry, its leaves' outlines where
// the target's own parent sees them. Shared across every reference that names
// the same target, so the key is the TARGET's id, never the reference. The
// per-reference instance transform is applied AFTER the cached geometry.
//
// Why pure-geometry only (the crux): a target whose subtree contains a
// reference has geometry that depends on the nested target AND on the ambient
// cycle-guard (`visiting`) state, so it is never safe to share. Caching ONLY
// targets whose subtree contains NO reference (`subtreeHasReference` is false)
// makes the geometry a pure function of the target's own content at this
// generation. Ref-containing targets fall through to exact uncached eval
// (recorded `.hasRefs` so a repeat lookup skips the purity walk but never
// serves cached geometry).
//
// Divergence from Rust (allowed by §2.3): Rust additionally keys on the
// target's `Rc::as_ptr` (it pairs with the Rust-only incremental Rc-diff
// index). This app rebuilds the index at the mutation chokepoint (Option B),
// so within a generation the document is immutable and id -> geometry is fixed;
// the generation epoch alone is the complete signal, and there is no
// pointer-identity check (Element is a value type — there is none to check).
// The per-hit `assert(cached == fresh)` proves it.
//
// Lifetime + invalidation: a module-global cache that PERSISTS across paints,
// so no-edit repaints (pan / zoom / hover, plus the fill + selection-trace
// passes) reuse it. It is generation-epoched off `Model.generation`, bumped on
// every mutation / undo / redo; `setRecomputeCacheGeneration` (the paint entry)
// clears all entries whenever the generation changes.

/// Observable cache state for a target's slot, for tests:
/// `.pure` (geometry cached), `.hasRefs` (recorded uncacheable), or `nil`
/// (no entry).
enum RecomputeCacheState: Equatable { case pure, hasRefs }

/// One cache slot, keyed by the target's id. `.pure` holds its geometry, valid for
/// the current epoch. `.hasRefs` records that the target's subtree contains a
/// nested reference, so its geometry is NOT cacheable; it only short-circuits
/// the purity walk on a repeat lookup — it never serves geometry.
private enum RecomputeCacheEntry {
    /// Geometry, and the `evaluationIdentity` of the resolver that produced it.
    /// The identity is re-checked on every hit: an entry computed for one
    /// document state is never served to another, however the thread's epoch
    /// happens to stand.
    case pure([Leaf], identity: UInt64)
    case hasRefs
}

/// One-line shape summary of a ring set, for the recompute-cache divergence
/// message. Rings and point counts distinguish "different geometry" from
/// "same geometry, different numbers"; the bounding box distinguishes "the same
/// shape somewhere else" from "a different shape". Deliberately not a full dump
/// -- a diverging entry can hold thousands of points, and an assertion message
/// nobody reads to the end is the tally mark this replaces.
func recomputeDigest(_ leaves: [Leaf]) -> String {
    let ps = leaves.flatMap(\.outline.anchors)
    if ps.isEmpty { return "empty (0 rings)" }
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    for ring in ps {
        for (x, y) in ring {
            minX = Swift.min(minX, x); minY = Swift.min(minY, y)
            maxX = Swift.max(maxX, x); maxY = Swift.max(maxY, y)
        }
    }
    let counts = ps.map { String($0.count) }.joined(separator: "+")
    if minX > maxX { return "\(ps.count) ring(s) [\(counts)] with no points" }
    return "\(ps.count) ring(s) [\(counts)] "
        + "bbox(\(minX), \(minY))-(\(maxX), \(maxY))"
}

// THREAD-LOCAL storage, mirroring Rust's `thread_local! RECOMPUTE_CACHE`. The
// production render path is single-threaded (the cache persists across paints
// on the render thread); per-thread storage additionally isolates the parallel
// test runner so concurrent tests neither data-race the dictionary nor share
// cache entries. The box is created lazily per thread and reused thereafter.
private final class RecomputeCacheBox {
    /// Identity of the Model the cached entries were computed from. See
    /// ``setRecomputeCacheEpoch(owner:generation:)`` — a generation alone does
    /// not identify a document state, only a document state WITHIN one model.
    var owner: UInt64? = nil
    var generation: UInt64 = 0
    var entries: [String: RecomputeCacheEntry] = [:]
}

private let recomputeCacheThreadKey = "JasLib.RecomputeCache"

private func recomputeCacheBox() -> RecomputeCacheBox {
    let dict = Thread.current.threadDictionary
    if let box = dict[recomputeCacheThreadKey] as? RecomputeCacheBox { return box }
    let box = RecomputeCacheBox()
    dict[recomputeCacheThreadKey] = box
    return box
}

/// Epoch the recompute cache: if the `(owner, generation)` pair differs from
/// the current epoch, clear every entry and adopt the new one. Called at each
/// entry point that reads the cache — the paint entry and the selection entry —
/// with `Model.generation` (bumped on every mutation / undo / redo), so this
/// drops the cache on any edit while preserving it across no-edit repaints.
///
/// `owner` IS A NEVER-REUSED COUNTER, NOT AN ADDRESS. It was
/// `ObjectIdentifier(model)` until 2026-08-04, and an address is recycled when
/// its object deallocates: two Models that never coexist shared a token, two
/// fresh ones shared a generation, and the epoch matched across them. The
/// per-hit assert caught it on about one test run in four. See
/// `Model.recomputeIdentity`.
///
/// `owner` IS LOAD-BEARING, and the reason is written down two files away.
/// ``CanvasRenderSignature`` carries a `modelId` because it must distinguish
/// "two tabs whose independent generation counters could otherwise collide at
/// the same value" — the repaint signature had that guard and this cache did
/// not, though it needs exactly the same one. Two documents open at the same
/// generation, each with a symbol master sharing an id (ids are per-document,
/// so "m1" in both is ordinary), would otherwise serve each other's geometry:
/// the instance in one tab paints the master from the other.
///
/// Rust guards the same hazard one layer down, per cache entry, by comparing
/// the target's `Rc::as_ptr`. `Element` is a value type here with no pointer to
/// compare, which is why this port carries the distinction in the epoch
/// instead. Same hazard, same coverage, two dialects.
/// Mint a never-reused epoch owner for an AD-HOC evaluation context — one that
/// is not a `Model` but is still a distinct document state, such as a
/// `RebuildResolver` built from a `Document`.
///
/// Why this exists: the guard "no declared epoch, no cache" is necessary and
/// NOT sufficient. A caller that does not epoch inherits whatever epoch the
/// last caller on this thread left live, so its lookups hit that caller's
/// entries. Measured: after the guard landed, the remaining failures were
/// `elementEvaluatedBBox` tests, which build a `RebuildResolver` and never
/// epoch, colliding on the id "m1" with an earlier test's model. The fix is not
/// to guess whether an epoch belongs to you — it is to DECLARE one.
private let adHocLock = NSLock()
private var adHocCounter: UInt64 = 1 << 40   // far from any Model identity
func nextAdHocEpochOwner() -> UInt64 {
    adHocLock.lock()
    defer { adHocLock.unlock() }
    adHocCounter &+= 1
    return adHocCounter
}

/// Combine a never-reused owner and a per-edit generation into the single
/// `evaluationIdentity` a resolver carries. Distinct owners never collide
/// because the owner occupies the high half; distinct generations within one
/// owner never collide because the generation occupies the low half.
public func recomputeIdentity(owner: UInt64, generation: UInt64) -> UInt64 {
    // 0 is reserved for "names no document state", so never return it.
    let combined = (owner &* 0x1_0000_0000) &+ (generation & 0xFFFF_FFFF)
    return combined == 0 ? 1 : combined
}

func setRecomputeCacheEpoch(owner: UInt64, generation: UInt64) {
    let box = recomputeCacheBox()
    if box.owner != owner || box.generation != generation {
        box.entries.removeAll(keepingCapacity: true)
        box.owner = owner
        box.generation = generation
    }
}

/// True iff `elem`'s OWNED subtree contains a reference anywhere — the purity
/// test deciding whether a target's geometry may be cached. Recurses group /
/// layer children and compound-shape operands (every containment edge
/// ``leaves(_:_:_:_:)`` itself descends). A reference reached by-id is NOT
/// part of the owned subtree, so this detects a reference at its own node, it
/// never follows one. Mirrors Rust `subtree_has_reference`.
func subtreeHasReference(_ elem: Element) -> Bool {
    switch elem {
    case .live(.reference):
        return true
    case .live(.compoundShape(let cs)):
        return cs.operands.contains(where: subtreeHasReference)
    case .live(.transformed(let t)):
        return subtreeHasReference(t.child)
    case .group(let g):
        return g.children.contains(where: subtreeHasReference)
    case .layer(let l):
        return l.children.contains(where: subtreeHasReference)
    default:
        return false
    }
}

/// Obtain the resolved target's geometry via the recompute cache.
/// Caches only pure-geometry targets (no nested reference); ref-containing
/// targets are evaluated fresh every time (recorded `.hasRefs`). The
/// per-reference instance transform is applied by the caller AFTER this returns.
///
/// Correctness gate: on every `.pure` hit, `assert(cached == fresh)` (mirroring
/// the Phase-4b `idIndex == rebuildIdIndex` assert). The fresh eval is inside
/// the `assert` autoclosure, so it runs only in debug (the whole test suite
/// runs in debug); zero release-build cost.
func cachedTargetGeometry(
    targetId: String, target: Element,
    resolver: ElementResolver, visiting: inout VisitSet
) -> [Leaf] {
    let box = recomputeCacheBox()

    // NO DECLARED EPOCH, NO CACHE. `owner == nil` means nobody has said WHICH
    // document state this thread is evaluating, and an id alone does not
    // identify geometry: two documents routinely hold different masters under
    // the same id. Serving a cached ring set here means serving whatever the
    // last caller on this thread happened to leave behind.
    //
    // This is not hypothetical and it is not a test artifact. It was measured
    // on 2026-08-04: the suite failed the per-hit `cached == fresh` assert on
    // ~5 runs in 20, and the tests in flight were exactly the ones that call
    // `evaluateWith` DIRECTLY -- referenceEvaluatesToTargetGeometry,
    // renderRefIndexResolvesReferenceToTarget,
    // instanceResolvesToMasterGeometryFromSymbols -- several of which use the
    // ids "r1"/"m1" for DIFFERENT geometry. None of them epochs, because
    // epoching was only ever done by paint and (later) selection.
    //
    // The earlier repair added `owner` to the epoch and did not fix this,
    // because it only helps callers that CALL it. The lesson is the one this
    // file already learned once: "some other caller runs before me" is not an
    // invariant, it is a habit.
    //
    // 2026-08-20, THE FOURTH SIGHTING, and the reason the opt-in moved: making
    // caching opt-in PER THREAD was still a habit, because an epoch declared by
    // one caller stays live for every later caller on that thread. Serialized,
    // the suite trapped on the same test every run -- a reader reaching
    // `controlPointPositions` through a hand-built resolver, inheriting a
    // Controller's epoch and being served that Controller's `m1`.
    //
    // The opt-in is now PER RESOLVER (``ElementResolver/evaluationIdentity``).
    // A resolver is the thing that answers "what is behind this id", so it is
    // the document context; a caller holding one that names no state gets a
    // fresh answer no matter what the thread's epoch says. The epoch survives
    // as the CLEARING trigger -- it drops the box on an edit -- but it is no
    // longer what authorises a hit.
    guard resolver.evaluationIdentity != 0, box.owner != nil else {
        return leaves(target, nil, resolver, &visiting)
    }

    switch box.entries[targetId] {
    case .pure(let geom, let identity) where identity == resolver.evaluationIdentity:
        // WHY `#if DEBUG` RATHER THAN THE BARE `assert` AUTOCLOSURE THIS USED
        // TO BE: `assert(_:_:)` autocloses its MESSAGE as well as its
        // condition, so a message that names the two geometries would have had
        // to evaluate `fresh` a second time to describe it. Computing it once
        // here costs the same in debug and still nothing in release -- SwiftPM
        // defines DEBUG only for the debug configuration, which is what the
        // whole test suite runs under.
        //
        // The message is the point. This assertion fired on three recorded
        // occasions naming NOTHING -- not the id, not the epoch, not the two
        // answers -- so every sighting was a tally mark rather than evidence,
        // and the defect stayed "a flake" for two weeks.
        #if DEBUG
        do {
            var freshVisit = VisitSet()
            let fresh = leaves(target, nil, resolver, &freshVisit)
            assert(
                geom == fresh,
                """
                reference geometry recompute cache diverged from fresh eval
                  targetId   = \(targetId)
                  epoch      = (owner: \(box.owner.map(String.init) ?? "nil"), \
                generation: \(box.generation))
                  entries    = \(box.entries.count) in this thread's box
                  cached     = \(recomputeDigest(geom))
                  fresh      = \(recomputeDigest(fresh))
                  resolver   = evaluationIdentity \(resolver.evaluationIdentity)
                The entry matched this resolver's evaluationIdentity, so both
                answers claim the same document state and one of them is wrong.
                That is a real divergence, NOT the cross-caller inheritance this
                cache used to suffer -- see ElementResolver.evaluationIdentity.
                """
            )
        }
        #endif
        return geom
    case .pure:
        // An entry for this id exists but was computed for a
        // DIFFERENT document state. This is the case the thread epoch could not
        // see, because it is not a property of the thread. Evaluate fresh and
        // leave the incumbent alone: two live document states sharing an id is
        // ordinary, and evicting on every alternation would make the cache
        // worse than none.
        return leaves(target, nil, resolver, &visiting)
    case .hasRefs:
        // Target contains a nested reference: never serve cached geometry.
        return leaves(target, nil, resolver, &visiting)
    case nil:
        // Cache miss: evaluate fresh, then record by purity.
        let fresh = leaves(target, nil, resolver, &visiting)
        box.entries[targetId] = subtreeHasReference(target)
            ? .hasRefs
            : .pure(fresh, identity: resolver.evaluationIdentity)
        return fresh
    }
}

/// Test/introspection: the cache state for a target, or `nil`
/// if no entry exists.
func recomputeCacheStateForTest(_ targetId: String) -> RecomputeCacheState? {
    switch recomputeCacheBox().entries[targetId] {
    case .pure: return .pure
    case .hasRefs: return .hasRefs
    case nil: return nil
    }
}

/// Test-only: drop all recompute-cache entries and reset the epoch to 0, so
/// each focused test starts from an empty cache.
func clearRecomputeCacheForTest() {
    let box = recomputeCacheBox()
    box.entries.removeAll()
    box.owner = nil
    box.generation = 0
}

// MARK: - From an element to its outline (LIVE.md, the section of that name)

/// The area of an element where it is seen, as rings of corners that are read
/// even-odd: for tests that ask which points it holds.
func elementToPolygonSet(_ elem: Element) -> BoolPolygonSet {
    var visiting = VisitSet()
    let o = unitedLeaves(leaves(elem, nil, NullResolver(), &visiting))
    return outlineRegion([[o]], { $0[0] }, .all).outline.corners(1e-3)
}

/// One shape without members, and its outline where the asker sees it.
struct Leaf: Equatable {
    var elem: Element
    /// Everything between the leaf's own numbers and the asker's. nil when
    /// neither the leaf nor anything around it has a transform.
    var frame: Transform?
    var outline: Outline

    func under(_ t: Transform) -> Leaf {
        Leaf(elem: elem, frame: composedFrames(t, frame), outline: outline.mapped(t))
    }
}

/// `outer` around `inner`; nil is no transform at all. Mirrors Rust `composed`.
func composedFrames(_ outer: Transform?, _ inner: Transform?) -> Transform? {
    if let o = outer, let i = inner { return o.multiply(i) }
    return outer ?? inner
}

/// The leaves of an element that have an outline, in their order, each under
/// its own transform and those around it, and under `over`.
func leaves(
    _ elem: Element, _ over: Transform?, _ resolver: ElementResolver, _ visiting: inout VisitSet
) -> [Leaf] {
    let frame = composedFrames(over, elem.transform)
    switch elem {
    case .group(let g):
        return g.children.flatMap { leaves($0, frame, resolver, &visiting) }
    case .layer(let l):
        return l.children.flatMap { leaves($0, frame, resolver, &visiting) }
    case .live(.reference(let r)):
        let found = r.shownLeaves(resolver, &visiting)
        guard let t = frame else { return found }
        return found.map { $0.under(t) }
    case .live(.transformed(let t)):
        return leaves(t.child, composedFrames(frame, t.matrix), resolver, &visiting)
    default:
        let own = outlineOfLeaf(elem, resolver, &visiting)
        let outline = frame.map(own.mapped) ?? own
        // What holds a number that is not finite has no area.
        if outline.isEmpty || !outline.isFinite { return [] }
        return [Leaf(elem: elem, frame: frame, outline: outline)]
    }
}

/// The outline of an element without members, in its own coordinates.
private func outlineOfLeaf(
    _ elem: Element, _ resolver: ElementResolver, _ visiting: inout VisitSet
) -> Outline {
    switch elem {
    // With one of the radii 0 the corners are square, and are anchors.
    case .rect(let r) where !(r.rx > 0.0 && r.ry > 0.0):
        return Outline(points: [(r.x, r.y), (r.x + r.width, r.y), (r.x + r.width, r.y + r.height), (r.x, r.y + r.height)],
                       rule: .nonzero)
    case .rect(let r): return Outline(path: rectGeometryPathCommands(r), rule: .nonzero)
    case .polygon(let p): return Outline(points: p.points, rule: .nonzero)
    case .polyline(let p): return Outline(points: p.points, rule: .nonzero)
    case .ellipse(let e): return ellipseOutline(e.cx, e.cy, e.rx, e.ry)
    case .path(let p): return Outline(path: p.d, rule: BoolFillRule(p.fillRule))
    // The letters are no outline; the line under them is, for a compound.
    case .textPath(let tp): return Outline(path: tp.d, rule: .evenodd)
    case .live(let v): return v.outlineWith(resolver, &visiting)
    case .line, .text, .group, .layer: return Outline()
    }
}

/// Four curves between the top, right, bottom and left of an ellipse.
private func ellipseOutline(_ cx: Double, _ cy: Double, _ rx: Double, _ ry: Double) -> Outline {
    guard rx > 0.0 && ry > 0.0 else { return Outline() }
    let (kx, ky) = (rx * ellipseKappa, ry * ellipseKappa)
    let top: Pt = (cx, cy - ry), right: Pt = (cx + rx, cy), bottom: Pt = (cx, cy + ry), left: Pt = (cx - rx, cy)
    return .nonZero([[
        .curve(top, (cx + kx, top.1), (right.0, cy - ky), right),
        .curve(right, (right.0, cy + ky), (cx + kx, bottom.1), bottom),
        .curve(bottom, (cx - kx, bottom.1), (left.0, cy + ky), left),
        .curve(left, (left.0, cy - ky), (cx - kx, top.1), top),
    ]])
}

/// Leaves as one area: one alone keeps its outline and its rule. Mirrors Rust
/// `united`.
func unitedLeaves(_ leaves: [Leaf]) -> Outline {
    switch leaves.count {
    case 0: return Outline()
    case 1: return leaves[0].outline
    default: return outlineRegion(leaves.map { [$0.outline] }, { $0.contains(true) }, .all).outline
    }
}

/// What a compound shape makes of its operands, all at once (LIVE.md, the
/// table of *Compound shapes*), and the same as an outline that is read
/// even-odd. One operand gives itself; none gives nothing.
func applyOperation(_ op: CompoundOperation, _ operands: [[Leaf]]) -> (ResultRegion, Outline) {
    let outlines = operands.map { $0.map(\.outline) }
    func any(_ c: [Bool]) -> Bool { c.contains(true) }
    let region: ResultRegion
    switch op {
    case .union: region = outlineRegion(outlines, any, .all)
    case .intersection: region = outlineRegion(outlines, { !$0.contains(false) }, .all)
    case .exclude: region = outlineRegion(outlines, { $0.filter { $0 }.count % 2 == 1 }, .all)
    case .subtractFront where operands.count < 2: region = outlineRegion(outlines, any, .all)
    case .subtractFront: region = outlineRegion(outlines, { any(Array($0.dropLast())) && !$0[$0.count - 1] }, .all)
    }
    // One that is there alone stays as it was drawn, from its first point.
    let there = outlines.enumerated().flatMap { i, o in o.enumerated().map { (i, $0.offset, $0.element) } }
    if there.count == 1, region.isLeaf(there[0].0, there[0].1, there[0].2) {
        return (region, .evenOdd(there[0].2.rings))
    }
    return (region, region.outline)
}

/// What a compound shape's saved form means. 1: MAKE could copy its operands'
/// transform onto the wrapper, and the operands' own were not drawn. 2: each
/// operand is drawn through its own transform. A file that says nothing is 1.
/// Mirrors Rust `COMPOUND_SCHEMA`.
let compoundSchema = 2

/// The transform a compound shape saved under schema 1 wears under schema 2.
///
/// MAKE used to put the operands' transform on the wrapper because the
/// operands' own were not drawn; now they are, so it would count twice. `worn`
/// is the wrapper's, `operandsWorn` the operands' own in order, all as saved.
/// Taken off where it can be told: the wrapper still wears exactly what the
/// front operand wears, or every operand wears one transform and the wrapper
/// was turned again after. Anything else is left. Mirrors Rust
/// `without_carried_transform`.
func withoutCarriedTransform(_ worn: Transform?, operandsWorn: [Transform?]) -> Transform? {
    guard let w = worn, let last = operandsWorn.last, let front = last else { return worn }
    if w == front { return nil }
    guard let back = front.inverse(), operandsWorn.allSatisfy({ $0 == front }) else { return worn }
    return w.multiply(back)
}

/// The rings a boolean reads: the flattened points of each piece of `d`
/// (``pathPieces(_:)``), so a piece drawn right after a close begins where the closed one
/// began. A close adds no point: the reader of a ring closes it, an open piece too. A
/// piece of fewer than three points is no ring. Mirrors Rust `flatten_path_to_rings`.
public func flattenPathToRings(_ d: [PathCommand]) -> BoolPolygonSet {
    pathPieces(d).map { piece in
        if case .closePath? = piece.last { return flattenPathCommands(piece.dropLast()) }
        return flattenPathCommands(piece)
    }.filter { $0.count >= 3 }
}

// MARK: - GeneratedElem — parametric concept instance (CONCEPTS.md §6)

/// A `Generated` live element: a parametric concept instance. It stores the
/// concept pack id and the parameter values; its geometry is produced by
/// evaluating the concept's generator expression with the parameters bound under
/// `param`. Unlike `Recorded`/`Reference` it has no by-id inputs — a generator is
/// self-contained — so it needs only the concept registry, not element
/// resolution. Mirrors Rust `GeneratedElem`. Common props are carried inline,
/// matching `RecordedElem`'s layout.
public struct GeneratedElem: Equatable {
    /// The concept pack this instance is generated from.
    public var conceptId: String
    /// Parameter values, bound under `param` when the generator runs.
    public var params: [String: Any]
    public var fill: Fill?
    public var stroke: Stroke?
    public var id: String?
    /// This generated element's user-visible name (`common.name`, SVG
    /// `inkscape:label`). See ``CompoundShape/name`` for why this slot exists
    /// and why the initializer parameter carries no default.
    public var name: String?
    public var transform: Transform?
    public var opacity: Double
    public var locked: Bool
    public var visibility: Visibility
    public var blendMode: BlendMode
    public var mask: Mask?

    public init(
        conceptId: String,
        params: [String: Any],
        name: String?,
        fill: Fill? = nil,
        stroke: Stroke? = nil,
        id: String? = nil,
        transform: Transform? = nil,
        opacity: Double = 1.0,
        locked: Bool = false,
        visibility: Visibility = .preview,
        blendMode: BlendMode = .normal,
        mask: Mask? = nil
    ) {
        self.conceptId = conceptId
        self.params = params
        self.name = name
        self.fill = fill
        self.stroke = stroke
        self.id = id
        self.transform = transform
        self.opacity = opacity
        self.locked = locked
        self.visibility = visibility
        self.blendMode = blendMode
        self.mask = mask
    }

    /// A generated element owns no children and has no by-id dependencies — it is
    /// self-contained (its inputs are the concept id + parameters).
    public var dependencies: [ElementRef] { [] }

    /// Manual `Equatable`: `params` is `[String: Any]` (not Equatable), so compare
    /// it by canonical JSON (the same deterministic serialization the codec
    /// emits), and every other field structurally.
    public static func == (lhs: GeneratedElem, rhs: GeneratedElem) -> Bool {
        lhs.conceptId == rhs.conceptId
            && lhs.fill == rhs.fill
            && lhs.stroke == rhs.stroke
            && lhs.id == rhs.id
            && lhs.name == rhs.name
            && lhs.transform == rhs.transform
            && lhs.opacity == rhs.opacity
            && lhs.locked == rhs.locked
            && lhs.visibility == rhs.visibility
            && lhs.blendMode == rhs.blendMode
            && lhs.mask == rhs.mask
            && canonicalRecordedValue(lhs.params) == canonicalRecordedValue(rhs.params)
    }

    /// Resolve the concept via the registry, evaluate its generator with `params`
    /// bound under `param`, and turn the resulting list of [x,y] points into a
    /// ring. An unknown concept, or a generator that does not produce a point
    /// list, yields an empty set — never a trap. Mirrors Rust
    /// `GeneratedElem::evaluate_with`.
    func evaluateWith(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> Outline {
        guard let def = resolver.resolveConcept(conceptId) else { return Outline() }
        let result = evaluate(def.generator, context: ["param": params])
        guard case .list(let items) = result else { return Outline() }
        var ring: [(Double, Double)] = []
        for item in items {
            guard let coords = item.value as? [Any], coords.count == 2,
                  let x = generatedNum(coords[0]), let y = generatedNum(coords[1]) else {
                continue
            }
            ring.append((x, y))
        }
        return Outline(points: ring, rule: .evenodd)
    }
}

/// Read a numeric value from an `Any` (NSNumber / Double / Int), or nil.
private func generatedNum(_ v: Any) -> Double? {
    jsonNumber(v)
}

// MARK: - Transformed (a live transform OPERATION over one child)

/// A `Transformed` live element: one child drawn under an affine `matrix`,
/// with the operation's own Scale Strokes choice (council 2026-10-16, ruling
/// 4: *"the transform remains in the element tree, and the rectangle stays a
/// rectangle"*). The child is never rewritten. Mirrors jas_dioxus
/// `TransformedElem`.
///
/// ⚖️ THE TWO CASES ARE TWO DRAWINGS, NOT TWO WIDTHS: `scaleStrokes == true`
/// draws the child UNDER the matrix (its stroke is outlined, then scaled);
/// `false` draws the child's geometry MAPPED through the matrix with the
/// stroke at its own width ("the stroke should stay 1pt" on every edge, under
/// any matrix). The canvas half is `drawTransformed` in CanvasSubwindow.
public struct TransformedElem: Equatable {
    /// One-element storage: a struct cannot hold its own enum inline.
    private var childStorage: [Element]
    /// The element the operation applies to.
    public var child: Element {
        get { childStorage[0] }
        set { childStorage = [newValue] }
    }
    /// The operation's matrix, in the wrapper's own coordinates (the
    /// wrapper's `transform`, if any, applies outside it).
    public var matrix: Transform
    /// The operation's Scale Strokes choice.
    public var scaleStrokes: Bool
    public var id: String?
    public var name: String?
    public var transform: Transform?
    public var opacity: Double
    public var locked: Bool
    public var visibility: Visibility
    public var blendMode: BlendMode
    public var mask: Mask?

    public init(
        child: Element,
        matrix: Transform,
        scaleStrokes: Bool,
        name: String? = nil,
        id: String? = nil,
        transform: Transform? = nil,
        opacity: Double = 1.0,
        locked: Bool = false,
        visibility: Visibility = .preview,
        blendMode: BlendMode = .normal,
        mask: Mask? = nil
    ) {
        self.childStorage = [child]
        self.matrix = matrix
        self.scaleStrokes = scaleStrokes
        self.name = name
        self.id = id
        self.transform = transform
        self.opacity = opacity
        self.locked = locked
        self.visibility = visibility
        self.blendMode = blendMode
        self.mask = mask
    }

    /// The operation's whole matrix over the child's LOCAL geometry: the
    /// child's own transform first, then `matrix`.
    public var childToWrapper: Transform {
        if let t = child.transform { return matrix.multiply(t) }
        return matrix
    }

    /// The child's region, mapped into the wrapper's coordinates.
    func evaluateWith(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> Outline {
        unitedLeaves(leaves(child, matrix, resolver, &visiting))
    }

    /// The child's bounds, boxed through its own transform and then the matrix.
    public var bounds: BBox { aabbThrough(child.bounds, childToWrapper) }

    /// RELEASE TRANSFORM: the child alone, with the operation composed in so
    /// the picture is unchanged (EDIT_SEMANTICS_FREEZE §3.4). ON composes the
    /// matrix into the child's transform; OFF bakes it into the child's
    /// coordinates with the width kept (`mapElementGeometry`). The wrapper's
    /// own transform composes on top and the child wears its looks (`wearing`);
    /// its id and name end with it. OFF over a live copy, a recorded or a
    /// generated shape is not ended: the child has no coordinates to hold it, so
    /// the wrapper stays. Mirrors jas_dioxus `TransformedElem::released`.
    public func released() -> Element {
        if !scaleStrokes && keepsItsOperation(child) { return .live(.transformed(self)) }
        let out = scaleStrokes ? placedUnder(matrix, child) : mapElementGeometry(child, matrix)
        return wearing(self, out, transform: transform)
    }
}

// MARK: - LiveVariant

/// Closed-world enum over all known LiveKinds. Adding a new kind adds
/// one case here; the top-level `Element` enum only ever has one
/// `.live(LiveVariant)` case.
public enum LiveVariant: Equatable {
    case compoundShape(CompoundShape)
    case reference(ReferenceElem)
    case recorded(RecordedElem)
    case generated(GeneratedElem)
    case transformed(TransformedElem)

    public var kind: String {
        switch self {
        case .compoundShape: return "compound_shape"
        case .reference: return "reference"
        case .recorded: return "recorded"
        case .generated: return "generated"
        case .transformed: return "transformed"
        }
    }

    public var kindSchemaVersion: Int {
        if case .compoundShape = self { return compoundSchema }
        return 1
    }

    /// This live element's own stable id. Both conformers carry their
    /// identity inline (CompoundShape.id / ReferenceElem.id) since `.live`
    /// has no flat `Element.id` slot. Mirrors how the reference's
    /// `common.id` flows through the generic id machinery in Rust/Python.
    public var id: String? {
        switch self {
        case .compoundShape(let cs): return cs.id
        case .reference(let r): return r.id
        case .recorded(let rec): return rec.id
        case .generated(let gen): return gen.id
        case .transformed(let t): return t.id
        }
    }

    /// This live element's user-visible name. Every conformer carries one
    /// inline, exactly as it carries its id — jas_dioxus reads the same value
    /// off `common().name` for all four kinds.
    public var name: String? {
        switch self {
        case .compoundShape(let cs): return cs.name
        case .reference(let r): return r.name
        case .recorded(let rec): return rec.name
        case .generated(let gen): return gen.name
        case .transformed(let t): return t.name
        }
    }

    public var fill: Fill? {
        switch self {
        case .compoundShape(let cs): return cs.fill
        case .reference(let r): return r.fill
        case .recorded(let rec): return rec.fill
        case .generated(let gen): return gen.fill
        // A wrapper's paint is its child's: it is an operation, not a shape.
        case .transformed(let t): return t.child.fill
        }
    }

    public var stroke: Stroke? {
        switch self {
        case .compoundShape(let cs): return cs.stroke
        case .reference(let r): return r.stroke
        case .recorded(let rec): return rec.stroke
        case .generated(let gen): return gen.stroke
        // A wrapper's paint is its child's: it is an operation, not a shape.
        case .transformed(let t): return t.child.stroke
        }
    }

    /// The paint this element holds itself, which is what the codecs store. A
    /// Transformed wrapper holds none: `fill` and `stroke` answer with its
    /// child's. Mirrors Rust `own_paint`.
    public var ownPaint: (fill: Fill?, stroke: Stroke?) {
        if case .transformed = self { return (nil, nil) }
        return (fill, stroke)
    }

    public var opacity: Double {
        switch self {
        case .compoundShape(let cs): return cs.opacity
        case .reference(let r): return r.opacity
        case .recorded(let rec): return rec.opacity
        case .generated(let gen): return gen.opacity
        case .transformed(let t): return t.opacity
        }
    }

    public var transform: Transform? {
        switch self {
        case .compoundShape(let cs): return cs.transform
        case .reference(let r): return r.transform
        case .recorded(let rec): return rec.transform
        case .generated(let gen): return gen.transform
        case .transformed(let t): return t.transform
        }
    }

    public var locked: Bool {
        switch self {
        case .compoundShape(let cs): return cs.locked
        case .reference(let r): return r.locked
        case .recorded(let rec): return rec.locked
        case .generated(let gen): return gen.locked
        case .transformed(let t): return t.locked
        }
    }

    public var visibility: Visibility {
        switch self {
        case .compoundShape(let cs): return cs.visibility
        case .reference(let r): return r.visibility
        case .recorded(let rec): return rec.visibility
        case .generated(let gen): return gen.visibility
        case .transformed(let t): return t.visibility
        }
    }

    public var blendMode: BlendMode {
        switch self {
        case .compoundShape(let cs): return cs.blendMode
        case .reference(let r): return r.blendMode
        case .recorded(let rec): return rec.blendMode
        case .generated(let gen): return gen.blendMode
        case .transformed(let t): return t.blendMode
        }
    }

    public var mask: Mask? {
        switch self {
        case .compoundShape(let cs): return cs.mask
        case .reference(let r): return r.mask
        case .recorded(let rec): return rec.mask
        case .generated(let gen): return gen.mask
        case .transformed(let t): return t.mask
        }
    }

    public var operands: [Element] {
        switch self {
        case .compoundShape(let cs): return cs.operands
        // A reference owns no children; its target is a dependency edge.
        case .reference: return []
        // A recorded element owns no children; its inputs are by-id edges.
        case .recorded: return []
        // A generated element owns no children; its geometry comes from the generator.
        case .generated: return []
        // The wrapped child is owned. Not yet editable through (route 4,
        // slice 3); listed so walks that ask what a live element OWNS see it.
        case .transformed(let t): return [t.child]
        }
    }

    /// Stable-id inputs reached by reference rather than containment, in
    /// deterministic order. Default empty for containment kinds (compound
    /// shape owns its operands); the reference reports its target, the
    /// recorded element its recipe inputs. Mirrors Rust
    /// `LiveElement::dependencies`.
    public var dependencies: [ElementRef] {
        switch self {
        case .compoundShape: return []
        case .reference(let r): return r.dependencies
        case .recorded(let rec): return rec.dependencies
        case .generated(let gen): return gen.dependencies
        // The child is OWNED, so it is no by-id edge.
        case .transformed: return []
        }
    }

    /// The outline of what the element shows, in its own coordinates.
    func outlineWith(_ resolver: ElementResolver, _ visiting: inout VisitSet) -> Outline {
        switch self {
        case .compoundShape(let cs): return cs.evaluateWith(resolver, &visiting)
        case .reference(let r): return r.evaluateWith(resolver, &visiting)
        case .recorded(let rec): return rec.evaluateWith(resolver, &visiting)
        case .generated(let gen): return gen.evaluateWith(resolver, &visiting)
        case .transformed(let t): return t.evaluateWith(resolver, &visiting)
        }
    }

    public var bounds: BBox {
        switch self {
        case .compoundShape(let cs): return cs.bounds
        // Resolver-free bounds are degenerate for a reference (its geometry
        // lives elsewhere); resolver-aware bounds land with render wiring (1b).
        case .reference: return (0, 0, 0, 0)
        // Likewise degenerate for a recorded element — its geometry is
        // replayed from inputs (mirrors ReferenceElem; Rust stubs the same).
        case .recorded: return (0, 0, 0, 0)
        // Degenerate too for a generated element — geometry comes from the generator.
        case .generated: return (0, 0, 0, 0)
        case .transformed(let t): return t.bounds
        }
    }

    // MARK: - Mutators returning a new value

    public func withLocked(_ locked: Bool) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.locked = locked
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.locked = locked
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.locked = locked
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.locked = locked
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.locked = locked
            return .transformed(updated)
        }
    }

    public func withVisibility(_ visibility: Visibility) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.visibility = visibility
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.visibility = visibility
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.visibility = visibility
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.visibility = visibility
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.visibility = visibility
            return .transformed(updated)
        }
    }

    /// Return a copy with the live element's own `opacity` replaced. Every
    /// conformer already STORES `opacity` (and reports it through the
    /// ``opacity`` accessor); only the setter was missing, which made
    /// `Element.withCommon`'s live arm a silent no-op for a Properties-panel
    /// Opacity edit while jas_dioxus wrote it through `common_mut()`.
    public func withOpacity(_ opacity: Double) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.opacity = opacity
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.opacity = opacity
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.opacity = opacity
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.opacity = opacity
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.opacity = opacity
            return .transformed(updated)
        }
    }

    /// Return a copy with the live element's own `blendMode` replaced. The
    /// `withOpacity` note applies verbatim.
    public func withBlendMode(_ blendMode: BlendMode) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.blendMode = blendMode
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.blendMode = blendMode
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.blendMode = blendMode
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.blendMode = blendMode
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.blendMode = blendMode
            return .transformed(updated)
        }
    }

    public func withTransform(_ transform: Transform?) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.transform = transform
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.transform = transform
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.transform = transform
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.transform = transform
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.transform = transform
            return .transformed(updated)
        }
    }

    public func withFill(_ fill: Fill?) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.fill = fill
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.fill = fill
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.fill = fill
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.fill = fill
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.child = JasLib.withFill(t.child, fill: fill)
            return .transformed(updated)
        }
    }

    public func mapFills(_ f: (Fill) -> Fill) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.fill = cs.fill.map(f)
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.fill = r.fill.map(f)
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.fill = rec.fill.map(f)
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.fill = gen.fill.map(f)
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.child = JasLib.mapElementFills(t.child, f)
            return .transformed(updated)
        }
    }

    public func mapStrokes(_ f: (Stroke) -> Stroke) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.stroke = cs.stroke.map(f)
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.stroke = r.stroke.map(f)
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.stroke = rec.stroke.map(f)
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.stroke = gen.stroke.map(f)
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.child = JasLib.mapElementStrokes(t.child, f)
            return .transformed(updated)
        }
    }

    public func withStroke(_ stroke: Stroke?) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.stroke = stroke
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.stroke = stroke
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.stroke = stroke
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.stroke = stroke
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.child = JasLib.withStroke(t.child, stroke: stroke)
            return .transformed(updated)
        }
    }

    public func withMask(_ mask: Mask?) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.mask = mask
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.mask = mask
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.mask = mask
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.mask = mask
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.mask = mask
            return .transformed(updated)
        }
    }

    /// Return a copy with the live element's own stable `id` replaced
    /// (pass `nil` to clear). Every conformer stamps its inline id,
    /// so `Controller.assignId` / `clearingIds` work over a compound,
    /// reference, or recorded element exactly as over any other id-bearing
    /// element — matching the reference implementations' generic
    /// `common_mut().id = ...`.
    public func withId(_ id: String?) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.id = id
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.id = id
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.id = id
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.id = id
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.id = id
            return .transformed(updated)
        }
    }

    /// Return a copy with the live element's own `name` replaced (pass `nil`
    /// to clear). The twin of ``withId(_:)``, and the setter half of ``name``:
    /// jas_dioxus writes this through the generic `common_mut().name`, so a
    /// rename must reach a live element in this port too.
    public func withName(_ name: String?) -> LiveVariant {
        switch self {
        case .compoundShape(let cs):
            var updated = cs
            updated.name = name
            return .compoundShape(updated)
        case .reference(let r):
            var updated = r
            updated.name = name
            return .reference(updated)
        case .recorded(let rec):
            var updated = rec
            updated.name = name
            return .recorded(updated)
        case .generated(let gen):
            var updated = gen
            updated.name = name
            return .generated(updated)
        case .transformed(let t):
            var updated = t
            updated.name = name
            return .transformed(updated)
        }
    }
}

// MARK: - Path addressing through a Transformed wrapper (route 4 slice 3b)

extension Element {
    /// The children a PATH can address: a Group's or Layer's children, and a
    /// Transformed wrapper's single child (`[.., w, 0]`). Empty for anything
    /// else. Deliberately separate from the container walks: generic walks
    /// treat a wrapper as one leaf; path resolution reaches through it.
    /// Compound-shape operands stay unaddressable. Twin of Rust
    /// `Element::path_children`.
    public var pathChildren: [Element] {
        switch self {
        case .group(let g): return g.children
        case .layer(let l): return l.children
        case .live(.transformed(let t)): return [t.child]
        default: return []
        }
    }

    /// What a group or a layer holds, a layer in a layer too; nil for any other
    /// element. Rust `is_group_or_layer` and `children`.
    public var members: [Element]? {
        switch self {
        case .group(let g): return g.children
        case .layer(let l): return l.children
        default: return nil
        }
    }

    /// The frame this element gives its path children: its own transform, and
    /// for a Transformed wrapper its transform after its matrix (`W·M`; the
    /// child is drawn at `W·M·C·p` under BOTH Scale Strokes values). `nil` is
    /// the identity. Twin of Rust `Element::child_frame_transform`.
    public var childFrameTransform: Transform? {
        if case .live(.transformed(let t)) = self {
            return t.transform.map { $0.multiply(t.matrix) } ?? t.matrix
        }
        return transform
    }
}
