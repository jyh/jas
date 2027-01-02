/// Layers panel menu definition.

import AppKit
import Foundation

/// Convert a RESOLVED interpreter `Value` (the production eval result for a
/// `value` op param) into the op-literal `Any` the `opApply` arms parse via
/// `jsonToValue` — NSNumber for numbers/bools (the `isBool` discriminator is
/// preserved), String for strings/colors. A non-coercible value (null / list /
/// path / closure) returns nil, which the caller treats as "skip the op"
/// exactly like the old handlers' typed guards. Mirrors Rust's
/// `value_to_json` → `op_apply` jsonToValue round-trip (OP_LOG.md §9).
private func opLiteral(_ v: Value) -> Any? {
    switch v {
    case .bool(let b): return NSNumber(value: b)
    case .number(let n): return NSNumber(value: n)
    case .string(let s): return s
    case .color(let c): return c
    case .null, .list, .path, .closure: return nil
    }
}

/// A `doc.op` spec as `opApply` reads it: `op` verbatim, every other string
/// field evaluated as an expression in the action's scope, other values
/// verbatim. A path or a list passes as its index array (`opApply`'s path
/// form, never the store's `__path__` marker); a null as `NSNull`. Rust
/// `doc_op_args` and the reference's `doc.op` arm are the same.
func docOpArgs(_ spec: [String: Any], context: [String: Any]) -> [String: Any] {
    var op: [String: Any] = [:]
    for (k, v) in spec {
        guard k != "op", let expr = v as? String else { op[k] = v; continue }
        switch evaluate(expr, context: context) {
        case .path(let p): op[k] = p
        case .list(let l): op[k] = l.map { $0.value }
        case let value: op[k] = opLiteral(value) ?? NSNull()
        }
    }
    return op
}

public enum LayersPanel {
    /// Source of truth is workspace/panels/layers.yaml's `menu:` block
    /// (review #15); the generic reader builds the items from the bundle.
    /// The three all-layers rows carry `{{if …}}` label expressions
    /// (Hide/Show, Outline/Preview, Lock/Unlock) over the
    /// `active_document.any_layer_*` facts; the menu view evaluates them via
    /// ``panelMenuLabel``.
    public static func menuItems() -> [PanelMenuItem] {
        menuItemsFromYaml("layers_panel_content")
    }

    /// What `moved` answers.
    public enum Move {
        /// The document after the move, and the moved elements' new paths, in order.
        case moved(Document, [ElementPath])
        /// The drawing's rules forbid it: nothing changes.
        case refused(Refusal)
        /// A path names nothing, or the index is past the last place.
        case notThere
    }

    /// Why elements may not go under a parent: the rules of layers.yaml,
    /// Drag-and-Drop, in its order. The last is the panel's own: a search or a
    /// type filter hides rows.
    public enum Refusal { case intoItselfOrDescendant, lockedParent, wrongParentKind, filterActive }

    /// The row of the Layers panel that `path` names, or nil when it names
    /// nothing. A transformed wrapper is one row, whatever it holds, so a path
    /// that goes into one names the wrapper.
    private static func panelRow(_ doc: Document, _ path: ElementPath) -> ElementPath? {
        let row = path.indices.dropFirst().lazy.map { ElementPath(path[..<$0]) }.first {
            if case .live(.transformed)? = doc.tryGetElement($0) { return true }
            return false
        } ?? path
        return doc.tryGetElement(row) == nil ? nil : row
    }

    /// Why the elements at `roots` may not go under `parent` (empty is the top
    /// level), or nil when they may: the first rule that fails.
    public static func moveRefusal(_ doc: Document, _ roots: [ElementPath],
                                   under parent: ElementPath) -> Refusal? {
        if roots.contains(where: { parent.starts(with: $0) }) { return .intoItselfOrDescendant }
        if doc.effectiveLocked(parent) { return .lockedParent }
        let holder = doc.tryGetElement(parent)
        for r in roots {
            switch (doc.tryGetElement(r), holder) {
            case (.layer?, nil), (.layer?, .layer?): continue
            case (.layer?, _): return .wrongParentKind
            case (_, .group?), (_, .layer?): continue
            default: return .wrongParentKind
            }
        }
        return nil
    }

    /// Of the rows `named`, in document order, those that move by themselves:
    /// one named beside its own container travels inside it.
    private static func rootsOf(_ named: Set<ElementPath>) -> [ElementPath] {
        named.filter { p in
            !p.indices.dropFirst().contains { named.contains(ElementPath(p[..<$0])) }
        }.sorted { $0.lexicographicallyPrecedes($1) }
    }

    /// The part of a row that a drop is over.
    public enum Zone { case before, into, after }

    /// Where dragged rows land: `move_elements`' `parent` and `index`, the part
    /// of the row that says so, and the first rule that forbids it.
    public struct Landing: Equatable {
        public let zone: Zone
        public let parent: ElementPath
        public let index: Int
        public let refused: Refusal?
    }

    /// Where the rows `dragged` land when they are let go over `row`, `at` of
    /// its height from its top (0 to 1), or nil when `row` names nothing. The
    /// top quarter of a layer or group is before it, the bottom quarter after,
    /// and the middle into it, on top of what it holds; any other row has an
    /// upper and a lower half. The panel draws the top of the drawing first, so
    /// before is above in the drawing. `index` counts the children that are not
    /// dragged. `filtering`: a search or a type filter hides rows. Twins: Rust
    /// `layers_drop::landing`, the reference's `drop_landing`; the cases are
    /// `algorithms/layers_drop_landing.json`.
    public static func landing(_ doc: Document, _ dragged: Set<ElementPath>, over row: ElementPath,
                               at: Double, filtering: Bool) -> Landing? {
        guard let slot = row.last, let over = doc.tryGetElement(row) else { return nil }
        let holds: Bool
        switch over {
        case .group, .layer: holds = true
        default: holds = false
        }
        let edge = holds ? 0.25 : 0.5
        let zone: Zone = at < edge ? .before : at < 1 - edge ? .into : .after
        let parent = zone == .into ? row : ElementPath(row.dropLast())
        let below = switch zone {
        case .into: over.pathChildren.count
        case .before: slot + 1
        case .after: slot
        }
        let index = (0..<below).filter { !dragged.contains(parent + [$0]) }.count
        return Landing(zone: zone, parent: parent, index: index,
                       refused: moveRefusal(doc, rootsOf(dragged), under: parent)
                           ?? (filtering ? .filterActive : nil))
    }

    /// The elements at `paths` moved under `parent`, side by side in document
    /// order: the Layers panel's drop. Every path names a row of the panel in
    /// the document as it stands before the move. `index` counts the children
    /// of `parent` that do not move, 0 at the bottom. An element named beside
    /// its own container travels inside it. The selection keeps its elements
    /// at their new paths, except those that have come into a selected
    /// container and are selected with it. New shapes go into the layer they
    /// went into before, or into the top-level layer that holds it now. Twins: Rust
    /// `layers_drop::moved`, the reference's `apply_move_elements`; the cases
    /// are `operations/move_elements.json`.
    public static func moved(_ doc: Document, _ paths: [ElementPath], under parent: ElementPath,
                             at index: Int) -> Move {
        var named: Set<ElementPath> = []
        for p in paths {
            guard let row = panelRow(doc, p) else { return .notThere }
            named.insert(row)
        }
        guard let parent = parent.isEmpty ? parent : panelRow(doc, parent) else { return .notThere }
        let roots = rootsOf(named)
        if let why = moveRefusal(doc, roots, under: parent) { return .refused(why) }
        let kids = doc.tryGetElement(parent)?.pathChildren.count ?? doc.layers.count
        let leaving = roots.filter { $0.dropLast().elementsEqual(parent) }.count
        guard index >= 0, index <= kids - leaving else { return .notThere }
        // `p` once the roots are gone.
        func left(_ p: ElementPath) -> ElementPath {
            p.indices.map { k in
                p[k] - roots.filter { $0.dropLast().elementsEqual(p[..<k]) && $0[k] < p[k] }.count
            }
        }
        let at = left(parent)
        let landed = roots.indices.map { at + [index + $0] }
        func after(_ p: ElementPath) -> ElementPath {
            if let j = roots.firstIndex(where: { p.starts(with: $0) }) {
                return landed[j] + p.dropFirst(roots[j].count)
            }
            var q = left(p)
            if q.count > at.count, q.starts(with: at), q[at.count] >= index { q[at.count] += roots.count }
            return q
        }
        var out = doc
        for r in roots.reversed() { out = out.deleteElement(r) }
        var moves: [(ElementPath, ElementPath)] = []
        moves.reserveCapacity(roots.count)
        for (r, to) in zip(roots, landed) {
            out = insertElementAtPath(out, at, to[at.count], doc.getElement(r))
            moves.append((r, to))
        }
        out = KeepPlace.keepPlaceFromMoves(doc, out, moves)
        return .moved(out.replacing(
            selectedLayer: after([doc.selectedLayer])[0],
            selection: outermost(doc.selection.map { ElementSelection(path: after($0.path), kind: $0.kind) })), landed)
    }

    /// What the tree draws while rows are dragged over the row `over`.
    struct DropMark: Equatable {
        let over: ElementPath
        let landing: Landing

        /// The row that a line is drawn on, of the rows `rows` in the order
        /// drawn: a drop after a row lands under everything that the row holds,
        /// so its line is under the last row of these. Nil where none is drawn.
        func lineAt(_ rows: [ElementPath]) -> ElementPath? {
            guard landing.refused == nil else { return nil }
            switch landing.zone {
            case .into: return nil
            case .before: return over
            case .after: return rows.last { $0.starts(with: over) }
            }
        }
    }

    /// The end of a drag of the rows `rows`: `move_elements` puts them where
    /// they land, one undo step. Their new paths, or nil where nothing moves:
    /// the rules refuse the drop, or it names what is not there.
    static func drop(_ rows: Set<ElementPath>, to landing: Landing, model: Model) -> [ElementPath]? {
        let paths = rows.sorted { $0.lexicographicallyPrecedes($1) }
        guard landing.refused == nil,
              case .moved(_, let landed) = moved(model.document, paths, under: landing.parent,
                                                 at: landing.index) else { return nil }
        model.withTxn {
            model.nameTxn("move_elements")
            _ = opApply(model, Controller(model: model), [
                "op": "move_elements", "paths": paths, "parent": landing.parent, "index": landing.index])
        }
        let remapped = layersPanelSelection(model: model)
        return remapped.isEmpty ? landed : remapped
    }

    /// Run a menu row: Close is the layout's, every other row its YAML action
    /// with its params, evaluated in the menu's own context. No list of
    /// commands stands here: a row that is in the menu and not in such a list
    /// does nothing.
    public static func dispatch(_ cmd: String, addr: PanelAddr, layout: inout WorkspaceLayout, model: Model? = nil) {
        if cmd == "close_panel" { layoutApply(&layout, opClosePanel(addr)); return }
        guard let m = model else { return }
        let pid = "layers_panel_content"
        let row = (WorkspaceData.load()?.panelMenuRaw(pid) ?? []).lazy
            .compactMap { $0 as? [String: Any] }.first { $0["action"] as? String == cmd }
        let ctx = panelMenuContext(pid, layout: layout, model: m)
        dispatchYamlAction(cmd, model: m, params: menuRowParams(row?["params"] as? [String: Any] ?? [:], ctx))
    }

    /// Params that are text are expressions; a bare name that stands for
    /// nothing is itself (`mode: edit`), as Rust's `dispatch_param_value`.
    static func menuRowParams(_ raw: [String: Any], _ ctx: [String: Any]) -> [String: Any] {
        raw.mapValues { v in
            guard let text = v as? String else { return v }
            if let any = evaluate(text, context: ctx).toAny() { return any }
            let bare = !text.isEmpty && text.allSatisfy { $0.isLetter || $0.isNumber || $0 == "_" }
            return bare ? text : NSNull()
        }
    }

    /// Dispatch a layers action through the compiled YAML effects (Phase 3).
    /// Wires snapshot/doc.set/doc.delete_at/doc.clone_at/doc.insert_after
    /// as platformEffects on the active Model. Injects
    /// active_document rollups and (if supplied) panel.layers_panel_selection
    /// into the evaluation context — needed by Group B actions.
    /// `panelScope` is the scope of the panel the action is dispatched FROM, if
    /// any (row 435): its keys fill `panel` only where the app-level scope below
    /// LACKS them, as Rust's `merge_panel_scope`, so passing one can only turn a
    /// null read into a value.
    public static func dispatchYamlAction(_ actionName: String, model: Model,
                                           panelSelection: [[Int]] = [],
                                           artboardsPanelSelection: [String] = [],
                                           params: [String: Any] = [:],
                                           panelScope: [String: Any]? = nil,
                                           onCloseDialog: (() -> Void)? = nil,
                                           onLayoutOp: (([String: Any]) -> Void)? = nil) {
        switch actionName {
        // `concepts_panel_select` is normally the generic `set_panel_state`
        // effect, but that effect is a no-op on an UNINITIALIZED panel scope
        // (the store's optional-chaining write), so route it through
        // ``ConceptsPanel/setSelectedConcept`` — which seeds the scope from its
        // YAML defaults before writing — so a fresh Model (e.g. the action
        // corpus) records the selection that `place_concept_instance` (its YAML,
        // `panel.selected_concept`) then reads.
        case "concepts_panel_select":
            ConceptsPanel.setSelectedConcept(model, params["concept_id"] as? String)
            return
        default:
            break
        }

        guard let ws = WorkspaceData.load(),
              let actions = ws.data["actions"] as? [String: Any],
              let actionDef = actions[actionName] as? [String: Any],
              let effects = actionDef["effects"] as? [Any]
        else { return }

        // Merge the action's DECLARED param defaults under the caller's params
        // BEFORE building the eval ctx, so an effect referencing `param.X`
        // resolves to the workspace's declared default rather than null->0 when
        // the caller omits it. Rust's `dispatch_action` has always done this;
        // this dispatcher did not, and the one place it showed was the biggest:
        // `zoom_in` / `zoom_out` from the keyboard and the menu pass NO anchor,
        // so the declared -1 ("anchor at the viewport centre") never arrived and
        // the zoom threw the artist's view away. See
        // ``mergeDeclaredParamDefaults`` for the precedence rule and the
        // three-verb blast radius.
        let params = mergeDeclaredParamDefaults(params, actionDef: actionDef)

        let ctx = actionContext(model: model, ws: ws, panelSelection: panelSelection,
                                artboardsPanelSelection: artboardsPanelSelection, params: params,
                                panelScope: panelScope)

        runLayersPanelEffects(effects, actionName: actionName, ctx: ctx,
                              model: model, actions: actions,
                              dialogs: ws.data["dialogs"] as? [String: Any],
                              onCloseDialog: onCloseDialog,
                              onLayoutOp: onLayoutOp)
    }

    /// The evaluation context a Layers YAML action runs in: the active
    /// document view, the `panel` dict (selections, isolation stack, the tree's
    /// binds), `param`, `state` and `preferences`. Shared by
    /// ``dispatchYamlAction`` and ``treeKey``, so a key resolves in the scope its
    /// action then runs in (Rust's `build_appstate_ctx`).
    static func actionContext(model: Model, ws: WorkspaceData,
                              panelSelection: [[Int]], artboardsPanelSelection: [String],
                              params: [String: Any],
                              panelScope: [String: Any]? = nil) -> [String: Any] {
        // The Artboards panel's selection: the caller's, or else the panel
        // scope's own -- what `ArtboardsPanel.dispatch` reads and passes. This
        // used to default to `[]`, so every OTHER caller (`ViewActions`, the
        // test FIFO, the dialogs, the action corpus) ran `delete_artboards`,
        // `duplicate_artboards` and `move_artboard_up/down` against an empty
        // selection: a no-op, while Rust reads the store. Found by
        // `artboard_actions.json` (2026-10-11).
        // (An empty argument and an empty panel scope read the same, so the
        // fallback changes no caller that passes one.)
        let artboardsPanelSelection: [String] = !artboardsPanelSelection.isEmpty
            ? artboardsPanelSelection
            : (model.stateStore.getPanelState("artboards")["artboards_panel_selection"] as? [Any])?
                .compactMap { $0 as? String } ?? []

        // The Layers panel's selection, likewise: the caller's, or else the one
        // the panel publishes into the store (`layersPanelSelection(model:)`,
        // which the hamburger menu's `enabled_when` rows already read).
        let panelSelection: [[Int]] = !panelSelection.isEmpty
            ? panelSelection : layersPanelSelection(model: model)

        let activeDoc = buildActiveDocumentView(
            model: model,
            layersPanelSelection: panelSelection,
            artboardsPanelSelection: artboardsPanelSelection
        )
        // Inject panel.layers_panel_selection as list of __path__ markers
        // for Group B actions (delete/duplicate_layer_selection).
        let selectionMarkers: [[String: Any]] = panelSelection.map {
            ["__path__": $0]
        }
        // panel.isolation_stack is the model's (`Model.layersIsolationStack`,
        // the stack the push and pop handlers below write), as __path__ markers:
        // exit_isolation_to_level pops `length - level_index` levels of it.
        var panel: [String: Any] = [
            "layers_panel_selection": selectionMarkers,
            "artboards_panel_selection": artboardsPanelSelection,
            "isolation_stack": model.layersIsolationStack.map { ["__path__": $0] },
            // The tree's other two binds, from the Layers panel's own store,
            // which `tree_visible_rows(…, panel.collapsed_paths, …,
            // panel.renaming_element)` reads. Absent, every collapsed row read
            // as expanded inside an action: a Shift range and the arrow keys
            // walked rows the tree hides (layers_nav_* corpus, 2026-10-28).
            "collapsed_paths": model.stateStore.getPanel("layers_panel_content", "collapsed_paths") ?? [Any](),
            "renaming_element": model.stateStore.getPanel("layers_panel_content", "renaming_element") ?? NSNull(),
            // The solo's two keys (`solo_element_visibility`), so a second
            // Option-click on the soloed row sees `panel.solo_path` and restores.
            "solo_path": model.stateStore.getPanel("layers_panel_content", "solo_path") ?? NSNull(),
            "solo_saved": model.stateStore.getPanel("layers_panel_content", "solo_saved") ?? [Any](),
            // The Symbols panel's master (`panel.selected_symbol`), which
            // `place_instance` reads; Rust's app scope carries it the same way.
            "selected_symbol": SymbolsPanel.selectedSymbol(model) ?? NSNull(),
            // The Concepts panel's concept (`panel.selected_concept`), which
            // `place_concept_instance` reads; Rust's app scope carries it too.
            "selected_concept": ConceptsPanel.selectedConcept(model) ?? NSNull(),
        ]
        for (k, v) in panelScope ?? [:] where panel[k] == nil {
            panel[k] = v
        }
        let ctx: [String: Any] = [
            "active_document": activeDoc,
            "panel": panel,
            "param": params,
            // The `state` namespace — the workspace defaults with the live
            // app-level facts overlaid, the same scope the panels render
            // against. Without it an action's `state.*` read had NO ctx entry
            // to resolve against and fell through to the raw store, which is
            // seeded with nothing: every `state.X` in an action's effects read
            // null. So `set_active_color`'s `if state.fill_on_top` took the
            // ELSE branch and recoloured the stroke when the fill was on top,
            // and `set_fill_type_solid`'s `state.fill_color == null` guard was
            // unconditionally true. Rust's `dispatch_action` has always built
            // this from AppState (`build_appstate_ctx`); this is Swift agreeing
            // (CPTRIAGE).
            "state": buildLiveStateMap(ws: ws, model: model),
            // The `preferences` namespace, so YAML expressions like
            // `preferences.viewport.zoom_step` resolve against the workspace
            // defaults. Rust's `build_appstate_ctx` has always inserted this;
            // this dispatcher did not, and an unresolved identifier evaluates
            // to null -> 0, which is silent and WRONG rather than inert:
            // zoom_in's `factor: preferences.viewport.zoom_step` became 0, so
            // `z * factor` was 0 and the clamp pinned the canvas at min_zoom
            // 0.1 — a keyboard zoom-IN that zooms all the way OUT. fit_*'s
            // `padding: preferences.viewport.fit_padding_px` became 0, fitting
            // with no margin. Measured by the view_state.json action fixtures
            // (VIEWSEED); before this line zoom_in from 2.0x landed at 0.1x.
            // The six View verbs are the only actions.yaml effects that read
            // preferences.* — `grep -n 'preferences\.' workspace/actions.yaml`
            // returns 13 lines, of which exactly 5 are effect ARGS (two
            // `factor:`, three `padding:`) and all 5 belong to those verbs; the
            // other 8 are prose or the unrelated
            // `active_document.print_preferences`. So the blast radius of this
            // line is exactly the View menu.
            "preferences": Preferences.current() ?? NSNull(),
        ]
        return ctx
    }

    /// A key on the focused Layers tree, through layers.yaml's `keyboard:` rows
    /// (STATUS-jas item 8 class L, step 2b): the chord resolves in the action
    /// context (``resolvePanelKey``) and the row's action is dispatched. false
    /// when no row binds the chord, so the caller lets the key pass. Mirrors Rust
    /// `layers_tree_key`.
    @discardableResult
    /// The tree's keyboard Delete/Backspace (row 141) of the rows
    /// that are showing: the last-layer rule, then `delete_layer_selection` through the PANEL
    /// dispatch. The action's YAML asks before an orphaning delete (row 327):
    /// it opens the confirm and runs nothing.
    static func keyboardDelete(model: Model, onDialogOpened: (() -> Void)?) {
        let paths = layersShowing(model, layersPanelSelection(model: model))
        guard !paths.isEmpty else { return }
        if paths.filter({ $0.count == 1 }).count >= model.document.layers.count { return }
        guard let ws = WorkspaceData.load() else { return }
        let ctx = buildPanelBodyContext(ws: ws, model: model, contentId: "layers_panel_content",
                                        opacityPanel: OpacityPanelState())
        dispatchPanelAction("delete_layer_selection", params: [:], actions: ws.actions(), ctx: ctx,
                            store: model.stateStore, model: model, onDialogOpened: onDialogOpened)
    }

    public static func treeKey(_ chord: KeyChord, model: Model,
                               onCloseDialog: (() -> Void)? = nil) -> Bool {
        panelKey(chord, contentId: "layers_panel_content", model: model, onCloseDialog: onCloseDialog)
    }

    /// ``treeKey`` for any panel with `keyboard:` rows. Mirrors Rust `panel_key`.
    @discardableResult
    static func panelKey(_ chord: KeyChord, contentId: String, model: Model,
                         onCloseDialog: (() -> Void)? = nil) -> Bool {
        guard let ws = WorkspaceData.load(),
              let panel = (ws.data["panels"] as? [String: Any])?[contentId] else { return false }
        let ctx = actionContext(model: model, ws: ws, panelSelection: [],
                                artboardsPanelSelection: [], params: [:])
        guard let cmd = resolvePanelKey(panel, chord: chord, context: ctx) else { return false }
        dispatchYamlAction(cmd.action, model: model, params: cmd.params, onCloseDialog: onCloseDialog)
        // The rows' panel writes (`list_toggle` of collapsed_paths, the
        // selection, renaming_element) publish nothing; the tree draws from the
        // store, so it redraws on this.
        model.panelStateVersion &+= 1
        return true
    }

    /// The tree's eye button (STATUS-jas item 8): Option-click runs
    /// `solo_element_visibility` (the siblings' saved visibilities live in the
    /// panel's `solo_path` / `solo_saved`), a plain click runs
    /// `cycle_element_visibility`, which also discards a pending solo. Mirrors
    /// the web tree's eye.
    public static func eyeClick(path: [Int], option: Bool, model: Model) {
        dispatchYamlAction(option ? "solo_element_visibility" : "cycle_element_visibility",
                           model: model, params: ["path": ["__path__": path]])
        model.panelStateVersion &+= 1
    }

    /// Run a `category: layers` action's `effects` in the CALLER's scope
    /// through this panel's registry (`snapshot`, `doc.op`, `doc.set`, …).
    /// ``dispatchPanelAction`` uses it for a Layers widget rendered from the
    /// YAML (a script's `row` step, a body view), whose scope carries the row
    /// it was pressed in; the generic table it ran with before (Align's) has
    /// no `doc.op`, so those effects were dropped without a word.
    static func runEffectsInScope(actionName: String, effects: [Any], ctx: [String: Any],
                                  model: Model, actions: [String: Any]?,
                                  dialogs: [String: Any]?) {
        runLayersPanelEffects(effects, actionName: actionName, ctx: ctx, model: model,
                              actions: actions, dialogs: dialogs, onCloseDialog: nil)
    }

    /// Build the LayersPanel platform-effect registry and run `effects` through
    /// the shared `runEffects` pipeline, naming the owning transaction
    /// `actionName` (OP_LOG.md §9). Extracted from ``dispatchYamlAction`` so the
    /// registry construction has a single home; the production dispatch and the
    /// test seam (``runEffectsForTest``) share ONE registry, so a production-
    /// route test exercises exactly the same handlers a panel/menu gesture does.
    private static func runLayersPanelEffects(
        _ effects: [Any], actionName: String, ctx: [String: Any],
        model: Model, actions: [String: Any]?, dialogs: [String: Any]?,
        onCloseDialog: (() -> Void)?,
        onLayoutOp: (([String: Any]) -> Void)? = nil
    ) {
        let platformEffects = layersPanelPlatformEffects(
            model: model, onCloseDialog: onCloseDialog, onLayoutOp: onLayoutOp)
        // Use the model's own StateStore so effects (open_dialog,
        // close_dialog, set_panel_state, and anything reading
        // panel / dialog scope via expressions) see the live app
        // state instead of a throwaway fresh store. Required for the
        // Artboards panel — open_artboard_options writes its dialog
        // state here and the DockPanelView bridge reads the
        // transition to show the overlay. ``dialogs`` must be
        // supplied for open_dialog to locate the dialog definition.
        //
        // OP_LOG.md §9: name this panel-action dispatch site so the owning
        // transaction is stamped with the actions.yaml verb (`nameTxn`). The
        // verb33 doc.* handlers above route through `opApply` (which calls
        // `recordOp`), so the named transaction now journals a real op per
        // panel/menu gesture — matching Rust's `run_yaml_effects_named`.
        runEffects(effects, ctx: ctx, store: model.stateStore,
                   actions: actions,
                   dialogs: dialogs,
                   platformEffects: platformEffects,
                   model: model, actionName: actionName)
    }

    /// The Layers registry: the platform-effect table that holds the `doc.*`
    /// handlers (and, as an overlay, every key Align's table and the tool table
    /// register). Built for each run by ``runLayersPanelEffects``; exposed so
    /// the click-effects gate (STATUS-jas row 288) can read which keys this
    /// route runs, from the table itself rather than a list typed beside it.
    static func layersPanelPlatformEffects(
        model: Model, onCloseDialog: (() -> Void)?,
        onLayoutOp: (([String: Any]) -> Void)? = nil
    ) -> [String: PlatformEffect] {
        // Platform handlers
        // OP_LOG.md Increment 1: the `snapshot` effect OPENS the undo
        // transaction (beginTxn) rather than pushing a bare checkpoint, so the
        // subsequent doc.* writes ride inside it via the enforced setDocument
        // path; the runEffects owner (the dispatch at the end) commits it once
        // (one undo step). Mirrors the Rust / Python / OCaml snapshot ->
        // begin_txn routing. beginTxn is a no-op while one is already open.
        let snapshotHandler: PlatformEffect = { _, _, _ in
            model.beginTxn()
            return nil
        }
        // OP_LOG.md §9: the verb33 doc.* handlers below route through the SHARED
        // `opApply` dispatcher (the same path the tool gestures use), so each
        // panel/menu gesture JOURNALS a real op (verb + RESOLVED params) into
        // the open transaction — matching Rust's `run_yaml_effect` arms which
        // build a resolved op JSON and call `op_apply`. The mutation is
        // byte-identical (opApply calls the SAME mutators these handlers used
        // before routing); the only added effect is `recordOp`. A shared
        // Controller is reused across handlers (it is stateless — a thin wrapper
        // over `model`). Mirrors `jas_dioxus` renderer.rs.
        let controller = Controller(model: model)
        let docSetHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any] else { return nil }
            let pathExpr = (spec["path"] as? String) ?? ""
            let fields = (spec["fields"] as? [String: Any]) ?? [:]
            let pathVal = evaluate(pathExpr, context: callCtx)
            guard case .path(let indices) = pathVal,
                  case .layer(let layer)? = model.document.tryGetElement(indices)
            else { return nil }
            var newVisibility = layer.visibility
            var newLocked = layer.locked
            var newName = layer.name
            var newColor = layer.color
            var newPrints = layer.prints
            for (dotted, exprV) in fields {
                let exprStr = (exprV as? String) ?? ""
                let v = evaluate(exprStr, context: callCtx)
                switch dotted {
                case "common.visibility":
                    if case .string(let s) = v {
                        switch s {
                        case "invisible": newVisibility = .invisible
                        case "outline": newVisibility = .outline
                        case "preview": newVisibility = .preview
                        default: break
                        }
                    }
                case "common.locked":
                    if case .bool(let b) = v { newLocked = b }
                case "name":
                    if case .string(let s) = v { newName = s }
                case "print":
                    if case .bool(let b) = v { newPrints = b }
                case "color":
                    // The layer's own colour (row 53(b)); a non-colour writes nothing.
                    // A `#rrggbb` read from context evaluates to .color, a literal to .string.
                    switch v {
                    case .string(let s), .color(let s):
                        if let c = normalizeLayerColor(s) { newColor = c }
                    default: break
                    }
                default: break
                }
            }
            // Clone-then-mutate the fields this effect speaks to. The
            // rebuild this replaced named 6 of Layer's 11 stored fields, so
            // every lock toggle, eye click and panel rename DESTROYED the
            // layer's `id` (breaking reference resolution, REFERENCE_GRAPH.md
            // §2.4) along with its blend mode, mask and both opacity flags —
            // the Swift copy-site omission class. Gated by
            // `CopySiteOmissionTests.layersPanelDocSetKeepsLayerIdentity`.
            let written = layer.withName(newName)
                               .withLocked(newLocked)
                               .withVisibility(newVisibility)
                               .withColor(newColor)
                               .withPrints(newPrints)
            // `replaceElement` keeps every other document field (Document Setup,
            // the Print dialog's state).
            model.editDocument(model.document.replaceElement(indices, with: .layer(written)))
            return nil
        }
        // Phase 3 Group B: delete/clone/insert. The returned Element (top-
        // level Layer wrapped via Element.layer or a nested element) flows
        // through ctx via as:-binding. Swift's [String: Any] ctx holds
        // Element values directly (no serde roundtrip needed).
        // doc.delete_at: path — OP_LOG.md §9 Phase P4. Routes through the SHARED
        // `opApply` dispatcher (`apply_delete_element_at`, the SAME
        // Document.deleteElement body). The optional `as:`-bound removed element
        // is resolved from the live doc BEFORE opApply mutates it (opApply has no
        // return value), preserving the Phase-3 return-binding contract.
        let docDeleteAtHandler: PlatformEffect = { value, callCtx, _ in
            guard let pathExpr = value as? String else { return nil }
            let pathVal = evaluate(pathExpr, context: callCtx)
            guard case .path(let indices) = pathVal, !indices.isEmpty
            else { return nil }
            let doc = model.document
            // Resolve the to-be-removed element for the optional `as:` binding
            // before the mutation (clamped/guarded exactly as the arm is).
            guard let removed = doc.tryGetElement(indices) else { return nil }
            opApply(model, controller, ["op": "delete_at", "path": indices])
            return removed
        }
        let docCloneAtHandler: PlatformEffect = { value, callCtx, _ in
            guard let pathExpr = value as? String else { return nil }
            let pathVal = evaluate(pathExpr, context: callCtx)
            guard case .path(let indices) = pathVal, !indices.isEmpty
            else { return nil }
            let doc = model.document
            if indices.count == 1 {
                guard indices[0] >= 0 && indices[0] < doc.layers.count
                else { return nil }
                return Element.layer(doc.layers[indices[0]]).clearingIds()
            }
            // A copy is born without ids: its original stays, and no id stands twice.
            return doc.getElement(indices).clearingIds()
        }
        // doc.insert_after: { path, element } — OP_LOG.md §9 Phase P4. VALUE-IN-OP:
        // the resolved Element (from a preceding NON-JOURNALED `doc.clone_at`
        // binder) is carried VERBATIM in the op under `element` and routed
        // through the SHARED `opApply` dispatcher (`apply_insert_element_after`
        // → Document.insertElementAfter, which handles both top-level Layer and
        // nested inserts). A top-level path with a non-Layer element is a no-op
        // inside the arm (mirrors the old guard).
        let docInsertAfterHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any] else { return nil }
            let pathExpr = (spec["path"] as? String) ?? ""
            let pathVal = evaluate(pathExpr, context: callCtx)
            guard case .path(let indices) = pathVal, !indices.isEmpty
            else { return nil }
            // element: may be a raw Element (from clone_at/delete_at) or a
            // bare identifier referring to a ctx-bound Element.
            let newElement: Element?
            if let e = spec["element"] as? Element {
                newElement = e
            } else if let name = spec["element"] as? String,
                      let e = callCtx[name] as? Element {
                newElement = e
            } else {
                newElement = nil
            }
            guard let elem = newElement else { return nil }
            // A top-level insert requires a Layer (the arm routes through
            // Document.insertElementAfter, which traps on a non-Layer at depth 1);
            // preserve the old handler's silent skip for that case.
            if indices.count == 1, case .layer = elem {} else if indices.count == 1 {
                return nil
            }
            opApply(model, controller,
                    ["op": "insert_after", "path": indices, "element": elem])
            return nil
        }

        // doc.wrap_in_layer: { paths, name } — OP_LOG.md §9 Phase P5. Append a new
        // top-level Layer containing the selected elements. Routes through the
        // SHARED `opApply` dispatcher (`apply_wrap_in_layer`, the SAME multi-step
        // collect/reverse-delete/append body) so the whole wrap JOURNALS as ONE
        // `wrap_in_layer` op. CRITICAL: the `name` expr is resolved against the
        // LIVE doc FIRST and journaled as the RESOLVED LITERAL — replay must NOT
        // re-derive a possibly-colliding name from the (now-mutated) tree. The
        // `__path__` markers are normalized to plain index arrays for the op.
        let docWrapInLayerHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any] else { return nil }
            let pathsExpr = (spec["paths"] as? String) ?? "[]"
            let pathsVal = evaluate(pathsExpr, context: callCtx)
            guard case .list(let items) = pathsVal else { return nil }
            var normalized: [[Int]] = []
            for item in items {
                if let obj = item.value as? [String: Any],
                   let arr = obj["__path__"] as? [Int] {
                    normalized.append(arr)
                }
            }
            if normalized.isEmpty { return nil }
            // ANY depth, as the reference (`effects.py` doc.wrap_in_layer) and
            // Rust take it: Collect in New Layer moves "all panel-selected
            // items", and a panel row is as often an element as a layer. This
            // handler used to refuse unless every path was a top-level layer, so
            // collecting an element was a silent no-op (2026-10-11,
            // `compound_layer_actions.json`). `applyWrapInLayer` already
            // collected any depth.
            // Resolve the name FIRST (against the live doc) and journal the LITERAL.
            let nameExpr = (spec["name"] as? String) ?? "'Layer'"
            let nameVal = evaluate(nameExpr, context: callCtx)
            let name: String
            if case .string(let s) = nameVal { name = s } else { name = "Layer" }
            opApply(model, controller,
                    ["op": "wrap_in_layer", "paths": normalized, "name": name])
            return nil
        }

        // doc.wrap_in_group: { paths } — OP_LOG.md §9 Phase P5. Wrap the elements
        // at the given paths into a new Group at the topmost source position.
        // Routes through the SHARED `opApply` dispatcher (`apply_wrap_in_group`)
        // so the multi-step mutation JOURNALS as ONE op carrying the RESOLVED
        // plain index arrays. All paths must share a parent and be nested
        // (depth >= 2); the arm collects in document order and inserts at the
        // topmost source index.
        let docWrapInGroupHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any] else { return nil }
            let pathsExpr = (spec["paths"] as? String) ?? "[]"
            let pathsVal = evaluate(pathsExpr, context: callCtx)
            guard case .list(let items) = pathsVal else { return nil }
            var normalized: [[Int]] = []
            for item in items {
                if let obj = item.value as? [String: Any],
                   let arr = obj["__path__"] as? [Int] {
                    normalized.append(arr)
                }
            }
            if normalized.isEmpty { return nil }
            normalized.sort { $0.lexicographicallyPrecedes($1) }
            // All paths must share the same parent and be nested (depth >= 2) —
            // the same same-parent invariant the arm assumes (it inserts the
            // group at the topmost source's parent).
            guard let first = normalized.first, first.count >= 2 else { return nil }
            let parentPath = Array(first.dropLast())
            for p in normalized where Array(p.dropLast()) != parentPath {
                return nil
            }
            opApply(model, controller, ["op": "wrap_in_group", "paths": normalized])
            return nil
        }

        // doc.unpack_group_at: path — OP_LOG.md §9 Phase P5. Replace a Group with
        // its children in place. Routes through the SHARED `opApply` dispatcher
        // (`apply_unpack_group_at`) so the multi-step extraction JOURNALS as ONE
        // op carrying the RESOLVED plain index path. A non-Group target (or a
        // top-level path) is a no-op inside the arm.
        let docUnpackGroupAtHandler: PlatformEffect = { value, callCtx, _ in
            guard let pathExpr = value as? String else { return nil }
            let pathVal = evaluate(pathExpr, context: callCtx)
            guard case .path(let indices) = pathVal, indices.count >= 2 else { return nil }
            opApply(model, controller, ["op": "unpack_group_at", "path": indices])
            return nil
        }

        // doc.create_layer: { name } — factory returning a new Layer
        // value. Bind via as: and insert with doc.insert_at.
        let docCreateLayerHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any] else { return nil }
            let nameExpr = (spec["name"] as? String) ?? "'Layer'"
            let nameVal = evaluate(nameExpr, context: callCtx)
            let name: String
            if case .string(let s) = nameVal { name = s } else { name = "Layer" }
            return Layer(name: name, children: [])
        }
        // doc.insert_at: { parent_path, index, element } — OP_LOG.md §9 Phase P4.
        // VALUE-IN-OP: the resolved Layer (from a preceding NON-JOURNALED
        // `doc.create_layer` binder) is wrapped as an Element and carried VERBATIM
        // in the op under `element`, routed through the SHARED `opApply`
        // dispatcher (`apply_insert_element_at`, the SAME top-level [Layer] insert
        // body, which clamps the index). Top-level insert only (Swift's top level
        // is [Layer]).
        let docInsertAtHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any] else { return nil }
            let parentExpr = (spec["parent_path"] as? String) ?? "path()"
            let parentVal = evaluate(parentExpr, context: callCtx)
            guard case .path(let parentIndices) = parentVal,
                  parentIndices.isEmpty
            else { return nil }
            // Resolve index — may be a plain number or an expression string.
            var index = 0
            if let s = spec["index"] as? String {
                if case .number(let n) = evaluate(s, context: callCtx) {
                    // saturatingInt mirrors Rust's `n as usize` (risk R9).
                    index = saturatingInt(n)
                }
            } else if let n = jsonInt(spec["index"]) {
                index = n
            }
            // Resolve element — raw Layer or ctx-bound identifier.
            let layer: Layer?
            if let l = spec["element"] as? Layer { layer = l }
            else if let name = spec["element"] as? String,
                    let l = callCtx[name] as? Layer { layer = l }
            else { layer = nil }
            guard let elem = layer else { return nil }
            opApply(model, controller, [
                "op": "insert_at", "parent_path": parentIndices,
                "index": index, "element": Element.layer(elem),
            ])
            return nil
        }

        // list_push / pop on panel.isolation_stack (and recent_colors): the
        // SHARED routes, so a tool-dispatched isolation action reaches the
        // same stack (G11, STATUS-jas row 73).
        let stackEffects = layersStackEffects(model: model)
        let listPushHandler = stackEffects["list_push"]!
        let popHandler = stackEffects["pop"]!

        // close_dialog: invoke the onCloseDialog callback if supplied.
        // Layer Options uses this to dismiss the SwiftUI sheet after
        // layer_options_confirm commits its changes. No-op when the
        // caller didn't provide a handler.
        let closeDialogHandler: PlatformEffect = { _, _, _ in
            onCloseDialog?()
            return nil
        }

        // doc.delete_selection — OP_LOG.md §9 Phase P4. Delete every currently-
        // selected element. Routes through the SHARED `opApply` dispatcher
        // (`apply_delete_selection`, the SAME Document.deleteSelection body) so
        // the deletion JOURNALS a real `delete_selection` op (targets carry the
        // pre-deletion selection ids). Reachable via the YAML orphan-confirm OK
        // actions; Swift's menu Delete/Cut use a native NSAlert confirm but route
        // the mutation through the SAME opApply verb (see JasCommands).
        let docDeleteSelectionHandler: PlatformEffect = { _, _, _ in
            opApply(model, controller, ["op": "delete_selection"])
            return nil
        }

        // doc.op: { op: <name>, ...fields }: one journaled op by name,
        // the model verbs' route (unlock_all, show_all, hide_selection) to the
        // op layer the menu's `MenuActions` reaches too. Every field but `op`
        // is an expression in the action's scope (`docOpArgs`), so a row
        // action names its row (`path: param.path`, STATUS-jas item 38). The engine's
        // `run_doc_effect` and the reference's `StateStore.apply_op` apply the
        // same op. A spec with no `op` name runs nothing.
        // doc.make_instance: { offset }: Object > Make Instance, the two
        // value-in-op ops ``MenuActions/makeInstanceOps(_:offset:)`` mints (an
        // offset by-id reference to the one selected element), each through
        // the op layer. Rust `run_doc_effect` and the reference's
        // `StateStore.make_instance` the same.
        let docMakeInstanceHandler: PlatformEffect = { value, _, _ in
            guard let spec = value as? [String: Any], let offset = jsonNumber(spec["offset"]),
                  let ops = MenuActions.makeInstanceOps(model.document, offset: offset) else { return nil }
            for op in ops { opApply(model, controller, op) }
            return nil
        }

        // doc.paste: { text: <expr>, offset, preserve_layers }: the three paste
        // actions. `text` names the pasteboard read (`param.clipboard`; null
        // when unreadable), handed to the op layer's `paste` op: the run, the
        // SVG-or-text rule and the lock are that one law, which self-brackets,
        // so a paste of nothing records nothing. Rust's `doc.paste`.
        // Row 862: when nothing landed because the payload begins as SVG yet is
        // not well-formed XML, open `open_refused_notice` with clipboard wording.
        let docPasteHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any],
                  let offset = jsonNumber(spec["offset"]) else { return nil }
            var text: Any = NSNull()
            if let expr = spec["text"] as? String, case .string(let t) = evaluate(expr, context: callCtx) {
                text = t
            }
            let genBefore = model.generation
            opApply(model, controller, ["op": "paste", "text": text, "offset": offset,
                                        "preserve_layers": jsonBool(spec["preserve_layers"]) ?? false])
            if model.generation == genBefore, let notice = pasteRefusedNoticeParams(text as? String) {
                var literal: [String: Any] = [:]
                for (k, v) in notice {
                    if let b = v as? Bool {
                        literal[k] = b ? "true" : "false"
                    } else if let s = v as? String {
                        literal[k] = "'\(s)'"
                    }
                }
                let ws = WorkspaceData.load()
                runEffects([["open_dialog": ["id": "open_refused_notice", "params": literal] as [String: Any]]],
                           ctx: callCtx, store: model.stateStore,
                           actions: ws?.actions(), dialogs: ws?.data["dialogs"] as? [String: Any],
                           model: model)
            }
            return nil
        }

        // doc.place_instance: { master: <expr>, offset }: the Symbols panel's
        // Place Instance, ``SymbolsPanel/placeInstance`` of the master the
        // expression names. Rust's `doc.place_instance`.
        // doc.new_symbol: {}: Make Symbol, the op ``SymbolsPanel/newSymbolOps``
        // mints; returns the master it made (read after the op) for `as:`,
        // which the YAML then panel-selects. Rust's `doc.new_symbol`.
        let docNewSymbolHandler: PlatformEffect = { _, _, _ in
            guard let ops = SymbolsPanel.newSymbolOps(model.document),
                  let path = ops[0]["path"] as? [Int] else { return nil }
            for op in ops { opApply(model, controller, op) }
            return SymbolsPanel.newSymbolMaster(model.document, path: path)
        }

        let docPlaceInstanceHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], let expr = spec["master"] as? String,
                  let offset = jsonNumber(spec["offset"]),
                  case .string(let master) = evaluate(expr, context: callCtx), !master.isEmpty else { return nil }
            SymbolsPanel.placeInstance(model, controller, master: master, offset: offset)
            return nil
        }

        // doc.place_concept_instance: { concept: <expr> }: the Concepts panel's
        // Place Instance, the value-in-op op
        // ``ConceptsPanel/placeConceptInstanceOps`` builds for the concept the
        // expression names. Rust's `doc.place_concept_instance`.
        let docPlaceConceptInstanceHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], let expr = spec["concept"] as? String,
                  case .string(let concept) = evaluate(expr, context: callCtx),
                  let ops = ConceptsPanel.placeConceptInstanceOps(model.document, conceptId: concept)
            else { return nil }
            for op in ops { opApply(model, controller, op) }
            return nil
        }

        // doc.set_concept_param: { name: <expr>, value: <expr> }: a parameter
        // field's commit, the op ``ConceptsPanel/setConceptParamOps`` builds for
        // the one selected generated instance. Rust's `doc.set_concept_param`.
        let docSetConceptParamHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], let nameExpr = spec["name"] as? String,
                  let valueExpr = spec["value"] as? String,
                  case .string(let name) = evaluate(nameExpr, context: callCtx),
                  let ops = ConceptsPanel.setConceptParamOps(
                      model.document, name: name, value: evaluate(valueExpr, context: callCtx))
            else { return nil }
            for op in ops { opApply(model, controller, op) }
            return nil
        }

        // doc.delete_symbol: { master: <expr> }: Delete Symbol, the op
        // ``SymbolsPanel/deleteSymbolOps`` builds for the master the
        // expression names. Rust's `doc.delete_symbol`.
        let docDeleteSymbolHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], let masterExpr = spec["master"] as? String,
                  case .string(let master) = evaluate(masterExpr, context: callCtx),
                  let ops = SymbolsPanel.deleteSymbolOps(model.document, master: master)
            else { return nil }
            for op in ops { opApply(model, controller, op) }
            return nil
        }

        // doc.redefine_symbol, doc.duplicate_symbol: { master: <expr> } and
        // doc.detach_instances: {}: the ops ``SymbolsPanel`` builds; Duplicate
        // returns the copy's id for `as:`. Rust's effects of the same names.
        func symbolNamed(_ value: Any?, _ callCtx: [String: Any]) -> String? {
            guard let spec = value as? [String: Any], let expr = spec["master"] as? String,
                  case .string(let master) = evaluate(expr, context: callCtx) else { return nil }
            return master
        }
        let docRedefineSymbolHandler: PlatformEffect = { value, callCtx, _ in
            guard let master = symbolNamed(value, callCtx) else { return nil }
            for op in SymbolsPanel.redefineSymbolOps(model.document, master: master) { opApply(model, controller, op) }
            return nil
        }
        let docDuplicateSymbolHandler: PlatformEffect = { value, callCtx, _ in
            symbolNamed(value, callCtx).flatMap { SymbolsPanel.duplicateSymbol(model, controller, master: $0) }
        }
        let docDetachInstancesHandler: PlatformEffect = { _, _, _ in
            for op in SymbolsPanel.detachInstancesOps(model.document) { opApply(model, controller, op) }
            return nil
        }

        // doc.outline_stroke: {}: Object > Outline Stroke, the op
        // ``Controller/outlineStrokeOp`` builds. Rust's `doc.outline_stroke`.
        let docOutlineStrokeHandler: PlatformEffect = { _, _, store in
            if let op = Controller.outlineStrokeOp(model.document, store.getDataPath("brush_libraries") as? [String: Any] ?? [:]) {
                opApply(model, controller, op)
            }
            return nil
        }

        // doc.apply_concept_operation: { op_id: <expr> }: a Concepts-panel
        // operation button, the op ``ConceptsPanel/applyConceptOperationOps``
        // resolves for the one selected generated instance. Rust's
        // `doc.apply_concept_operation`.
        let docApplyConceptOperationHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], let opIdExpr = spec["op_id"] as? String,
                  case .string(let opId) = evaluate(opIdExpr, context: callCtx),
                  let ops = ConceptsPanel.applyConceptOperationOps(model.document, opId: opId)
            else { return nil }
            for op in ops { opApply(model, controller, op) }
            return nil
        }

        // doc.promote_to_concept: {}: Object > Promote to Concept, the op
        // ``ConceptsPanel/promoteToConceptOps`` builds for the one selected
        // shape a fitter matches. Rust's `doc.promote_to_concept`.
        let docPromoteToConceptHandler: PlatformEffect = { _, _, _ in
            for op in ConceptsPanel.promoteToConceptOps(model.document) ?? [] { opApply(model, controller, op) }
            return nil
        }

        // doc.promote_to_gradient: { fill_on_top: <expr> }: the fill/stroke
        // widget's Gradient button, the op ``promoteToGradientOps(_:fillOnTop:)``
        // builds for the active attribute. Rust's `doc.promote_to_gradient`.
        let docPromoteToGradientHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], let expr = spec["fill_on_top"] as? String,
                  case .bool(let fillOnTop) = evaluate(expr, context: callCtx)
            else { return nil }
            for op in promoteToGradientOps(model.document, fillOnTop: fillOnTop) { opApply(model, controller, op) }
            return nil
        }

        // doc.demote_to_solid: { fill_on_top: <expr> }: the fill/stroke widget's
        // Color button, the op ``demoteToSolidOps(_:fillOnTop:)`` builds for the
        // active attribute. Rust's `doc.demote_to_solid`.
        let docDemoteToSolidHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], let expr = spec["fill_on_top"] as? String,
                  case .bool(let fillOnTop) = evaluate(expr, context: callCtx)
            else { return nil }
            for op in demoteToSolidOps(model.document, fillOnTop: fillOnTop) { opApply(model, controller, op) }
            return nil
        }

        let docOpHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any], spec["op"] is String else { return nil }
            // The store's namespaces under the caller's (STATUS-jas row 144): the
            // engine's panel door leaves `panel` to the store (`scopeLocals`), so
            // read the call context alone, `panel.*` was null. Taken when the
            // effect runs, so a write earlier in the same batch is seen.
            opApply(model, controller,
                    docOpArgs(spec, context: model.stateStore.evalContext(extra: callCtx)))
            return nil
        }

        // make_compound_shape — replace the >=2 selected siblings with a single
        // live compound shape (UNION). A self-bracketing edit: makeCompoundShape
        // joins the txn the `snapshot` effect already opened and the runEffects
        // owner commits it. Mirrors the other apps' compound-shape verb.
        let makeCompoundShapeHandler: PlatformEffect = { _, _, _ in
            if let told = controller.makeCompoundShape() {
                openToolDialog((id: "boolean_left_out_notice", params: told.params), model: model)
            }
            return nil
        }

        // doc.copy_selection_to_clipboard — non-document side effect (no op /
        // no journal): write the current selection's SVG to the system
        // pasteboard, mirroring the menu Cut copy-half. Paired with
        // doc.delete_selection in cut_orphan_confirm_ok.
        // ONE payload body (``EditClipboard/copySelection(_:pasteboard:)``),
        // not a second copy of it. The pasteboard is the system one unless the
        // caller names another (``EditClipboard/copy(model:pasteboard:)``).
        // File > Revert (row 374): the one law over the version the host
        // holds (`HostDocument`, the file on disk in the app).
        let docRevertHandler: PlatformEffect = { _, _, _ in
            MenuActions.revertDocument(model, saved: { HostDocument.savedText(model) })
            return nil
        }

        let docCopySelectionToClipboardHandler: PlatformEffect = { _, callCtx, _ in
            let name = (callCtx["param"] as? [String: Any])?["pasteboard"] as? String
            let pasteboard = name.map { NSPasteboard(name: NSPasteboard.Name(rawValue: $0)) } ?? .general
            EditClipboard.copySelection(model, pasteboard: pasteboard)
            return nil
        }

        // ── Artboard handlers (ARTBOARDS.md §Menu, §Rename, §Reordering) ──
        //
        // OP_LOG.md §9 Phase P2/P3 — each evaluates its YAML exprs to RESOLVED
        // literals, builds the per-verb op JSON, and routes through the SHARED
        // `opApply` dispatcher (`apply_create_artboard` / `apply_set_artboard_*`
        // / ...), the SAME Artboard-helper mutation body these handlers used
        // before routing. Routing through `opApply` JOURNALS the edit as a real
        // op (one op per field-call, so artboard_options_confirm — which chains
        // ten set_artboard_field calls — lands as ten ops in its one txn) and
        // replays byte-identically. VALUE-IN-OP: create/duplicate mint the id
        // ONCE here (production entropy) and journal it as a LITERAL, so replay
        // reads it VERBATIM and never re-mints. Mirrors Rust renderer.rs.

        let docCreateArtboardHandler: PlatformEffect = { value, callCtx, _ in
            let spec = (value as? [String: Any]) ?? [:]
            let doc = model.document
            // Collision-retry id mint through THE ONE MINT LOOP (production
            // entropy) — the ONLY mint; opApply replays the recorded literal
            // and never mints.
            var existing = Set(doc.artboards.map(\.id))
            guard let id = mintUniqueIds(1, existing: &existing,
                                         mint: { generateArtboardId() })?[0]
            else { return nil }
            // Build a RESOLVED flat `fields` object: the default name (derived
            // from the live doc) plus each YAML expr evaluated to a literal
            // (replay has no eval context). A `name` override in `spec` replaces
            // the default below.
            var fields: [String: Any] = ["name": nextArtboardName(doc.artboards)]
            for (k, v) in spec {
                let val: Value
                if let s = v as? String {
                    val = evaluate(s, context: callCtx)
                } else if let b = jsonBool(v) {
                    val = .bool(b)
                } else if let n = jsonNumber(v) {
                    val = .number(n)
                } else {
                    continue
                }
                if let literal = opLiteral(val) { fields[k] = literal }
            }
            opApply(model, controller,
                    ["op": "create_artboard", "id": id, "fields": fields])
            return id
        }

        let docDeleteArtboardByIdHandler: PlatformEffect = { value, callCtx, _ in
            guard let idExpr = value as? String else { return nil }
            let val = evaluate(idExpr, context: callCtx)
            guard case .string(let target) = val else { return nil }
            opApply(model, controller, ["op": "delete_artboard_by_id", "id": target])
            return nil
        }

        let docDuplicateArtboardHandler: PlatformEffect = { value, callCtx, _ in
            let idExpr: String
            var ox = 20.0
            var oy = 20.0
            // The artboards duplicated together, by the same offset.
            var among: [String] = []
            if let s = value as? String {
                idExpr = s
            } else if let m = value as? [String: Any] {
                idExpr = (m["id"] as? String) ?? ""
                if let s = m["offset_x"] as? String,
                   case .number(let n) = evaluate(s, context: callCtx) { ox = n }
                if let s = m["offset_y"] as? String,
                   case .number(let n) = evaluate(s, context: callCtx) { oy = n }
                if let s = m["among"] as? String,
                   case .list(let ids) = evaluate(s, context: callCtx) {
                    among = ids.compactMap { $0.value as? String }
                }
            } else {
                return nil
            }
            let idVal = evaluate(idExpr, context: callCtx)
            guard case .string(let target) = idVal else { return nil }
            let doc = model.document
            // Resolve the source up front: a missing source short-circuits
            // BEFORE we mint, so a no-op duplicate journals nothing (matching
            // the opApply arm). VALUE-IN-OP: mint new_id + derive name HERE
            // (the ONLY mint / derive) and journal both as literals.
            guard doc.artboards.contains(where: { $0.id == target }) else { return nil }
            var existing = Set(doc.artboards.map(\.id))
            guard let newId = mintUniqueIds(1, existing: &existing,
                                            mint: { generateArtboardId() })?[0]
            else { return nil }
            // Judged on the document before the command: of two artboards
            // selected together, the second does not copy the first one's
            // copies. And an element that lies on two is copied once, so the
            // first of them brings the artwork of all.
            let before = model.documentBeforeTxn
            among = among.filter { id in before.artboards.contains { $0.id == id } }
            if !among.contains(target) { among = [target] }
            let artwork = among[0] == target ? artworkOnArtboards(before, ids: among) : []
            opApply(model, controller, [
                "op": "duplicate_artboard", "id": target, "new_id": newId,
                "name": nextArtboardName(doc.artboards),
                "offset_x": ox, "offset_y": oy,
                "artwork": artwork.sorted { $0.lexicographicallyPrecedes($1) },
            ])
            return nil
        }

        let docSetArtboardFieldHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any] else { return nil }
            let idExpr = (spec["id"] as? String) ?? ""
            guard let field = spec["field"] as? String else { return nil }
            let idVal = evaluate(idExpr, context: callCtx)
            guard case .string(let target) = idVal else { return nil }
            let val: Value
            if let s = spec["value"] as? String {
                val = evaluate(s, context: callCtx)
            } else if let b = jsonBool(spec["value"]) {
                val = .bool(b)
            } else if let n = jsonNumber(spec["value"]) {
                val = .number(n)
            } else {
                return nil
            }
            guard var literal = opLiteral(val) else { return nil }
            // A text is cut after so many characters, counted as Rust's `chars`.
            if let text = literal as? String, let n = jsonNumber(spec["max_length"]) {
                literal = String(String.UnicodeScalarView(text.unicodeScalars.prefix(Int(n))))
            }
            opApply(model, controller, [
                "op": "set_artboard_field", "id": target,
                "field": field, "value": literal,
            ])
            return nil
        }

        let docSetArtboardOptionsFieldHandler: PlatformEffect = { value, callCtx, _ in
            guard let spec = value as? [String: Any],
                  let field = spec["field"] as? String else { return nil }
            let val: Value
            if let s = spec["value"] as? String {
                val = evaluate(s, context: callCtx)
            } else if let b = jsonBool(spec["value"]) {
                val = .bool(b)
            } else {
                return nil
            }
            guard let literal = opLiteral(val) else { return nil }
            opApply(model, controller, [
                "op": "set_artboard_options_field", "field": field, "value": literal,
            ])
            return nil
        }

        // The eight print-config field setters (PRINT.md §1–§6) — OP_LOG.md §9
        // Phase P1. Each evaluates its YAML `value` expr to a RESOLVED literal,
        // builds a `{op, field, value[, index]}` op JSON, and routes through the
        // SHARED `opApply` dispatcher (which calls `applyPrintConfigField`, the
        // SAME field-match + type-coerce + setDocument body the per-field
        // switches drove before P1). Routing through `opApply` JOURNALS the edit
        // as a real op so it replays byte-identically (checkpoint_equivalence).
        // `set_output_ink_field` also carries an `index`; a missing index on the
        // ink verb skips (preserving the old early-return). A type mismatch /
        // unknown field is a no-op inside `opApply` that journals nothing.
        // Factory: one closure per print-config verb, all sharing this body.
        func printConfigHandler(_ verb: String) -> PlatformEffect {
            return { value, callCtx, _ in
                guard let spec = value as? [String: Any],
                      let field = spec["field"] as? String else { return nil }
                let val: Value
                if let s = spec["value"] as? String {
                    val = evaluate(s, context: callCtx)
                } else if let b = jsonBool(spec["value"]) {
                    val = .bool(b)
                } else if let n = jsonNumber(spec["value"]) {
                    val = .number(n)
                } else {
                    return nil
                }
                guard let literal = opLiteral(val) else { return nil }
                var op: [String: Any] = ["op": verb, "field": field, "value": literal]
                if verb == "set_output_ink_field" {
                    guard let indexNum = jsonInt(spec["index"]) else { return nil }
                    op["index"] = indexNum
                }
                opApply(model, controller, op)
                return nil
            }
        }
        let docSetDocumentSetupFieldHandler = printConfigHandler("set_document_setup_field")
        let docSetPrintPreferencesFieldHandler = printConfigHandler("set_print_preferences_field")
        let docSetMarksAndBleedFieldHandler = printConfigHandler("set_marks_and_bleed_field")
        let docSetOutputFieldHandler = printConfigHandler("set_output_field")
        let docSetOutputInkFieldHandler = printConfigHandler("set_output_ink_field")
        let docSetGraphicsFieldHandler = printConfigHandler("set_graphics_field")
        let docSetColorManagementFieldHandler = printConfigHandler("set_color_management_field")
        let docSetAdvancedFieldHandler = printConfigHandler("set_advanced_field")

        // geometry.export_pdf — PRINT.md §1B. Generates a PDF from the
        // current document and presents an NSSavePanel for the user to
        // pick the destination. filename_hint optional.
        let geometryExportPdfHandler: PlatformEffect = { value, _, _ in
            let spec = value as? [String: Any] ?? [:]
            let bytes = documentToPdf(model.document)
            let hint: String = (spec["filename_hint"] as? String).flatMap { $0.isEmpty ? nil : $0 }
                ?? pdfFilenameForModel(model)
            PdfExport.save(bytes, hint)
            return nil
        }

        // doc.move_artboards_up / _down — OP_LOG.md §9 Phase P2. Resolve the ids
        // list expr to literal strings, build a `{op, ids}` op, and route
        // through the SHARED `opApply` dispatcher (`apply_move_artboards_up/down`,
        // the SAME swap-with-neighbor-skipping-selected body the inline reorder
        // ran). A boundary no-op (top/bottom artboard) journals nothing.
        func moveArtboards(verb: String, idsExpr: String, callCtx: [String: Any]) {
            let val = evaluate(idsExpr, context: callCtx)
            guard case .list(let items) = val else { return }
            let ids = items.compactMap { $0.value as? String }
            opApply(model, controller, ["op": verb, "ids": ids])
        }

        let docMoveArtboardsUpHandler: PlatformEffect = { value, callCtx, _ in
            guard let idsExpr = value as? String else { return nil }
            moveArtboards(verb: "move_artboards_up", idsExpr: idsExpr, callCtx: callCtx)
            return nil
        }

        let docMoveArtboardsDownHandler: PlatformEffect = { value, callCtx, _ in
            guard let idsExpr = value as? String else { return nil }
            moveArtboards(verb: "move_artboards_down", idsExpr: idsExpr, callCtx: callCtx)
            return nil
        }

        // One artboard for each element that ``convertibleToArtboards`` names, then
        // those elements are deleted, the last first so that the paths of the
        // others stay. One op each. Rust's `artboard_effects::convert`.
        let docConvertToArtboardsHandler: PlatformEffect = { _, _, _ in
            let found = convertibleToArtboards(model.document)
            for (_, box) in found {
                var existing = Set(model.document.artboards.map(\.id))
                guard let id = mintUniqueIds(1, existing: &existing, mint: { generateArtboardId() })?[0] else { return nil }
                opApply(model, controller, ["op": "create_artboard", "id": id, "fields": [
                    "name": nextArtboardName(model.document.artboards),
                    "x": box.x, "y": box.y, "width": box.width, "height": box.height] as [String: Any]])
            }
            for (path, _) in found.reversed() { opApply(model, controller, ["op": "delete_at", "path": path]) }
            return nil
        }

        var platformEffects: [String: PlatformEffect] = [
            "snapshot": snapshotHandler,
            "doc.set": docSetHandler,
            "doc.delete_at": docDeleteAtHandler,
            "doc.clone_at": docCloneAtHandler,
            "doc.insert_after": docInsertAfterHandler,
            "doc.insert_at": docInsertAtHandler,
            "doc.create_layer": docCreateLayerHandler,
            "doc.wrap_in_layer": docWrapInLayerHandler,
            "doc.wrap_in_group": docWrapInGroupHandler,
            "doc.unpack_group_at": docUnpackGroupAtHandler,
            "doc.create_artboard": docCreateArtboardHandler,
            "doc.delete_artboard_by_id": docDeleteArtboardByIdHandler,
            "doc.duplicate_artboard": docDuplicateArtboardHandler,
            "doc.set_artboard_field": docSetArtboardFieldHandler,
            "doc.set_artboard_options_field": docSetArtboardOptionsFieldHandler,
            "doc.set_document_setup_field": docSetDocumentSetupFieldHandler,
            "doc.set_print_preferences_field": docSetPrintPreferencesFieldHandler,
            "doc.set_marks_and_bleed_field": docSetMarksAndBleedFieldHandler,
            "doc.set_output_field": docSetOutputFieldHandler,
            "doc.set_output_ink_field": docSetOutputInkFieldHandler,
            "doc.set_graphics_field": docSetGraphicsFieldHandler,
            "doc.set_color_management_field": docSetColorManagementFieldHandler,
            "doc.set_advanced_field": docSetAdvancedFieldHandler,
            "doc.move_artboards_up": docMoveArtboardsUpHandler,
            "doc.move_artboards_down": docMoveArtboardsDownHandler,
            "doc.convert_to_artboards": docConvertToArtboardsHandler,
            "doc.delete_selection": docDeleteSelectionHandler,
            "doc.op": docOpHandler,
            "doc.make_instance": docMakeInstanceHandler,
            "doc.paste": docPasteHandler,
            "doc.place_instance": docPlaceInstanceHandler,
            "doc.new_symbol": docNewSymbolHandler,
            "doc.place_concept_instance": docPlaceConceptInstanceHandler,
            "doc.set_concept_param": docSetConceptParamHandler,
            "doc.promote_to_concept": docPromoteToConceptHandler,
            "doc.promote_to_gradient": docPromoteToGradientHandler,
            "doc.demote_to_solid": docDemoteToSolidHandler,
            "doc.apply_concept_operation": docApplyConceptOperationHandler,
            "doc.delete_symbol": docDeleteSymbolHandler,
            "doc.redefine_symbol": docRedefineSymbolHandler,
            "doc.duplicate_symbol": docDuplicateSymbolHandler,
            "doc.detach_instances": docDetachInstancesHandler,
            "doc.outline_stroke": docOutlineStrokeHandler,
            "doc.copy_selection_to_clipboard": docCopySelectionToClipboardHandler,
            "doc.revert": docRevertHandler,
            "make_compound_shape": makeCompoundShapeHandler,
            "geometry.export_pdf": geometryExportPdfHandler,
            "list_push": listPushHandler,
            "pop": popHandler,
            // A `set:` write of fill_color / stroke_color has to LEAVE the
            // store: it is an app-level fact whose home is the model
            // (`model.defaultFill` / `defaultStroke`, plus the selection).
            // `runEffects` fires this hook for exactly those keys, and the
            // panel-body dispatcher has always registered it (via
            // `alignPlatformEffects`) — but this dispatcher, the GENERIC one
            // behind the menu commands, the dialog footers, the Artboards panel
            // and the `--test-fifo action <name>` channel, did not. So
            // `set_fill_none` / `set_stroke_none` / `set_active_color` reached
            // the store and stopped there: the document kept its old paint and
            // the panels kept reading it, while the store alone disagreed
            // (CPTRIAGE, found by the fill_stroke_none action fixture). Same
            // closure `alignPlatformEffects` installs, so the two dispatchers
            // now answer a colour write identically.
            "apply_active_color": { write, _, _ in
                if let write = write as? ColorWrite {
                    applyActiveColorWrite(model: model, write: write)
                }
                return nil
            },
        ]
        // Align panel operations (ALIGN.md). Each fires a same-named platform
        // effect (actions.yaml: effects [snapshot, {align_left: true}]); the
        // handler bakes the translations into raw coords via applyAlignOperation
        // (elem.translated), mirroring Rust and the live alignPlatformEffects.
        for op in ["align_left", "align_horizontal_center", "align_right",
                   "align_top", "align_vertical_center", "align_bottom",
                   "distribute_left", "distribute_horizontal_center", "distribute_right",
                   "distribute_top", "distribute_vertical_center", "distribute_bottom",
                   "distribute_vertical_spacing", "distribute_horizontal_spacing"] {
            platformEffects[op] = { _, _, store in
                applyAlignOperation(model: model, store: store, op: op)
                return nil
            }
        }
        // EVERY key the panel's table (`alignPlatformEffects`) registers is
        // reachable from this route too; a key this table already defines keeps
        // its own handler. This route serves the menu and keyboard
        // (``ViewActions``), the test FIFO (the Mac's level-2 action channel),
        // the dialogs and the action corpus, and it used to restate the panel
        // table's keys BY HAND. Each one it missed was a verb skipped by
        // `runEffects` without a word here while the same verb worked from its
        // panel. Measured on 2026-10-10 by the action corpus:
        //   * nine of the thirteen boolean ops, Release / Expand Compound Shape
        //     and Repeat (`boolean.json`), and the four it did have ignored the
        //     Boolean Options precision;
        //   * `notify_panel_state_changed`, so a Stroke panel verb (cap, join,
        //     dashed) wrote the panel and never reached the selection
        //     (`stroke_actions.json`) -- the CAPREACH defect, fixed in the
        //     panel's table on 2026-08-05 and never in this one.
        // Rust has one effect match for both routes; this overlay is the one
        // table this port can have without moving every handler.
        for (key, handler) in alignPlatformEffects(model: model)
            where platformEffects[key] == nil {
            platformEffects[key] = handler
        }
        // VIEW-STATE effects (VIEWSEED). actions.yaml's six View verbs —
        // zoom_in, zoom_out, zoom_to_actual_size, fit_in_window,
        // fit_active_artboard, fit_all_artboards — declare `doc.zoom.*`
        // effects, and this generic dispatcher had NO handler registered for
        // any of them, so every one of those actions was a SILENT NO-OP here:
        // `runEffects` skips an unknown effect key without complaint. The
        // handlers exist and are correct — they live in the tool-runtime table
        // (``buildYamlToolEffects``), which YamlTool registers for canvas
        // gestures — so the Zoom tool's click could zoom while the same verb
        // dispatched as an ACTION could not. Rust has no such split: one
        // `run_yaml_effect` match serves both its tool and its action dispatch.
        //
        // Only the view keys are lifted across, not the whole tool table:
        // these effects touch view state alone (zoomLevel / viewOffsetX /
        // viewOffsetY on Model), never document content, so they cannot
        // interact with the doc.* handlers above. Measured by the
        // `view_state.json` action fixtures, which seed a non-identity view
        // and pin the resulting triple; without this registration all thirteen
        // vectors leave the seeded view exactly as they found it. As of
        // 2026-07-27 this is also the MENU AND KEYBOARD path (``ViewActions``),
        // not only the corpus's.
        let toolViewEffects = buildYamlToolEffects(model: model)
        for key in ["doc.zoom.apply", "doc.zoom.set", "doc.zoom.set_full",
                    "doc.zoom.scrubby", "doc.zoom.fit_rect",
                    "doc.zoom.fit_marquee", "doc.zoom.fit_elements",
                    "doc.zoom.fit_all_artboards", "doc.zoom.fit_selection",
                    "doc.pan.apply"] {
            guard let handler = toolViewEffects[key] else {
                assertionFailure("view effect '\(key)' vanished from the tool table")
                continue
            }
            platformEffects[key] = handler
        }
        // EVERY OTHER TOOL-TABLE EFFECT, where this table has none (2026-10-16).
        // Lifting by key left every key nobody named a SILENT NO-OP here:
        // `doc.set_attr_on_selection` (Apply / Remove Brush), `doc.snapshot`,
        // and the Scale, Rotate and Shear dialogs' `doc.{scale,rotate,shear}.apply`
        // with `doc.preview.{restore,clear}`, so those five dialog OKs and the
        // brush apply changed nothing on the Mac while Rust ran them. Measured by
        // `brush_actions.json` and `transform_options_actions.json`. Rust has one
        // effect match for tools and actions; this makes the action table a
        // superset of the tool table, and this table's own handlers still win.
        for (key, handler) in toolViewEffects where platformEffects[key] == nil {
            platformEffects[key] = handler
        }
        if onCloseDialog != nil {
            platformEffects["close_dialog"] = closeDialogHandler
        }
        // `layout: {op: <verb>, <field>: <expr>, ...}`: one verb of the shared
        // layout-op runtime (`layoutApply`), handed to the caller that holds a
        // pane layout (the Model holds none). `op` is the literal verb; every
        // other string is an expression (`kind: param.pane`). Mirrors Rust's
        // `run_yaml_effect` `layout` arm.
        if let onLayoutOp {
            platformEffects["layout"] = { value, callCtx, _ in
                guard let spec = value as? [String: Any] else { return nil }
                var op: [String: Any] = [:]
                for (k, v) in spec {
                    if k != "op", let expr = v as? String {
                        op[k] = evaluate(expr, context: callCtx).toAny() ?? NSNull()
                    } else {
                        op[k] = v
                    }
                }
                onLayoutOp(op)
                return nil
            }
        }

        return platformEffects
    }

    #if DEBUG
    /// TEST SEAM (OP_LOG.md §9 production-route proofs). Run an arbitrary
    /// `effects` list through the SAME LayersPanel platform-effect registry +
    /// `nameTxn` path the production ``dispatchYamlAction`` uses, so a
    /// production-route test drives the REAL handlers (not a hand-rolled copy).
    /// `ctx` defaults to empty; pass `params` for actions that read `param.*`.
    static func runEffectsForTest(
        actionName: String, effects: [Any], model: Model,
        params: [String: Any] = [:]
    ) {
        let ws = WorkspaceData.load()
        let ctx: [String: Any] = ["param": params]
        runLayersPanelEffects(effects, actionName: actionName, ctx: ctx,
                              model: model,
                              actions: ws?.data["actions"] as? [String: Any],
                              dialogs: ws?.data["dialogs"] as? [String: Any],
                              onCloseDialog: nil)
    }
    #endif
}
