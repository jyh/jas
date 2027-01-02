import Foundation

/// Document controller (MVC pattern).
///
/// The Controller provides mutation operations on the Model's document.
/// Since Document is immutable (a struct), mutations produce a new
/// Document that replaces the old one in the Model.
public class Controller {
    public let model: Model

    public init(model: Model = Model()) {
        self.model = model
    }

    public var document: Document {
        model.document
    }

    public func setDocument(_ document: Document) {
        model.editDocument(document)
    }

    public func setFilename(_ filename: String) {
        model.filename = filename
    }

    /// Append a layer. T4: this speaks to `layers` and nothing else, so it goes
    /// through `Document.replacing`. The inline `Document(...)` it replaced
    /// passed five of eight fields, and the designated init defaults the rest,
    /// so a call to THIS METHOD erased the off-canvas symbol masters
    /// (SYMBOLS.md §6), the Document Setup record and the Print preferences —
    /// the same failure mode `addElement` below carries a comment about.
    /// Scoped exactly: no production caller reaches this method today (its only
    /// callers are tests; the interactive add-layer path is `op_apply`'s
    /// `wrap_in_layer` / layer-insert arms, and Rust has no `add_layer` on
    /// Controller at all), so this repair removes a loaded trap rather than a
    /// user-visible bug.
    public func addLayer(_ layer: Layer) {
        let old = model.document
        model.editDocument(old.replacing(layers: old.layers + [layer]))
    }

    public func removeLayer(at index: Int) {
        let doc = model.document
        var layers = doc.layers
        layers.remove(at: index)
        let (newDoc, remap) = remapSelectionAndLayer(
            doc, doc.replacing(layers: layers), .delete(delPath: [index])
        )
        model.editDocument(newDoc, remap: remap)
    }

    /// Add an element that was drawn with a tool: ``addElement(_:)``, but for a
    /// locked or a hidden active layer, which takes no new drawing. Its
    /// coordinates are the page's; a layer with a transform gets its own.
    public func drawElement(_ element: Element) {
        if !model.drawingRefused && !addToEditedMask(element, drawn: true) { drawIntoActiveLayer(element) }
    }

    /// `element`, drawn on the page, topmost in the active layer and alone
    /// selected, also while a mask is edited (a new text, TYPING.md).
    func drawIntoActiveLayer(_ element: Element) {
        let doc = model.document
        addToActiveLayer(doc.drawn(element, intoLayer: min(max(0, doc.selectedLayer), max(0, doc.layers.count - 1))))
    }

    /// While a mask is edited, `element` at the end of its subtree. `false`
    /// when none is, or when its subtree is no container: the layer gets the
    /// element then.
    /// One that was `drawn` stands on the page and is put where it is seen there.
    func addToEditedMask(_ element: Element, drawn: Bool) -> Bool {
        guard case .mask(let path) = model.editingTarget else { return false }
        return addElementToMask(element, at: path, drawn: drawn)
    }

    /// Add an element to the current editing target and select the
    /// new element. In content-mode (the default), the element is
    /// appended to the selected layer. In mask-editing mode
    /// (OPACITY.md §Preview interactions) the element is appended
    /// to the masked element's mask subtree instead — mask-mode
    /// falls back to the layer path when the mask subtree isn't a
    /// container (shouldn't happen with masks created via
    /// ``makeMaskOnSelection``, but protects against
    /// externally-built masks).
    public func addElement(_ element: Element) {
        // A mask subtree that is no container takes no child: fall through to
        // the layer, so the user's stroke isn't lost.
        if !addToEditedMask(element, drawn: false) { addToActiveLayer(element) }
    }

    /// `element` topmost in the active layer, and alone selected.
    private func addToActiveLayer(_ element: Element) {
        let doc = model.document
        guard !doc.layers.isEmpty else { return }
        let idx = min(max(0, doc.selectedLayer), doc.layers.count - 1)
        let target = doc.layers[idx]
        let childIdx = target.children.count
        // T4: the layer names no part of this edit — the op only appends to it —
        // so every one of ITS fields comes back unchanged. The inline
        // `Layer(name:children:opacity:transform:)` this replaced kept four of
        // eleven, silently erasing the target layer's `id`, `locked`,
        // `visibility`, `blendMode`, `isolatedBlending`, `knockoutGroup` and
        // `mask`. Scoped exactly: this is the commit path behind the
        // `doc.add_element` YAML effect (so every YAML drawing tool), plus
        // TypeTool, TypeOnPathTool and two path-committing arms in
        // YamlToolEffects — i.e. it fired on the artist's every shape. Rust
        // never had the hole: `add_element` appends through
        // `layers[idx].children_mut()`, so the layer is mutated, not rebuilt.
        let newLayer = target.withChildren(target.children + [element])
        var layers = doc.layers
        layers[idx] = newLayer
        let es = ElementSelection.all([idx, childIdx])
        // Preserve every non-layer document field the same structural way:
        // Document's designated initializer defaults symbols / artboards /
        // artboardOptions / documentSetup / printPreferences when they aren't
        // passed, so a shorter call wiped the artboard out from under the user
        // the moment they drew their first shape. `replacing` forwards
        // everything not named, so the off-canvas master store (SYMBOLS.md §6)
        // and the setup/print records survive without a field list to maintain.
        model.editDocument(doc.replacing(layers: layers,
                                         selectedLayer: idx,
                                         selection: [es]))
    }

    /// Stamp a stable `id` onto the element at `path` — the lazy
    /// assign-on-create primitive (REFERENCE_GRAPH.md §4). The id is
    /// minted by the initiator and carried in the operation payload,
    /// never minted here, so every app applies the identical value. A
    /// no-op when the path is invalid. The caller owns identity: this
    /// overwrites any existing id (re-identification is the initiator's
    /// responsibility; reference remapping arrives with the graph).
    public func assignId(_ path: ElementPath, id: String) {
        let doc = model.document
        guard let elem = doc.tryGetElement(path) else { return }
        model.editDocument(doc.replaceElement(path, with: elem.withId(id)))
    }

    /// Create a by-id reference to the element at `targetPath`
    /// (REFERENCE_GRAPH.md §4). Assign-on-create: stamp `targetId` onto the
    /// target *iff* it has no id yet (the lazy-mint trigger); if it already
    /// has one, that id names the edge and `targetId` is ignored. A new
    /// `ReferenceElem` (its own id = `refId`) is then appended via
    /// ``addElement``. Both ids are minted by the initiator and carried in
    /// the operation payload — never minted here — so every app applies the
    /// identical values. A no-op when `targetPath` is invalid. Mirrors Rust
    /// `Controller::create_reference`.
    public func createReference(_ targetPath: ElementPath, targetId: String, refId: String) {
        let doc = model.document
        guard let target = doc.tryGetElement(targetPath) else { return }
        let resolvedId: String
        if let existing = target.id {
            resolvedId = existing
        } else {
            model.editDocument(doc.replaceElement(targetPath, with: target.withId(targetId)))
            resolvedId = targetId
        }
        // A created reference is a 0 -> 1 BIRTH: it wears no operand's
        // identity (EDIT_SEMANTICS_FREEZE.md §3.4), so it is born unnamed.
        // Rust passes `CommonProps { id: Some(ref_id), ..default() }` here,
        // whose `name` is None.
        let reference = Element.live(.reference(ReferenceElem(
            target: ElementRef(resolvedId), name: nil, id: refId)))
        addElement(reference)
    }

    // MARK: - Symbols P2 — operations (SYMBOLS.md §7)
    //
    // Value-in-op: every id is minted by the initiator/UI and carried in the
    // op payload, never minted inside the Controller (same rule as
    // createReference / assignId), so all apps apply identical values. Each
    // clones the doc, mutates, and setDocument — no internal snapshot; the
    // caller owns undo.

    /// Make Symbol (promote): move the element at `path` into `doc.symbols` as
    /// a master and leave a `ReferenceElem` instance in its place (SYMBOLS.md
    /// §7, Fork S6 — the dual of Detach). Assign-on-create: if the element
    /// already has an id, that id is KEPT as the master key and `masterId` is
    /// ignored (mirrors createReference's target rule); otherwise `masterId`
    /// is stamped. The instance carries `id = refId` and targets the master
    /// id. Net: the master lives off-canvas in `symbols`, an instance sits
    /// where the element was, so the canvas looks unchanged (the instance
    /// resolves to the master geometry). A no-op on an invalid path. Mirrors
    /// Rust `Controller::make_symbol`.
    public func makeSymbol(_ path: ElementPath, masterId: String, refId: String) {
        let doc = model.document
        guard let target = doc.tryGetElement(path) else { return }
        // Resolve the master id: keep the element's own id if it has one, else
        // stamp the carried masterId (assign-on-create).
        let resolvedId = target.id ?? masterId
        // The master carries the resolved id.
        let master = target.withId(resolvedId)
        // The in-place instance targets the master id, with its own refId.
        // Born unnamed: the NAME rides with the master, which is `target`
        // itself (only its id is re-stamped). Rust passes a default
        // `CommonProps` here for the same reason.
        let reference = Element.live(.reference(ReferenceElem(
            target: ElementRef(resolvedId), name: nil, id: refId)))
        // Replace the element in place with the instance, then push the master
        // into the off-canvas store. The target subtree moved off-canvas, so
        // any open focus on `path` or its descendants closes cleanly.
        let newDoc = doc.replaceElement(path, with: reference)
        model.editDocument(
            newDoc.replacing(symbols: newDoc.symbols + [master]),
            remap: .clearSubtree(path: path)
        )
    }

    /// Place Instance: append a `ReferenceElem` targeting an existing master
    /// (`masterId`) to the active layer via ``addElement`` (which auto-selects
    /// it) — exactly like createReference's final step (SYMBOLS.md §7). No
    /// offset: placement offset is a UI concern. It is fine if `masterId` does
    /// not currently exist; the instance simply renders empty until the master
    /// appears (dangling is already handled by the resolver). The instance
    /// carries `id = refId`, minted by the initiator. Mirrors Rust
    /// `Controller::place_instance`.
    public func placeInstance(masterId: String, refId: String) {
        // A placed instance is a 0 -> 1 birth; born unnamed, like Rust's
        // `place_instance` (default `CommonProps` but for the id).
        let reference = Element.live(.reference(ReferenceElem(
            target: ElementRef(masterId), name: nil, id: refId)))
        addElement(reference)
    }

    /// Append a new generated instance of `conceptId` (with the given default
    /// `params`) to the active layer and select it (CONCEPTS.md §6). The element
    /// id is minted by the initiator (value-in-op). Mirrors Rust
    /// `Controller::place_concept_instance`.
    public func placeConceptInstance(conceptId: String, params: [String: Any], elemId: String) {
        // A placed concept instance is a 0 -> 1 birth; born unnamed, like
        // Rust's `place_concept_instance` (default `CommonProps` but for id).
        let generated = Element.live(.generated(GeneratedElem(
            conceptId: conceptId, params: params, name: nil, id: elemId)))
        addElement(generated)
    }

    /// Set one parameter on the `GeneratedElem` at `path` to `value`, so the
    /// concept instance re-generates its geometry live (CONCEPTS.md §6.4 — "tune
    /// the same parameters without redoing anything"). Value-in-op: the new
    /// value is carried in the payload. No-op when `path` is invalid or the
    /// element there is not a generated instance. Mirrors Rust
    /// `Controller::set_concept_param`.
    public func setConceptParam(_ path: ElementPath, name: String, value: Double) {
        let doc = model.document
        guard let elem = doc.tryGetElement(path) else { return }
        guard case .live(.generated(var gen)) = elem else { return }
        gen.params[name] = value
        model.editDocument(doc.replaceElement(path, with: .live(.generated(gen))))
    }

    /// Apply a concept operation's RESOLVED `changes` to the generated instance
    /// at `path` (CONCEPTS.md §9): merge each `name -> value` of `changes` into
    /// the `GeneratedElem`'s params (a multi-param generalization of
    /// `setConceptParam`). `changes` is the production-resolved effect of an
    /// operation (value-in-op), so this performs no expression evaluation — it
    /// just writes the values; the geometry re-derives from the generator at the
    /// next render. No-op if `path` is invalid, the element there is not a
    /// generated instance, or `changes` is empty. Mirrors Rust
    /// `Controller::apply_concept_operation`.
    public func applyConceptOperation(_ path: ElementPath, changes: [String: Any]) {
        guard !changes.isEmpty else { return }
        let doc = model.document
        guard let elem = doc.tryGetElement(path) else { return }
        guard case .live(.generated(var gen)) = elem else { return }
        for (name, value) in changes {
            gen.params[name] = value
        }
        model.editDocument(doc.replaceElement(path, with: .live(.generated(gen))))
    }

    /// Promote the raw element at `path` to a live `GeneratedElem` of
    /// `conceptId` with the fitted `params` and placement `transform`
    /// (CONCEPTS.md §10 — the fitter / `promote`). The recovered params + the
    /// origin-centered generator + the placement transform re-render the same
    /// geometry the raw element drew. The original element's identity (id,
    /// opacity, locked, visibility, blend mode, mask) is PRESERVED; only the
    /// placement transform is (re)set. Every operand is value-in-op — the
    /// detection already happened at production time — so this just builds the
    /// element. No-op if `path` is missing. Mirrors Rust
    /// `Controller::promote_to_concept`.
    public func promoteToConcept(
        _ path: ElementPath, conceptId: String,
        params: [String: Any], transform: Transform
    ) {
        let doc = model.document
        guard let existing = doc.tryGetElement(path) else { return }
        // Preserve the raw element's identity; (re)set only the placement. The
        // promotable kinds (Polygon / Polyline) carry an opacity slot the flat
        // Element accessors do not expose, so read it from the concrete struct.
        let opacity: Double = {
            switch existing {
            case .polygon(let p): return p.opacity
            case .polyline(let p): return p.opacity
            default: return 1.0
            }
        }()
        let generated = GeneratedElem(
            conceptId: conceptId,
            params: params,
            // PROMOTE is 1 -> 1 and speaks to the GENERATOR, not the identity:
            // Rust clones the whole `common` here (its own battery is named
            // "preserving the original element's identity (id/name)"). This
            // port hand-listed six fields and could not list `name` at all,
            // so a promoted element silently came back unnamed.
            name: existing.name,
            // A promote re-describes the shape, it does not repaint it.
            fill: existing.fill,
            stroke: existing.stroke,
            id: existing.id,
            transform: transform,
            opacity: opacity,
            locked: existing.isLocked,
            visibility: existing.visibility,
            blendMode: existing.blendMode,
            mask: existing.mask)
        model.editDocument(doc.replaceElement(path, with: .live(.generated(generated))))
    }

    /// Detach (break the link / expand): replace the `ReferenceElem` instance
    /// at `path` with an INDEPENDENT copy of its resolved target (SYMBOLS.md
    /// §7, Fork S6 — the inverse of Make Symbol). The target id is resolved by
    /// a pure lookup over ALL id-bearing elements (`doc.symbols` AND `layers`;
    /// deterministic, no entropy). The copy is born id-less (``clearingIds``,
    /// per the duplication rule) and wears what the instance did: its
    /// transforms, its paint, its opacity, mode and mask, its name
    /// (`ReferenceElem.detached`). The master and every other instance are untouched, and nothing is minted. A no-op
    /// when the path is invalid, not a reference, or the target is
    /// unresolvable. Mirrors Rust `Controller::detach`.
    public func detach(_ path: ElementPath) {
        let doc = model.document
        guard let elem = doc.tryGetElement(path) else { return }
        // Must be a reference instance.
        guard case .live(.reference(let instance)) = elem else { return }
        // An independent copy of what the instance draws, born id-less.
        guard let copy = instance.detached(DocResolver(doc)) else { return }
        model.editDocument(doc.replaceElement(path, with: copy.clearingIds()))
    }

    /// Set the instance `transform` of the `ReferenceElem` at `path` (Symbols
    /// P4, SYMBOLS.md §4 / Fork F2). Value-in-op: the `transform` is carried in
    /// the payload (not minted), letting an instance be mirrored/scaled relative
    /// to its master. This is the instance transform, distinct from the render
    /// CTM (`transform`); the render composition is
    /// `transform` (CTM) ∘ instance `transform`. No-op when `path` is invalid
    /// or the element there is not a reference. Mirrors Rust
    /// `Controller::set_instance_transform`.
    public func setInstanceTransform(_ path: ElementPath, transform: Transform) {
        let doc = model.document
        guard let elem = doc.tryGetElement(path) else { return }
        guard case .live(.reference(var instance)) = elem else { return }
        // Rebuild the reference with the instance transform set, preserving the
        // target, render CTM, paint overrides, and common props.
        instance.instanceTransform = transform
        model.editDocument(doc.replaceElement(path, with: .live(.reference(instance))))
    }

    /// Redefine: replace the master with id `masterId` in `doc.symbols` with a
    /// clone of the element at `path` (re-id the clone to `masterId`), then
    /// replace the element at `path` in place with a `ReferenceElem` instance
    /// (`id = refId`, targeting `masterId`) — the selection becomes an
    /// instance of the redefined master (SYMBOLS.md §7, Fork S2). All other
    /// instances of `masterId` re-resolve to the new definition on the next
    /// paint. A no-op when `masterId` is not in `symbols` or `path` is
    /// invalid. Mirrors Rust `Controller::redefine`.
    public func redefine(masterId: String, _ path: ElementPath, refId: String) {
        let doc = model.document
        // The master must already exist.
        guard let masterIdx = doc.symbols.firstIndex(where: { $0.id == masterId })
        else { return }
        guard let source = doc.tryGetElement(path) else { return }

        // New master = clone of the selection, re-id'd to masterId.
        let newMaster = source.withId(masterId)

        // The selection becomes an instance of the redefined master. Born
        // unnamed — the name went to `newMaster`, which is the clone. Rust's
        // `redefine` passes a default `CommonProps` but for the id.
        let reference = Element.live(.reference(ReferenceElem(
            target: ElementRef(masterId), name: nil, id: refId)))
        let newDoc = doc.replaceElement(path, with: reference)
        var newSymbols = newDoc.symbols
        newSymbols[masterIdx] = newMaster
        model.editDocument(newDoc.replacing(symbols: newSymbols))
    }

    /// Duplicate Symbol: a copy of the master `masterId` right after it in
    /// `symbols` (SYMBOLS.md §7), under the carried `newId` and `name` (nil or
    /// empty for none), with no other id in it. No-op when no master carries
    /// `masterId`. Mirrors Rust `Controller::duplicate_symbol`.
    public func duplicateSymbol(masterId: String, newId: String, name: String?) {
        let doc = model.document
        guard let idx = doc.symbols.firstIndex(where: { $0.id == masterId }) else { return }
        var symbols = doc.symbols
        symbols.insert(symbols[idx].clearingIds().withId(newId).withName(name ?? ""), at: idx + 1)
        model.editDocument(doc.replacing(symbols: symbols))
    }

    /// Delete Symbol: remove the master whose `common.id == masterId` from
    /// `doc.symbols` (SYMBOLS.md §7). No-op when no master carries that id.
    /// The instances (`ReferenceElem`s targeting `masterId`) are left
    /// untouched — they simply become dangling and resolve to empty until the
    /// master returns (recoverable via undo, since the caller owns the
    /// snapshot). The Symbols-panel confirm-before-delete warning is a UI
    /// concern, not part of this op. Mirrors Rust `Controller::delete_symbol`.
    public func deleteSymbol(masterId: String) {
        let doc = model.document
        guard let idx = doc.symbols.firstIndex(where: { $0.id == masterId })
        else { return }
        var newSymbols = doc.symbols
        newSymbols.remove(at: idx)
        model.editDocument(doc.replacing(symbols: newSymbols))
    }

    /// Append ``element`` to the mask subtree of the element at
    /// ``path``. Returns ``true`` when the append succeeded,
    /// ``false`` when the target element has no mask or the mask
    /// subtree root isn't a ``group`` element — the caller then
    /// falls back to layer-append. OPACITY.md §Preview
    /// interactions.
    private func addElementToMask(_ element: Element, at path: [Int], drawn: Bool) -> Bool {
        let doc = model.document
        guard let target = doc.tryGetElement(path) else { return false }
        guard let mask = target.mask else { return false }
        // Only Group / Layer accept new children; on any other root
        // the caller falls back to layer-append.
        let newSubtree: Element
        // It is drawn on the page, and is to be seen there.
        let own = mask.subtreeElement.transform
        let frame = !drawn ? nil : model.seenMaskFrame(path).map { f in own.map { f.multiply($0) } ?? f } ?? own
        let element = frame.map { drawnInto(element, $0) } ?? element
        // T4: the mask's subtree root is a bystander this append rebuilds to
        // reach its children. The nine-argument literal this replaced looked
        // exhaustive and still dropped the two fields it never named — the
        // group's `name` and its `id` — which is precisely why the fix is a
        // structural one and not a longer list.
        switch mask.subtreeElement {
        case .group(let g): newSubtree = .group(g.withChildren(g.children + [element]))
        case .layer(let l): newSubtree = .layer(l.withChildren(l.children + [element]))
        default: return false
        }
        let newMask = Mask(
            subtreeElement: newSubtree,
            clip: mask.clip,
            invert: mask.invert,
            disabled: mask.disabled,
            linked: mask.linked,
            unlinkTransform: mask.unlinkTransform
        )
        let newTarget = withMask(target, mask: newMask)
        var newDoc = doc.replaceElement(path, with: newTarget)
        // No canonical path for "inside a mask" — select the
        // mask-target element itself after the add.
        newDoc = newDoc.replacing(selection: [ElementSelection.all(path)])
        model.editDocument(newDoc)
        return true
    }

    /// XOR two selections per element. See the Rust port for the semantic
    /// table; mixed `.all` / `.partial` cases collapse to `.all`.
    ///
    /// ORDER IS PART OF THE RESULT (LAYER_STRUCTURE.md §10, D6). This used to
    /// iterate the two `Dictionary`s, so the surviving entries came out in hash
    /// order — the same defect twice over, since the result was a `Set` as well.
    /// The dictionaries are lookup-only now and emission walks `current` then
    /// `newSel` IN THEIR OWN ORDER. Byte-identical to Rust `toggle_selection`,
    /// which was repaired in the same shape and for the same reason.
    private func toggleSelection(_ current: Selection, _ newSel: Selection) -> Selection {
        let currentByPath = Dictionary(current.map { ($0.path, $0) }, uniquingKeysWith: { a, _ in a })
        let newByPath = Dictionary(newSel.map { ($0.path, $0) }, uniquingKeysWith: { a, _ in a })
        var result: Selection = []
        // Walk CURRENT in its own order: survivors keep their existing
        // z-position in the selection, and elements in BOTH are resolved here.
        for curEs in current {
            guard let newEs = newByPath[curEs.path] else {
                result.append(curEs)
                continue
            }
            switch (curEs.kind, newEs.kind) {
            case (.all, .all):
                // Cancel out — element drops out of selection.
                continue
            case (.partial(let a), .partial(let b)):
                // Keep the element even when the XOR is empty — it
                // stays selected as `.partial([])` ("element
                // selected, no CPs highlighted"). `.all` XOR `.all`
                // still drops above; that is the element-level
                // deselect gesture.
                let xor = a.symmetricDifference(b)
                result.append(ElementSelection(path: curEs.path, kind: .partial(xor)))
            default:
                // Mixed `.all` / `.partial` — keep `.all` to preserve
                // pre-refactor behavior for this rare case.
                result.append(ElementSelection.all(curEs.path))
            }
        }
        // Then NEW in its own order: newly-hit elements append behind them.
        for newEs in newSel where currentByPath[newEs.path] == nil {
            result.append(newEs)
        }
        return result
    }

    // MARK: - Selection helpers

    /// Flat 2-level selection with group expansion. Used by `selectRect`
    /// and `selectPolygon` — the only difference between them is the
    /// hit-test predicate.
    /// A DOCUMENT-space polygon mapped into the space `parent` maps to document
    /// space; `nil` when the frame is singular. Twin of Rust
    /// `polygon_in_parent_space`.
    private func polygonInParentSpace(_ poly: [(Double, Double)], _ parent: Transform) -> [(Double, Double)]? {
        guard let inv = parent.inverse() else { return nil }
        return poly.map { inv.applyPoint($0.0, $0.1) }
    }

    /// `outer · inner`, where `nil` is the identity.
    private func composeSelectionFrame(_ outer: Transform?, _ inner: Transform?) -> Transform? {
        switch (outer, inner) {
        case let (o?, i?): return o.multiply(i)
        case let (o, i): return o ?? i
        }
    }

    /// Whether a free, visible leaf of this unit is hit: one rule for a group,
    /// a layer in a layer, a `TransformedElem` wrapper and a leaf (row 856). A
    /// locked or hidden element never answers for its unit, and a lock binds
    /// what is inside it (transcripts/LAYER_STRUCTURE.md section 13). The band
    /// ASKS about members and ANSWERS with the unit alone (section 16.4), so
    /// the caller appends one path. Twin of Rust `selectable_unit_hits`.
    private func selectableUnitHits(_ elem: Element, _ ancestorVis: Visibility, _ parentFrame: Transform?,
                                    _ predicate: (Element, Transform?) -> Bool) -> Bool {
        if elem.isLocked { return false }
        let vis = min(ancestorVis, elem.visibility)
        if vis == .invisible { return false }
        if let members = elem.members {
            let childFrame = composeSelectionFrame(parentFrame, elem.transform)
            return members.contains { selectableUnitHits($0, vis, childFrame, predicate) }
        }
        if case .live(.transformed(let t)) = elem {
            if !t.scaleStrokes && t.matrix.inverse() == nil {
                // The matrix is in the coordinates: ask the shape it draws. What
                // has no coordinates of its own maps to itself again, without
                // end; the hit test resolves it.
                if keepsItsOperation(t.child) {
                    return !t.child.isLocked && t.child.visibility != .invisible && predicate(elem, parentFrame)
                }
                let mapped = mapElementGeometry(t.child, t.matrix)
                let ownFrame = composeSelectionFrame(parentFrame, elem.transform)
                return selectableUnitHits(mapped, vis, ownFrame, predicate)
            }
            let childFrame = composeSelectionFrame(parentFrame, elem.childFrameTransform)
            return selectableUnitHits(t.child, vis, childFrame, predicate)
        }
        return predicate(elem, parentFrame)
    }

    /// The predicate's second argument is the element's PARENT frame: the
    /// transform mapping its parent's space to document space (`nil` is the
    /// identity), composed down through each group and wrapper
    /// (transform-correct path verbs S6). Twin of Rust `select_flat`.
    private func selectFlat(_ model: Model, predicate: (Element, Transform?) -> Bool, extend: Bool) {
        let doc = model.document
        var selection: Selection = []
        for (li, layer) in doc.layers.enumerated() {
            let layerVis = layer.visibility
            if doc.effectiveLocked([li]) || layerVis == .invisible { continue }
            let layerFrame = layer.transform
            for (ci, child) in layer.children.enumerated() {
                if doc.effectiveLocked([li, ci]) { continue }
                if selectableUnitHits(child, layerVis, layerFrame, predicate) {
                    selection.append(ElementSelection.all([li, ci]))
                }
            }
        }
        let finalSel = extend ? toggleSelection(doc.selection, selection) : selection
        // Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        model.setDocumentUnbracketed(doc.replacing(selection: finalSel), intent: .selection)
    }

    /// `selectFlat` with the isolation ROOT's children as the units (G11 step 4;
    /// seat design 2026-11-08 g11-marquee-scope). The descent to `root`
    /// composes each ancestor's visibility cap and transform; a root that does
    /// not resolve to a layer or group selects NOTHING, never the layer walk.
    /// Each child answers via `selectableUnitHits` (one rule for groups and
    /// transformed wrappers, row 856). Twin of Rust `select_flat_in`.
    private func selectFlatIn(_ model: Model, root: ElementPath,
                              predicate: (Element, Transform?) -> Bool, extend: Bool) {
        let doc = model.document
        var selection: Selection = []
        var kids: [Element]? = nil
        var vis: Visibility = .preview
        var frame: Transform? = nil
        if root[0] >= 0, root[0] < doc.layers.count {
            let layer = doc.layers[root[0]]
            kids = layer.children; vis = layer.visibility; frame = layer.transform
            for idx in root.dropFirst() {
                guard let k = kids, idx >= 0, idx < k.count, let members = k[idx].members else {
                    kids = nil; break
                }
                let node = k[idx]
                kids = members
                vis = min(vis, node.visibility)
                frame = composeSelectionFrame(frame, node.transform)
            }
        }
        for (ci, child) in (kids ?? []).enumerated() {
            let path = root + [ci]
            if doc.effectiveLocked(path) { continue }
            if selectableUnitHits(child, vis, frame, predicate) {
                selection.append(ElementSelection.all(path))
            }
        }
        let finalSel = extend ? toggleSelection(doc.selection, selection) : selection
        model.setDocumentUnbracketed(doc.replacing(selection: finalSel), intent: .selection)
    }

    /// Recursive selection with customizable leaf handling. Used by
    /// `groupSelectRect` and `directSelectRect` — they differ only in
    /// what happens when a leaf element is reached.
    ///
    /// The handler's third argument is the element's PARENT frame: the
    /// transform mapping its parent's space to DOCUMENT space (`nil` is the
    /// identity), composed from every ancestor. When `isolated` is given, a
    /// Transformed wrapper that IS that entry is entered and its child is the
    /// leaf, under the frame `W·M` (the `findElementCpNear` rule); otherwise a
    /// wrapper is one leaf. Twin of Rust `select_recursive`.
    private func selectRecursive(_ model: Model,
                                 isolated: [Int]? = nil,
                                 leafHandler: ([Int], Element, Visibility, Transform?) -> ElementSelection?,
                                 extend: Bool) {
        let doc = model.document
        var selection: Selection = []

        func compose(_ outer: Transform?, _ inner: Transform?) -> Transform? {
            guard let o = outer else { return inner }
            guard let i = inner else { return o }
            return o.multiply(i)
        }
        func check(_ path: [Int], _ elem: Element, _ ancestorVis: Visibility, _ frame: Transform?) {
            if elem.isLocked { return }
            let effective = min(ancestorVis, elem.visibility)
            if effective == .invisible { return }
            if case .live(.transformed(let t)) = elem, let iso = isolated, iso == path {
                check(path + [0], t.child, effective, compose(frame, elem.childFrameTransform))
                return
            }
            switch elem {
            case .layer(let v):
                let childFrame = compose(frame, v.transform)
                for (i, child) in v.children.enumerated() { check(path + [i], child, effective, childFrame) }
            case .group(let v):
                let childFrame = compose(frame, v.transform)
                for (i, child) in v.children.enumerated() { check(path + [i], child, effective, childFrame) }
            default:
                if let es = leafHandler(path, elem, effective, frame) {
                    selection.append(es)
                }
            }
        }

        for (li, layer) in doc.layers.enumerated() {
            check([li], .layer(layer), .preview, nil)
        }
        let finalSel = extend ? toggleSelection(doc.selection, selection) : selection
        // Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        model.setDocumentUnbracketed(doc.replacing(selection: finalSel), intent: .selection)
    }

    // MARK: - Public selection methods

    // RESOLVEDHIT: every selection path resolves through the Model's id index,
    // so an element whose geometry lives behind a stable id (a symbol
    // instance, a recorded or generated element) is caught where it is DRAWN.
    // The canvas has always resolved these; selection had not, so an instance
    // was visible and uncatchable. Mirrors Rust's `IndexResolver` at the
    // matching call sites in `document/controller.rs`.
    ///
    /// Epoching the recompute cache here is not optional bookkeeping: this is a
    /// SECOND READER of a cache whose only other reader (paint) owned the
    /// epoch. A reader that consumes a cache without stating which document
    /// state it wants is asking to be served someone else's answer.
    private var hitResolver: ElementResolver {
        setRecomputeCacheEpoch(owner: model.recomputeIdentity, generation: model.generation)
        return IdIndexResolver(
            index: model.idIndex,
            identity: recomputeIdentity(owner: model.recomputeIdentity,
                                        generation: model.generation))
    }

    /// With `root` (the innermost isolation entry, G11) the units are that
    /// container's children and a band outside it selects nothing
    /// (`selectFlatIn`); `nil` or an empty root is the layer walk. Twin of Rust
    /// `select_rect_in` and the reference `select_rect(…, root=)`.
    public func selectRect(x: Double, y: Double, width: Double, height: Double, extend: Bool = false,
                           root: ElementPath? = nil) {
        let resolver = hitResolver
        // Compared where each element is DRAWN (transform-correct path verbs
        // S6): with a parent frame the rect's corners are mapped into the
        // parent space and tested as a polygon; with none this is the old call.
        let corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)]
        let predicate: (Element, Transform?) -> Bool = { [self] elem, parent in
            guard let p = parent else { return elementIntersectsRectWith(elem, x, y, width, height, resolver) }
            guard let poly = polygonInParentSpace(corners, p) else { return false }
            return elementIntersectsPolygonWith(elem, poly, resolver)
        }
        if let r = root, !r.isEmpty {
            selectFlatIn(model, root: r, predicate: predicate, extend: extend)
        } else {
            selectFlat(model, predicate: predicate, extend: extend)
        }
    }

    public func selectPolygon(polygon: [(Double, Double)], extend: Bool = false) {
        let resolver = hitResolver
        // Where each element is DRAWN (S6), as `selectRect` above.
        selectFlat(model,
                   predicate: { elem, parent in
                       guard let p = parent else { return elementIntersectsPolygonWith(elem, polygon, resolver) }
                       guard let poly = polygonInParentSpace(polygon, p) else { return false }
                       return elementIntersectsPolygonWith(elem, poly, resolver)
                   },
                   extend: extend)
    }

    public func groupSelectRect(x: Double, y: Double, width: Double, height: Double, extend: Bool = false) {
        let resolver = hitResolver
        let corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)]
        let bodyPred: (Element, Transform?) -> Bool = { [self] elem, parent in
            guard let p = parent else { return elementIntersectsRectWith(elem, x, y, width, height, resolver) }
            guard let poly = polygonInParentSpace(corners, p) else { return false }
            return elementIntersectsPolygonWith(elem, poly, resolver)
        }
        selectRecursive(model, leafHandler: { [self] path, elem, vis, parent in
            let hit: Bool
            if case .live(.transformed) = elem {
                hit = selectableUnitHits(elem, vis, parent, bodyPred)
            } else {
                hit = bodyPred(elem, parent)
            }
            return hit ? ElementSelection.all(path) : nil
        }, extend: extend)
    }

    public func directSelectRect(x: Double, y: Double, width: Double, height: Double, extend: Bool = false) {
        let resolver = hitResolver
        let corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)]
        let bodyPred: (Element, Transform?) -> Bool = { [self] elem, parent in
            guard let p = parent else { return elementIntersectsRectWith(elem, x, y, width, height, resolver) }
            guard let poly = polygonInParentSpace(corners, p) else { return false }
            return elementIntersectsPolygonWith(elem, poly, resolver)
        }
        selectRecursive(model, isolated: model.layersIsolationStack.last, leafHandler: { [self] path, elem, vis, parent in
            // A non-isolated TransformedElem wrapper follows the same
            // selectableUnitHits rule as selectFlat (row 879): if no free,
            // visible leaf inside intersects the marquee, neither its body nor
            // its raw bounding-box corners may be selected.
            let isWrapper: Bool
            if case .live(.transformed) = elem { isWrapper = true } else { isWrapper = false }
            let bodyHit = isWrapper
                ? selectableUnitHits(elem, vis, parent, bodyPred)
                : bodyPred(elem, parent)
            if isWrapper && !bodyHit { return nil }
            // The marquee is in DOCUMENT space and is compared where the
            // element is DRAWN (transform-correct path verbs S3): each control
            // point through the full frame (`parent` · own), the body by mapping
            // the rect's corners into the PARENT space, where
            // `elementIntersectsPolygonWith` applies the element's own
            // transform. With no parent frame this is exactly the old call. A
            // singular frame selects nothing. Twin of Rust `partial_select_rect`.
            let full: Transform? = {
                switch (parent, elem.transform) {
                case let (p?, o?): return p.multiply(o)
                case let (p, o): return p ?? o
                }
            }()
            if let f = full, f.inverse() == nil { return nil }
            // RESOLVED: the resolver-less form collapses a symbol instance's
            // four corners onto the document ORIGIN, so a direct-select
            // marquee dropped anywhere near (0,0) partially-selected every
            // instance in the document.
            let cps = elem.controlPointPositions(resolvedBy: resolver)
            let hitCPs: [Int] = cps.enumerated().compactMap { (i, local) in
                let pt = full.map { $0.applyPoint(local.0, local.1) } ?? local
                return pointInRect(pt.0, pt.1, x, y, width, height) ? i : nil
            }
            if !hitCPs.isEmpty {
                return ElementSelection.partial(path, hitCPs)
            } else if bodyHit {
                // Marquee covers the body but no CPs. Select the
                // element with an empty CP set — the Direct
                // Selection tool must not promote "body
                // intersects" to "every CP selected" (which is
                // what `.all` would mean).
                return ElementSelection.partial(path, [])
            }
            return nil
        }, extend: extend)
    }

    /// Select every TOP-LEVEL object: one entry per direct child of a layer,
    /// **a group counting as ONE**. RULED 2026-07-28 (JYH: "keep the Rust
    /// shape") — transcripts/LAYER_STRUCTURE.md §16. Locked and invisible
    /// objects are excluded, and "locked" is INHERITED (§13).
    ///
    /// THIS USED TO DELEGATE TO `selectFlat`, and that was the whole defect.
    /// `selectFlat`'s group branch inserts the group AND every unlocked
    /// grandchild, so a group of three yielded FOUR entries — a selection
    /// containing an element and its own descendants, which no operation has a
    /// coherent reading of: translate it and the group moves by 24 while each
    /// child, already carried by its parent, moves 24 again. The branch is not
    /// wrong; it was written for the MARQUEE, where "did anything inside the
    /// band match?" is the right question and the members belong in the answer.
    /// Select All called it with `predicate: { _ in true }`, so every group
    /// always hit and a rubber-band rule fired universally. jas_dioxus never had
    /// the bug because `select_all` is its own loop — so this is now its own
    /// loop too, and `selectRect` / `selectPolygon` keep `selectFlat` unchanged.
    ///
    /// ONE lock read, deliberately, exactly as Rust does it: `effectiveLocked`
    /// on the CHILD path already folds in the layer's own flag, so a layer-level
    /// short-circuit above the inner loop would be redundant — and a redundant
    /// guard is one no mutation can turn red, which is how a guard rots.
    public func selectAll() {
        let doc = model.document
        var entries: Selection = []
        for (li, layer) in doc.layers.enumerated() {
            let layerVis = layer.visibility
            if layerVis == .invisible { continue }
            for (ci, child) in layer.children.enumerated() {
                if doc.effectiveLocked([li, ci]) { continue }
                if min(layerVis, child.visibility) == .invisible { continue }
                entries.append(ElementSelection.all([li, ci]))
            }
        }
        // Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        model.setDocumentUnbracketed(doc.replacing(selection: entries), intent: .selection)
    }

    public func setSelection(_ selection: Selection) {
        // Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        model.setDocumentUnbracketed(model.document.replacing(selection: selection), intent: .selection)
    }

    /// Append `path` to the selection, IDEMPOTENTLY — a path already selected
    /// is a no-op. This is shift-click's additive seam (`doc.add_to_selection`).
    ///
    /// Rust has carried `Controller::add_to_selection` since the Vec selection
    /// was written, guard and all, because a `Vec` has no free dedup. This port
    /// inlined the same body in the YAML effect instead, so the guard lived in
    /// the interpreter rather than the Controller and nothing shared could reach
    /// it. Now the effect calls THIS, and the shared `add_to_selection` op verb
    /// drives the same function — LAYER_STRUCTURE.md §10 "THE MIGRATION HAZARD".
    /// Mirrors Rust `Controller::add_to_selection`.
    public func addToSelection(_ path: ElementPath) {
        let doc = model.document
        if doc.selection.contains(where: { $0.path == path }) { return }
        // A selected ancestor covers the path (§16.4, `outermost`, at the write).
        setSelection(doc.selection + [ElementSelection.all(path)])
    }

    public func selectElement(_ path: ElementPath) {
        guard !path.isEmpty else { fatalError("Path must be non-empty") }
        let doc = model.document
        let elem = doc.getElement(path)
        // Both reads below are INHERITED down the path. Until LOCKINHERIT the
        // first one read the element's OWN `isLocked` flag, one line above an
        // ancestor-aware visibility read — so a click on a child of a locked
        // layer selected it. transcripts/LAYER_STRUCTURE.md §13.
        if doc.effectiveLocked(path) { return }
        if doc.effectiveVisibility(path) == .invisible { return }
        if path.count >= 2 {
            let parentPath = Array(path.dropLast())
            let parent = doc.getElement(parentPath)
            if case .group(let g) = parent {
                // THE GROUP ALONE (§20, implemented 2026-07-29). This used to
                // write the group AND every sibling into the selection — the
                // second producer of the expanded shape, after doc.set_selection.
                //
                // The artist's experience is unchanged: clicking a child still
                // selects the whole group, operations still reach every member
                // (mapPaintable), and the panel still marks every member's row
                // (pathIsSelectedOrUnder). What changes is that the MODEL no
                // longer holds a group and its own children as peers.
                let selection: Selection = [ElementSelection.all(parentPath)]
                // Selection-only: a non-undoable write (OP_LOG.md §7/§8).
                model.setDocumentUnbracketed(doc.replacing(selection: selection), intent: .selection)
                return
            }
        }
        let _ = elem
        // Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        model.setDocumentUnbracketed(doc.replacing(selection: [ElementSelection.all(path)]), intent: .selection)
    }

    public func selectControlPoint(path: ElementPath, index: Int) {
        guard !path.isEmpty else { fatalError("Path must be non-empty") }
        let es = ElementSelection.partial(path, [index])
        // Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        model.setDocumentUnbracketed(model.document.replacing(selection: [es]), intent: .selection)
    }

    public func movePathHandle(_ path: ElementPath, anchorIdx: Int,
                              handleType: String, dx: Double, dy: Double) {
        var doc = model.document
        let elem = doc.getElement(path)
        if case .path(let v) = elem {
            // The drag arrives in DOCUMENT space; handles live in the path's
            // LOCAL space (the S-3 mapping `moveSelection` uses). Twin of Rust
            // `Controller::move_path_handle`.
            let (dx, dy) = documentDeltaToPathLocal(doc, path, dx, dy)
            let newD = JasLib.movePathHandle(v.d, anchorIdx: anchorIdx, handleType: handleType, dx: dx, dy: dy)
            // Rust's twin is `PathElem { d: new_cmds, ..elem.clone() }`
            // (geometry/element.rs, move_path_handle) and so preserves
            // every field structurally. Swift has no `..clone()`, so this
            // rebuild must restate all 17 non-`d` fields by hand; the
            // earlier version forwarded only eight and silently promoted
            // outline/invisible paths to `.preview` and erased name/id.
            // Pinned by Tests/Document/MovePathHandleFieldsTests.swift,
            // whose Mirror walk covers fields added to Path later.
            let newElem = Element.path(Path(d: newD, fill: v.fill, stroke: v.stroke,
                                               widthPoints: v.widthPoints,
                                               opacity: v.opacity, transform: v.transform,
                                               locked: v.locked,
                                               visibility: v.visibility,
                                               blendMode: v.blendMode,
                                               mask: v.mask,
                                               fillGradient: v.fillGradient,
                                               strokeGradient: v.strokeGradient,
                                               strokeBrush: v.strokeBrush,
                                               strokeBrushOverrides: v.strokeBrushOverrides,
                                               toolOrigin: v.toolOrigin,
                                               name: v.name,
                                               id: v.id,
                                               fillRule: v.fillRule))
            doc = doc.replaceElement(path, with: newElem)
            model.editDocument(doc)
        }
    }

    /// True when `moveControlPoints` implements this move by translating the
    /// element's OWN `transform` rather than its local control points.
    ///
    /// A live element with no coordinates of its own (`movesByItsTransform`)
    /// moves whole by adding the delta to its `transform`'s `e`/`f`. That lands the element in its
    /// PARENT's space already, so the element's own transform must be left OUT
    /// of the conversion — while every ancestor's is still applied. Converting
    /// it by the full chain moves it along its own rotated axes: the
    /// exact defect this repair exists to remove, reintroduced one level down.
    ///
    /// The predicate must agree with the MOVER it predicts, or the conversion
    /// is applied to a move that does not happen (or withheld from one that
    /// does), silently. `Element.moveControlPoints` moves a reference whole
    /// for `.all` (its reference arm) AND for `.partial([0,1,2,3])` (the
    /// `.group, .layer, .live` arm, which reads the element's OWN
    /// control-point count — 4 for a reference, `controlPointCount`'s
    /// `default`). So this reads the same count. Until 2026-09-21 it read
    /// `isAll(total: 0)` and converted the corners spelling through the
    /// reference's own transform: a scaled instance moved by half the delta.
    /// Twin: Rust's `moves_in_parent_space`, the reference's
    /// `_moves_in_parent_space`.
    private func movesInParentSpace(_ elem: Element, _ kind: SelectionKind) -> Bool {
        elem.movesByItsTransform && kind.isAll(total: elem.controlPointCount)
    }

    /// Map a DOCUMENT-space delta to `path`'s LOCAL space.
    ///
    /// With `M` the linear part of the accumulated transform, a local move of
    /// `v` displaces the rendered element by `M v`; so to displace it by
    /// `(dx, dy)` the local move is `M^-1 (dx, dy)`. ⛔ ONLY THE LINEAR PART
    /// PARTICIPATES — a translation component moves points, not the vectors
    /// between them, so it must never be added to a delta. (`inverse()` returns
    /// a full affine inverse; this reads only `a`/`b`/`c`/`d` from it, which is
    /// what makes the translation-bearing arms pass.)
    ///
    /// Returns the delta unchanged when there is no transform — so the
    /// untransformed path is bit-for-bit what it always was — and when the
    /// matrix is SINGULAR: a degenerate transform collapses the element onto a
    /// line or a point, where no local delta can produce an arbitrary
    /// document-space displacement. Leaving the delta alone there preserves the
    /// long-standing behaviour rather than inventing one, and is stated here
    /// because it is a choice, not an oversight.
    private func documentDeltaToLocal(
        _ doc: Document, _ path: ElementPath, dx: Double, dy: Double,
        _ elem: Element, _ kind: SelectionKind
    ) -> (Double, Double) {
        let includeOwn = !movesInParentSpace(elem, kind)
        guard let combined = accumulatedTransform(doc, path, includeOwn: includeOwn),
              let inv = combined.inverse() else { return (dx, dy) }
        return (inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy)
    }

    /// Move all selected control points by the DOCUMENT-space delta (dx, dy).
    ///
    /// The delta is expressed in document (page) space — the space the
    /// Properties panel's X/Y fields, the canvas drag and a journaled
    /// `move_selection` op all speak. Control points live in the element's
    /// LOCAL space, so each element's delta is mapped through
    /// `documentDeltaToLocal` before it reaches `moveControlPoints` (which is
    /// local-space by contract and is not the site of this correction).
    /// Without that mapping a transformed element travels along its own
    /// rotated / scaled axes — the S-3 transform-blind class,
    /// `transcripts/EDIT_SEMANTICS_FREEZE.md` §3.3.
    public func moveSelection(dx: Double, dy: Double) {
        let doc = model.document
        let entries = doc.selection
        // What moves whole, so a live copy that goes with its original goes no
        // further than it. Twin of Rust's `move_selection`.
        let moves = Moves(onPage: doc, entries.filter { es in
            doc.tryGetElement(es.path).map { es.kind.isAll(total: $0.controlPointCount) } ?? false
        }.map { ($0.path, (dx, dy)) })
        let selectedPaths = Set(entries.map(\.path))
        var replacements: [(ElementPath, Element)] = []
        replacements.reserveCapacity(entries.count)
        var newSelection = entries
        var selectionChanged = false
        for (i, es) in entries.enumerated() {
            // AN ANCESTOR IN THE SELECTION COVERS ITS DESCENDANTS (§16.4).
            //
            // Moving a container moves its members, so a descendant entry
            // beneath a selected ancestor would apply the move a second time —
            // or, worse, apply a control-point edit that supersedes it. A group
            // dragged with one member's control point also selected left that
            // member rebuilt as a Polygon with the group's translation lost.
            //
            // §16.4 rules such a selection out, but it is not yet enforced at
            // the extend/add seams or at `doc.set_selection`'s container
            // expansion (§20). Applying the rule here makes the operation
            // correct whatever produced the selection.
            // Twin: `an_ancestor_in_the_selection_covers_its_descendants`.
            if (0..<es.path.count).contains(where: { selectedPaths.contains(Array(es.path.prefix($0))) }) {
                continue
            }
            guard let elem = doc.tryGetElement(es.path) else { continue }
            // S-3: the delta arrives in DOCUMENT space; control points live in
            // the element's LOCAL space.
            let (ldx, ldy) = documentDeltaToLocal(doc, es.path, dx: dx, dy: dy, elem, es.kind)
            let newElem = moves.settle(elem.moveControlPoints(es.kind, dx: ldx, dy: ldy))
            replacements.append((es.path, newElem))
            // A sample that PROMOTES the element (Rect -> Polygon) must carry
            // the control-point selection across the promotion, or the next
            // sample of the same drag addresses indices that no longer mean
            // what they did. Twin of Rust's `move_selection`.
            let kind = remapCpSelectionAfterMove(elem, newElem, es.kind)
            if kind != es.kind {
                newSelection[i] = ElementSelection(path: es.path, kind: kind)
                selectionChanged = true
            }
        }
        var newDoc = doc.replaceElements(replacements)
        if selectionChanged {
            newDoc = newDoc.replacing(selection: newSelection)
        }
        model.editDocument(newDoc)
    }

    /// Object > Simplify (EDITING.md, *Simplify*): the straight stretches of
    /// the selected polygons and paths themselves become few cubic curves, no
    /// further than `precision` off in the element's own coordinates. Curves,
    /// and all other elements, stay as they are. One undo step, or none when
    /// nothing changes. Mirrors Rust `simplify_selection`.
    public func simplifySelection(precision: Double) {
        var newDoc = model.document
        var changed = false
        for es in model.document.selection {
            let new: Element?
            switch model.document.tryGetElement(es.path) {
            case .polygon(let p)?:
                let d = simplifyPolyline(p.points, precision: precision, closed: true)
                var made = Path(d: d, fillRule: .nonzero)
                (made.fill, made.fillGradient) = (p.fill, p.fillGradient)
                (made.stroke, made.strokeGradient) = (p.stroke, p.strokeGradient)
                new = d.isEmpty ? nil : CommonWorn(of: .polygon(p)).on(.path(made))
            case .path(var p)?:
                if let d = simplifyPath(p.d, precision: precision) {
                    p.d = d
                    new = .path(p)
                } else {
                    new = nil
                }
            default: new = nil
            }
            if let new {
                newDoc = newDoc.replaceElement(es.path, with: new)
                changed = true
            }
        }
        if changed { model.editDocument(newDoc) }
    }

    /// `Object > Outline Stroke` (specification/STROKES.md): in the place of each
    /// selected element what it becomes with its stroke as a shape,
    /// ``outlinedStroke(_:_:brushes:)``. The selection stays on them, whole.
    public func outlineStroke(brushes: [String: Any]) {
        let doc = model.document
        let resolver = DocResolver(doc)
        let made: [(ElementPath, Element)] = doc.selection.compactMap { es in
            guard !doc.effectiveLocked(es.path), let elem = doc.tryGetElement(es.path) else { return nil }
            return outlinedStroke(elem, resolver, brushes: brushes).map { (es.path, $0) }
        }
        if made.isEmpty { return }
        var newDoc = doc
        for (path, elem) in made { newDoc = newDoc.replaceElement(path, with: elem) }
        let paths = Set(made.map(\.0))
        model.editDocument(newDoc.replacing(selection: doc.selection.map { paths.contains($0.path) ? .all($0.path) : $0 }))
    }

    /// The op of Outline Stroke: with the brushes that the selected strokes are
    /// drawn with, so that it does the same wherever it is done again. nil when
    /// there is nothing to outline. Rust `Controller::outline_stroke_op`.
    static func outlineStrokeOp(_ doc: Document, _ libraries: [String: Any]) -> [String: Any]? {
        guard hasStrokeToOutline(doc) else { return nil }
        let resolver = DocResolver(doc)
        var used = Set<String>()
        func note(_ e: Element) {
            e.forEachPart { if case .path(let p) = $0, let slug = p.strokeBrush { used.insert(slug) } }
        }
        for e in doc.selection.compactMap({ doc.tryGetElement($0.path) }) {
            note(e)
            for id in idsShown(by: e, in: doc) { resolver.resolve(ElementRef(id)).map(note) }
        }
        var brushes: [String: [String: Any]] = [:]
        for slug in used.sorted() {
            guard let found = brush(slug, in: libraries) else { continue }
            let library = String(slug[..<(slug.firstIndex(of: "/") ?? slug.endIndex)])
            brushes[library] = ["brushes": (brushes[library]?["brushes"] as? [[String: Any]] ?? []) + [found]]
        }
        return brushes.isEmpty ? ["op": "outline_stroke"] : ["op": "outline_stroke", "brushes": brushes]
    }

    /// `active_document.selection_has_stroke_to_outline`.
    static func hasStrokeToOutline(_ doc: Document) -> Bool {
        let resolver = DocResolver(doc)
        return doc.selection.contains { es in
            !doc.effectiveLocked(es.path)
                && doc.tryGetElement(es.path).map { JasLib.hasStrokeToOutline($0, resolver) } == true
        }
    }

    /// `Object > Lock` (Ctrl+2, `workspace/actions.yaml` §lock): set the
    /// `locked` flag on each selected element and clear the selection.
    ///
    /// **ON EACH SELECTED ELEMENT, AND ON NOTHING ELSE.** A Group or Layer's
    /// lock reaches its contents by INHERITANCE (``Document/effectiveLocked(_:)``),
    /// never by being written onto them — this is step 1 of
    /// ``Document/togglingElementLock(at:)``, the Layers-panel lock button,
    /// applied once per selected path, and it uses the very same
    /// ``Element/withLocked(_:)`` helper. It is deliberately the same shape
    /// rather than a second one: until LOCKMAT this function kept its own
    /// recursive `lockRecursive` whose `case .group` arm stamped
    /// `locked = true` onto every descendant, which is the MATERIALIZATION
    /// transcripts/LAYER_STRUCTURE.md §13 repealed (RULED by JYH 2026-07-28).
    /// §13 repaired the panel path and left this one, and the two then said
    /// different things about the same artist action.
    ///
    /// Why the residue could not simply be left: §13.1 landed `jas:locked`, so
    /// stamped flags SURVIVE SAVE AND RELOAD, and under inheritance nothing
    /// clears a single one of them — opening the parent leaves every child
    /// locked, and `Unlock All` is the whole document or nothing.
    ///
    /// The selection is cleared WHOLESALE, which is `togglingElementLock`'s
    /// step 2 in the case where every selected path was just locked: it is not
    /// cosmetic, because nothing downstream refuses to move or delete a locked
    /// element, so a lock that left the selection alone would leave locked
    /// content draggable.
    ///
    /// `withLocked` is clone-then-mutate on all twelve Element cases, so the
    /// copy-site omission class cannot reach this walk — the group arm it
    /// replaced needed a hand-written comment to stay honest about eleven
    /// fields, and this one has no rebuild to get wrong. `tryGetElement` rather
    /// than `getElement`, matching `togglingElementLock`'s guard: a selection
    /// entry naming no element is skipped, not trapped on.
    ///
    /// The twin is jas_dioxus `Controller::lock_selection`.
    public func lockSelection() {
        var doc = model.document
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            doc = doc.replaceElement(es.path, with: elem.withLocked(true))
        }
        model.editDocument(doc.replacing(selection: []))
    }

    public func unlockAll() {
        let doc = model.document

        func unlockChildren(_ elements: [Element]) -> [Element] {
            elements.map { elem in
                switch elem {
                // T4: unlocking speaks to `locked`; every other field of every
                // container this walk rebuilds comes back untouched. The three
                // inline literals this replaced kept five or six of eleven
                // fields, so unlock-all destroyed the `id` of EVERY layer and
                // group in the document (and a Group's `name` besides). Rust's
                // `unlock_element` is clone-then-mutate and never had the hole.
                case .group(let g):
                    var v = g.withChildren(unlockChildren(g.children))
                    v.locked = false
                    return Element.group(v)
                case .layer(let l):
                    var v = l.withChildren(unlockChildren(l.children))
                    v.locked = false
                    return Element.layer(v)
                default:
                    return elem.isLocked ? elem.withLocked(false) : elem
                }
            }
        }
        let newLayers = doc.layers.map { layer -> Layer in
            var v = layer.withChildren(unlockChildren(layer.children))
            v.locked = false
            return v
        }
        // UNLOCK ALL PRESERVES THE SELECTION (RULED 2026-07-29). This used to
        // REPLACE it with every path just unlocked, while Rust CLEARED it — a
        // live divergence on a shared verb, and `actions.yaml` describes
        // `unlock_all` without mentioning the selection at all.
        //
        // The PRESERVATION LAW settles it: an edit changes what it speaks to
        // and preserves the rest, and selection order is part of the document
        // (§10/D6). Unlock All speaks to `locked`; the selection is the rest.
        //
        // Lock and Hide DO clear, and actions.yaml gives the reason — "because
        // nothing downstream refuses to move or delete a selected element for
        // being locked". That is a workaround for the enforcement §15 will
        // add, and it does not apply here: unlocking makes nothing
        // unselectable, so clearing would destroy artist state for nothing.
        //
        // Deleting the re-selection also retires a second defect inside the
        // first: `collectLocked` began at depth 2, so a LAYER's own lock was
        // never collected and the replacement selection silently omitted it.
        model.editDocument(doc.replacing(layers: newLayers))
    }

    /// Set every element in the current selection to
    /// `Visibility.invisible` and clear the selection.
    ///
    /// If an element is a Group or Layer, only the container's own
    /// flag is set — a parent's `.invisible` caps every descendant,
    /// so the effect reaches the whole subtree without rewriting
    /// every node.
    public func hideSelection() {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            doc = doc.replaceElement(es.path, with: elem.withVisibility(.invisible))
        }
        model.editDocument(doc.replacing(selection: []))
    }

    /// Traverse the document, set every element whose own visibility
    /// is `Visibility.invisible` back to `Visibility.preview`, and
    /// replace the current selection with exactly the paths that were
    /// shown. Elements that are effectively invisible only because an
    /// ancestor is invisible are *not* individually modified — it is
    /// the ancestor whose own flag is unset, and that cascades.
    public func showAll() {
        let doc = model.document
        var shownPaths: [ElementPath] = []

        func showIn(_ elem: Element, _ path: ElementPath) -> Element {
            var newElem = elem
            if elem.visibility == .invisible {
                newElem = elem.withVisibility(.preview)
                shownPaths.append(path)
            }
            // T4: show-all speaks to `visibility`, already written onto
            // `newElem` above. Rebuilding the container to carry the rewritten
            // children must change NOTHING else — the two inline literals this
            // replaced kept five or six of eleven fields, so showing all
            // destroyed the `id` of every layer and group in the document (and
            // a Group's `name`). Rust's `show_all_in` is clone-then-mutate.
            switch newElem {
            case .group(let g):
                return .group(g.withChildren(g.children.enumerated().map { (i, c) in
                    showIn(c, path + [i])
                }))
            case .layer(let l):
                return .layer(l.withChildren(l.children.enumerated().map { (i, c) in
                    showIn(c, path + [i])
                }))
            default:
                return newElem
            }
        }

        let newLayers: [Layer] = doc.layers.enumerated().map { (li, layer) in
            let shown = showIn(.layer(layer), [li])
            // showIn preserves the Element variant: a .layer input always produces a .layer output.
            guard case .layer(let l) = shown else { fatalError("unreachable") }
            return l
        }
        var newSelection: Selection = []
        for path in shownPaths {
            newSelection.append(ElementSelection.all(path))
        }
        model.editDocument(doc.replacing(layers: newLayers, selection: outermost(newSelection)))
    }

    /// Recursively flatten every unlocked group across all layers (locked
    /// groups are kept, but their children are still flattened). Moved here
    /// from `MenuActions` 2026-10-25 so the op layer (`ungroup_all`, reached by
    /// the YAML's `doc.op`) runs this law; Rust `Controller::ungroup_all`. No-op (no undo
    /// step) when nothing changed. Undoable: editDocument self-brackets one undo
    /// step.
    ///
    /// PRESERVATION. Ungroup All speaks to group NESTING and to the selection.
    /// Everything else — a kept locked group's name, id, mask, blend mode and
    /// opacity flags; every layer's own attributes; the document's symbols,
    /// artboards, artboard options, Document Setup and print preferences — is a
    /// bystander and comes back untouched. That is structural here, not a
    /// checklist: the three writes below are clone-then-mutate
    /// (``Group/withChildren(_:)``, ``Layer/withChildren(_:)``,
    /// ``Document/replacing(layers:symbols:selectedLayer:selection:artboards:artboardOptions:documentSetup:printPreferences:)``),
    /// so there is no field list that can fall behind the structs.
    ///
    /// This body used to rebuild all three through their memberwise
    /// initializers naming 4 of 11, 5 of 11 and 3 of 8 fields — the Swift
    /// copy-site omission class (EDIT_SEMANTICS_FREEZE.md §3.1), landing at a
    /// shipping menu action. Ungroup All DELETED every artboard and reset the
    /// Print dialog; a kept locked group lost its name, id and mask. Rust never
    /// had the defect (`(**child).clone()` / `new_doc.layers = new_layers`,
    /// `controller.rs:2348,2376` — the same in-place shape). Gated by
    /// `UngroupAllPreservationTests`, which asserts BY VALUE.
    ///
    /// "Unlocked" is INHERITED (transcripts/LAYER_STRUCTURE.md §13): a Group
    /// inside a locked layer or a locked group is left alone, structure
    /// included, exactly as one with its own flag set is.
    public func ungroupAll() {
        let doc = model.document
        var changed = false
        var moved: [ElementPath: [Transform]] = [:]

        // `ancestorLocked` is the INHERITED half of the lock read
        // (transcripts/LAYER_STRUCTURE.md §13): a Group survives when its own
        // flag is set OR when anything it sits inside is locked. This is the
        // same `effectiveLocked` fold, threaded through a walk that already has
        // the ancestors in hand. It is NOT a new guard — `ungroup_all` always
        // read lock; §13 changed what the word means.
        func flatten(
            _ children: [Element], _ ancestorLocked: Bool,
            _ oldAnc: [Transform], _ parentPath: ElementPath
        ) -> [Element] {
            var result: [Element] = []
            for child in children {
                switch child {
                case .group(let g) where !(ancestorLocked || g.locked):
                    changed = true
                    var childAnc = oldAnc
                    if let tf = g.transform { childAnc.append(tf) }
                    let items = flattenItems(g.children, false, childAnc, parentPath, result.count)
                    for (item, itemAnc) in items {
                        moved[parentPath + [result.count]] = itemAnc
                        result.append(item)
                    }
                case .group(let g):
                    // Locked group: recurse into children but keep the group
                    let myPath = parentPath + [result.count]
                    var childAnc = oldAnc
                    if let tf = g.transform { childAnc.append(tf) }
                    result.append(.group(g.withChildren(flatten(g.children, true, childAnc, myPath))))
                case .layer(let l):
                    // A layer in a layer stays, and its groups are asked.
                    let myPath = parentPath + [result.count]
                    var childAnc = oldAnc
                    if let tf = l.transform { childAnc.append(tf) }
                    result.append(.layer(l.withChildren(flatten(l.children, ancestorLocked || l.locked, childAnc, myPath))))
                default:
                    result.append(child)
                }
            }
            return result
        }

        var steps: [PathRemap] = []
        @discardableResult
        func collectSteps(_ children: [Element], _ prefix: ElementPath, _ ancestorLocked: Bool) -> Int {
            var total = 0
            for i in stride(from: children.count - 1, through: 0, by: -1) {
                let child = children[i]
                let path = prefix + [i]
                switch child {
                case .group(let g) where !(ancestorLocked || g.locked):
                    let flatN = collectSteps(g.children, path, false)
                    steps.append(.unpackGroup(path: path, childCount: flatN))
                    total += flatN
                case .group(let g):
                    _ = collectSteps(g.children, path, true)
                    total += 1
                case .layer(let l):
                    _ = collectSteps(l.children, path, ancestorLocked || l.locked)
                    total += 1
                default:
                    total += 1
                }
            }
            return total
        }

        func flattenItems(
            _ children: [Element], _ ancestorLocked: Bool,
            _ oldAnc: [Transform], _ parentPath: ElementPath, _ baseIdx: Int
        ) -> [(Element, [Transform])] {
            var items: [(Element, [Transform])] = []
            for child in children {
                switch child {
                case .group(let g) where !(ancestorLocked || g.locked):
                    changed = true
                    var childAnc = oldAnc
                    if let tf = g.transform { childAnc.append(tf) }
                    items.append(contentsOf: flattenItems(
                        g.children, false, childAnc, parentPath, baseIdx + items.count))
                case .group(let g):
                    let myPath = parentPath + [baseIdx + items.count]
                    var childAnc = oldAnc
                    if let tf = g.transform { childAnc.append(tf) }
                    let rebuilt = Element.group(g.withChildren(flatten(g.children, true, childAnc, myPath)))
                    items.append((rebuilt, oldAnc))
                case .layer(let l):
                    let myPath = parentPath + [baseIdx + items.count]
                    var childAnc = oldAnc
                    if let tf = l.transform { childAnc.append(tf) }
                    let rebuilt = Element.layer(l.withChildren(flatten(l.children, ancestorLocked || l.locked, childAnc, myPath)))
                    items.append((rebuilt, oldAnc))
                default:
                    items.append((child, oldAnc))
                }
            }
            return items
        }

        for li in stride(from: doc.layers.count - 1, through: 0, by: -1) {
            let l = doc.layers[li]
            _ = collectSteps(l.children, [li], l.locked)
        }

        let newLayers = doc.layers.enumerated().map { i, layer in
            let anc = layer.transform.map { [$0] } ?? []
            return layer.withChildren(flatten(layer.children, layer.locked, anc, [i]))
        }
        guard changed else { return }
        let kept = KeepPlace.keepPlace(doc.replacing(layers: newLayers), moved: moved)
        // Undoable: editDocument self-brackets one undo step.
        model.editDocument(kept.replacing(selection: []), remap: .sequence(steps))
    }

    /// Group the selected elements into a new Group. **R1 — group ALWAYS
    /// flattens** (transcripts/LAYER_STRUCTURE.md §3, ratified 2026-07-28).
    ///
    /// Every selected element becomes a child of the new Group regardless of
    /// where it came from — across layers, across sibling groups, at any
    /// depth. There is no refusal and no silent no-op. This replaced a guard
    /// that required all selected paths to share one parent prefix; with it,
    /// Cmd+G on a selection spanning two layers did nothing and said nothing
    /// (defect D2). The guard was about PARENTS, not layers: a selection
    /// spanning two different Groups failed identically.
    ///
    /// **Why flattening rather than preservation.** A Group is an element and
    /// its children are its children; there is no representation in which one
    /// Group's children live in two different parents. Unlike paste there is
    /// no structure-preserving option to choose between, so this is the
    /// Preservation Law's *what it cannot preserve it must not guess* clause
    /// resolved by T3's documented default.
    ///
    /// **Placement: the FRONTMOST selected element's parent, at the z-slot
    /// that element vacates.** Frontmost is the GREATEST path — paths sort
    /// ascending and the canvas paints layers forward, so a higher index
    /// paints later and therefore on top. Same rule BOOLEAN.md fixes and
    /// `makeCompoundShape` already implements with the last operand. Placing
    /// the group frontmost minimises visual change: it renders roughly where
    /// the frontmost member already rendered, instead of hurling the selection
    /// backward past unrelated content.
    ///
    /// Note this half of R1 also corrects the SAME-PARENT case. `actions.yaml`
    /// §group has always said the group "inherits the z-order position of the
    /// frontmost selected object"; both ports inserted at `paths[0]`, the
    /// BACKMOST. The two agree only when the selection is contiguous, which is
    /// why the existing corpus golden never saw it.
    ///
    /// **On electing a winner from geometry.** The Preservation Law forbids
    /// electing an IDENTITY winner from geometry, z-order included, and this
    /// is deliberately NOT that. Identity here is a FRESH group — a 0 -> 1
    /// creation under the cardinality law, wearing default properties and
    /// never a member's id — while z-order is being used for PLACEMENT, which
    /// is inherently an ordering concern. The surface resemblance will
    /// otherwise read as a contradiction.
    ///
    /// **Emptied source containers are KEPT — both layers and groups.** A
    /// container the selection drained was never what the edit spoke to; it is
    /// a bystander (T4), and it carries a name, an id and blend flags that
    /// deleting would destroy on an unrequested 1 -> 0. This is NOT the orphan
    /// D3 was fixed for: there a container was emptied by a WRONG insert that
    /// should have landed inside it, whereas here the emptying is the correct
    /// consequence of a move the artist asked for.
    ///
    /// Twin probes: `Tests/Document/GroupFlattenTests.swift` and the Rust
    /// `r1_*` tests in `jas_dioxus/src/document/controller.rs`, case for case,
    /// plus the shared corpus family `test_fixtures/actions/group_flatten.json`.
    public func groupSelection() {
        let doc = model.document
        guard !doc.selection.isEmpty else { return }
        guard doc.selection.allSatisfy({ doc.tryGetElement($0.path) != nil }) else { return }
        // Group in DOCUMENT order, whatever order the selection was made in:
        // Rust's `group_selection` sorts its paths the same way. Lifting each
        // path through `deletionTarget` keeps any enclosing TransformedElem
        // wrapper intact rather than stripping its matrix.
        let sorted = doc.selection.map { doc.deletionTarget($0.path) }.sorted { $0.lexicographicallyPrecedes($1) }
        var paths: [ElementPath] = []
        for p in sorted where paths.last != p { paths.append(p) }
        // An ancestor carries its own children, so a selected path that sits
        // UNDER another selected path is dropped from the move. Without this,
        // selecting a Group and one of its children would clone the child into
        // the new group AND leave it inside the cloned subtree: the same
        // element twice, one live id duplicated.
        //
        // UNRULED, and taken as the conservative reading rather than as law:
        // brief §6 open question 3 (mixed DEPTHS) is not settled, and this is
        // the sub-case where the naive reading is not merely debatable but
        // unsafe. Banked for JYH.
        let roots = paths.filter { p in
            !paths.contains { q in
                q != p && p.count > q.count && Array(p.prefix(q.count)) == q
            }
        }
        guard roots.count >= 2 else { return }
        // Rust resolves each path with `get_element`, which returns None for a
        // stale path and makes the whole operation a silent no-op. Swift's
        // `getElement` INDEXES and would trap, so the same staleness that is
        // quiet in Rust would be a crash here. Check resolvability first.
        guard roots.allSatisfy({ pathResolves(doc, $0) }) else { return }
        let elements = roots.map { doc.getElement($0) }
        // The destination: where the FRONTMOST root stood.
        let insertPath = placeOfTheTopmost(doc, roots)
        // Delete the sources in reverse document order (descending paths keep
        // the remaining indices valid). `deleteElement` recurses.
        var newDoc = doc
        var deletedRev: [ElementPath] = []
        for path in roots.reversed() {
            deletedRev.append(newDoc.deletionTarget(path))
            newDoc = newDoc.deleteElement(path)
        }
        // The new Group is a fresh 0 -> 1 container: it never wears a member's
        // identity.
        let group = Element.group(Group(children: elements))
        // Insert at the destination's TRUE depth. This previously read only
        // `insertPath[1]` and inserted into `layers[insertPath[0]].children`,
        // discarding every deeper component -- so grouping a selection that
        // already lived inside a Group placed the new group one level too high
        // AND left the emptied container behind as an orphan (D3).
        // `deleteElement` recurses correctly, so the delete and the insert
        // disagreed about depth inside a single operation. Mirrors Rust's
        // `insert_element_at`, which recurses on `&path[1..]`.
        // Gate: Tests/Document/NestedGroupProbeTests.swift, and its Rust twin
        // `grouping_inside_a_group_stays_inside_that_group`.
        let parentPath = Array(insertPath.dropLast())
        let childIdx = insertPath.last ?? 0
        var inserted = insertElementAtPath(newDoc, parentPath, childIdx, group)
        let moves: [(ElementPath, ElementPath)] = roots.enumerated().map { j, r in
            (r, insertPath + [j])
        }
        inserted = KeepPlace.keepPlaceFromMoves(doc, inserted, moves)
        let newSelection: Selection = [ElementSelection.all(insertPath)]
        model.editDocument(
            inserted.replacing(selection: newSelection),
            remap: .wrapInGroup(
                removed: roots,
                deletedRev: deletedRev,
                insertParent: parentPath,
                insertIndex: childIdx
            )
        )
    }

    /// True when every component of `path` addresses a real child, so
    /// `Document.getElement` will not trap. Rust's `get_element` returns an
    /// Option and its callers no-op on None; this is the Swift equivalent of
    /// that check, kept local to the one caller that needs it.
    private func pathResolves(_ doc: Document, _ path: ElementPath) -> Bool {
        return doc.tryGetElement(path) != nil
    }

    /// The children of `elem` if it is a container, else []. Mirrors the same
    /// container set `Document.getElement` walks.
    private func groupChildContainer(_ elem: Element) -> [Element] {
        switch elem {
        case .group(let g): return g.children
        case .layer(let l): return l.children
        case .live(.compoundShape(let c)): return c.operands
        default: return []
        }
    }

    /// Ungroup all selected Group elements, replacing each with its children.
    /// After ungrouping, the selection contains the formerly-grouped children.
    public func ungroupSelection() {
        let doc = model.document
        guard !doc.selection.isEmpty else { return }
        // Collect selected paths that are Groups
        var groupPaths: [ElementPath] = []
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            if case .group = elem {
                groupPaths.append(es.path)
            }
        }
        guard !groupPaths.isEmpty else { return }
        groupPaths.sort { $0.lexicographicallyPrecedes($1) }
        // Reverse path order ungroups a descendant before its ancestor, and
        // ungrouping a path edits only its parent at indices >= its own. The
        // members splice into the group's OWN parent (MENU.md), and the
        // selection is remapped in the same walk (STATUS-jas item 20: a
        // separate offset pass carried one parent's shift into the next).
        var newDoc = doc
        var recorded: [ElementPath] = []
        var steps: [PathRemap] = []
        var moved: [ElementPath: [Transform]] = [:]
        for gpath in groupPaths.reversed() where gpath.count >= 2 {
            guard case .group(let g)? = newDoc.tryGetElement(gpath) else { continue }
            var childAnc = KeepPlace.ancestorTransforms(newDoc, gpath)
            if let tf = g.transform { childAnc.append(tf) }
            let n = g.children.count
            let target = newDoc.deletionTarget(gpath)
            guard target.count >= 2 else { continue }
            let parent = Array(target.dropLast())
            let idx = target[target.count - 1]
            newDoc = newDoc.deleteElement(gpath)
            var siblings = childrenOfPath(newDoc, parent)
            siblings.insert(contentsOf: g.children, at: idx)
            // setChildrenOfPath rebuilds the container with withChildren, so a
            // layer keeps every field (the T4 bystander clause).
            newDoc = setChildrenOfPath(newDoc, parent, siblings)
            if target == gpath {
                steps.append(.unpackGroup(path: gpath, childCount: n))
            } else {
                steps.append(.unpackWrappedGroup(path: gpath, target: target, childCount: n))
            }
            var nextMoved: [ElementPath: [Transform]] = [:]
            nextMoved.reserveCapacity(moved.count + n)
            for (p, anc) in moved {
                let remapped: ElementPath
                if p.count > gpath.count && Array(p.prefix(gpath.count)) == gpath {
                    remapped = parent + [idx + p[gpath.count]] + Array(p.dropFirst(gpath.count + 1))
                } else if p.count > parent.count && Array(p.prefix(parent.count)) == parent && p[parent.count] > idx {
                    var q = p
                    q[parent.count] += n - 1
                    remapped = q
                } else {
                    remapped = p
                }
                nextMoved[remapped] = anc
            }
            for j in 0..<n {
                let landed = parent + [idx + j]
                if nextMoved[landed] == nil {
                    nextMoved[landed] = childAnc
                }
            }
            moved = nextMoved
            recorded = recorded.map { p in
                if p.count > gpath.count && Array(p.prefix(gpath.count)) == gpath {
                    return parent + [idx + p[gpath.count]] + Array(p.dropFirst(gpath.count + 1))
                }
                if p.count > parent.count && Array(p.prefix(parent.count)) == parent && p[parent.count] > idx {
                    var q = p
                    q[parent.count] += n - 1
                    return q
                }
                return p
            }
            recorded += (0..<n).map { parent + [idx + $0] }
        }
        guard !steps.isEmpty else { return }
        newDoc = KeepPlace.keepPlace(newDoc, moved: moved)
        var seen = Set<ElementPath>()
        let newSelection: Selection = recorded
            .filter { seen.insert($0).inserted }
            .sorted { $0.lexicographicallyPrecedes($1) }
            .map { ElementSelection.all($0) }
        model.editDocument(newDoc.replacing(selection: newSelection), remap: .sequence(steps))
    }

    /// Make a compound shape from the current selection using UNION.
    /// Thin wrapper around makeCompoundShape(operation:).
    @discardableResult
    public func makeCompoundShape() -> BooleanTold? {
        makeCompoundShape(operation: .union)
    }

    /// Make a compound shape of the selected elements that can go in
    /// (BOOLEAN.md, *Compound shapes from the panel*). Gives what
    /// `boolean_left_out_notice` says when something was left out. Mirrors
    /// Rust `make_compound_shape_with_op`.
    @discardableResult
    public func makeCompoundShape(operation: CompoundOperation) -> BooleanTold? {
        let done = booleanMakeCompound(model.document, operation)
        if let (doc, remap) = done.edit { model.editDocument(doc, remap: remap) }
        return done.told
    }

    /// Alt/Option+click on the four Shape Mode buttons. Creates a
    /// live compound shape with the chosen [opName] (union,
    /// subtract_front, intersection, exclude) instead of applying
    /// the destructive variant. Unknown op names are no-ops.
    @discardableResult
    public func applyCompoundCreation(_ opName: String) -> BooleanTold? {
        let op: CompoundOperation
        switch opName {
        case "union": op = .union
        case "subtract_front": op = .subtractFront
        case "intersection": op = .intersection
        case "exclude": op = .exclude
        default: return nil
        }
        return makeCompoundShape(operation: op)
    }

    /// RELEASE TRANSFORM (council 2026-10-16, ruling 4; route 4 slice 3):
    /// every selected Transformed wrapper, through groups and layers, is
    /// replaced IN PLACE by `TransformedElem.released()`. 1 -> 1, so the
    /// selection is kept. One undo step; nothing to release is a no-op with
    /// no step. Mirrors jas_dioxus `Controller::release_transform`.
    public func releaseTransform() {
        let doc = model.document
        func wrappers(_ elem: Element, _ path: ElementPath, _ out: inout [ElementPath]) {
            switch elem {
            case .live(.transformed): out.append(path)
            case .group(let g): for (i, c) in g.children.enumerated() { wrappers(c, path + [i], &out) }
            case .layer(let l): for (i, c) in l.children.enumerated() { wrappers(c, path + [i], &out) }
            default: break
            }
        }
        var paths: [ElementPath] = []
        for es in doc.selection {
            if let elem = doc.tryGetElement(es.path) { wrappers(elem, es.path, &paths) }
        }
        guard !paths.isEmpty else { return }
        func wearingWrapsInGroup(_ worn: TransformedElem, _ childBlend: BlendMode) -> Bool {
            let blends = childBlend != .normal
            return worn.mask != nil || (blends && (worn.opacity < 1 || worn.blendMode != .normal))
        }
        @discardableResult
        func collectReleaseSteps(
            _ elem: Element, _ path: ElementPath, _ baking: Bool, _ out: inout [PathRemap]
        ) -> BlendMode {
            switch elem {
            case .live(.transformed(let t)):
                if baking {
                    if t.scaleStrokes {
                        let childMode = collectReleaseSteps(t.child, path + [0], true, &out)
                        if wearingWrapsInGroup(t, childMode) { return t.blendMode }
                        out.append(.unpackGroup(path: path, childCount: 1))
                        return childMode != .normal ? childMode : t.blendMode
                    }
                    return t.blendMode
                } else {
                    if !t.scaleStrokes && keepsItsOperation(t.child) { return t.blendMode }
                    let childMode = t.scaleStrokes
                        ? t.child.blendMode
                        : collectReleaseSteps(t.child, path + [0], true, &out)
                    if wearingWrapsInGroup(t, childMode) { return t.blendMode }
                    out.append(.unpackGroup(path: path, childCount: 1))
                    return childMode != .normal ? childMode : t.blendMode
                }
            case .group(let g) where baking:
                for i in stride(from: g.children.count - 1, through: 0, by: -1) {
                    collectReleaseSteps(g.children[i], path + [i], true, &out)
                }
                return g.blendMode
            case .layer(let l) where baking:
                for i in stride(from: l.children.count - 1, through: 0, by: -1) {
                    collectReleaseSteps(l.children[i], path + [i], true, &out)
                }
                return l.blendMode
            default:
                if baking && keepsItsOperation(elem) {
                    // `mapElementGeometry` wraps Reference/Recorded/Generated in a new TransformedElem.
                    out.append(.rewrapGroup(path: path, childCount: 1))
                    return .normal
                }
                // CompoundShape operands are not path-addressable.
                return elem.blendMode
            }
        }
        let sortedPaths = Set(paths).sorted { $1.lexicographicallyPrecedes($0) }
        var steps: [PathRemap] = []
        var newDoc = doc
        for path in sortedPaths {
            if case .live(.transformed(let t))? = newDoc.tryGetElement(path) {
                collectReleaseSteps(.live(.transformed(t)), path, false, &steps)
                newDoc = newDoc.replaceElement(path, with: t.released())
            }
        }
        if steps.isEmpty {
            model.editDocument(newDoc)
        } else {
            model.editDocument(newDoc, remap: .sequence(steps))
        }
    }

    /// The compound shapes that Release and Expand take apart: the selected ones
    /// and those in selected groups and layers, in order, but for locked ones and
    /// what is in something locked. Rust `Controller::selected_compounds`.
    public static func selectedCompounds(_ doc: Document) -> [ElementPath] {
        var found: Set<ElementPath> = []
        func collect(_ elem: Element, _ path: ElementPath) {
            if elem.isLocked { return }
            switch elem {
            case .live(.compoundShape): found.insert(path)
            case .group(let g): for (i, c) in g.children.enumerated() { collect(c, path + [i]) }
            case .layer(let l): for (i, c) in l.children.enumerated() { collect(c, path + [i]) }
            default: break
            }
        }
        for es in doc.selection {
            let within = (1..<max(1, es.path.count)).contains { doc.tryGetElement(Array(es.path[..<$0]))?.isLocked ?? false }
            if !within, let elem = doc.tryGetElement(es.path) { collect(elem, es.path) }
        }
        return found.sorted { $0.lexicographicallyPrecedes($1) }
    }

    /// Put `partsOf(compound)` in place of every compound shape the selection
    /// holds, each in the compound's OWN parent at its own place, at any depth,
    /// and select the parts.
    ///
    /// The selection holds a compound THROUGH groups and layers, never into
    /// another compound: a group selected around a compound answers as its sole
    /// member would. A locked one, or one that stands in what is locked, is
    /// neither released nor expanded. Mirrors Rust `replace_selected_compounds`.
    ///
    /// A transformed element holds one child. In it one part stands where the
    /// compound stood, and several stand there in a group; when there is none,
    /// the transformed element goes too.
    private func replaceSelectedCompounds(with partsOf: (CompoundShape) -> [Element]) {
        let doc = model.document
        var paths = Self.selectedCompounds(doc)
        guard !paths.isEmpty else { return }
        func isTransformed(_ path: ElementPath) -> Bool {
            if case .live(.transformed)? = doc.tryGetElement(path) { return true }
            return false
        }
        var newDoc = doc
        var counts: [ElementPath: Int] = [:]
        // Where the parts of each stand in a group of their own.
        var grouped: Set<ElementPath> = []
        var steps: [PathRemap] = []
        // In reverse, so an earlier sibling's index stands.
        for k in paths.indices.reversed() {
            var path = paths[k]
            guard case .live(.compoundShape(let cs)) = newDoc.getElement(path) else { return }
            let parts = partsOf(cs)
            if isTransformed(Array(path.dropLast())) {
                if !parts.isEmpty {
                    counts[path] = parts.count
                    if parts.count > 1 { grouped.insert(path) }
                    newDoc = newDoc.replaceElement(path, with: parts.count == 1 ? parts[0] : .group(Group(children: parts)))
                    steps.append(.clearSubtree(path: path))
                    continue
                }
                while path.count > 1, isTransformed(Array(path.dropLast())) { path.removeLast() }
                paths[k] = path
            }
            counts[path] = parts.count
            newDoc = newDoc.deleteElement(path).insertElements(parts, at: path)
            steps.append(.delete(delPath: path))
            if let last = path.last {
                let parent = Array(path.dropLast())
                for j in 0..<parts.count {
                    steps.append(.insert(parent: parent, index: last + j))
                }
            }
        }
        // Each earlier compound shifted what follows it IN ITS PARENT, a later
        // compound or a group that holds one, by (its part count - 1).
        var selected: Selection = []
        for (k, path) in paths.enumerated() {
            var first = path
            for earlier in paths[..<k] {
                let d = earlier.count - 1
                if path.count > d, path[..<d] == earlier[..<d], path[d] > earlier[d] {
                    first[d] += (grouped.contains(earlier) ? 1 : counts[earlier]!) - 1
                }
            }
            selected += (0..<counts[path]!).map {
                ElementSelection.all(grouped.contains(path) ? first + [$0] : first.dropLast() + [first.last! + $0])
            }
        }
        model.editDocument(newDoc.replacing(selection: selected), remap: .sequence(steps))
    }

    /// Release every compound shape the selection holds: its operands, where
    /// the compound showed them, take its place and are selected. Each keeps
    /// its own paint; the compound's is discarded.
    public func releaseCompoundShape() {
        replaceSelectedCompounds { $0.release() }
    }

    /// Expand every compound shape the selection holds into one static element
    /// that draws the same picture (`CompoundShape.expand`), and select them.
    /// Each is 1 -> 1 and keeps the compound's identity, so nothing is minted.
    public func expandCompoundShape() {
        let resolver = DocResolver(model.document)
        replaceSelectedCompounds { $0.expand(resolver) }
    }

    /// One of the nine boolean operations on the selection: `"union"`,
    /// `"intersection"`, `"exclude"`, `"subtract_front"`, `"subtract_back"`,
    /// `"crop"`, `"divide"`, `"trim"`, `"merge"` (BOOLEAN.md). Any other name
    /// does nothing. Gives what `boolean_left_out_notice` says when something
    /// was left out or cannot cut. Mirrors Rust `apply_destructive_boolean`.
    @discardableResult
    public func applyDestructiveBoolean(
        _ opName: String, options: BooleanOptions = BooleanOptions()
    ) -> BooleanTold? {
        let done = booleanOperate(model.document, opName, options, mint: { generateElementId() })
        if let (doc, remap) = done.edit { model.editDocument(doc, remap: remap) }
        return done.told
    }

    /// Re-apply the last destructive or compound-creating boolean op
    /// to the current selection. [lastOp] is the 13-value enum from
    /// BOOLEAN.md §Repeat state: op names ending in _compound route
    /// to applyCompoundCreation; all others route to
    /// applyDestructiveBoolean. No-op when [lastOp] is nil or empty.
    @discardableResult
    public func applyRepeatBooleanOperation(
        _ lastOp: String?, options: BooleanOptions = BooleanOptions()
    ) -> BooleanTold? {
        guard let op = lastOp, !op.isEmpty else { return nil }
        let suffix = "_compound"
        if op.hasSuffix(suffix) {
            let base = String(op.dropLast(suffix.count))
            return applyCompoundCreation(base)
        }
        return applyDestructiveBoolean(op, options: options)
    }

    /// Build the document with `fill` applied to every selected element,
    /// WITHOUT committing it. Used by the undoable ``setSelectionFill(_:)``.
    /// Mirrors the Rust `Controller::fill_applied`.
    private func fillApplied(_ fill: Fill?) -> Document {
        var doc = model.document
        if doc.selection.isEmpty { return doc }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { withFill($0, fill: fill) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        return doc
    }

    /// Set the fill of every element in the current selection (undoable,
    /// self-bracketing via ``Model/editDocument(_:)``).
    public func setSelectionFill(_ fill: Fill?) {
        if model.document.selection.isEmpty { return }
        model.editDocument(fillApplied(fill))
    }

    /// Build the document with `stroke` applied to every selected element,
    /// WITHOUT committing it. Mirrors the Rust `Controller::stroke_applied`.
    private func strokeApplied(_ stroke: Stroke?) -> Document {
        var doc = model.document
        if doc.selection.isEmpty { return doc }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { withStroke($0, stroke: stroke) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        return doc
    }

    /// Set the stroke of every element in the current selection (undoable,
    /// self-bracketing).
    public func setSelectionStroke(_ stroke: Stroke?) {
        if model.document.selection.isEmpty { return }
        model.editDocument(strokeApplied(stroke))
    }

    /// Rewrite each selected element's stroke through `f`, which receives
    /// that element's OWN current stroke (`nil` when it has none).
    ///
    /// Unlike ``setSelectionStroke(_:)`` — which stamps one identical
    /// Stroke across the whole selection — this preserves the per-element
    /// fields `f` leaves alone, so a Stroke-panel edit to one attribute
    /// cannot carry the first element's width / colour onto its siblings.
    /// Used by `applyStrokePanelToSelection`. Mirrors the Rust
    /// `Controller::map_selection_stroke`.
    public func mapSelectionStroke(_ f: (Stroke?) -> Stroke?) {
        guard let doc = strokeMapped(f, clearNone: false) else { return }
        model.editDocument(doc)
    }

    /// Rewrite each selected element's stroke colour through `f` (TSPAN.md,
    /// Row 754): sets the colour on the element's stroke and each range's own
    /// stroke, returns explicit `"none"` ranges back to inherit, omits
    /// equal-to-element overrides, and merges.
    public func mapSelectionStrokeColor(_ f: (Stroke?) -> Stroke?) {
        guard let doc = strokeMapped(f, clearNone: true) else { return }
        model.editDocument(doc)
    }

    /// Live, NON-undoable ``mapSelectionStroke(_:)`` for per-tick
    /// colour-slider drag: undo is captured once on pointer-up by
    /// `setActiveColor`, so the drag must not push checkpoints.
    public func mapSelectionStrokeLive(_ f: (Stroke?) -> Stroke?) {
        guard let doc = strokeMapped(f, clearNone: false) else { return }
        model.beginLiveGesture()
        model.setDocumentUnbracketed(doc, intent: .liveDrag)
    }

    /// Live, NON-undoable ``mapSelectionStrokeColor(_:)`` for per-tick drag.
    public func mapSelectionStrokeColorLive(_ f: (Stroke?) -> Stroke?) {
        guard let doc = strokeMapped(f, clearNone: true) else { return }
        model.beginLiveGesture()
        model.setDocumentUnbracketed(doc, intent: .liveDrag)
    }

    private func strokeMapped(_ f: (Stroke?) -> Stroke?, clearNone: Bool) -> Document? {
        var doc = model.document
        if doc.selection.isEmpty { return nil }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            // The RECOLOUR path, and it must recurse too. `fillMapped` /
            // `strokeMapped` read each element's OWN paint and rewrite it, which
            // is how per-element opacity survives a colour change — and it is
            // the path the COLOR PANEL actually uses (`applyActiveColorWrite`),
            // not the stamp-one-value path. Routing only the stamp path left
            // clicking a swatch with a group selected doing nothing. Found by
            // JYH clicking it, 2026-07-29.
            //
            // The closure reads the LEAF's own paint, so each member is
            // recoloured individually and keeps its own opacity.
            let newElem = elem.mapPaintable { mapElementStrokesOpt($0, f, clearNone: clearNone) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        return doc
    }

    /// Rewrite each selected element's fill through `f`, which receives
    /// that element's OWN current fill (`nil` when it has none). The
    /// per-element counterpart of ``setSelectionFill(_:)``: preserves the
    /// fields `f` leaves alone (e.g. a colour pick must not reset each
    /// element's fill opacity). Mirrors Rust `map_selection_fill`.
    public func mapSelectionFill(_ f: (Fill?) -> Fill?) {
        guard let doc = fillMapped(f) else { return }
        model.editDocument(doc)
    }

    /// Live, NON-undoable ``mapSelectionFill(_:)`` for per-tick drag.
    public func mapSelectionFillLive(_ f: (Fill?) -> Fill?) {
        guard let doc = fillMapped(f) else { return }
        model.beginLiveGesture()
        model.setDocumentUnbracketed(doc, intent: .liveDrag)
    }

    private func fillMapped(_ f: (Fill?) -> Fill?) -> Document? {
        var doc = model.document
        if doc.selection.isEmpty { return nil }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { withFill($0, fill: f($0.fill)) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        return doc
    }

    /// Apply a colour edit (`"invert"`, `"complement"`, or `"grayscale"`) to a single `Color`.
    /// Returns `color` unchanged when the edit name is unknown or leaves RGB equal.
    public static func transformColorEdit(_ edit: String, _ color: Color) -> Color {
        func u8(_ v: Double) -> UInt8 {
            let scaled = (v * 255.0).rounded()
            return UInt8(min(255.0, max(0.0, scaled)))
        }
        let (rf, gf, bf, a) = color.toRgba()
        let r = u8(rf), g = u8(gf), b = u8(bf)
        let nr: UInt8, ng: UInt8, nb: UInt8
        switch edit {
        case "invert":
            nr = 255 - r; ng = 255 - g; nb = 255 - b
        case "complement":
            let sum = UInt16(max(r, g, b)) + UInt16(min(r, g, b))
            nr = UInt8(sum - UInt16(r))
            ng = UInt8(sum - UInt16(g))
            nb = UInt8(sum - UInt16(b))
        case "grayscale":
            let lumD = 0.299 * Double(r) + 0.587 * Double(g) + 0.114 * Double(b)
            let clamped = min(255.0, max(0.0, lumD.rounded()))
            let lum = UInt8(clamped)
            nr = lum; ng = lum; nb = lum
        default:
            return color
        }
        if nr == r && ng == g && nb == b { return color }
        return Color.rgb(r: Double(nr) / 255.0, g: Double(ng) / 255.0, b: Double(nb) / 255.0, a: a)
    }

    /// Apply a per-range colour or fill-opacity edit (`invert`, `complement`,
    /// `grayscale`, or `fill_opacity`) to every selected paintable leaf
    /// (TSPAN.md, Row 623). For Text / TextPath on the fill side, transforms
    /// each range's own effective fill rather than clearing per-tspan overrides.
    /// No-op (leaves no undo step) when nothing changes.
    @discardableResult
    public func editSelectionColor(
        edit: String, fillOnTop: Bool, opacity: Double? = nil
    ) -> Bool {
        let clampedOpacity: Double?
        switch edit {
        case "fill_opacity":
            guard let op = opacity, op.isFinite else { return false }
            clampedOpacity = min(1.0, max(0.0, op))
        case "invert", "complement", "grayscale":
            clampedOpacity = nil
        default:
            return false
        }

        let doc = model.document
        guard !doc.selection.isEmpty else { return false }
        var newDoc = doc
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem: Element
            if fillOnTop {
                newElem = elem.mapPaintable { leaf in
                    mapElementFills(leaf) { fill in
                        if let op = clampedOpacity {
                            return Fill(color: fill.color, opacity: op)
                        }
                        let nc = Controller.transformColorEdit(edit, fill.color)
                        return nc == fill.color ? fill : Fill(color: nc, opacity: fill.opacity)
                    }
                }
            } else {
                newElem = elem.mapPaintable { leaf in
                    mapElementStrokes(leaf) { st in
                        let newColor = clampedOpacity == nil ? Controller.transformColorEdit(edit, st.color) : st.color
                        let newOp = clampedOpacity ?? st.opacity
                        if newColor == st.color && newOp == st.opacity { return st }
                        return Stroke(
                            color: newColor, width: st.width, linecap: st.linecap,
                            linejoin: st.linejoin, miterLimit: st.miterLimit,
                            align: st.align, dashPattern: st.dashPattern,
                            dashOffset: st.dashOffset, dashAlignAnchors: st.dashAlignAnchors,
                            startArrow: st.startArrow, endArrow: st.endArrow,
                            startArrowScale: st.startArrowScale, endArrowScale: st.endArrowScale,
                            arrowAlign: st.arrowAlign, opacity: newOp)
                    }
                }
            }
            newDoc = newDoc.replaceElement(es.path, with: newElem)
        }
        if newDoc.layers == doc.layers { return false }
        model.editDocument(newDoc)
        return true
    }

    /// Exchange the fill and the stroke of every selected paintable leaf, each
    /// its own two (`swapPaint`). When nothing changes the model drops the
    /// undo step (`commitTxn`).
    public func swapSelectionPaint() { mapSelectionLeaves(swapPaint) }

    /// Exchange the two arrowheads of every selected stroke, each its own two
    /// (`swapArrowheads`). When nothing changes the model drops the undo step
    /// (`commitTxn`).
    public func swapSelectionArrowheads() { mapSelectionLeaves(swapArrowheads) }

    /// Pass every selected paintable leaf, as it was, through `f`.
    private func mapSelectionLeaves(_ f: (Element) -> Element) {
        let doc = model.document
        var newDoc = doc
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            newDoc = newDoc.replaceElement(es.path, with: elem.mapPaintable(f))
        }
        model.editDocument(newDoc)
    }

    /// Set strokeBrush on every selected element (paths only). Used
    /// by apply_brush_to_selection / remove_brush_from_selection.
    public func setSelectionStrokeBrush(_ slug: String?) {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { putStrokeBrushOn($0, slug) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        model.editDocument(doc)
    }

    /// Set strokeBrushOverrides on every selected element (paths only).
    public func setSelectionStrokeBrushOverrides(_ overrides: String?) {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { withStrokeBrushOverrides($0, overrides: overrides) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        model.editDocument(doc)
    }

    /// Set the fillGradient of every element in the current selection.
    /// Phase 5 — pass `nil` to demote (clear gradient; existing solid
    /// fill remains).
    public func setSelectionFillGradient(_ gradient: Gradient?) {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { withFillGradient($0, fillGradient: gradient) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        model.editDocument(doc)
    }

    /// Every selected paintable member whose active attribute (fill when
    /// `fillOnTop`, else stroke) holds no gradient takes the seed of its own
    /// solid colour; a member holding one keeps it (the fill/stroke widget's
    /// Gradient button, GRADIENT.md §Fill-type coupling). Nothing to promote:
    /// the document is not edited. Rust's
    /// `Controller::promote_selection_to_gradient`.
    public func promoteSelectionToGradient(fillOnTop: Bool) {
        var doc = model.document
        var changed = false
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let promoted = elem.mapPaintable { promoteLeafToGradient($0, fillOnTop: fillOnTop) }
            if promoted != elem {
                doc = doc.replaceElement(es.path, with: promoted)
                changed = true
            }
        }
        if changed { model.editDocument(doc) }
    }

    /// Every selected paintable member whose active attribute holds a
    /// gradient takes its first stop as the solid and loses the gradient (the
    /// fill/stroke widget's Color button, GRADIENT.md §Demotion to solid).
    /// Nothing to demote: the document is not edited. Rust's
    /// `Controller::demote_selection_to_solid`.
    public func demoteSelectionToSolid(fillOnTop: Bool) {
        var doc = model.document
        var changed = false
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let demoted = elem.mapPaintable { demoteLeafToSolid($0, fillOnTop: fillOnTop) }
            if demoted != elem {
                doc = doc.replaceElement(es.path, with: demoted)
                changed = true
            }
        }
        if changed { model.editDocument(doc) }
    }

    /// Set the strokeGradient of every element in the current selection.
    public func setSelectionStrokeGradient(_ gradient: Gradient?) {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { withStrokeGradient($0, strokeGradient: gradient) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        model.editDocument(doc)
    }

    // ── Opacity mask lifecycle (OPACITY.md § States) ───────────

    /// Create an opacity mask on every selected element that does not
    /// already have one. The subtree starts as an empty ``Group``;
    /// users populate it via the MASK_PREVIEW click (Phase 4).
    /// ``clip`` and ``invert`` come from the document preferences
    /// ``new_masks_clipping`` / ``new_masks_inverted``.
    public func makeMaskOnSelection(clip: Bool, invert: Bool) {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            if elem.mask != nil { continue }
            let m = Mask(
                subtreeElement: .group(Group(children: [])),
                clip: clip,
                invert: invert,
                disabled: false,
                linked: true,
                unlinkTransform: nil
            )
            doc = doc.replaceElement(es.path, with: withMask(elem, mask: m))
        }
        model.editDocument(doc)
    }

    /// Remove the opacity mask from every selected element.
    public func releaseMaskOnSelection() {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            if elem.mask == nil { continue }
            doc = doc.replaceElement(es.path, with: withMask(elem, mask: nil))
        }
        model.editDocument(doc)
    }

    /// Set `mask.clip` on every selected element that has a mask.
    public func setMaskClipOnSelection(_ clip: Bool) {
        updateMaskOnSelection { old in
            Mask(subtreeElement: old.subtreeElement,
                 clip: clip, invert: old.invert,
                 disabled: old.disabled, linked: old.linked,
                 unlinkTransform: old.unlinkTransform)
        }
    }

    /// Set `mask.invert` on every selected element that has a mask.
    public func setMaskInvertOnSelection(_ invert: Bool) {
        updateMaskOnSelection { old in
            Mask(subtreeElement: old.subtreeElement,
                 clip: old.clip, invert: invert,
                 disabled: old.disabled, linked: old.linked,
                 unlinkTransform: old.unlinkTransform)
        }
    }

    /// Toggle `mask.disabled` on every selected mask, driven by the
    /// first selected element's current state.
    public func toggleMaskDisabledOnSelection() {
        guard let current = firstMask(model.document)?.disabled else { return }
        let newState = !current
        updateMaskOnSelection { old in
            Mask(subtreeElement: old.subtreeElement,
                 clip: old.clip, invert: old.invert,
                 disabled: newState, linked: old.linked,
                 unlinkTransform: old.unlinkTransform)
        }
    }

    /// Toggle `mask.linked` on every selected mask. On unlink, captures
    /// each element's current transform into `unlink_transform`. On
    /// relink, clears `unlink_transform`.
    public func toggleMaskLinkedOnSelection() {
        guard let currentLinked = firstMask(model.document)?.linked else { return }
        let newLinked = !currentLinked
        var doc = model.document
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path), let old = elem.mask else { continue }
            let newMask = Mask(
                subtreeElement: old.subtreeElement,
                clip: old.clip, invert: old.invert,
                disabled: old.disabled,
                linked: newLinked,
                unlinkTransform: newLinked ? nil : elem.transform
            )
            doc = doc.replaceElement(es.path, with: withMask(elem, mask: newMask))
        }
        model.editDocument(doc)
    }

    /// Internal helper: apply `transform` to every selected element's
    /// mask. Elements without a mask are skipped.
    private func updateMaskOnSelection(_ transform: (Mask) -> Mask) {
        var doc = model.document
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path), let old = elem.mask else { continue }
            doc = doc.replaceElement(es.path, with: withMask(elem, mask: transform(old)))
        }
        model.editDocument(doc)
    }

    /// Write Character-panel text attributes to every `Text` /
    /// `TextPath` element in the current selection. Non-text elements
    /// in the selection are left alone. Fields not present in `attrs`
    /// preserve their current value on each element. Mirrors the Rust
    /// `apply_character_panel_to_selection` pipeline.
    ///
    /// Recognised keys (mostly string): `font_family`, `font_size`
    /// (number), `font_weight`, `font_style`, `text_decoration`,
    /// `text_transform`, `font_variant`, `baseline_shift`,
    /// `line_height`, `letter_spacing`, `xml_lang`, `aa_mode`,
    /// `rotate`, `horizontal_scale`, `vertical_scale`, `kerning`.
    /// Unknown keys are silently ignored.
    public func setSelectionTextAttributes(_ attrs: [String: Any]) {
        setSelectionTextAttributes(perElement: { _ in attrs })
    }

    /// Apply a PER-ELEMENT character-attribute dict to every selected Text /
    /// TextPath. `build` receives each element, so a field-scoped
    /// Character-panel apply can derive its values from THAT element — the
    /// Leading group's Auto test reads the element's own font size, which one
    /// shared dict cannot express across a mixed selection. Keys the dict
    /// omits are left untouched on the element. `pieces`, when given, is what
    /// becomes of its pieces.
    public func setSelectionTextAttributes(
        perElement build: (Element) -> [String: Any],
        pieces: (([Tspan]) -> [Tspan])? = nil
    ) {
        var doc = model.document
        if doc.selection.isEmpty { return }
        var changed = false
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let attrs = build(elem)
            let newElem: Element
            switch elem {
            case .text(let t):
                let out = Self.applyTextAttrs(t, attrs: attrs)
                newElem = .text(pieces.map { out.withTspans($0(out.tspans)) } ?? out)
            case .textPath(let tp):
                let out = Self.applyTextPathAttrs(tp, attrs: attrs)
                newElem = .textPath(pieces.map { out.withTspans($0(out.tspans)) } ?? out)
            default:
                continue
            }
            doc = doc.replaceElement(es.path, with: newElem)
            changed = true
        }
        // Nothing in the selection was text, so there is no edit — and an
        // edit that changes nothing must not become an undo step. Matches
        // the Rust apply's `if changed` guard.
        if changed { model.editDocument(doc) }
    }

    /// Apply a character-attribute dict onto a single `Text`, returning
    /// a new value with only the overlapping keys replaced.
    ///
    /// CLONE-THEN-MUTATE, and it must stay that way. This was an open-coded
    /// rebuild naming 27 of `Text`'s 31 stored properties, so every
    /// Character-panel apply silently destroyed the element's `name`, `id`,
    /// `blendMode` and `mask` — the Swift copy-site omission class
    /// (EDIT_SEMANTICS_FREEZE.md §3.1). The `id` loss is a direct violation of
    /// the Preservation Law: setting a font does not speak to a text element's
    /// identity. Rust's twin
    /// (`app_state.rs::apply_character_panel_to_selection`) is
    /// `let mut new_t = t.clone(); set_character_attrs!(new_t, attrs);` and
    /// always conformed, so the rebuild was also a live port divergence.
    ///
    /// Do NOT repair this shape by adding the four missing arguments — that
    /// is the repair that has failed twice in this class, because the next new
    /// field lands right back in the same place. With `var out = t` there is
    /// no field list left to fall behind. Gated by
    /// `CopySiteOmissionTests.characterApplyKeepsTextIdentityAndPaint` and
    /// structurally by `scripts/check_swift_copy_sites.py`.
    private static func applyTextAttrs(_ t: Text, attrs: [String: Any]) -> Text {
        var out = t
        out.fontFamily = (attrs["font_family"] as? String) ?? t.fontFamily
        out.fontSize = (attrs["font_size"] as? NSNumber)?.doubleValue ?? t.fontSize
        out.fontWeight = (attrs["font_weight"] as? String) ?? t.fontWeight
        out.fontStyle = (attrs["font_style"] as? String) ?? t.fontStyle
        out.textDecoration = (attrs["text_decoration"] as? String) ?? t.textDecoration
        out.textTransform = (attrs["text_transform"] as? String) ?? t.textTransform
        out.fontVariant = (attrs["font_variant"] as? String) ?? t.fontVariant
        out.baselineShift = (attrs["baseline_shift"] as? String) ?? t.baselineShift
        out.lineHeight = (attrs["line_height"] as? String) ?? t.lineHeight
        out.letterSpacing = (attrs["letter_spacing"] as? String) ?? t.letterSpacing
        out.xmlLang = (attrs["xml_lang"] as? String) ?? t.xmlLang
        out.aaMode = (attrs["aa_mode"] as? String) ?? t.aaMode
        out.rotate = (attrs["rotate"] as? String) ?? t.rotate
        out.horizontalScale = (attrs["horizontal_scale"] as? String) ?? t.horizontalScale
        out.verticalScale = (attrs["vertical_scale"] as? String) ?? t.verticalScale
        out.kerning = (attrs["kerning"] as? String) ?? t.kerning
        return out
    }

    /// Apply a character-attribute dict onto a single `TextPath`,
    /// returning a new value with overlapping keys replaced.
    ///
    /// Same clause and same repair as ``applyTextAttrs(_:attrs:)`` — see its
    /// note. The rebuild this replaced named 25 of `TextPath`'s 29 stored
    /// properties and lost the identical four.
    private static func applyTextPathAttrs(_ tp: TextPath, attrs: [String: Any]) -> TextPath {
        var out = tp
        out.fontFamily = (attrs["font_family"] as? String) ?? tp.fontFamily
        out.fontSize = (attrs["font_size"] as? NSNumber)?.doubleValue ?? tp.fontSize
        out.fontWeight = (attrs["font_weight"] as? String) ?? tp.fontWeight
        out.fontStyle = (attrs["font_style"] as? String) ?? tp.fontStyle
        out.textDecoration = (attrs["text_decoration"] as? String) ?? tp.textDecoration
        out.textTransform = (attrs["text_transform"] as? String) ?? tp.textTransform
        out.fontVariant = (attrs["font_variant"] as? String) ?? tp.fontVariant
        out.baselineShift = (attrs["baseline_shift"] as? String) ?? tp.baselineShift
        out.lineHeight = (attrs["line_height"] as? String) ?? tp.lineHeight
        out.letterSpacing = (attrs["letter_spacing"] as? String) ?? tp.letterSpacing
        out.xmlLang = (attrs["xml_lang"] as? String) ?? tp.xmlLang
        out.aaMode = (attrs["aa_mode"] as? String) ?? tp.aaMode
        out.rotate = (attrs["rotate"] as? String) ?? tp.rotate
        out.horizontalScale = (attrs["horizontal_scale"] as? String) ?? tp.horizontalScale
        out.verticalScale = (attrs["vertical_scale"] as? String) ?? tp.verticalScale
        out.kerning = (attrs["kerning"] as? String) ?? tp.kerning
        return out
    }

    /// Set each selected element's width profile, THROUGH CONTAINERS, with the
    /// points computed PER LEAF by `pointsFor`, so a profile scales by the
    /// stroke it is drawn on. Mirrors Rust `set_selection_width_profile`
    /// (2026-10-11): one list from the first selection's width gave a group's
    /// lines the default 1 pt and two lines of different widths one taper.
    public func setSelectionWidthProfile(_ pointsFor: (Element) -> [StrokeWidthPoint]) {
        var doc = model.document
        if doc.selection.isEmpty { return }
        for es in doc.selection {
            guard let elem = doc.tryGetElement(es.path) else { continue }
            let newElem = elem.mapPaintable { withWidthPoints($0, widthPoints: pointsFor($0)) }
            doc = doc.replaceElement(es.path, with: newElem)
        }
        model.editDocument(doc)
    }

    /// Duplicate the selected elements, offset by (dx, dy).
    ///
    /// **The selection this leaves behind is in DOCUMENT ORDER, and it names
    /// the COPIES** — transcripts/LAYER_STRUCTURE.md §19, RULED 2026-07-28 by
    /// JYH (*"yes document order"*). Mirrors Rust `Controller::copy_selection`.
    ///
    /// The walk runs BACK-TO-FRONT and that is load-bearing: inserting after
    /// [0,1] shifts [0,3], so a forward walk would read its own insertions as
    /// sources. What was wrong was letting the RESULT inherit the walk's order
    /// as a byproduct — nobody chose descending, and §10 (D6) made selection
    /// order part of the document precisely because a copied fragment's z-order
    /// is part of the artwork. Duplicate, then Copy, and the clipboard listed
    /// the elements backwards.
    ///
    /// **The same shift that forces the descending walk also invalidates the
    /// copy paths it has already recorded**, which is a separate defect found
    /// while gating §19 and repaired here. Duplicating [0,1] and [0,3]: the walk
    /// copies d first and records [0,4], then copies b, and THAT insertion
    /// pushes everything above [0,1] up one slot — so the recorded [0,4] stops
    /// naming d's copy and starts naming **d itself, the source**. The result
    /// was not merely mis-ordered; a Copy afterwards put a source element on the
    /// clipboard. `shiftedPath(_:forInsertionAt:)` keeps the recorded paths
    /// honest as the document moves underneath them, and the sort is then a sort
    /// of the right paths rather than a tidy list of the wrong ones.
    public func copySelection(dx: Double, dy: Double) {
        copySelection(of: model.document.selection, dx: dx, dy: dy)
    }

    /// Duplicate `sourceSelection`, offset by `(dx, dy)`, committing a single
    /// remapped edit so focus paths track every shifted sibling.
    public func copySelection(of sourceSelection: Selection, dx: Double, dy: Double) {
        let origDoc = model.document
        var doc = origDoc
        // Copy paths only: copying always selects the new element AS A WHOLE,
        // so the `kind` is `.all` for every entry and the running state is a
        // plain path list that stays rewritable as the document shifts.
        var copyPaths: [ElementPath] = []
        var insertedPaths: [ElementPath] = []
        var seenTargets: Set<ElementPath> = []
        var normalized: [ElementPath] = []
        for es in sourceSelection {
            guard origDoc.tryGetElement(es.path) != nil else { continue }
            let targetPath = origDoc.deletionTarget(es.path)
            guard seenTargets.insert(targetPath).inserted else { continue }
            if targetPath.count > 1 {
                let parent = Array(targetPath.dropLast())
                guard origDoc.tryGetElement(parent)?.members != nil else { continue }
            }
            normalized.append(targetPath)
        }
        // Sort paths in reverse so insertions don't shift the sources not yet read.
        normalized.sort { $1.lexicographicallyPrecedes($0) }
        // A copy goes as a whole, however its source was chosen (SELECTION.md
        // Copy / Alt+drag): moving by `es.kind` bent the copy on the first
        // frame while every later move translated all of it.
        for targetPath in normalized {
            guard let elem = origDoc.tryGetElement(targetPath) else { continue }
            let (ldx, ldy) = documentDeltaToLocal(origDoc, targetPath, dx: dx, dy: dy, elem, .all)
            // A copy must not inherit the source's stable id (no two
            // elements may share an identity); it is born id-less.
            let copied = elem.moveControlPoints(.all, dx: ldx, dy: ldy).clearingIds()
            doc = doc.insertElementAfter(targetPath, element: copied)
            var copyPath = targetPath
            copyPath[copyPath.count - 1] += 1
            insertedPaths.append(copyPath)
            // This insertion moves every copy path already recorded that sits
            // at or after it under the same parent.
            copyPaths = copyPaths.map { shiftedPath($0, forInsertionAt: copyPath) }
            copyPaths.append(copyPath)
        }
        // §19: document order, not the walk's order.
        copyPaths.sort { $0.lexicographicallyPrecedes($1) }
        model.editDocument(
            doc.replacing(selection: copyPaths.map(ElementSelection.all)),
            remap: .insertMany(insertedPaths: insertedPaths)
        )
    }
}

/// Rewrite `path` for an element having been inserted at `insertedAt`.
///
/// A path held across a structural insertion goes stale: inserting a sibling
/// ahead of it pushes it up one slot, and nothing in the path itself says so.
/// ``Controller/copySelection(dx:dy:)`` is where that bit us (§19) — it records
/// a copy path and then inserts BELOW it, so the recorded path silently came to
/// name the source instead of the copy.
///
/// Only the slot the insertion happened in can move: `insertedAt` splits into a
/// parent prefix and a sibling index, and a path is affected only when it shares
/// that prefix AND sits at or after that index. Paths in other subtrees, paths
/// shorter than the prefix, and the prefix itself are untouched. Nothing below
/// the affected component changes — the subtree moved intact.
///
/// Mirrors Rust `shift_path_for_insertion`.
func shiftedPath(_ path: ElementPath, forInsertionAt insertedAt: ElementPath) -> ElementPath {
    guard !insertedAt.isEmpty else { return path }
    let depth = insertedAt.count - 1
    guard path.count > depth,
          Array(path[..<depth]) == Array(insertedAt[..<depth]),
          path[depth] >= insertedAt[depth]
    else { return path }
    var out = path
    out[depth] += 1
    return out
}

/// Resolve the current selection to the stable `common.id`s of the selected
/// elements, in document order (OP_LOG.md §9 / Fork 4: the `targets` of a
/// journaled op). Id-less selected elements are silently dropped (`id` is
/// optional; a recorded source must carry an id — a documented prerequisite,
/// not a bug). Sorting by path makes the order deterministic and cross-language
/// stable even though Swift's `Selection` is a `Set`. One definition reused by
/// the production `OpApply` path and the `#if DEBUG` harness so both populate
/// `targets` identically. Mirrors Rust `controller::selection_to_ids`.
public func selectionToIds(_ doc: Document) -> [String] {
    doc.selection
        .sorted { $0.path.lexicographicallyPrecedes($1.path) }
        .compactMap { doc.tryGetElement($0.path)?.id }
}

// MARK: - Fill / Stroke summary

public enum FillSummary: Equatable {
    case noSelection
    case uniform(Fill?)
    case mixed
}

public enum StrokeSummary: Equatable {
    case noSelection
    case uniform(Stroke?)
    case mixed
}

/// Summarize the fill of all selected elements.
public func selectionFillSummary(_ doc: Document) -> FillSummary {
    let sel = doc.selection
    guard !sel.isEmpty else { return .noSelection }
    // A selected CONTAINER summarises the paint of its members, at any depth —
    // the read twin of `mapPaintable`. For Text / TextPath (TSPAN.md, Row 623),
    // inspect every non-empty tspan's effective fill so a text whose words carry
    // differing fills reports `.mixed`.
    var first = true
    var value: Fill? = nil
    var isMixed = false
    func fold(_ v: Fill?) {
        if isMixed { return }
        if first {
            value = v
            first = false
        } else if v != value {
            isMixed = true
        }
    }
    func foldLeaf(_ leaf: Element) {
        if isMixed { return }
        switch leaf {
        case .group(let g):
            g.children.forEach { foldLeaf($0) }
        case .layer(let l):
            l.children.forEach { foldLeaf($0) }
        case .text(let t):
            var sawNonEmpty = false
            for ts in t.tspans where !ts.content.isEmpty {
                sawNonEmpty = true
                fold(ts.effectiveFill(t.fill))
            }
            if !sawNonEmpty { fold(t.fill) }
        case .textPath(let tp):
            var sawNonEmpty = false
            for ts in tp.tspans where !ts.content.isEmpty {
                sawNonEmpty = true
                fold(ts.effectiveFill(tp.fill))
            }
            if !sawNonEmpty { fold(tp.fill) }
        case .live(.transformed(let tr)):
            foldLeaf(tr.child)
        case .rect, .ellipse, .line, .polyline, .polygon, .path, .live:
            fold(leaf.fill)
        }
    }
    for es in sel {
        guard let elem = doc.tryGetElement(es.path) else { continue }
        foldLeaf(elem)
        if isMixed { return .mixed }
    }
    // `first` still true means the selection reached no paintable leaf at all
    // (an empty container). That is NOT "nothing selected" — the `sel.isEmpty`
    // guard above owns that — and Rust returns `Uniform(None)` here, so this
    // must too or the ports disagree on an empty group.
    return .uniform(value)
}

/// Summarise the effective fill across `[charStart, charEnd)` of a Text or
/// TextPath (TSPAN.md, Row 623(b)). Returns `.mixed` when overlapping tspans
/// resolve to differing fills.
public func elementRangeFillSummary(
    _ elem: Element, charStart: Int, charEnd: Int
) -> FillSummary {
    let tspans: [Tspan]
    let parentFill: Fill?
    switch elem {
    case .text(let t): tspans = t.tspans; parentFill = t.fill
    case .textPath(let tp): tspans = tp.tspans; parentFill = tp.fill
    default: return .uniform(elem.fill)
    }
    if charStart >= charEnd {
        return .uniform(elementCaretFill(elem, caret: charStart))
    }
    var first = true
    var value: Fill? = nil
    var pos = 0
    for ts in tspans {
        let len = ts.content.unicodeScalars.count
        if len == 0 { continue }
        let end = pos + len
        if end > charStart && pos < charEnd {
            let eff = ts.effectiveFill(parentFill)
            if first {
                value = eff
                first = false
            } else if eff != value {
                return .mixed
            }
        }
        pos = end
    }
    return .uniform(first ? parentFill : value)
}

/// Effective fill at a bare caret offset in a Text or TextPath: matches typing
/// inheritance (character immediately to the left of `caret`, or offset 0).
public func elementCaretFill(_ elem: Element, caret: Int) -> Fill? {
    let tspans: [Tspan]
    let parentFill: Fill?
    switch elem {
    case .text(let t): tspans = t.tspans; parentFill = t.fill
    case .textPath(let tp): tspans = tp.tspans; parentFill = tp.fill
    default: return elem.fill
    }
    let probe = max(0, caret - 1)
    var pos = 0
    for ts in tspans {
        let len = ts.content.unicodeScalars.count
        if len > 0 && probe < pos + len {
            return ts.effectiveFill(parentFill)
        }
        pos += len
    }
    return parentFill
}

/// Fill summary for the Color panel and fill/stroke widget (TSPAN.md,
/// Row 623(b)). When a text-edit session is active on `model`, summarises the
/// selected character range (or pending / caret fill at a bare caret);
/// otherwise falls back to `selectionFillSummary`.
public func activeFillSummary(_ model: Model) -> FillSummary {
    if let session = model.currentEditSession,
       pathIsValid(model.document, session.path) {
        let elem = model.document.getElement(session.path)
        if session.hasSelection {
            let (lo, hi) = session.selectionRange
            return elementRangeFillSummary(elem, charStart: lo, charEnd: hi)
        }
        if let pending = session.pendingOverride?.fill {
            switch pending {
            case .noFill: return .uniform(nil)
            case .paint(let f): return .uniform(f)
            }
        }
        return .uniform(elementCaretFill(elem, caret: session.insertion))
    }
    return selectionFillSummary(model.document)
}

/// Apply a chosen fill colour (or `nil` to suppress) to `[charStart, charEnd)`
/// of `tspans` (TSPAN.md, Row 623(b)). Preserves each targeted range's effective
/// fill opacity on a colour pick, omits overrides matching `parentFill`, and
/// merges adjacent equal tspans.
public func applyFillToTspanRange(
    _ tspans: [Tspan], parentFill: Fill?, charStart: Int, charEnd: Int, color: Color?
) -> [Tspan] {
    let total = tspans.reduce(0) { $0 + $1.content.unicodeScalars.count }
    guard charStart < charEnd, charEnd <= total else { return tspans }
    var (split, first, last) = splitTspanRange(tspans, charStart: charStart, charEnd: charEnd)
    if let f = first, let l = last {
        // Not a paragraph's marker inside the range: it is empty.
        for i in f...l {
            if split[i].content.isEmpty { continue }
            let tf: TspanFill
            if let c = color {
                let op = split[i].effectiveFill(parentFill)?.opacity ?? 1.0
                tf = .paint(Fill(color: c, opacity: op))
            } else {
                tf = .noFill
            }
            var updated = mergeFields(split[i], fill: tf)
            if updated.effectiveFill(parentFill) == parentFill {
                updated = mergeFields(updated, fill: nil)
            }
            split[i] = updated
        }
    }
    return mergeTspans(split)
}

/// Transform the effective fill of every tspan covering `[charStart, charEnd)`
/// through `f` (used by Invert / Complement on a text-edit range selection).
public func transformFillInTspanRange(
    _ tspans: [Tspan], parentFill: Fill?, charStart: Int, charEnd: Int, _ f: (Fill) -> Fill
) -> [Tspan] {
    let total = tspans.reduce(0) { $0 + $1.content.unicodeScalars.count }
    guard charStart < charEnd, charEnd <= total else { return tspans }
    var (split, first, last) = splitTspanRange(tspans, charStart: charStart, charEnd: charEnd)
    if let fi = first, let li = last {
        // Not a paragraph's marker inside the range: it is empty.
        for i in fi...li {
            if split[i].content.isEmpty { continue }
            if let ef = split[i].effectiveFill(parentFill) {
                let nf = f(ef)
                if nf == parentFill {
                    split[i] = mergeFields(split[i], fill: nil)
                } else {
                    let tf: TspanFill = .paint(nf)
                    split[i] = mergeFields(split[i], fill: tf)
                }
            }
        }
    }
    return mergeTspans(split)
}

/// Route a fill colour write (`color` or `nil` for no fill) into the active
/// text-edit session when one is open (TSPAN.md, Row 623(b)). Returns `true`
/// if handled by the edit session.
public func applyFillToEditSession(model: Model, color: Color?, live: Bool) -> Bool {
    guard let session = model.currentEditSession,
          pathIsValid(model.document, session.path) else { return false }
    let doc = model.document
    let elem = doc.getElement(session.path)
    switch elem {
    case .text, .textPath: break
    default: return false
    }
    if !session.hasSelection {
        let tf: TspanFill
        if let c = color {
            let op = elementCaretFill(elem, caret: session.insertion)?.opacity ?? 1.0
            tf = .paint(Fill(color: c, opacity: op))
        } else {
            tf = .noFill
        }
        let tpl = mergeFields(Tspan.defaultTspan(), fill: tf)
        session.setPendingOverride(tpl)
        model.objectWillChange.send()
        return true
    }
    let (lo, hi) = session.selectionRange
    let newElem: Element
    switch elem {
    case .text(let t):
        newElem = .text(t.withTspans(
            applyFillToTspanRange(t.tspans, parentFill: t.fill, charStart: lo, charEnd: hi, color: color)))
    case .textPath(let tp):
        newElem = .textPath(tp.withTspans(
            applyFillToTspanRange(tp.tspans, parentFill: tp.fill, charStart: lo, charEnd: hi, color: color)))
    default:
        return false
    }
    let newDoc = doc.replaceElement(session.path, with: newElem)
    if live {
        model.beginLiveGesture()
        model.setDocumentUnbracketed(newDoc, intent: .liveDrag)
    } else {
        model.editDocument(newDoc)
    }
    return true
}

/// Route a Color-panel colour edit (`"invert"` or `"complement"`) into the
/// active text-edit session when fill is on top (TSPAN.md, Row 623(b)).
public func editFillInEditSession(model: Model, edit: String) -> Bool {
    guard model.fillOnTop,
          let session = model.currentEditSession,
          pathIsValid(model.document, session.path) else { return false }
    let doc = model.document
    let elem = doc.getElement(session.path)
    switch elem {
    case .text, .textPath: break
    default: return false
    }
    func xform(_ fill: Fill) -> Fill {
        let nc = Controller.transformColorEdit(edit, fill.color)
        return nc == fill.color ? fill : Fill(color: nc, opacity: fill.opacity)
    }
    if !session.hasSelection {
        let cur: Fill?
        if let pending = session.pendingOverride?.fill {
            switch pending {
            case .noFill: cur = nil
            case .paint(let f): cur = f
            }
        } else {
            cur = elementCaretFill(elem, caret: session.insertion)
        }
        if let f = cur {
            let nf = xform(f)
            if nf != f {
                let tf: TspanFill = .paint(nf)
                session.setPendingOverride(mergeFields(Tspan.defaultTspan(), fill: tf))
                ColorPanel.pushRecentColor(nf.color.toHex(), model: model)
                model.objectWillChange.send()
            }
        }
        return true
    }
    let (lo, hi) = session.selectionRange
    let newElem: Element
    switch elem {
    case .text(let t):
        newElem = .text(t.withTspans(
            transformFillInTspanRange(t.tspans, parentFill: t.fill, charStart: lo, charEnd: hi, xform)))
    case .textPath(let tp):
        newElem = .textPath(tp.withTspans(
            transformFillInTspanRange(tp.tspans, parentFill: tp.fill, charStart: lo, charEnd: hi, xform)))
    default:
        return false
    }
    let pushedHex: String?
    if case .uniform(let nf?) = elementRangeFillSummary(newElem, charStart: lo, charEnd: hi) {
        pushedHex = nf.color.toHex()
    } else {
        pushedHex = nil
    }
    let newDoc = doc.replaceElement(session.path, with: newElem)
    if newDoc.layers != doc.layers {
        model.editDocument(newDoc)
        if let hex = pushedHex {
            ColorPanel.pushRecentColor(hex, model: model)
        }
    }
    return true
}

/// True when `path` is a selected path OR sits underneath one.
///
/// The Layers panel's row marker. RULED 2026-07-29 — JYH: *"when we select a
/// group on the canvas, it should be as if the children are selected too."*
/// "AS IF" is the design: the container's shorthand is expanded HERE, at the
/// point of use, rather than by writing descendants into `doc.selection`. The
/// stored selection stays minimal, so no operation can see a group and its own
/// child as peers — the shape that produced all eight container defects.
///
/// Compared ELEMENT-WISE, never as a string prefix: `[0,1]` must not match
/// `[0,10]`. Twin: Rust `path_is_selected_or_under`.
///
/// It looks the path and each path above it up in the set. It asked every
/// selected path in turn until 2026-12-18, and the Layers rows ask it once each,
/// so Select All took the square of the drawing's size (row 566).
public func pathIsSelectedOrUnder(_ selected: Set<ElementPath>, _ path: ElementPath) -> Bool {
    !selected.isEmpty && (0...path.count).contains { selected.contains(Array(path.prefix($0))) }
}

/// The stroke the Stroke panel should DISPLAY for the current selection.
///
/// Found by JYH at council 2026-07-29: selecting a group showed 1 pt while both
/// members carried 5. `strokePanelLiveOverrides` read `doc.selection.first` and
/// then that element's OWN stroke — nil for a container — and fell through to a
/// hard-coded 1.0. BOTH ports did it identically, so no cross-language gate saw
/// it. The eighth consumer of the container-blind premise.
///
/// Strokes that differ have no one stroke to show: this is then the first, and
/// the panel shows what they share instead (``selectionStrokePanelSummary(_:)``,
/// ruled 2026-12-29).
///
/// Twin: Rust `selection_stroke_for_panel`.
public func selectionStrokeForPanel(_ doc: Document) -> Stroke? {
    // The FIRST PAINTABLE LEAF, not the first selection ENTRY: reading the
    // entry gives nil for a container, so a mixed GROUP answered 1 pt while its
    // members selected DIRECTLY answered with the first one's weight. A group is
    // a mixed selection of one (MIXED_SELECTION.md §4).
    selectionPanelStrokes(doc).strokes.first ?? nil
}

/// Collect every effective stroke across selected paintable leaves, plus
/// whether any selected leaf is a `Text` or `TextPath` (TSPAN.md, Row 754).
public func selectionEffectiveStrokes(_ doc: Document) -> (strokes: [Stroke?], hasText: Bool) {
    var out: [Stroke?] = []
    var hasText = false
    for es in doc.selection {
        guard let elem = doc.tryGetElement(es.path) else { continue }
        collectLeafStrokes(elem, &out, &hasText)
    }
    return (out, hasText)
}

/// `active_document.selection_drawn_by_brushes` (runtime_contexts.yaml):
/// something selected has a stroke, and each such stroke is drawn by its brush
/// from `libs`. A brush passes over all that the Stroke panel sets but the
/// weight, so the panel disables the rest then. Twin: Rust
/// `selection_drawn_by_brushes`.
public func selectionDrawnByBrushes(_ doc: Document, _ libs: [String: Any]) -> Bool {
    var brushed = false, plain = false
    for es in doc.selection {
        doc.tryGetElement(es.path)?.forEachPaintable { leaf in
            var worn: [Stroke?] = [], text = false
            collectLeafStrokes(leaf, &worn, &text)
            guard worn.contains(where: { $0 != nil }) else { return }
            if case .path(let p) = leaf, let slug = p.strokeBrush,
               brushDraws(libs, slug, overrides: p.strokeBrushOverrides) { brushed = true } else { plain = true }
        }
    }
    return brushed && !plain
}

/// The strokes a leaf wears, added to `out`: a text has one for every range
/// that is not empty.
private func collectLeafStrokes(_ leaf: Element, _ out: inout [Stroke?], _ hasText: inout Bool) {
    func ranges(_ tspans: [Tspan], _ own: Stroke?) {
        hasText = true
        let worn = tspans.filter { !$0.content.isEmpty }.map { $0.effectiveStroke(own) }
        out += worn.isEmpty ? [own] : worn
    }
    switch leaf {
    case .group(let g):
        g.children.forEach { collectLeafStrokes($0, &out, &hasText) }
    case .layer(let l):
        l.children.forEach { collectLeafStrokes($0, &out, &hasText) }
    case .text(let t): ranges(t.tspans, t.stroke)
    case .textPath(let tp): ranges(tp.tspans, tp.stroke)
    case .live(.transformed(let tr)):
        collectLeafStrokes(tr.child, &out, &hasText)
    case .rect, .ellipse, .line, .polyline, .polygon, .path, .live:
        out.append(leaf.stroke)
    }
}

/// The strokes the Stroke panel shows, and whether they differ (STROKE.md,
/// "The display side has its own rule"): those of every selected element, a
/// group's members and a text's ranges each for itself. Twin: Rust
/// `selection_panel_strokes`.
public func selectionPanelStrokes(_ doc: Document) -> (strokes: [Stroke?], differ: Bool) {
    let (strokes, _) = selectionEffectiveStrokes(doc)
    return (strokes, strokes.contains { $0 != strokes[0] })
}

/// The Stroke panel's summary of the selected strokes, property by property
/// (TSPAN.md, Row 754). Each field holds the common value when every one of
/// them is a stroke and has it, or `nil` when two differ (or one is no stroke).
public struct StrokePanelSummary: Equatable {
    public var hasAnyStroke: Bool = false
    public var width: Double? = nil
    public var linecap: LineCap? = nil
    public var linejoin: LineJoin? = nil
    public var miterLimit: Double? = nil
    public var align: StrokeAlign? = nil
    public var dashed: Bool? = nil
    public var dashPattern: [Double]? = nil
    /// The six lengths one by one, where the patterns differ too.
    public var dashLengths: [Double?] = Array(repeating: nil, count: 6)
    public var dashAlignAnchors: Bool? = nil
    public var startArrow: Arrowhead? = nil
    public var endArrow: Arrowhead? = nil
    public var startArrowScale: Double? = nil
    public var endArrowScale: Double? = nil
    public var arrowAlign: ArrowAlign? = nil

    public init() {}
}

/// What the strokes that the panel shows share
/// (``selectionPanelStrokes(_:)``), one property at a time.
public func selectionStrokePanelSummary(_ doc: Document) -> StrokePanelSummary {
    guard !doc.selection.isEmpty else { return StrokePanelSummary() }
    let (strokes, _) = selectionPanelStrokes(doc)
    guard !strokes.isEmpty else { return StrokePanelSummary() }
    var out = StrokePanelSummary()
    out.hasAnyStroke = strokes.contains { $0 != nil }
    guard out.hasAnyStroke, !strokes.contains(where: { $0 == nil }) else { return out }
    let some = strokes.compactMap { $0 }
    func common<T: Equatable>(_ get: (Stroke) -> T) -> T? {
        let first = get(some[0])
        return some.dropFirst().allSatisfy { get($0) == first } ? first : nil
    }
    out.width = common(\.width)
    out.linecap = common(\.linecap)
    out.linejoin = common(\.linejoin)
    out.miterLimit = common(\.miterLimit)
    out.align = common(\.align)
    out.dashed = common { !$0.dashPattern.isEmpty }
    out.dashPattern = common(\.dashPattern)
    // An odd pattern goes round twice, as it is painted.
    out.dashLengths = (0..<6).map { i in
        common { s -> Double? in
            let n = s.dashPattern.count
            return i < n || (n % 2 == 1 && i < 2 * n) ? s.dashPattern[i % n] : nil
        } ?? nil
    }
    out.dashAlignAnchors = common(\.dashAlignAnchors)
    out.startArrow = common(\.startArrow)
    out.endArrow = common(\.endArrow)
    out.startArrowScale = common(\.startArrowScale)
    out.endArrowScale = common(\.endArrowScale)
    out.arrowAlign = common(\.arrowAlign)
    return out
}

/// Summarize the stroke of all selected elements.
public func selectionStrokeSummary(_ doc: Document) -> StrokeSummary {
    let sel = doc.selection
    guard !sel.isEmpty else { return .noSelection }
    // A selected CONTAINER summarises the paint of its members, at any depth —
    // the read twin of `mapPaintable`. For Text / TextPath (TSPAN.md, Row 754),
    // inspect every non-empty tspan's effective stroke so a text whose words
    // carry differing strokes reports `.mixed`.
    let (strokes, _) = selectionEffectiveStrokes(doc)
    var first = true
    var value: Stroke? = nil
    for v in strokes {
        if first {
            value = v
            first = false
        } else if v != value {
            return .mixed
        }
    }
    return .uniform(value)
}

/// Find the first id-bearing element named `id`, searching `doc.symbols`
/// (sorted-by-id for determinism, matching every order-dependent symbols site)
/// then `doc.layers` in pre-order. A pure lookup — no entropy — used by
/// ``Controller/detach(_:)`` to resolve an instance's target across both the
/// off-canvas master store and the canvas tree (SYMBOLS.md §7), and by Copy and
/// Paste. Returns an owned copy so callers can mutate it independently. Mirrors
/// Rust `find_element_by_id`.
func findElementById(_ doc: Document, _ id: String) -> Element? {
    func walk(_ elem: Element) -> Element? {
        if elem.id == id { return elem }
        // Recurse into Group / Layer children only, mirroring the reference's
        // `Element::children` (None for every leaf and Live kind).
        switch elem {
        case .group(let g):
            for child in g.children {
                if let found = walk(child) { return found }
            }
        case .layer(let l):
            for child in l.children {
                if let found = walk(child) { return found }
            }
        case .live(.transformed(let t)):
            if let found = walk(t.child) { return found }
        default:
            break
        }
        return nil
    }
    // Symbols first, in sorted-by-id order (the §2 deterministic-order rule).
    let sortedMasters = doc.symbols.sorted { ($0.id ?? "") < ($1.id ?? "") }
    for master in sortedMasters {
        if let found = walk(master) { return found }
    }
    // Then the layer tree.
    for layer in doc.layers {
        if let found = walk(.layer(layer)) { return found }
    }
    return nil
}
