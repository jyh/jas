/// Unified panel menu lookup functions.
///
/// Each panel kind delegates to its own module for menu items, dispatch,
/// and checked-state queries. Labels are read from the workspace YAML
/// `summary:` field of the panel's content spec.

import Foundation

/// Build a panel's hamburger menu from the compiled workspace bundle
/// (the panel YAML `menu:` array) rather than a hand-written native
/// list. The YAML is the single source of truth (review #15); each
/// panel's `menuItems()` now delegates here.
///
/// Mirrors the Rust reference `panel_menu::menu_items_from_yaml`:
/// a bare `separator` string becomes ``PanelMenuItem/separator``; an
/// entry with a `checked` / `checked_when` expression becomes a
/// ``PanelMenuItem/toggle`` (or a ``PanelMenuItem/radio`` when its
/// action recurs across the menu); everything else — plain actions,
/// dynamic library submenus (which carry an explicit `action:`), and
/// disabled placeholders (no `action:`) — becomes a
/// ``PanelMenuItem/action``.
///
/// A radio group is a set of entries that share one YAML `action`
/// (e.g. every `set_color_panel_mode` row). The YAML carries no
/// explicit `group:` key — sameness of the action *is* the grouping —
/// so we count action occurrences to tell a one-off checkbox apart
/// from a mutually-exclusive radio member, and fold each member's
/// `params` values into its command (`set_color_panel_mode:rgb`) so
/// the no-params menu dispatch stays able to distinguish them.
public func menuItemsFromYaml(_ contentId: String) -> [PanelMenuItem] {
    guard let ws = WorkspaceData.load() else { return [] }
    return menuItems(fromRaw: ws.panelMenuRaw(contentId))
}

/// The builder behind ``menuItemsFromYaml``, over a panel's raw `menu:` array.
/// An entry that declares `items_from` becomes ``PanelMenuItem/submenu``,
/// carrying the mapping for evaluation when the menu opens (the 2026-10-28
/// brush-library design, A.2); a `type: submenu` entry without one stays a
/// disabled action, as before.
func menuItems(fromRaw menu: [Any]) -> [PanelMenuItem] {
    // Count action occurrences: an action that recurs marks a radio
    // group; a one-off action with a `checked` expr is a plain toggle.
    var actionCounts: [String: Int] = [:]
    for entry in menu {
        if let obj = entry as? [String: Any],
           let action = obj["action"] as? String {
            actionCounts[action, default: 0] += 1
        }
    }

    var items: [PanelMenuItem] = []
    for entry in menu {
        // A bare `separator` YAML item compiles to the string "separator".
        if let s = entry as? String, s == "separator" {
            items.append(.separator)
            continue
        }
        guard let obj = entry as? [String: Any],
              let label = obj["label"] as? String else { continue }
        if let spec = obj["items_from"] as? [String: Any] {
            items.append(.submenu(label: label, spec: spec))
            continue
        }
        let action = obj["action"] as? String
        // A radio-group member is one whose `action` recurs across the
        // menu (grouping is by action sameness, not an explicit key).
        let isRadioMember = action.map { (actionCounts[$0] ?? 0) > 1 } ?? false

        // Radio members share one action, so fold their `params` values
        // into the command to keep them distinguishable when the menu
        // view dispatches the bare command with no params. Every other
        // entry keeps its action verbatim — folding params there would
        // corrupt single-action commands like `close_panel`
        // (params: { panel: color }).
        let command: String = isRadioMember
            ? commandWithParams(obj)
            : (action ?? "")

        // A `checked_when:` expression marks a stateful
        // item: a radio member, or a standalone checkbox (toggle).
        let hasChecked = obj["checked_when"] != nil
        if hasChecked && isRadioMember {
            items.append(.radio(label: label, command: command, group: action ?? ""))
        } else if hasChecked {
            items.append(.toggle(label: label, command: command))
        } else {
            // Plain actions, dynamic submenus (`type: submenu`, which
            // carry an explicit `action:` so the menu view's special
            // case fires), and disabled placeholders (no `action:`,
            // gated off by the panel's enabled state) all surface as
            // actions.
            items.append(.action(label: label, command: command))
        }
    }
    return items
}

/// Build the runtime command for a menu entry: the `action` string
/// with any `params` values appended as `:value` segments (in the
/// compiled JSON's param order). Entries with no action produce an
/// empty command (disabled placeholders). Lets several radio members
/// share one YAML `action` yet dispatch to distinct native commands
/// without threading params through the menu view.
///
/// Mirrors the Rust reference `panel_menu::command_with_params`.
func commandWithParams(_ obj: [String: Any]) -> String {
    var cmd = (obj["action"] as? String) ?? ""
    if let params = obj["params"] as? [String: Any] {
        // Preserve insertion order from the compiled JSON. JSONSerialization
        // hands back an unordered dictionary, so recover the declared key
        // order from the canonical `params` ordering when there is more
        // than one — single-param entries (the common radio case:
        // `mode`, `size`, `cap`, `join`) are order-insensitive.
        for v in params.values {
            let seg: String
            if let s = v as? String { seg = s }
            else if let b = jsonBool(v) { seg = b ? "true" : "false" }
            else if let n = v as? NSNumber, jsonNumber(n) != nil { seg = n.stringValue }
            else { seg = "\(v)" }
            cmd += ":" + seg
        }
    }
    return cmd
}

/// Human-readable label for a panel kind, read from the workspace YAML
/// `summary:` field of the panel's content spec.
public func panelLabel(_ kind: PanelKind) -> String {
    let contentId = panelKindToContentId(kind)
    if let summary = WorkspaceData.load()?.panel(contentId)?["summary"] as? String {
        return summary
    }
    return contentId.replacingOccurrences(of: "_panel_content", with: "")
}

/// Menu items for a panel kind.
public func panelMenu(_ kind: PanelKind) -> [PanelMenuItem] {
    switch kind {
    case .layers: return LayersPanel.menuItems()
    case .color: return ColorPanel.menuItems()
    case .swatches: return SwatchesPanel.menuItems()
    case .stroke: return StrokePanel.menuItems()
    case .properties: return PropertiesPanel.menuItems()
    case .character: return CharacterPanel.menuItems()
    case .paragraph: return ParagraphPanel.menuItems()
    case .artboards: return ArtboardsPanel.menuItems()
    case .align: return AlignPanel.menuItems()
    case .boolean: return BooleanPanel.menuItems()
    case .opacity: return OpacityPanel.menuItems()
    case .magicWand: return MagicWandPanel.menuItems()
    case .symbols: return SymbolsPanel.menuItems()
    case .brushes: return BrushesPanel.menuItems()
    // Gradient / Concepts have no native panel module: their menu is the
    // bundle's, as it is for every other panel. Until 2026-09-26 this arm
    // returned nothing, so both menus were empty although the bundle declares
    // them (Concepts' Place Instance, each panel's Close).
    case .gradient: return menuItemsFromYaml("gradient_panel_content")
    case .concepts: return ConceptsPanel.menuItems()
    }
}

/// A panel-menu label as the menu shows it: its `{{expr}}` regions evaluated
/// against the panel menu's own context (``panelMenuContext``), the context
/// its `enabled_when` and `checked_when` read, as the shared walk
/// (`MenuState.menuState`) does. The Layers panel's toggle-all rows read the
/// `active_document.any_layer_*` facts. No native table restates a label.
public func panelMenuLabel(_ kind: PanelKind, label: String,
                           layout: WorkspaceLayout, model: Model?) -> String {
    guard label.contains("{{") else { return label }
    let ctx = panelMenuContext(panelKindToContentId(kind), layout: layout, model: model)
    return evaluateText(label, context: ctx)
}

/// Dispatch a menu command for a panel kind.
///
/// The panel whose menu it is becomes the ACTIVE panel first, so an action
/// reading `panel.*` reads THIS panel's state. The active panel is otherwise
/// whichever panel rendered last (``DockPanelView`` sets it on every render),
/// and the Brushes menu's Delete read the Layers panel's
/// `panel.selected_library` and did nothing. The engine's panel door makes the
/// event's panel active the same way.
public func panelDispatch(_ kind: PanelKind, cmd: String, addr: PanelAddr, layout: inout WorkspaceLayout, model: Model? = nil) {
    if let store = model?.stateStore {
        let pid = panelKindToContentId(kind)
        if !store.hasPanel(pid) {
            store.initPanel(pid, defaults: WorkspaceData.load()?.panelStateDefaults(pid) ?? [:])
        }
        store.setActivePanel(pid)
    }
    switch kind {
    case .layers: LayersPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .color: ColorPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .swatches: SwatchesPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .stroke: StrokePanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .properties: PropertiesPanel.dispatch(cmd, addr: addr, layout: &layout)
    // Character: Close is the layout's; every other row runs its actions.yaml
    // entry in the panel's scope, as the engine and the web do (row 174).
    case .character:
        if cmd == "close_panel" { layoutApply(&layout, opClosePanel(addr)) }
        else { panelDispatchRow(.character, action: cmd, params: [:], model: model) }
    case .paragraph: ParagraphPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .artboards: ArtboardsPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .align: AlignPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .boolean: BooleanPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .opacity: OpacityPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .magicWand: MagicWandPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .symbols: SymbolsPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .brushes: BrushesPanel.dispatch(cmd, addr: addr, layout: &layout, model: model)
    case .concepts: ConceptsPanel.menuDispatch(cmd, addr: addr, layout: &layout, model: model)
    // Gradient: Close is the layout's; every other row runs its YAML action
    // in the panel's scope (Save Gradient Library, design 2026-11-17 §2).
    // Until then its other rows were disabled placeholders and Close was the
    // whole dispatch. No Gradient row is a radio, so nothing is folded.
    case .gradient:
        if cmd == "close_panel" { layoutApply(&layout, opClosePanel(addr)) }
        else { panelDispatchRow(.gradient, action: cmd, params: [:], model: model) }
    }
    // Publish the write (row 220). The panel body redraws on the model's
    // objectWillChange; a row whose write changes no document (Artboards'
    // Duplicate with nothing selected still sets `rearrange_dirty`, the
    // Rearrange badge) published nothing, and the badge waited for an
    // unrelated redraw. Every other panel-action route bumps after its write.
    model?.panelStateVersion &+= 1
}

/// The panel, submenu label and `items_from` spec of the menu item an
/// `open_menu` effect named by its declared `id` (``StateStore/pendingMenu``),
/// or nil when no panel menu declares an `items_from` item with that id. Every
/// panel kind is searched, the toggle-only ones (Brushes, Gradient, Concepts)
/// included, which ``PanelKind/all`` leaves out. Rust's twin is
/// `panel_menu::menu_request_target`, which also needs the panel's address.
public func panelMenuRequest(_ id: String) -> (kind: PanelKind, label: String, spec: [String: Any])? {
    guard !id.isEmpty, let ws = WorkspaceData.load() else { return nil }
    for kind in PanelKind.all + [.brushes, .gradient, .concepts] {
        // `panelMenuRaw`: the raw array, separators included (a cast of the
        // whole array to objects reads `[]` for any menu with a separator).
        for entry in ws.panelMenuRaw(panelKindToContentId(kind)) {
            guard let obj = entry as? [String: Any], obj["id"] as? String == id,
                  let spec = obj["items_from"] as? [String: Any],
                  let label = obj["label"] as? String else { continue }
            return (kind, label, spec)
        }
    }
    return nil
}

/// The rows of a panel's `items_from` submenu, evaluated now in the panel
/// menu's own context (``panelMenuContext``), so a menu opened again reads
/// the store as it is then.
public func panelSubmenuRows(_ kind: PanelKind, spec: [String: Any],
                             layout: WorkspaceLayout, model: Model? = nil) -> [MenuState.ItemsFromRow] {
    let ctx = panelMenuContext(panelKindToContentId(kind), layout: layout, model: model)
    return MenuState.itemsFromEntries(spec, ctx)
}

/// Run one selected `items_from` row: its YAML action with its evaluated
/// params. The row carries its params, so nothing is folded into a command
/// string and split back off (``commandWithParams``). A row with no action
/// runs nothing.
public func panelDispatchRow(_ kind: PanelKind, action: String, params: [String: Any],
                             addr: PanelAddr, layout: inout WorkspaceLayout, model: Model? = nil) {
    panelDispatchRow(kind, action: action, params: params, model: model)
}

/// ``panelDispatchRow(_:action:params:addr:layout:model:)`` for a caller that
/// holds no panel address: a row popped up by an `open_menu` request. The row
/// runs in its panel's store scope, which needs neither.
public func panelDispatchRow(_ kind: PanelKind, action: String, params: [String: Any], model: Model?) {
    guard !action.isEmpty, let model = model else { return }
    let pid = panelKindToContentId(kind)
    if !model.stateStore.hasPanel(pid) {
        model.stateStore.initPanel(pid, defaults: WorkspaceData.load()?.panelStateDefaults(pid) ?? [:])
    }
    model.stateStore.setActivePanel(pid)
    // The Gradient menu's transforms read `panel.stops`, which the action
    // runner takes from the STORE, while ``gradientPanelLiveOverrides`` lays
    // the selection's gradient over the panel only for the dock. Lay it over
    // the store too, so Reverse Gradient reverses the gradient the panel draws
    // (row 147; the engine's `panel_scope::sync_gradient_state`). Not while
    // the slider's press snapshot stands: then the store's stops ARE the preview.
    if pid == "gradient_panel_content" {
        // A released press leaves NSNull, as the slider's own reader allows.
        let held = model.stateStore.getPanel(pid, "stops__press")
        if held == nil || held is NSNull {
            for (k, v) in gradientPanelLiveOverrides(model: model) { model.stateStore.setPanel(pid, k, v) }
        }
    }
    // The Character menu's toggles negate `panel.<key>`, read from the STORE,
    // whose sibling a toggle never clears: after All Caps then Small Caps the
    // next All Caps wrote `not true`, a dead click (STATUS-flask §944). Lay
    // the selection over the store first (the engine's
    // `panel_scope::sync_character_state`).
    if pid == "character_panel_content", let live = characterPanelLiveOverrides(model: model) {
        // A blank field has nothing to lay over the store's number.
        for (k, v) in live where !(v is NSNull) { model.stateStore.setPanel(pid, k, v) }
    }
    runYamlActionByName(action, params: params, model: model)
}

/// Query whether a toggle/radio command is checked for a panel kind.
///
/// ONE path for every panel: the panel's bundle menu entry is looked up by
/// its runtime command, its `checked_when:` predicate is
/// evaluated against the panel's context, and that is the answer. The
/// fourteen per-panel native hooks this replaced are gone — with them went
/// `BrushesPanel`'s hand-written `arr.contains { ($0 as? String) == v }`,
/// which was the ONLY place five of the Brushes panel's check marks worked
/// (jas_dioxus answered `false` for all of them): the same YAML predicate,
/// two different answers, which is precisely what the prime directive
/// forbids.
///
/// `model` stays optional so legacy call sites without one still work; a
/// panel whose live state is in the shared store then falls back to the
/// bundle's declared defaults.
///
/// Mirrors the Rust `panels::panel_is_checked`.
public func panelIsChecked(_ kind: PanelKind, cmd: String,
                           layout: WorkspaceLayout, model: Model? = nil) -> Bool {
    let contentId = panelKindToContentId(kind)
    let ctx = panelMenuContext(contentId, layout: layout, model: model)
    return panelMenuIsChecked(contentId, cmd, ctx: ctx)
}

/// The `checked_when:` predicate of the panel-menu entry
/// whose runtime command is `cmd`, or nil when there is no such entry or it
/// declares no predicate.
///
/// The command is matched with the SAME fold `menuItemsFromYaml` applies
/// (`commandWithParams` for radio members, the bare action otherwise), so a
/// caller holding a `PanelMenuItem`'s command can always find its own entry.
///
/// One spelling: `checked_when:`, the only key the shared `MenuState` walk
/// evaluates. `{align,character,paragraph}.yaml` once wrote `checked:` and
/// this function read both; the YAML is canonical now and
/// `test_panel_menu_state.py` refuses the alias.
///
/// Mirrors the Rust `panel_menu::checked_expr`.
public func panelMenuCheckedExpr(_ contentId: String, _ cmd: String) -> String? {
    guard !cmd.isEmpty, let ws = WorkspaceData.load() else { return nil }
    let menu = ws.panelMenuRaw(contentId)
    var actionCounts: [String: Int] = [:]
    for entry in menu {
        if let obj = entry as? [String: Any],
           let action = obj["action"] as? String {
            actionCounts[action, default: 0] += 1
        }
    }
    for entry in menu {
        guard let obj = entry as? [String: Any] else { continue }
        let action = obj["action"] as? String
        let isRadioMember = action.map { (actionCounts[$0] ?? 0) > 1 } ?? false
        let entryCmd = isRadioMember ? commandWithParams(obj) : (action ?? "")
        guard entryCmd == cmd else { continue }
        let expr = obj["checked_when"] as? String
        guard let expr = expr, !expr.isEmpty else { return nil }
        return expr
    }
    return nil
}

/// Whether the panel-menu entry for `cmd` is checked, evaluating its bundle
/// predicate against `ctx` through the SHARED menu-state evaluator.
///
/// An entry with no predicate — and a command that names no entry — is not
/// checked, matching `MenuState`'s `checked: NSNull()` for an item with no
/// `checked_when`.
public func panelMenuIsChecked(_ contentId: String, _ cmd: String,
                               ctx: [String: Any]) -> Bool {
    guard let expr = panelMenuCheckedExpr(contentId, cmd) else { return false }
    return MenuState.evalBool(expr, ctx)
}

/// Build the expression context a panel's menu predicates are evaluated
/// against: the panel's own state table as `panel`, the `preferences` tier the
/// bundle ships, the live `state` scope, the `active_document` view and the
/// OPACITY.md selection predicates at top level — the namespaces the bundle's
/// panel-menu `enabled_when` / `checked_when` rows read, censused by
/// `everyPanelMenuPredicateReadIsPublishedToTheMenuContext`.
///
/// `panel` starts from the bundle's declared state defaults, is overlaid with
/// the shared panel store (where most of this app's panel state actually
/// lives), then with the handful of values this app keeps on
/// `WorkspaceLayout` and on the `Model` instead. Those overlays are the whole
/// of what the deleted native hooks encoded — a statement about STORAGE, not
/// about menus.
///
/// The other three namespaces come from the SAME builders the panel BODY
/// renders against (`DockPanelView.buildPanelCtx`), so a predicate reads one
/// fact one way whether it sits in the hamburger menu or in a widget's
/// `bind:`. Until they were added the menu context published `panel` and
/// `preferences` alone, and every `enabled_when` naming `state.`,
/// `active_document.` or `selection_has_mask` read null — invisible while
/// `panelIsEnabled` never consulted the YAML.
///
/// Mirrors the Rust `panel_menu::panel_menu_ctx`.
public func panelMenuContext(_ contentId: String, layout: WorkspaceLayout,
                             model: Model?) -> [String: Any] {
    let ws = WorkspaceData.load()
    var panel: [String: Any] = ws?.panelStateDefaults(contentId) ?? [:]
    if let store = model?.stateStore, store.hasPanel(contentId) {
        for (k, v) in store.getPanelState(contentId) { panel[k] = v }
    }
    for (k, v) in layoutHeldPanelState(contentId, layout: layout) { panel[k] = v }
    for (k, v) in modelHeldPanelState(contentId, model: model) { panel[k] = v }
    // A menu asks what its body shows (``shownPanelState``), or it checks All
    // Caps beside Small Caps and the last paragraph's Hanging Punctuation.
    for (k, v) in shownPanelState(contentId, model: model) { panel[k] = v }
    var ctx: [String: Any] = ["panel": panel]
    // The data namespace, read from the store the library effects write, so an
    // `items_from` source such as `keys(data.brush_libraries)` lists what is
    // there when the menu opens (the 2026-10-28 brush-library design, A.2).
    // Without a model it falls back to the bundle's libraries.
    var data = (model?.stateStore.getDataPath("") as? [String: Any])
        ?? ["brush_libraries": ws?.brushLibraries() ?? [:]] as [String: Any]
    // The swatch libraries are app-global on the Mac (`model.swatchLibraries`),
    // not in the store, so `keys(data.swatch_libraries)` (Open Swatch Library,
    // design §3.4) reads them from there, as the panel body does.
    if let model = model { data["swatch_libraries"] = model.swatchLibraries.libs }
    // The app tier (``AppGradientLibraries``, design 2026-11-17 §1); the
    // bundle's without a model.
    if let model = model { data["gradient_libraries"] = model.gradientLibraries.libs }
    else if data["gradient_libraries"] == nil, let g = ws?.data["gradient_libraries"] { data["gradient_libraries"] = g }
    ctx["data"] = data
    ctx["preferences"] = Preferences.current() ?? [:]
    if let ws = ws {
        ctx["state"] = buildLiveStateMap(ws: ws, model: model)
    } else {
        ctx["state"] = [:] as [String: Any]
    }
    ctx["active_document"] = buildActiveDocumentView(
        model: model,
        layersPanelSelection: layersPanelSelection(model: model),
        artboardsPanelSelection: artboardsPanelSelection(model: model)
    )
    // What the system lends (`runtime_contexts.yaml`).
    ctx["host"] = ["picks_screen_color": true]
    // `selection_has_mask` and its siblings sit at TOP level, as the body's
    // context places them, so `enabled_when: "!selection_has_mask"` reads the
    // same key from both surfaces.
    for (k, v) in buildSelectionPredicates(model: model) { ctx[k] = v }
    return ctx
}

/// The layers-panel TREE selection, as paths, read from the shared store
/// under the key layers.yaml declares (`panel.layers_panel_selection`, content
/// `layers_panel_content` — the ONE name for it since 2026-09-05; the panel's
/// file alone had spelled it `panel_selection`).
///
/// `TreeViewContent` reads and writes the selection here (since 2026-10-28; it
/// was view-lived `@State` mirrored one way before that). Before the mirror
/// existed nothing outside that view could read it, so
/// `active_document.layers_panel_selection_count` was 0 in every context this
/// app built. One store value for the tree, the keys and the menus now.
func layersPanelSelection(model: Model?) -> [[Int]] {
    guard let store = model?.stateStore,
          let raw = store.getPanel("layers_panel_content", "layers_panel_selection") as? [Any]
    else { return [] }
    return raw.compactMap(layersStoredPath)
}

/// Of the selected rows `selection`, those that the panel's search and type
/// filter leave showing (`layersSelectionShowing`).
func layersShowing(_ model: Model, _ selection: [[Int]]) -> [[Int]] {
    let read = { (key: String) in model.stateStore.getPanel("layers_panel_content", key) }
    return layersSelectionShowing(model.document.layers, selection: selection,
                                  query: read("search_query") as? String ?? "",
                                  checked: Set((read("type_filter") as? [Any] ?? []).compactMap { $0 as? String }))
}

/// One stored path: a `__path__` marker (the stored form, STATUS-jas item 38
/// step 3c, and what the YAML's own writes produce), or a bare list, still read.
private func layersStoredPath(_ entry: Any) -> [Int]? {
    let raw = (entry as? [String: Any])?["__path__"] ?? entry
    guard let arr = raw as? [Any] else { return nil }
    let ints = arr.compactMap { jsonInt($0) }
    return ints.count == arr.count ? ints : nil
}

/// Paths as the store holds them: sorted (a Set has no order and the YAML
/// indexes `[0]`) `__path__` markers, so a YAML `list_toggle` of `param.path`
/// compares like with like and finds the tree's entry.
private func layersPathMarkers(_ paths: Set<[Int]>) -> [[String: Any]] {
    paths.sorted(by: { $0.lexicographicallyPrecedes($1) }).map { ["__path__": $0] }
}

/// Write one key of the Layers panel's store, seeding the panel from the
/// workspace defaults first: the tree can draw before anything initialised it,
/// and `StateStore.setPanel` on an unknown panel would drop the write. Bumps
/// `panelStateVersion` so the views reading the store redraw.
private func setLayersPanelKey(model: Model, _ key: String, _ value: Any) {
    let store = model.stateStore
    if !store.hasPanel("layers_panel_content") {
        let defaults = WorkspaceData.load()?.panelStateDefaults("layers_panel_content") ?? [:]
        store.initPanel("layers_panel_content", defaults: defaults)
    }
    store.setPanel("layers_panel_content", key, value)
    model.panelStateVersion &+= 1
}

func setLayersPanelSelection(model: Model, _ paths: Set<[Int]>) {
    setLayersPanelKey(model: model, "layers_panel_selection", layersPathMarkers(paths))
}

/// The collapsed containers of the Layers tree (`panel.collapsed_paths`), the
/// list `toggle_element_twirl` and the Left/Right arrow rows toggle and
/// `tree_visible_rows` reads. A container not listed is expanded.
func layersCollapsedPaths(model: Model?) -> Set<[Int]> {
    guard let raw = model?.stateStore.getPanel("layers_panel_content", "collapsed_paths") as? [Any]
    else { return [] }
    return Set(raw.compactMap(layersStoredPath))
}

/// Row 78: the Layers reveal, run when the canvas selection CHANGES
/// (`Model.document`'s setter calls it): layers.yaml's "a selected element
/// inside a collapsed group auto-expands its ancestors" as actions.yaml's
/// `scroll_to_selected`, never a write from the tree's draw. With nothing
/// collapsed there is nothing to open, so the dispatch is skipped.
func revealLayersSelection(model: Model) {
    guard let raw = model.stateStore.getPanel("layers_panel_content", "collapsed_paths") as? [Any],
          !raw.isEmpty else { return }
    LayersPanel.dispatchYamlAction("scroll_to_selected", model: model, params: [:])
    // The panel write publishes nothing; the tree draws from the store.
    model.panelStateVersion &+= 1
}

func setLayersCollapsedPaths(model: Model, _ paths: Set<[Int]>) {
    setLayersPanelKey(model: model, "collapsed_paths", layersPathMarkers(paths))
}

/// The row being renamed inline (`panel.renaming_element`), or nil: written by
/// `rename_element` (F2, Enter, a double-click) and cleared to null by
/// `confirm_rename` / `cancel_rename`.
func layersRenamingPath(model: Model?) -> [Int]? {
    model?.stateStore.getPanel("layers_panel_content", "renaming_element").flatMap(layersStoredPath)
}

/// Stores the PLAIN list, as every YAML route (`rename_element` stores
/// `as_path(param.path).indices`) and the web do: `lp_name_edit`'s
/// `panel.renaming_element == node.path` is false on the `__path__` marker
/// (STATUS-flask §646; row 265: the tree's double-click stored the marker).
func setLayersRenamingPath(model: Model, _ path: [Int]?) {
    setLayersPanelKey(model: model, "renaming_element",
                      path.map { $0 as Any } ?? NSNull())
}

/// The artboards-panel selection ids (`artboards_panel_selection`). The short
/// spelling `"artboards"` is the canonical `artboards_panel_content` scope:
/// ``StateStore/panelContentId(_:)`` normalises it on every read and write.
func artboardsPanelSelection(model: Model?) -> [String] {
    (model?.stateStore.getPanel("artboards", "artboards_panel_selection") as? [String]) ?? []
}

/// The `panel.*` values this app keeps on the ``Model`` rather than in the
/// shared panel store, keyed exactly as the panel's YAML state table
/// declares them. One panel: the layers isolation stack, which the YAML
/// `list_push` / `list_pop` effects route to `model.layersIsolationStack`.
func modelHeldPanelState(_ contentId: String,
                                 model: Model?) -> [String: Any] {
    switch contentId {
    case "layers_panel_content":
        guard let m = model else { return [:] }
        return ["isolation_stack": m.layersIsolationStack]
    default:
        return [:]
    }
}

/// The `panel.*` fields that show the selection, or the paint in hand, and not
/// what the panel holds of its own: ``buildPanelBodyContext`` and
/// ``panelMenuContext`` both lay them over the stored panel, so a menu's checks
/// and its dimmed rows go by what the body draws (row 793: the Stroke menu
/// checked the panel's own cap beside a selected line with another, and the
/// Gradient menu offered Reverse Gradient on a solid fill). For display alone:
/// nothing here is written to the store or to the selection. The Rust apps'
/// twins are `build_live_panel_overrides` and `panel_scope::engine_scope`.
func shownPanelState(_ contentId: String, model: Model?) -> [String: Any] {
    guard let model else { return [:] }
    switch contentId {
    // The selected text's attributes; none, and the stored panel stands.
    case "character_panel_content": return characterPanelLiveOverrides(model: model) ?? [:]
    // `text_selected` and `area_text_selected` always, so that the `disabled`
    // binds of paragraph.yaml never read its declared `true`.
    case "paragraph_panel_content": return paragraphPanelLiveOverrides(model: model)
    // The active colour, so the sliders follow the selection.
    case "color_panel_content": return colorPanelLiveOverrides(model: model) ?? [:]
    case "stroke_panel_content": return strokePanelLiveOverrides(model: model)
    // `grad_dither_checkbox` negates what it reads (W2b-7), so over the stored
    // panel, as the web's dock and the engine lay it.
    case "gradient_panel_content": return gradientPanelLiveOverrides(model: model)
    // The box round the selection, in the document's space.
    case "properties_panel_content": return propertiesPanelLiveOverrides(model: model)
    // The selection's opacity and mode; none, and the stored panel stands.
    case "opacity_panel_content": return opacityPanelLiveOverrides(model: model)
    default: return [:]
    }
}

/// Write a declared `panel.*` key this app keeps on the MODEL (the writer
/// beside ``modelHeldPanelState``, one map for both directions). Returns false
/// for a key the model does not hold, which then belongs to the store.
/// `paths` are index arrays.
@discardableResult
func setModelHeldPanelState(_ contentId: String, _ key: String, paths: [[Int]], model: Model) -> Bool {
    switch (contentId, key) {
    case ("layers_panel_content", "isolation_stack"):
        model.layersIsolationStack = paths
        return true
    default:
        return false
    }
}

/// The `panel.*` values this app keeps on ``WorkspaceLayout`` rather than in
/// the shared panel store, keyed exactly as the panel's YAML state table
/// declares them.
///
/// Two panels only. Everything else reads back out of the store the YAML
/// actions write to, which is why the other twelve native hooks reduced to
/// nothing at all.
private func layoutHeldPanelState(_ contentId: String,
                                  layout: WorkspaceLayout) -> [String: Any] {
    switch contentId {
    case "color_panel_content":
        let mode: String
        switch layout.colorPanelMode {
        case .grayscale: mode = "grayscale"
        case .hsb: mode = "hsb"
        case .rgb: mode = "rgb"
        case .cmyk: mode = "cmyk"
        case .webSafeRgb: mode = "web_safe_rgb"
        }
        return ["mode": mode]
    case "opacity_panel_content":
        return opacityHeldPanelState(layout.opacityPanel)
    default:
        return [:]
    }
}

/// The Opacity panel's `panel.*` values this app keeps on
/// ``OpacityPanelState``: one map for the menu's context and the body's.
func opacityHeldPanelState(_ op: OpacityPanelState) -> [String: Any] {
    [
        "thumbnails_hidden": op.thumbnailsHidden,
        "options_shown": op.optionsShown,
        "new_masks_clipping": op.newMasksClipping,
        "new_masks_inverted": op.newMasksInverted,
    ]
}

/// Query whether a menu command is enabled for a panel kind.
///
/// ONE path for every panel, the twin of `panelIsChecked`: the panel's bundle
/// menu entry is looked up by its runtime command, its `enabled_when:`
/// predicate is evaluated against the panel's context, and that is the answer
/// (`true` with no predicate, as `MenuState` defaults). The native hook this
/// replaced — `ColorPanel.isEnabled`'s `activeDefaultPaintColor != nil` —
/// restated a rule color.yaml already states; every other panel answered
/// `true` without reading the YAML at all, so "New Brush" never greyed out
/// and the gradient rows declared `enabled_when: "false"` stayed live in both
/// active ports.
///
/// Mirrors the Rust `panels::panel_is_enabled`.
public func panelIsEnabled(_ kind: PanelKind, cmd: String,
                           layout: WorkspaceLayout, model: Model? = nil) -> Bool {
    let contentId = panelKindToContentId(kind)
    let ctx = panelMenuContext(contentId, layout: layout, model: model)
    return panelMenuIsEnabled(contentId, cmd, ctx: ctx)
}

/// The `enabled_when:` predicate of the panel-menu entry whose runtime
/// command is `cmd`, or nil when there is no such entry or it declares none.
/// Matched with the SAME fold `menuItemsFromYaml` applies, exactly as
/// `panelMenuCheckedExpr` is. One spelling only: the panel-menu vocabulary
/// writes `enabled_when:` everywhere (the menubar's word too).
///
/// Mirrors the Rust `panel_menu::enabled_expr`.
public func panelMenuEnabledExpr(_ contentId: String, _ cmd: String) -> String? {
    guard !cmd.isEmpty, let ws = WorkspaceData.load() else { return nil }
    let menu = ws.panelMenuRaw(contentId)
    var actionCounts: [String: Int] = [:]
    for entry in menu {
        if let obj = entry as? [String: Any],
           let action = obj["action"] as? String {
            actionCounts[action, default: 0] += 1
        }
    }
    for entry in menu {
        guard let obj = entry as? [String: Any] else { continue }
        let action = obj["action"] as? String
        let isRadioMember = action.map { (actionCounts[$0] ?? 0) > 1 } ?? false
        let entryCmd = isRadioMember ? commandWithParams(obj) : (action ?? "")
        guard entryCmd == cmd else { continue }
        guard let expr = obj["enabled_when"] as? String, !expr.isEmpty else { return nil }
        return expr
    }
    return nil
}

/// Whether the panel-menu entry for `cmd` is enabled, evaluating its bundle
/// predicate against `ctx` through the SHARED menu-state evaluator. An entry
/// with no predicate — and a command that names no entry — is enabled,
/// matching `MenuState`'s `enabled: true` default.
///
/// Mirrors the Rust `panel_menu::is_enabled_from_yaml`.
public func panelMenuIsEnabled(_ contentId: String, _ cmd: String,
                               ctx: [String: Any]) -> Bool {
    guard let expr = panelMenuEnabledExpr(contentId, cmd) else { return true }
    return MenuState.evalBool(expr, ctx)
}
