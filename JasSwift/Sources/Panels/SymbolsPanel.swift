/// Symbols panel menu definition and the ops its YAML effects apply
/// (SYMBOLS.md §8).
///
/// The panel body (master row list + footer) is rendered by the generic
/// YAML interpreter from `workspace/panels/symbols.yaml`; this module
/// provides the hamburger-menu wiring (Window-menu integration), the
/// value-in-op ops the `doc.*` effects apply (minting ids where a verb
/// needs them, as Rust's `symbols_host` does), and Delete Symbol's confirm
/// presenter (``runDeleteSymbol(_:confirm:)``). Since 2026-10-26 every
/// symbol verb runs its YAML.

import Foundation

public enum SymbolsPanel {
    /// Source of truth is workspace/panels/symbols.yaml's `menu:` block;
    /// the generic reader builds the items from the bundle.
    public static func menuItems() -> [PanelMenuItem] {
        menuItemsFromYaml("symbols_panel_content")
    }

    /// Dispatch a menu command. `close_panel` is handled locally; New Symbol
    /// and Place Instance run their YAML, and Delete Symbol runs its YAML
    /// through ``runDeleteSymbol(_:confirm:)``, which presents its confirm.
    public static func dispatch(_ cmd: String, addr: PanelAddr,
                                 layout: inout WorkspaceLayout,
                                 model: Model? = nil) {
        switch cmd {
        case "close_panel":
            layoutApply(&layout, opClosePanel(addr))
        case "delete_symbol_action":
            guard let m = model else { return }
            runDeleteSymbol(m)
        // Their YAML says what they do (`doc.new_symbol`, `doc.place_instance`, ...).
        case "new_symbol", "place_instance", "redefine_symbol", "duplicate_symbol", "detach_instances":
            guard let m = model else { return }
            LayersPanel.dispatchYamlAction(cmd, model: m)
        default:
            break
        }
    }

    // MARK: - Native action arms (value-in-op; modeled on makeInstance)

    /// The StateStore scope id for the Symbols panel. The shared
    /// `symbols_panel_select` action writes `selected_symbol` here via
    /// `set_panel_state { panel: symbols }` (the effect appends the
    /// `_panel_content` suffix), and the YAML `panel.selected_symbol`
    /// read resolves against this same active-panel scope. The native
    /// arms read / write the identical key so all paths agree.
    private static let scopeId = "symbols_panel_content"

    /// Read the panel-selected master id from the shared store (or nil).
    /// Keys on the stable master id so the selection survives instance
    /// placement / deletion. A null sentinel (NSNull, from the YAML init)
    /// reads back as no selection.
    static func selectedSymbol(_ model: Model) -> String? {
        model.stateStore.getPanel(scopeId, "selected_symbol") as? String
    }

    /// Write the panel-selected master id (or clear it). Bumps the panel
    /// state version so the row highlight / footer-button binds refresh.
    /// `setPanel` is a no-op when the scope does not yet exist, so seed it
    /// first — the native arms can fire before the panel has rendered (the
    /// arm minted the only master, so nothing initialized the scope yet).
    private static func setSelectedSymbol(_ model: Model, _ id: String?) {
        if !model.stateStore.hasPanel(scopeId) {
            let defaults = WorkspaceData.load()?.panelStateDefaults(scopeId) ?? [:]
            model.stateStore.initPanel(scopeId, defaults: defaults)
        }
        model.stateStore.setPanel(scopeId, "selected_symbol", id ?? NSNull())
        model.panelStateVersion &+= 1
    }

    /// The one value-in-op op Make Symbol applies (`doc.new_symbol` in
    /// actions.yaml, SYMBOLS.md §7), or nil unless exactly ONE element is
    /// wholly selected, or the mint fails: `make_symbol` of its path with a
    /// minted master id and reference id. Rust `symbols_host::new_symbol_ops`.
    static func newSymbolOps(_ doc: Document) -> [[String: Any]]? {
        guard doc.selection.count == 1, let es = doc.selection.first, es.kind == .all,
              let ids = mint(doc, 2) else { return nil }
        return [["op": "make_symbol", "path": es.path, "master_id": ids[0], "ref_id": ids[1]]]
    }

    /// The master a Make Symbol at `path` made, read AFTER the op: an element
    /// that had an id keeps it as the master's. Rust
    /// `symbols_host::new_symbol_master`.
    static func newSymbolMaster(_ doc: Document, path: [Int]) -> String? {
        if case .live(.reference(let r)) = doc.tryGetElement(path) { return r.target.id }
        return nil
    }

    /// Place Instance (`doc.place_instance` in actions.yaml, SYMBOLS.md §7), as
    /// value-in-op ops: `place_instance` of `master` with a freshly minted
    /// reference id, then the move by `offset` that keeps it off the instance
    /// already there. Nothing into a locked active layer. The move is for the
    /// reference alone: where the placing did not select it (it went into the
    /// mask being edited) nothing is moved. Rust `symbols_host::place_instance`.
    static func placeInstance(_ model: Model, _ controller: Controller, master: String, offset: Double) {
        guard !model.document.activeLayerLocked, let refId = mint(model.document, 1)?[0] else { return }
        opApply(model, controller, ["op": "place_instance", "master_id": master, "ref_id": refId])
        let doc = model.document
        guard doc.selection.count == 1, let es = doc.selection.first,
              doc.tryGetElement(es.path)?.id == refId else { return }
        opApply(model, controller, ["op": "move_selection", "dx": offset, "dy": offset])
    }

    /// Mint `count` collision-free element ids against every id already in
    /// `doc` (layer forest, the operands a live compound shape owns, and the
    /// master store — `Document.elementIds`) through THE ONE MINT LOOP.
    /// nil means the caller mints nothing and aborts.
    private static func mint(_ doc: Document, _ count: Int) -> [String]? {
        var existing = doc.elementIds
        return mintUniqueIds(count, existing: &existing,
                             mint: { generateElementId() })
    }

    /// The one op Delete Symbol applies (`doc.delete_symbol` in actions.yaml,
    /// SYMBOLS.md §7), or nil unless `master` names a master in the store:
    /// `delete_symbol` of that id. Its instances stay in place, resolving to
    /// nothing. Rust `symbols_host::delete_symbol_ops`.
    static func deleteSymbolOps(_ doc: Document, master: String) -> [[String: Any]]? {
        guard doc.symbols.contains(where: { $0.id == master }) else { return nil }
        return [["op": "delete_symbol", "master_id": master]]
    }

    /// What the Symbols panel calls the master at `index`: its name, or `Symbol`
    /// and its place from 1. Rust `symbols_host::symbol_label`.
    static func label(_ index: Int, _ master: Element) -> String {
        if let name = master.name, !name.isEmpty { return name }
        return "Symbol \(index + 1)"
    }

    /// Duplicate Symbol (`doc.duplicate_symbol` in actions.yaml, PANELS.md): the
    /// op `duplicate_symbol` of `master` with a minted id, named as the panel
    /// shows the master with `copy` after it. The copy's id, or nil (nothing
    /// ran) when `master` names no master. Rust `symbols_host::run_duplicate_symbol`.
    static func duplicateSymbol(_ model: Model, _ controller: Controller, master: String) -> String? {
        let doc = model.document
        guard let at = doc.symbols.firstIndex(where: { $0.id == master }), let id = mint(doc, 1)?[0] else { return nil }
        opApply(model, controller, ["op": "duplicate_symbol", "master_id": master, "new_id": id,
                                    "name": "\(label(at, doc.symbols[at])) copy"])
        return id
    }

    /// The element Redefine Symbol takes: the one selected, whole and no layer.
    private static func redefining(_ doc: Document) -> (path: [Int], elem: Element)? {
        guard doc.selection.count == 1, let es = doc.selection.first, es.kind == .all,
              let elem = doc.tryGetElement(es.path) else { return nil }
        if case .layer = elem { return nil }
        return (es.path, elem)
    }

    /// `active_document.redefinable_symbols` (runtime_contexts.yaml): the masters
    /// the selected element can become, those it shows neither whole nor in part. Rust
    /// `symbols_host::redefinable_symbols`.
    static func redefinableSymbols(_ doc: Document) -> [String] {
        guard !doc.symbols.isEmpty, let (_, elem) = redefining(doc) else { return [] }
        let shown = idsShown(by: elem, in: doc)
        return doc.symbols.filter { idsWithin($0).isDisjoint(with: shown) }.compactMap(\.id)
    }

    /// How far the element at `path` moves on the page so that the middle of its
    /// box, seen in its parent, lies on the middle of `master`'s. Nil where one
    /// has no box, it lies there, or a transform flattens it, so that it cannot
    /// go everywhere. Rust `symbols_host::onto_master`.
    private static func ontoMaster(_ doc: Document, _ path: [Int], _ elem: Element, _ master: Element) -> (Double, Double)? {
        let resolver = DocResolver(doc)
        func middle(_ e: Element) -> (Double, Double)? {
            resolvedBoundsWith(e, resolver) { $0.geometricBounds }.map {
                let b = boxInParent(e, $0)
                return (b.x + b.width / 2, b.y + b.height / 2)
            }
        }
        let around = accumulatedTransform(doc, path, includeOwn: false) ?? .identity
        let whole = accumulatedTransform(doc, path, includeOwn: true) ?? .identity
        guard let m = middle(master), let e = middle(elem), whole.inverse() != nil else { return nil }
        let dx = m.0 - e.0, dy = m.1 - e.1
        let onPage = (around.a * dx + around.c * dy, around.b * dx + around.d * dy)
        return onPage != (0, 0) && onPage.0.isFinite && onPage.1.isFinite ? onPage : nil
    }

    /// Redefine Symbol (`doc.redefine_symbol` in actions.yaml, LIVE.md), as
    /// value-in-op ops: the master's name on the selected element, the move that
    /// keeps the other instances where they are, `redefine` with the element's
    /// own id for the instance (or a minted one), and the move back. Empty
    /// unless `master` is one of ``redefinableSymbols(_:)``. Rust
    /// `symbols_host::redefine_symbol_ops`.
    static func redefineSymbolOps(_ doc: Document, master: String) -> [[String: Any]] {
        guard redefinableSymbols(doc).contains(master), let (path, elem) = redefining(doc),
              let old = doc.symbols.first(where: { $0.id == master }),
              let refId = elem.id ?? mint(doc, 1)?[0] else { return [] }
        var ops: [[String: Any]] = []
        if elem.name != old.name { ops.append(["op": "set_element_name", "path": path, "name": old.name ?? ""]) }
        let moved = ontoMaster(doc, path, elem, old)
        if let (dx, dy) = moved { ops.append(["op": "move_selection", "dx": dx, "dy": dy]) }
        ops.append(["op": "redefine", "master_id": master, "path": path, "ref_id": refId])
        if let (dx, dy) = moved { ops.append(["op": "move_selection", "dx": -dx, "dy": -dy]) }
        return ops
    }

    /// The instances Detach Instance takes: the wholly selected references that
    /// show something. Their number is `active_document.selected_instances`.
    /// Rust `symbols_host::selected_instances`.
    static func selectedInstances(_ doc: Document) -> [(path: [Int], id: String?)] {
        let resolver = DocResolver(doc)
        return doc.selection.compactMap { es in
            guard es.kind == .all, case .live(.reference(let r)) = doc.tryGetElement(es.path),
                  r.drawn(resolver) != nil else { return nil }
            return (es.path, r.id)
        }
    }

    /// Detach Instance (`doc.detach_instances` in actions.yaml, LIVE.md):
    /// `detach` of each of ``selectedInstances(_:)``, which then gets the
    /// instance's id again. Rust `symbols_host::detach_instances_ops`.
    static func detachInstancesOps(_ doc: Document) -> [[String: Any]] {
        selectedInstances(doc).flatMap { path, id -> [[String: Any]] in
            let detach: [String: Any] = ["op": "detach", "path": path]
            return id.map { [detach, ["op": "assign_id", "path": path, "id": $0]] } ?? [detach]
        }
    }

    /// After so many parts a picture shows no more instances. Thirty masters,
    /// each with two instances of the next, would be a thousand million parts.
    /// Rust `element_preview::PICTURE_PARTS`.
    static let pictureParts = 1000

    /// The element of the Symbols panel's picture of the master `id`
    /// (PANELS.md, *The Symbols panel*): the master as an instance shows it,
    /// never hidden, with every instance inside it drawn as what it refers to;
    /// one met inside what it shows itself stays as it is, and draws nothing.
    /// Nil for no such master. Rust `element_preview::symbol_preview_svg`.
    static func pictureElement(_ doc: Document, _ id: String) -> Element? {
        let resolver = DocResolver(doc)
        var room = pictureParts
        func drawn(_ e: Element, _ open: [String]) -> Element {
            room -= 1
            switch e {
            case .group(let g): return .group(g.withChildren(g.children.map { drawn($0, open) }))
            case .layer(let l): return .layer(l.withChildren(l.children.map { drawn($0, open) }))
            case .live(.compoundShape(var c)):
                c.operands = c.operands.map { drawn($0, open) }
                return .live(.compoundShape(c))
            case .live(.transformed(var t)):
                t.child = drawn(t.child, open)
                return .live(.transformed(t))
            case .live(.reference(let r)):
                guard room > 0, !open.contains(r.target.id), let shown = r.detached(resolver) else { return e }
                return drawn(shown, open + [r.target.id])
            default: return e
            }
        }
        guard doc.symbols.contains(where: { $0.id == id }) else { return nil }
        return ReferenceElem(target: ElementRef(id), name: nil, id: nil).drawn(resolver).map { drawn($0, [id]) }
    }

    /// Delete Symbol, every Mac route (the panel's Delete button and its
    /// menu): actions.yaml `delete_symbol_action`. A master with live
    /// instances leaves `delete_symbol_orphan_confirm` open in the store,
    /// which the Mac presents AS its NSAlert (`confirm`, injectable for
    /// tests): the dialog is closed there, and a Delete runs
    /// `delete_symbol_orphan_confirm_ok`'s YAML with the dialog's `master` as
    /// `param.master`, exactly as the dialog's Delete button passes it.
    /// Otherwise the YAML deleted the master already, as ONE undo step.
    /// `JasCommands.runDeleteSelection`'s form.
    static func runDeleteSymbol(_ model: Model,
                                confirm: (Int) -> Bool = JasCommands.confirmOrphaningDelete) {
        LayersPanel.dispatchYamlAction("delete_symbol_action", model: model)
        guard model.stateStore.getDialogId() == "delete_symbol_orphan_confirm" else { return }
        let params = model.stateStore.getDialogParams() ?? [:]
        let count = (params["count"] as? NSNumber)?.intValue ?? 0
        model.stateStore.closeDialog()
        if confirm(count) {
            LayersPanel.dispatchYamlAction("delete_symbol_orphan_confirm_ok", model: model,
                                           params: ["master": params["master"] ?? NSNull()])
        }
    }
}
