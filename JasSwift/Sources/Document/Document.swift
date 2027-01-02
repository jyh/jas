import Foundation
import Collections

/// A path identifies an element by its position in the document tree.
/// Each integer is a child index at that level.
/// `[0]` → layers[0] (a Layer).
/// `[0, 2]` → layers[0].children[2].
/// `[0, 2, 1]` → layers[0].children[2] (a group), child 1.
public typealias ElementPath = [Int]

/// Sorted, de-duplicated collection of control-point indices.
///
/// Invariant: the backing array is sorted ascending and contains no
/// duplicates. All constructors and mutators preserve it, so callers
/// can rely on deterministic iteration order and binary-search
/// membership checks.
public struct SortedCps: Equatable, Hashable {
    private var indices: [UInt16]

    public init() { self.indices = [] }

    /// Build a sorted-unique `SortedCps` from any sequence of `Int` CP indices.
    public init<S: Sequence>(_ seq: S) where S.Element == Int {
        var v = seq.map { UInt16($0) }
        v.sort()
        // Drop adjacent duplicates.
        var dedup: [UInt16] = []
        dedup.reserveCapacity(v.count)
        for x in v {
            if dedup.last != x { dedup.append(x) }
        }
        self.indices = dedup
    }

    public static func single(_ i: Int) -> SortedCps {
        var s = SortedCps()
        s.indices = [UInt16(i)]
        return s
    }

    public func contains(_ i: Int) -> Bool {
        let v = UInt16(i)
        var lo = 0, hi = indices.count
        while lo < hi {
            let mid = (lo + hi) >> 1
            if indices[mid] < v { lo = mid + 1 }
            else if indices[mid] > v { hi = mid }
            else { return true }
        }
        return false
    }

    public var count: Int { indices.count }
    public var isEmpty: Bool { indices.isEmpty }

    /// Iterate CP indices in ascending order.
    public func toArray() -> [Int] { indices.map { Int($0) } }

    /// Insert `i`; no-op if already present.
    public mutating func insert(_ i: Int) {
        let v = UInt16(i)
        var lo = 0, hi = indices.count
        while lo < hi {
            let mid = (lo + hi) >> 1
            if indices[mid] < v { lo = mid + 1 }
            else if indices[mid] > v { hi = mid }
            else { return }
        }
        indices.insert(v, at: lo)
    }

    /// Symmetric difference (XOR) of two sorted sets.
    public func symmetricDifference(_ other: SortedCps) -> SortedCps {
        var out: [UInt16] = []
        out.reserveCapacity(indices.count + other.indices.count)
        var a = 0, b = 0
        while a < indices.count && b < other.indices.count {
            if indices[a] < other.indices[b] { out.append(indices[a]); a += 1 }
            else if indices[a] > other.indices[b] { out.append(other.indices[b]); b += 1 }
            else { a += 1; b += 1 }
        }
        out.append(contentsOf: indices[a...].dropFirst(0))
        out.append(contentsOf: other.indices[b...].dropFirst(0))
        var result = SortedCps()
        result.indices = out
        return result
    }
}

/// Per-element selection state: either the element is fully selected
/// (`all`) or only a subset of its control points are selected
/// (`partial`).
public enum SelectionKind: Equatable, Hashable {
    case all
    case partial(SortedCps)

    /// True if control-point index `i` is selected. `.all` contains
    /// every index; `.partial(s)` checks against the sorted vector.
    public func contains(_ i: Int) -> Bool {
        switch self {
        case .all: return true
        case .partial(let s): return s.contains(i)
        }
    }

    /// Number of selected CPs. The caller supplies `total` so `.all`
    /// can answer without knowing it at construction time.
    public func count(total: Int) -> Int {
        switch self {
        case .all: return total
        case .partial(let s): return s.count
        }
    }

    /// True when every CP of an element with `total` CPs is selected.
    public func isAll(total: Int) -> Bool {
        switch self {
        case .all: return true
        case .partial(let s): return s.count == total
        }
    }

    /// Return an explicit set of selected CPs for an element with
    /// `total` CPs.
    public func toSorted(total: Int) -> SortedCps {
        switch self {
        case .all: return SortedCps(0..<total)
        case .partial(let s): return s
        }
    }
}

/// Per-element selection entry: which element, and how it is selected.
///
/// Equality and hashing are by **path only**, so two `ElementSelection`
/// values with the same path but different `kind`s are considered
/// equal — `Selection` is effectively a path-keyed map.
public struct ElementSelection: Equatable, Hashable {
    public let path: ElementPath
    public let kind: SelectionKind

    public init(path: ElementPath, kind: SelectionKind = .all) {
        self.path = path
        self.kind = kind
    }

    /// Convenience: build an `.all` selection entry for `path`.
    public static func all(_ path: ElementPath) -> ElementSelection {
        ElementSelection(path: path, kind: .all)
    }

    /// Convenience: build a `.partial` selection entry for `path` from
    /// any sequence of CP indices.
    public static func partial<S: Sequence>(_ path: ElementPath, _ cps: S) -> ElementSelection
    where S.Element == Int {
        ElementSelection(path: path, kind: .partial(SortedCps(cps)))
    }

    // Hash/equality by path only so Selection behaves as a path-keyed collection
    public func hash(into hasher: inout Hasher) {
        hasher.combine(path)
    }

    public static func == (lhs: ElementSelection, rhs: ElementSelection) -> Bool {
        lhs.path == rhs.path
    }

    /// Full equality including selection kind (for tests).
    public func exactlyEquals(_ other: ElementSelection) -> Bool {
        path == other.path && kind == other.kind
    }
}

/// A selection is an ORDERED ARRAY of `ElementSelection` entries, unique by
/// path. RULED 2026-07-28 (transcripts/LAYER_STRUCTURE.md §10, D6).
///
/// **Ruled on determinism, not performance.** This was `Set<ElementSelection>`.
/// A `Set`'s iteration order is per-process hash order, and both copy paths
/// iterate `doc.selection` — measured: five selected elements over ten separate
/// test processes gave ten different orders and document order not once. The
/// z-order of a copied fragment is part of the artwork, so a paste that stacks
/// differently between two runs of the same build is a defect. Rust's
/// `Selection` is `Vec<ElementSelection>`; this is now the identical
/// representation.
///
/// **Deliberately NOT an ordered-set type.** `swift-collections` is already a
/// dependency (`Package.swift:12`; `TreeDictionary` is live in this file and in
/// `Model.swift`), so
/// `OrderedSet` would have been free — the ruling turns on the OTHER reason:
/// identical representation across the active ports beats the convenience.
///
/// **THE COST, and where it is actually paid.** `Set` gave free deduplication;
/// an array does not. The migration made the COMPILER enumerate every insertion
/// site — 28 in production, 23 more in the test targets — and each was answered
/// individually against its jas_dioxus counterpart rather than blanket-guarded.
///
/// The audit's result, measured: a `contains(where:)` guard at all 24 of them
/// left the whole Swift suite GREEN when removed, so 24 of those guards were
/// redundant and are NOT here. Rust reaches the same conclusion by construction
/// — it pushes plainly at every site but three, because a path enumerated from
/// `layers[li].children[ci]` cannot repeat. The guards that remain are exactly
/// the ones jas_dioxus also writes, at the two places a duplicate is genuinely
/// reachable: `Controller.addToSelection` (its whole contract is idempotence)
/// and the magic wand's "add" mode (a new match may already be selected).
///
/// The canonical-JSON selection serializer no longer sorts, so if a duplicate
/// ever does appear it is visible in every golden carrying a multi-entry
/// selection — `add_to_selection_twice_on_one_path_yields_one_entry` in
/// `test_fixtures/operations/select_all_top_level.json` is the case that reds.
public typealias Selection = [ElementSelection]

/// `selection` without the entries whose ancestor is in it too: to select a
/// container is to select what is in it, so the outermost entry stands for both,
/// and an operation that goes entry by entry reaches nothing twice
/// (LAYER_STRUCTURE.md §16.4). What stays keeps its order. Twin of Rust `outermost`.
public func outermost(_ selection: Selection) -> Selection {
    // No entry of one depth covers another: the usual selection, and nothing is built.
    guard let depth = selection.first?.path.count,
          selection.contains(where: { $0.path.count != depth }) else { return selection }
    let paths = Set(selection.map(\.path))
    return selection.filter { es in !(1..<max(1, es.path.count)).contains { paths.contains(Array(es.path.prefix($0))) } }
}

/// A document consisting of an ordered list of layers, a selection,
/// and a list of artboards (with document-global options).
public struct Document: Equatable {
    public let layers: [Layer]
    /// Off-canvas master store for Symbols (SYMBOLS.md §2, Fork S1). Each
    /// master is a plain `Element` keyed by its `id`; instances are
    /// `ReferenceElem`s targeting a master id. AUTHORITATIVE document data
    /// (unlike the derived dependency index), so it IS part of Equatable and
    /// every codec. It is NOT in `layers`, so render and hit-test never touch
    /// it (masters are never painted). Storage order is unconstrained, but it
    /// MUST be emitted sorted-by-id at every order-dependent site (codecs,
    /// resolver, index) per §2 "deterministic order".
    public let symbols: [Element]
    public let selectedLayer: Int
    public let selection: Selection
    /// Print-page regions. The at-least-one-artboard invariant
    /// (ARTBOARDS.md) is enforced by the init: if `artboards` is
    /// passed empty, a default Letter artboard is seeded. Parsers
    /// that want the "empty artboards, trust load-time repair
    /// elsewhere" semantic should use `init(rawLayers:..., rawArtboards:...)`.
    public let artboards: [Artboard]
    /// Document-global artboard display toggles (fade outside,
    /// update while dragging).
    public let artboardOptions: ArtboardOptions
    /// Per-document Document Setup state: bleed, image outline display,
    /// substituted-glyph highlight (PRINT.md §Phase 1A).
    public let documentSetup: DocumentSetup
    /// Per-document Print dialog last-used state (PRINT.md §Phase 1B).
    public let printPreferences: PrintPreferences

    public init(
        layers: [Layer] = [Layer(name: "Layer", children: [])],
        symbols: [Element] = [],
        selectedLayer: Int = 0,
        selection: Selection = [],
        artboards: [Artboard] = [],
        artboardOptions: ArtboardOptions = .default,
        documentSetup: DocumentSetup = .default,
        printPreferences: PrintPreferences = .default
    ) {
        self.layers = layers
        self.symbols = symbols
        self.selectedLayer = selectedLayer
        self.selection = selection
        self.artboards = artboards
        self.artboardOptions = artboardOptions
        self.documentSetup = documentSetup
        self.printPreferences = printPreferences
    }

    /// Fresh-document initializer: seeds one default artboard via the
    /// at-least-one-artboard invariant (ARTBOARDS.md). Use this for
    /// explicit "new document" flows (File → New, workspace session
    /// restore) rather than the generic `init`. Internal rebuilds
    /// (setDocument, replaceElement, etc.) preserve the caller's
    /// current artboards, including explicit empty.
    public static func newEmptyDocument(
        idGenerator: () -> String = generateArtboardId
    ) -> Document {
        Document(
            layers: [Layer(name: "Layer", children: [])],
            artboards: ensureArtboardsInvariant([], idGenerator: idGenerator).artboards
        )
    }

    /// Parser-facing init: accepts whatever artboards the caller
    /// decoded, no invariant enforcement. Used by `testJsonToDocument`
    /// and similar legacy-fixture readers.
    public init(
        rawLayers: [Layer],
        rawSymbols: [Element] = [],
        rawSelectedLayer: Int,
        rawSelection: Selection,
        rawArtboards: [Artboard],
        rawArtboardOptions: ArtboardOptions,
        rawDocumentSetup: DocumentSetup = .default,
        rawPrintPreferences: PrintPreferences = .default
    ) {
        self.layers = rawLayers
        self.symbols = rawSymbols
        self.selectedLayer = rawSelectedLayer
        self.selection = rawSelection
        self.artboards = rawArtboards
        self.artboardOptions = rawArtboardOptions
        self.documentSetup = rawDocumentSetup
        self.printPreferences = rawPrintPreferences
    }

    /// Copy-with-changes: return a Document identical to `self` except
    /// for the fields explicitly passed. Use this instead of the
    /// designated `Document(...)` initializer for in-place edits — the
    /// designated init's empty defaults silently drop unset fields,
    /// and "drop the artboards every time the selection changes" is
    /// what made the artboard frame disappear after a selection
    /// mutation.
    public func replacing(
        layers: [Layer]? = nil,
        symbols: [Element]? = nil,
        selectedLayer: Int? = nil,
        selection: Selection? = nil,
        artboards: [Artboard]? = nil,
        artboardOptions: ArtboardOptions? = nil,
        documentSetup: DocumentSetup? = nil,
        printPreferences: PrintPreferences? = nil
    ) -> Document {
        Document(
            layers: layers ?? self.layers,
            symbols: symbols ?? self.symbols,
            selectedLayer: selectedLayer ?? self.selectedLayer,
            selection: selection ?? self.selection,
            artboards: artboards ?? self.artboards,
            artboardOptions: artboardOptions ?? self.artboardOptions,
            documentSetup: documentSetup ?? self.documentSetup,
            printPreferences: printPreferences ?? self.printPreferences
        )
    }

    /// Layers eye-button (regular click): cycle the visibility of the element
    /// at `path` Preview -> Outline -> Invisible -> Preview and, when it
    /// becomes Invisible, drop it (and its descendants) from the selection.
    /// Pure. Mirrors Rust `cycle_element_visibility_at`, OCaml
    /// `Document.cycle_element_visibility_at`, and the Python eye handler.
    public func cyclingElementVisibility(at path: ElementPath) -> Document {
        settingElementVisibility(at: path, getElement(path).visibility.cycled)
    }

    /// The Layers solo's write (STATUS-jas item 8): the element at `path`'s OWN
    /// visibility set to `visibility`; nothing is written onto its descendants.
    /// An element that becomes invisible leaves the selection with its
    /// descendants, as the eye cycle's does. Mirrors Rust
    /// `Document::setting_element_visibility` and the reference's
    /// `setting_element_visibility`.
    public func settingElementVisibility(at path: ElementPath, _ visibility: Visibility) -> Document {
        let e = getElement(path)
        let doc = replaceElement(path, with: e.withVisibility(visibility))
        if visibility == .invisible {
            let filtered = doc.selection.filter {
                !($0.path == path || $0.path.starts(with: path))
            }
            return doc.replacing(selection: filtered)
        }
        return doc
    }

    /// The Layers rename commit (STATUS-jas item 38): the element at `path` is
    /// named `name`; an empty name clears it, so the row shows its type label.
    /// A path naming no element returns the document unchanged. Mirrors Rust
    /// `Document::naming_element` and the reference's `naming_element`.
    public func namingElement(at path: ElementPath, _ name: String) -> Document {
        guard let e = tryGetElement(path) else { return self }
        // `withName` already reads an empty name as no name, for every kind.
        return replaceElement(path, with: e.withName(name))
    }

    /// Layers LOCK-button behaviour — the twin of
    /// ``cyclingElementVisibility(at:)``, which the eye button has had
    /// factored out (and testable) all along while the lock button's
    /// identical document work stayed inlined in a SwiftUI closure. Pure.
    /// Mirrors Rust `renderer.rs` `toggle_element_lock_at`.
    ///
    /// Two things happen, in this order:
    ///   1. the element's own `locked` flips — and ONLY the element's own, at
    ///      any depth. A container's lock reaches its contents by INHERITANCE
    ///      (``effectiveLocked(_:)``), never by being written onto them;
    ///   2. locking removes the element AND its descendants from the
    ///      selection, exactly as ``cyclingElementVisibility(at:)`` does
    ///      when an element becomes `.invisible`.
    ///
    /// Step 2 is not cosmetic: nothing downstream refuses to move or delete
    /// a selected element for being locked, so a lock that left the
    /// selection alone left locked content draggable (D5a).
    ///
    /// The MATERIALIZATION that used to sit between the two — writing
    /// `locked = true` onto every direct child and restoring a caller-owned
    /// table of prior states on unlock — was REPEALED by
    /// transcripts/LAYER_STRUCTURE.md §13 (RULED 2026-07-28). It cannot
    /// coexist with inheritance: kept together they double-apply, and the
    /// children end up carrying flags an artist never set, which then survive
    /// into the saved file. The `savedToRestore` parameter went with it, and
    /// so did `YamlPanelBodyView.savedLockStates` and jas_dioxus's
    /// `AppState.layers_saved_lock_states`.
    public func togglingElementLock(at path: ElementPath) -> Document {
        guard let e = tryGetElement(path) else { return self }
        let wasUnlocked = !e.isLocked
        let doc = replaceElement(path, with: e.withLocked(wasUnlocked))
        // Locking an element removes it and its descendants from selection.
        if wasUnlocked {
            let filtered = doc.selection.filter {
                !($0.path == path || $0.path.starts(with: path))
            }
            return doc.replacing(selection: filtered)
        }
        return doc
    }

    /// Return the ElementSelection for the given path, or nil.
    public func getElementSelection(_ path: ElementPath) -> ElementSelection? {
        selection.first { $0.path == path }
    }

    /// Return the set of all element paths in the selection.
    public var selectedPaths: Set<ElementPath> {
        Set(selection.map(\.path))
    }

    /// Every element `id` present in this document: the whole layer forest
    /// (recursing into groups and nested layers, and into the operands a live
    /// compound shape OWNS) plus the off-canvas symbol masters. Id-less
    /// elements contribute nothing.
    ///
    /// This is the avoid-set for `mintUniqueIds` at every element-id mint.
    /// Masters ARE included: a master's id is a real element id that instances
    /// target by name, so a canvas element must not be minted onto it. Rust's
    /// `Document::element_ids` is the twin.
    ///
    /// Deliberately UNLIKE `rebuildIdIndex`, which leaves out top layers and
    /// masks on purpose (a reference does not find what is there). The two
    /// walks answer different questions: "what may a reference name?" vs
    /// "what id is already taken?". Uniqueness spans the whole document
    /// (REFERENCE_GRAPH.md §2.5), so this one must be wider.
    public var elementIds: Set<String> {
        var out: Set<String> = []
        for top in layers.map(Element.layer) + symbols {
            top.forEachPartIncludingMasks { if let id = $0.id { out.insert(id) } }
        }
        return out
    }

    /// The bounding box of all layers combined: what Fit in Window frames
    /// (`documentBounds`) and what the SVG writer puts in the root `viewBox`.
    /// Mirrors Rust's `Document::bounds`.
    ///
    /// RESOLVED, because a symbol instance measures its TARGET's geometry (the
    /// resolver-less `Element.bounds` answers a zero box at the origin for
    /// reference, recorded and generated kinds); and a layer or element that
    /// occupies nothing (an empty layer, a dangling reference) contributes
    /// nothing rather than the origin. (0, 0, 0, 0) when nothing occupies
    /// anything.
    public var bounds: BBox {
        guard !layers.isEmpty else { return (0, 0, 0, 0) }
        let resolver = IdIndexResolver(index: rebuildIdIndex(self))
        // The accumulator keeps the EXTREMES (min x, min y, max x, max y), as
        // `resolvedChildrenBounds` does one level down and as the reference
        // does: a running (x, y, w, h) re-derives each max as x + w and can
        // land an ulp off it from the third occupied layer on.
        var acc: (Double, Double, Double, Double)?
        for layer in layers {
            guard let own = resolvedBoundsWith(.layer(layer), resolver, { $0.bounds })
            else { continue }
            let b = boxInParent(.layer(layer), own)
            if let (ax, ay, bx, by) = acc {
                acc = (min(ax, b.x), min(ay, b.y),
                       max(bx, b.x + b.width), max(by, b.y + b.height))
            } else {
                acc = (b.x, b.y, b.x + b.width, b.y + b.height)
            }
        }
        guard let (ax, ay, bx, by) = acc else { return (0, 0, 0, 0) }
        return (x: ax, y: ay, width: bx - ax, height: by - ay)
    }

    /// The smallest box around the painted boxes of what is selected, on the
    /// page: what Zoom to Selection frames. What occupies nothing gives nothing;
    /// nil when nothing does.
    public var selectionBounds: BBox? {
        let resolver = IdIndexResolver(index: rebuildIdIndex(self))
        var acc: (Double, Double, Double, Double)?
        for es in selection {
            guard let e = tryGetElement(es.path),
                  resolvedBoundsWith(e, resolver, { $0.bounds }) != nil,
                  let b = elementBoxOnPage(self, es.path, resolver, { $0.bounds })
            else { continue }
            if let (ax, ay, bx, by) = acc {
                acc = (min(ax, b.x), min(ay, b.y),
                       max(bx, b.x + b.width), max(by, b.y + b.height))
            } else {
                acc = (b.x, b.y, b.x + b.width, b.y + b.height)
            }
        }
        guard let (ax, ay, bx, by) = acc else { return nil }
        return (x: ax, y: ay, width: bx - ax, height: by - ay)
    }

    /// Return the element at the given path.
    public func getElement(_ path: ElementPath) -> Element {
        guard !path.isEmpty else { fatalError("Path must be non-empty") }
        var node: Element = .layer(layers[path[0]])
        for idx in path.dropFirst() {
            node = childrenOf(node)[idx]
        }
        return node
    }

    /// Bounds-checked element lookup. Returns `nil` for an empty path
    /// or any index that falls outside its level (a stale selection /
    /// dangling path), instead of trapping like `getElement`. Mirrors
    /// the Rust `Document::get_element -> Option<&Element>` contract so
    /// callers that may hold paths into a since-mutated document (e.g.
    /// the active-document view derived from a stale selection) degrade
    /// gracefully rather than crash.
    public func tryGetElement(_ path: ElementPath) -> Element? {
        guard let first = path.first else { return nil }
        guard first >= 0, first < layers.count else { return nil }
        var node: Element = .layer(layers[first])
        for idx in path.dropFirst() {
            // `pathChildren`, not `childrenOf`: a leaf has none, so a path
            // walking THROUGH one is dangling (nil), never a trap.
            let children = node.pathChildren
            guard idx >= 0, idx < children.count else { return nil }
            node = children[idx]
        }
        return node
    }

    /// Effective visibility of the element at `path`, computed as the
    /// minimum of the visibilities of every element along the path
    /// from the root layer down to the target. A parent Group/Layer
    /// caps the visibility of everything it contains: if any
    /// ancestor is `.invisible`, the result is `.invisible`
    /// regardless of the target's own flag.
    public func effectiveVisibility(_ path: ElementPath) -> Visibility {
        guard !path.isEmpty else { return .preview }
        guard path[0] < layers.count else { return .preview }
        var node: Element = .layer(layers[path[0]])
        var effective = node.visibility
        for idx in path.dropFirst() {
            // A leaf has no children: a path through one stops here, as
            // Rust's `effective_visibility` does.
            let children = node.pathChildren
            guard idx >= 0, idx < children.count else { return effective }
            node = children[idx]
            if node.visibility < effective { effective = node.visibility }
        }
        return effective
    }

    /// Effective LOCK of the element at `path`: the OR of the `locked` flags
    /// of every element along the path from the root layer down to the target.
    /// A Group or Layer's lock locks everything it contains, at every depth.
    ///
    /// RULED by JYH 2026-07-28 (transcripts/LAYER_STRUCTURE.md §13): lock is
    /// INHERITED, not materialized. The repealed design wrote `locked = true`
    /// onto a container's direct children and kept a restore table; this one
    /// stores nothing and reads down the path, exactly as
    /// ``effectiveVisibility(_:)`` does. Because the fold is an OR, a child
    /// CANNOT be unlocked inside a locked parent — JYH ruled that
    /// expressiveness loss explicitly, so there is deliberately no escape
    /// hatch here.
    ///
    /// An empty or unresolvable path is NOT locked: nothing is protected by an
    /// address that names no artwork, and a caller that cannot find its element
    /// must not be told the missing thing is locked.
    ///
    /// The twin is jas_dioxus `Document::effective_locked`.
    public func effectiveLocked(_ path: ElementPath) -> Bool {
        guard !path.isEmpty else { return false }
        guard path[0] >= 0, path[0] < layers.count else { return false }
        var node: Element = .layer(layers[path[0]])
        var locked = node.isLocked
        for idx in path.dropFirst() {
            let children = childrenOf(node)
            guard idx >= 0, idx < children.count else { return locked }
            node = children[idx]
            if node.isLocked { locked = true }
        }
        return locked
    }

    /// Is the ACTIVE layer — the one plain Paste targets — effectively locked?
    ///
    /// RULED by JYH 2026-07-28 (transcripts/LAYER_STRUCTURE.md §15): plain Paste
    /// REFUSES into a locked active layer, because the artist picked that layer
    /// explicitly and landing artwork elsewhere would silently override an
    /// explicit choice.
    ///
    /// **THIS IS ONE DEFINITION SERVING TWO CONSUMERS, deliberately.** The
    /// ENFORCEMENT reads it (`activePasteTarget` in `OpApply.swift`) and so does
    /// the AFFORDANCE — it is the `active_document.active_layer_locked` menu
    /// predicate that greys `paste` and `paste_in_place` out
    /// (`buildMenuContext` in `JasCommands.swift`). A menu that greyed an item
    /// out on one rule while the code refused on another would be worse than
    /// either alone, and there is no second rule here to drift to.
    ///
    /// A document with NO LAYERS is not locked: there is nothing to protect, and
    /// paste's own empty-document no-op is a different refusal with a different
    /// cause. The out-of-range clamp mirrors `pasteFragmentInto`'s.
    ///
    /// The twin is jas_dioxus `Document::active_layer_locked`.
    public var activeLayerLocked: Bool {
        if layers.isEmpty { return false }
        let active = min(max(selectedLayer, 0), layers.count - 1)
        return effectiveLocked([active])
    }

    /// `element`, drawn on the page, as it is written into the layer `layer`:
    /// a layer with a transform of its own shows it where it was drawn.
    func drawn(_ element: Element, intoLayer layer: Int) -> Element {
        guard layers.indices.contains(layer), let frame = layers[layer].transform else { return element }
        return drawnInto(element, frame)
    }

    /// Where the mask of the element at `path` stands on the page: under what
    /// the containers wear and, linked, under the element's own transform, else
    /// under the one it had when it was unlinked (CANVAS.md, *Where the mask
    /// lies*). Nil is no transform, or no mask. Mirrors Rust `mask_frame`.
    func maskFrame(_ path: ElementPath) -> Transform? {
        guard let masked = tryGetElement(path), let mask = masked.mask else { return nil }
        let under = mask.linked ? masked.transform : mask.unlinkTransform
        guard let above = accumulatedTransform(self, path, includeOwn: false) else { return under }
        return under.map { above.multiply($0) } ?? above
    }

    /// Whether the ACTIVE layer takes no new drawing: it is locked, or hidden,
    /// so that the drawing would seem to vanish (transcripts/LAYERS.md,
    /// "Drawing on a layer"). A paste asks for the lock alone
    /// (``activeLayerLocked``). The twin is jas_dioxus
    /// `Document::active_layer_refuses_drawing`.
    public var activeLayerRefusesDrawing: Bool {
        if layers.isEmpty { return false }
        let active = min(max(selectedLayer, 0), layers.count - 1)
        return activeLayerLocked || effectiveVisibility([active]) == .invisible
    }

    /// `elems` in a row among the children of `path`'s parent, the first of them
    /// at `path`. The parent is rebuilt only to reach its children, so every
    /// field of its own stays (EDIT_SEMANTICS_FREEZE.md, the bystander clause).
    /// Among the layers each stands as a layer.
    public func insertElements(_ elems: [Element], at path: ElementPath) -> Document {
        guard let at = path.last else { return self }
        if path.count == 1 {
            var newLayers = layers
            newLayers.insert(contentsOf: elems.map(asLayer), at: min(at, layers.count))
            return Document(layers: newLayers, symbols: symbols, selectedLayer: selectedLayer, selection: selection, artboards: artboards, artboardOptions: artboardOptions, documentSetup: documentSetup, printPreferences: printPreferences)
        }
        let parent = Array(path.dropLast())
        guard let holder = tryGetElement(parent), let members = holder.members else { return self }
        return replaceElement(parent, with: withChildren(holder, Array(members[..<at]) + elems + members[at...]))
    }

    /// `element` as it stands among the layers, where only layers can: what is
    /// none gets a nameless layer around it, as in a saved file. So New Symbol
    /// leaves a layer with an instance in a layer's place.
    private func asLayer(_ element: Element) -> Layer {
        if case .layer(let l) = element { return l }
        return Layer(children: [element])
    }

    /// Return a new document with the element at path replaced by newElem.
    public func replaceElement(_ path: ElementPath, with newElem: Element) -> Document {
        guard !path.isEmpty else { fatalError("Path must be non-empty") }
        var newLayers = layers
        if path.count == 1 {
            newLayers[path[0]] = asLayer(newElem)
        } else {
            let layerElem = replaceInGroup(.layer(layers[path[0]]), Array(path.dropFirst()), newElem)
            // replaceInGroup always returns a Group or Layer, so this branch is unreachable.
            guard case .layer(let l) = layerElem else { fatalError("unreachable") }
            newLayers[path[0]] = l
        }
        return Document(layers: newLayers, symbols: symbols, selectedLayer: selectedLayer, selection: selection, artboards: artboards, artboardOptions: artboardOptions, documentSetup: documentSetup, printPreferences: printPreferences)
    }

    /// Return a new document with all `(path, element)` pairs replaced in a
    /// single pass, copying each touched container's `children` array at most
    /// once instead of once per path (row 569).
    public func replaceElements(_ updates: [(ElementPath, Element)]) -> Document {
        if updates.isEmpty { return self }
        var newLayers = layers
        var byLayer: [Int: [(ArraySlice<Int>, Element)]] = [:]
        var layerOrder: [Int] = []
        for (path, newElem) in updates {
            guard let li = path.first else { fatalError("Path must be non-empty") }
            if path.count == 1 {
                newLayers[li] = asLayer(newElem)
                byLayer.removeValue(forKey: li)
            } else {
                if byLayer[li] == nil { layerOrder.append(li) }
                byLayer[li, default: []].append((path.dropFirst(), newElem))
            }
        }
        for li in layerOrder {
            guard let layerUpdates = byLayer.removeValue(forKey: li) else { continue }
            let layerElem = replaceManyInNode(.layer(newLayers[li]), layerUpdates)
            guard case .layer(let l) = layerElem else { fatalError("unreachable") }
            newLayers[li] = l
        }
        return Document(layers: newLayers, symbols: symbols, selectedLayer: selectedLayer, selection: selection, artboards: artboards, artboardOptions: artboardOptions, documentSetup: documentSetup, printPreferences: printPreferences)
    }
    /// Return a new document with newElem inserted immediately after path.
    public func insertElementAfter(_ path: ElementPath, element newElem: Element) -> Document {
        guard !path.isEmpty else { fatalError("Path must be non-empty") }
        var newLayers = layers
        if path.count == 1 {
            guard case .layer(let l) = newElem else {
                fatalError("Inserting at layer level requires a .layer element")
            }
            newLayers.insert(l, at: path[0] + 1)
        } else {
            let layerElem = insertAfterInGroup(.layer(layers[path[0]]), Array(path.dropFirst()), newElem)
            // insertAfterInGroup always returns a Group or Layer, so this branch is unreachable.
            guard case .layer(let l) = layerElem else { fatalError("unreachable") }
            newLayers[path[0]] = l
        }
        return Document(layers: newLayers, symbols: symbols, selectedLayer: selectedLayer, selection: selection, artboards: artboards, artboardOptions: artboardOptions, documentSetup: documentSetup, printPreferences: printPreferences)
    }

    /// Return a new document with the element at path removed.
    public func deleteElement(_ path: ElementPath) -> Document {
        guard !path.isEmpty else { fatalError("Path must be non-empty") }
        let path = deletionTarget(path)
        var newLayers = layers
        if path.count == 1 {
            newLayers.remove(at: path[0])
        } else {
            let layerElem = removeFromGroup(.layer(layers[path[0]]), Array(path.dropFirst()))
            // removeFromGroup always returns a Group or Layer, so this branch is unreachable.
            guard case .layer(let l) = layerElem else { fatalError("unreachable") }
            newLayers[path[0]] = l
        }
        return Document(layers: newLayers, symbols: symbols, selectedLayer: selectedLayer, selection: selection, artboards: artboards, artboardOptions: artboardOptions, documentSetup: documentSetup, printPreferences: printPreferences)
    }

    /// Return a new document with all selected elements removed and selection cleared.
    /// What deleting `path` removes: the path itself, except that a
    /// Transformed wrapper never loses its child, so deleting a wrapped child
    /// (`[.., w, 0]`) deletes the wrapper, at every depth of nesting (route 4
    /// slice 3b). Twin of Rust `Document::deletion_target`.
    public func deletionTarget(_ path: ElementPath) -> ElementPath {
        var p = path
        while p.count > 2, case .live(.transformed)? = tryGetElement(Array(p.dropLast())) {
            p = Array(p.dropLast())
        }
        return p
    }

    public func deleteSelection() -> Document {
        let sortedPaths = Set(
            selection.filter { tryGetElement($0.path) != nil }.map { deletionTarget($0.path) }
        )
            .sorted { $0.lexicographicallyPrecedes($1) }.reversed()
        var doc = self
        var activeLayer = doc.selectedLayer
        for path in sortedPaths where doc.tryGetElement(path) != nil {
            doc = doc.deleteElement(path)
            if path.count == 1 && path[0] < activeLayer {
                activeLayer -= 1
            }
        }
        let newLayer = doc.layers.isEmpty ? 0 : min(max(0, activeLayer), doc.layers.count - 1)
        return Document(layers: doc.layers,
                           symbols: symbols,
                           selectedLayer: newLayer,
                           selection: [],
                           artboards: artboards,
                           artboardOptions: artboardOptions,
                           documentSetup: documentSetup,
                           printPreferences: printPreferences)
    }
}

// MARK: - id→element index (REFERENCE_GRAPH.md §2.3/§2.4)

/// The persistent id→element index (REFERENCE_GRAPH.md §2.4). A
/// `TreeDictionary` (swift-collections HAMT) gives O(log n) lookup/insert,
/// O(1) structure-sharing copy (so each undo snapshot carries the index
/// cheaply — see ``Model``), and value semantics so it can be paired with the
/// snapshot without an authoritative-state risk. It is `Equatable` because
/// `Element` is, which lets the debug-only gate compare a stored index against
/// a from-scratch rebuild by value. Mirrors Rust's `rpds::RedBlackTreeMap`
/// (`IdIndex`); §2.3 explicitly permits each app to pick its own persistent
/// map, so equivalence is pinned on `resolve()` *results*, not on the map type.
public typealias IdIndex = TreeDictionary<String, Element>

/// Build the persistent id→element index from `doc`. This is the SINGLE
/// canonical walk (REFERENCE_GRAPH.md §2.3 trust mechanism): it is both the
/// builder that populates the Model's companion index (so paint reads it
/// without rebuilding) AND the oracle the gate compares against. The walk is
/// identical to the pre-companion per-paint rebuild, so the resulting map's
/// values are bit-identical — zero behavior change.
///
/// Indexes id-bearing descendants of every layer — top-level layer ids are not
/// resolution targets (references target shapes), matching the Rust reference.
///
/// Also indexes `doc.symbols` (SYMBOLS.md §2): each master is walked with the
/// same discipline so a `ReferenceElem` instance can resolve a
/// master by its `id`. Unlike a top-level layer, a master's OWN id is a valid
/// target (a master is reached only through a reference), so each master is
/// indexed directly (its own id + id-bearing descendants), not skipped.
/// Masters live off-canvas (not in `layers`), so indexing them here makes them
/// resolvable WITHOUT ever making them painted — the whole point of the
/// off-canvas store. Masters are sorted by id first so a (well-formed:
/// impossible) duplicate-id master resolves deterministically (first-by-id
/// wins), matching the §2 deterministic-order rule.
public func rebuildIdIndex(_ doc: Document) -> IdIndex {
    var index = IdIndex()
    for layer in doc.layers {
        for child in layer.children {
            collectRefIds(child, into: &index)
        }
    }
    let sortedMasters = doc.symbols.sorted { ($0.id ?? "") < ($1.id ?? "") }
    for master in sortedMasters {
        collectRefIds(master, into: &index)
    }
    return index
}

/// Recursive worker for ``rebuildIdIndex``. First-occurrence wins (the
/// unique-id invariant means no collisions in practice; this just makes the
/// build deterministic), so an already-present id is never overwritten.
private func collectRefIds(_ elem: Element, into index: inout IdIndex) {
    if let id = elem.id, index[id] == nil {
        index[id] = elem
    }
    switch elem {
    case .group(let g): for c in g.children { collectRefIds(c, into: &index) }
    case .layer(let l): for c in l.children { collectRefIds(c, into: &index) }
    case .live(.transformed(let t)): collectRefIds(t.child, into: &index)
    // An original that became an operand keeps its copies (LIVE.md).
    case .live(.compoundShape(let cs)): for o in cs.operands { collectRefIds(o, into: &index) }
    default: break
    }
}

/// An `ElementResolver` that reads an already-built ``IdIndex`` (the Phase-4b
/// paint seam). The canvas installs the Model's persistent index here instead
/// of rebuilding per paint; lookups are O(log n) against the structure-shared
/// map. Mirrors Rust's `RenderResolver` reading the installed `IdIndex`.
public struct IdIndexResolver: ElementResolver {
    private let index: IdIndex

    /// See ``ElementResolver/evaluationIdentity``. 0 unless the caller names a
    /// document state, and 0 means "never cached" -- correct, and slower.
    public let evaluationIdentity: UInt64

    /// Resolve against `index` WITHOUT naming a document state. Every lookup
    /// through this resolver is evaluated fresh.
    ///
    /// This is the right initializer for a caller that built its own index from
    /// a Document in hand and has no persistent identity to offer. It used to
    /// be the only one, and callers using it were nonetheless served the last
    /// epoch-declaring caller's cached geometry; that is the defect the
    /// identity closes.
    public init(index: IdIndex) {
        self.index = index
        self.evaluationIdentity = 0
    }

    /// Resolve against `index` AS a named document state, so evaluated
    /// reference geometry may be cached and reused across repaints of it.
    ///
    /// `identity` must be never-reused for the life of the process and must
    /// change whenever the document changes -- ``Model/recomputeIdentity``
    /// paired with ``Model/generation`` is exactly such a value, and
    /// ``recomputeIdentity(owner:generation:)`` combines them.
    public init(index: IdIndex, identity: UInt64) {
        self.index = index
        self.evaluationIdentity = identity
    }
    public func resolve(_ id: ElementRef) -> Element? { index[id.id] }
    public func resolveConcept(_ conceptId: String) -> ConceptDef? {
        conceptDefFromRegistry(conceptId)
    }
}

/// Resolve a concept pack from the bundled workspace registry (CONCEPTS.md 3b),
/// so a placed Generated instance evaluates its concept's geometry on the render
/// path. Mirrors Rust `RenderResolver.resolve_concept` (reads the cached
/// workspace). Concepts are static workspace data, so this is cheap.
func conceptDefFromRegistry(_ conceptId: String) -> ConceptDef? {
    guard let ws = WorkspaceData.load(),
          let c = ws.concept(conceptId),
          let generator = c["generator"] as? String else { return nil }
    let closed = jsonBool(c["closed"]) ?? true
    return ConceptDef(generator: generator, closed: closed)
}

/// The resolver over a whole document, for a reader that may meet no live
/// element: the index is built at the first question and kept for the rest.
/// It names no document state, so nothing it answers is cached. Mirrors Rust
/// `DocResolver`.
final class DocResolver: ElementResolver {
    private let doc: Document
    private lazy var index = rebuildIdIndex(doc)
    init(_ doc: Document) { self.doc = doc }
    func resolve(_ id: ElementRef) -> Element? { index[id.id] }
    func resolveConcept(_ conceptId: String) -> ConceptDef? { conceptDefFromRegistry(conceptId) }
}

// MARK: - RebuildResolver (REFERENCE_GRAPH.md §2.4 — rebuild-on-demand)

/// An `ElementResolver` that rebuilds the id→element index from a `Document`
/// on construction (the rebuild-on-demand strategy). Retained as the
/// convenience build-and-resolve used by the resolver/symbols fixtures and any
/// caller that lacks a precomputed index; the hot paint path reads the Model's
/// persistent companion index via ``IdIndexResolver`` instead (no per-paint
/// rebuild). Delegates to ``rebuildIdIndex`` so its `resolve()` results are
/// identical to the companion index. Mirrors Rust's `register_ref_index`.
public struct RebuildResolver: ElementResolver {
    private let inner: IdIndexResolver

    /// Build the index from `doc` (via the shared ``rebuildIdIndex`` walk) and
    /// wrap it in an ``IdIndexResolver``.
    public init(document doc: Document) {
        // A rebuilt index from a Document IS a named document state, so this
        // resolver carries an identity of its own. It is minted fresh per
        // construction: two RebuildResolvers over equal Documents are still two
        // states as far as this cache is concerned, which is the conservative
        // answer and the one that cannot be wrong.
        let identity = nextAdHocEpochOwner()
        self.inner = IdIndexResolver(index: rebuildIdIndex(doc), identity: identity)
        // Building an index from a Document IS declaring a document context, so
        // it declares an epoch too. Without this the resolver inherits whichever
        // epoch was last live on this thread and reads that caller's cached
        // geometry for any id they share — measured as an intermittent
        // `cached == fresh` assert failure at roughly one run in ten.
        setRecomputeCacheEpoch(owner: identity, generation: 0)
    }

    public var evaluationIdentity: UInt64 { inner.evaluationIdentity }
    public func resolve(_ id: ElementRef) -> Element? { inner.resolve(id) }
    public func resolveConcept(_ conceptId: String) -> ConceptDef? {
        inner.resolveConcept(conceptId)
    }
}

// MARK: - Private helpers

/// The children a path walks through: a Group's or Layer's, and a Transformed
/// wrapper's single child (`[.., w, 0]`, route 4 slice 3b). Traps for anything
/// else, as before.
private func childrenOf(_ elem: Element) -> [Element] {
    switch elem {
    case .group, .layer, .live(.transformed): return elem.pathChildren
    default: fatalError("Element has no children")
    }
}

/// A Transformed wrapper's single slot can be REPLACED and never inserted into
/// or removed from, so a wrapper never gains or loses its child. Rust's
/// `insert_*_in_children` / `remove_from_children` skip a wrapper the same way
/// (it offers no `children_mut`).
private func isWrapper(_ elem: Element) -> Bool {
    if case .live(.transformed) = elem { return true }
    return false
}

/// Replace a container's children and change NOTHING else.
///
/// EDIT_SEMANTICS_FREEZE.md T4, the BYSTANDER CLAUSE: *an edit preserves,
/// unchanged, every element it does not name — including the containers it
/// rebuilds to reach its target.* `replaceInGroup` / `removeFromGroup` /
/// `insertAfterInGroup` rebuild every container on the path down to the element
/// the caller named, and those containers are bystanders.
///
/// This used to be a private twin that rebuilt Layer/Group from FOUR fields,
/// destroying the container's `id`, `mask`, `blendMode`, `visibility`,
/// `isolatedBlending`, `knockoutGroup` and a Group's `name` on EVERY nested
/// element edit in the port — so a hidden group un-hid itself when a shape
/// inside it moved, and every reference bound to a container's id was orphaned.
/// It now delegates to `Group.withChildren` / `Layer.withChildren`
/// (`Geometry/Element.swift`), which forward every field, so there is ONE
/// children-rebuild body per container kind and the omission is not expressible
/// twice. Rust needs no twin at all: `replace_element` rewrites the child slot
/// in place, so the parent's `common` is never reconstructed.
private func withChildren(_ elem: Element, _ newChildren: [Element]) -> Element {
    switch elem {
    case .group(let g):
        return .group(g.withChildren(newChildren))
    case .layer(let l):
        return .layer(l.withChildren(newChildren))
    case .live(.transformed(var t)) where newChildren.count == 1:
        t.child = newChildren[0]
        return .live(.transformed(t))
    default:
        fatalError("Element has no children")
    }
}

private func insertAfterInGroup(_ node: Element, _ rest: [Int], _ newElem: Element) -> Element {
    if rest.count == 1 && isWrapper(node) { return node }
    var children = childrenOf(node)
    if rest.count == 1 {
        children.insert(newElem, at: rest[0] + 1)
    } else {
        children[rest[0]] = insertAfterInGroup(children[rest[0]], Array(rest.dropFirst()), newElem)
    }
    return withChildren(node, children)
}

private func replaceInGroup(_ node: Element, _ rest: [Int], _ newElem: Element) -> Element {
    var children = childrenOf(node)
    if rest.count == 1 {
        children[rest[0]] = newElem
    } else {
        children[rest[0]] = replaceInGroup(children[rest[0]], Array(rest.dropFirst()), newElem)
    }
    return withChildren(node, children)
}

private func replaceManyInNode(_ node: Element, _ updates: [(ArraySlice<Int>, Element)]) -> Element {
    var children = childrenOf(node)
    var deeper: [Int: [(ArraySlice<Int>, Element)]] = [:]
    var deeperOrder: [Int] = []
    for (rest, newElem) in updates {
        let idx = rest.first!
        if rest.count == 1 {
            children[idx] = newElem
            deeper.removeValue(forKey: idx)
        } else {
            if deeper[idx] == nil { deeperOrder.append(idx) }
            deeper[idx, default: []].append((rest.dropFirst(), newElem))
        }
    }
    for idx in deeperOrder {
        guard let sub = deeper.removeValue(forKey: idx) else { continue }
        children[idx] = replaceManyInNode(children[idx], sub)
    }
    return withChildren(node, children)
}

private func removeFromGroup(_ node: Element, _ rest: [Int]) -> Element {
    if rest.count == 1 && isWrapper(node) { return node }
    var children = childrenOf(node)
    if rest.count == 1 {
        children.remove(at: rest[0])
    } else {
        children[rest[0]] = removeFromGroup(children[rest[0]], Array(rest.dropFirst()))
    }
    return withChildren(node, children)
}
