import Foundation

/// The Swift app's panel and dialog widget events.
///
/// `YamlPanelBodyView` routes a value widget's commit, and a boolean
/// widget's press, through here. This drives ``WidgetEvent`` (the contract,
/// `WIDGET_EVENTS.md`) with the app's host:
///
/// * **the scope** the view rendered the widget with, so the disabled check
///   and a press's current value read what the person saw;
/// * **the bind write** through ``commitPanelWidgetValue`` (the panel-write
///   host: the per-panel rules and `notifyPanelStateChanged`), or the dialog
///   overlay's write closure;
/// * **the dispatch** through ``dispatchPanelAction``, whose native
///   intercepts (`set_concept_param`, …) a catalog dispatch would miss.
///
/// It is a value the view builds per event and the tests build the same way,
/// so the wiring is driven without a view.
struct PanelWidgetEvents {
    let model: Model
    /// The panel the widget belongs to; nil for a dialog widget.
    let panelId: String?
    /// The view's render scope (`YamlElementView.context`).
    var scope: [String: Any] = [:]
    var onDialogWrite: ((String, Any?) -> Void)? = nil
    var onDialogOpened: (() -> Void)? = nil
    var onDialogClosed: (() -> Void)? = nil

    /// Commit `text` into an input widget. A nil `text` is a commit that
    /// carried no value.
    @discardableResult
    func commit(_ widget: [String: Any], text: String?) -> WidgetEvent.Result {
        run { host, panel, ws in
            WidgetEvent.commit(widget: widget, text: text, store: model.stateStore,
                               panel: panel, actions: ws?.actions(),
                               dialogs: ws?.dialogs(),
                               platformEffects: platformEffects,
                               host: host)
        }
    }

    /// Press a boolean widget.
    @discardableResult
    func press(_ widget: [String: Any]) -> WidgetEvent.Result {
        run { host, panel, ws in
            WidgetEvent.press(widget: widget, store: model.stateStore, panel: panel,
                              actions: ws?.actions(), dialogs: ws?.dialogs(),
                              platformEffects: platformEffects,
                              host: host)
        }
    }

    /// One slider gesture on a stops widget (WIDGET_EVENTS.md §The stops
    /// kind): `name` is the gesture and `params` its raw parameters.
    @discardableResult
    func gesture(_ widget: [String: Any], name: String, params: [String: Any]) -> WidgetEvent.Result {
        run { host, panel, ws in
            WidgetEvent.gesture(widget: widget, name: name, params: params, store: model.stateStore,
                                panel: panel, actions: ws?.actions(), dialogs: ws?.dialogs(),
                                platformEffects: platformEffects, model: model,
                                host: host)
        }
    }

    /// Click a button or icon button (WIDGET_EVENTS.md, "Clicking a button").
    /// `modifiers` are the click's `shift`/`ctrl`/`meta`/`alt`.
    /// Any node's declared entries for `event` (``WidgetEvent/behaviorEvent``),
    /// in this route's scope: a Layers row's container reached by a script's
    /// `row` step, with the row's `node` in ``scope``.
    @discardableResult
    func behavior(_ widget: [String: Any], event: String,
                  modifiers: [String: Any] = [:]) -> WidgetEvent.Result {
        run { host, _, ws in
            WidgetEvent.behaviorEvent(widget: widget, event: event, store: model.stateStore,
                                      modifiers: modifiers, actions: ws?.actions(),
                                      dialogs: ws?.dialogs(), platformEffects: platformEffects,
                                      model: model, host: host)
        }
    }

    /// Deliver `input`, `keydown` or `blur` to a text field
    /// (``WidgetEvent/textEntry``) in this route's scope: a Layers row's
    /// rename field, reached by a script's `row` step, has the row's `node`
    /// in ``scope``.
    @discardableResult
    func textEntry(_ widget: [String: Any], event: String, text: String?, key: String? = nil,
                   modifiers: [String: Any] = [:]) -> WidgetEvent.Result {
        run { host, panel, ws in
            WidgetEvent.textEntry(widget: widget, event: event, store: model.stateStore,
                                  panel: panel, text: text, key: key, modifiers: modifiers,
                                  actions: ws?.actions(), dialogs: ws?.dialogs(),
                                  platformEffects: platformEffects, model: model, host: host)
        }
    }

    /// Run item `index` of `widget`'s `context_menu:` in this route's scope
    /// (``WidgetEvent/contextMenuItem``): a Layers row's, with its `node`.
    @discardableResult
    func contextMenuItem(_ widget: [String: Any], index: Int) -> WidgetEvent.Result {
        run { host, _, ws in
            WidgetEvent.contextMenuItem(widget: widget, index: index, store: model.stateStore,
                                        actions: ws?.actions(), dialogs: ws?.dialogs(),
                                        platformEffects: platformEffects, model: model, host: host)
        }
    }

    @discardableResult
    func click(_ widget: [String: Any], modifiers: [String: Any] = [:]) -> WidgetEvent.Result {
        run { host, panel, ws in
            WidgetEvent.click(widget: widget, event: "click", store: model.stateStore,
                              panel: panel, modifiers: modifiers,
                              actions: ws?.actions(), dialogs: ws?.dialogs(),
                              platformEffects: platformEffects,
                              host: host)
        }
    }

    /// Pick a dropdown item by its `value`: `toggle`, or with Alt held
    /// `alt_toggle` (WIDGET_EVENTS.md, "Picking a dropdown item").
    @discardableResult
    func pick(_ widget: [String: Any], value: String, alt: Bool) -> WidgetEvent.Result {
        run { host, panel, ws in
            WidgetEvent.pick(widget: widget, itemValue: value,
                             event: alt ? "alt_toggle" : "toggle",
                             store: model.stateStore, panel: panel,
                             actions: ws?.actions(), dialogs: ws?.dialogs(),
                             platformEffects: platformEffects,
                             host: host)
        }
    }

    /// The platform effects an event runs with. A panel's are Align's. A
    /// dialog's are also the tool table's, which carries
    /// `doc.{scale,rotate,shear}.apply` and `doc.preview.{restore,clear}`:
    /// the dialog's `on_change` (`rotate_options_preview`) runs inside the
    /// event, and without them it changed nothing on the canvas. A dialog's
    /// OK already runs with that table (``LayersPanel/dispatchYamlAction``).
    private var platformEffects: [String: PlatformEffect] {
        var table = alignPlatformEffects(model: model)
        if panelId == nil {
            for (key, handler) in buildYamlToolEffects(model: model) where table[key] == nil {
                table[key] = handler
            }
        }
        return table
    }

    private func run(
        _ event: (WidgetEvent.Host, [String: Any]?, WorkspaceData?) -> WidgetEvent.Result
    ) -> WidgetEvent.Result {
        let store = model.stateStore
        let ws = WorkspaceData.load()
        let panel = panelId.flatMap { ws?.panel($0) }
        Self.publishLivePaint(model: model, store: store, defaults: ws?.stateDefaults() ?? [:])
        if let pid = panelId {
            // `panel.` targets and `set_panel_state` write the active panel.
            store.setActivePanel(pid)
            Self.seedTwoWayGlobals(panel: panel, panelId: pid, store: store)
            Self.seedLayoutHeldPanelState(scope: scope, panelId: pid, store: store)
            // A press reads what the panel shows: Swap Arrowheads trades the
            // two ends shown, the Dashed box writes the opposite of its own
            // look, and a dash edit writes the whole pattern. A box that is
            // blank starts as an unpressed one does. A written field is the
            // panel's own, a dash field with its group
            // (``StrokePanelDashes/becomeOwn(_:edited:)``).
            if pid == "stroke_panel_content" {
                let dashes = StrokePanelDashes(store).shown(model.document, default: model.defaultStroke)
                store.lendPanel(pid, strokePanelLiveOverrides(model: model).merging(dashes.fields) { $1 })
            }
        }
        defer { if let pid = panelId { store.returnLent(pid) } }
        let dialogBefore = store.getDialogId()
        // Row 277: a behavior's `dialog.*` writes land in the store, and the
        // dialog VIEW re-syncs only on `onDialogWrite`, which `writeBind` fires
        // for the widget's own bound field alone. So the view, whose context
        // OK's params resolve against, never heard a Size preset's width.
        let dialogStateBefore = dialogBefore != nil ? store.getDialogState() : [:]
        var heard = Set<String>()
        // The dialog whose opening the view has heard of.
        var told = dialogBefore
        let host = WidgetEvent.Host(scope: scope, writeBind: { scope, key, value, global in
            if scope != "panel" { heard.insert(key) }
            self.writeBind(scope: scope, key: key, value: value, global: global)
        }, dispatch: { action, params, ctx in
            self.dispatch(action, params, ctx) { told = store.getDialogId() }
        })
        let result = event(host, panel, ws)
        if let id = dialogBefore, store.getDialogId() == id, let onDialogWrite = onDialogWrite {
            for (key, value) in store.getDialogState() where !heard.contains(key)
                && !Self.sameValue(dialogStateBefore[key], value) {
                onDialogWrite(key, value)
            }
        }
        if result.outcome == "committed" {
            // A behavior's store writes bypass commitPanelField's bump, and
            // a bound widget re-reads only when the version moves.
            model.panelStateVersion &+= 1
        }
        if dialogBefore != nil, store.getDialogId() == nil {
            onDialogClosed?()
        }
        // An action run by a behaviour's `dispatch:` effect (the Boolean
        // panel's buttons) does not come through `dispatch` below. The notice
        // it opened stood in the store and nobody saw it.
        if let now = store.getDialogId(), now != told {
            onDialogOpened?()
        }
        return result
    }

    /// Row 364 (b): before an event, the store's three paint facts are made the
    /// live ones the panel rendered with (``liveAppStateOverrides``). A
    /// behaviour's `condition`, params and its action's guards read `state.*`
    /// from the STORE (as the reference's `_run_behaviors` does), and nothing
    /// else told the store the selection: `YamlTool.syncAppState` writes the
    /// tool's own store. So `set_fill_type_solid`'s `state.fill_color == null`
    /// ("THAT SHAPE's fill", actions.yaml) read a stale colour and the Color
    /// panel's Color button painted nothing on a stroke-only shape. A MIXED
    /// selection publishes nothing, and the declared default stands, as the
    /// spec says ("the guard sees the default standing in scope").
    static func publishLivePaint(model: Model, store: StateStore, defaults: [String: Any]) {
        let live = liveAppStateOverrides(model: model)
        for key in ["fill_on_top", "fill_color", "stroke_color"] {
            // An explicit null (a shape with no fill) is stored as NSNull, so
            // it stays a null and is never read as "unset".
            if let v = live[key] ?? defaults[key] { store.set(key, v) }
        }
    }

    /// Value equality for store values (JSON-shaped `Any?`).
    static func sameValue(_ a: Any?, _ b: Any?) -> Bool {
        switch (a, b) {
        case (nil, nil): return true
        case (nil, _), (_, nil): return false
        case let (x?, y?): return NSDictionary(dictionary: ["v": x]).isEqual(to: ["v": y])
        }
    }

    private func writeBind(scope: String, key: String, value: Any?, global: String?) {
        guard scope == "panel" else {
            onDialogWrite?(key, value)
            return
        }
        guard let pid = panelId else { return }
        var value = value
        if value == nil, pid == "character_panel_content", key == "leading" {
            // Character `leading` is Auto when the element's line_height is
            // empty; clearing the field re-derives the Auto-tracked value
            // (font_size × 1.2) explicitly so the apply pipeline writes
            // line_height back as the empty element attribute and the next
            // render reads a concrete number into the input. Rust
            // `character_auto_leading`: 120% of the size SHOWN; letters of
            // several sizes show none, and then it is the text's own.
            let ownSize = { (path: ElementPath?) -> Double? in
                path.flatMap { CharacterAttrs(element: model.document.getElement($0))?.fontSize }
            }
            let fs = jsonNumber(characterPanelLiveOverrides(model: model)?["font_size"])
                ?? ownSize(model.document.selection.first?.path)
                ?? jsonNumber(model.stateStore.getPanel("character_panel_content", "font_size")) ?? 12.0
            value = fs * 1.2
        }
        commitPanelWidgetValue(model: model, panelId: pid, key: key, value: value,
                               mirror: global)
    }

    private func dispatch(_ action: String, _ params: [String: Any], _ ctx: [String: Any], opened: @escaping () -> Void) {
        dispatchPanelAction(action, params: params,
                            actions: WorkspaceData.load()?.actions(), ctx: ctx,
                            store: model.stateStore, model: model,
                            onDialogOpened: { opened(); self.onDialogOpened?() })
    }

    /// Swift hydrates a panel from its `state:` defaults and never runs its
    /// `init:`, and the app store is not seeded with the bundle's `state`
    /// defaults. So a field and the global it is two-way bound to can start
    /// with the global ABSENT, and a behavior that flips both
    /// (`not state.magic_wand_fill_color`) would flip a null and leave the
    /// two disagreeing. Before an event, each absent bound global takes its
    /// field's value: the one value the contract says they are.
    static func seedTwoWayGlobals(panel: [String: Any]?, panelId: String,
                                  store: StateStore) {
        guard let initMap = panel?["init"] as? [String: Any] else { return }
        for key in initMap.keys.sorted() {
            guard let global = WidgetEvent.mirroredGlobal(panel: panel, key: key),
                  store.get(global) == nil,
                  let field = store.getPanel(panelId, key), !(field is NSNull)
            else { continue }
            store.set(global, field)
        }
    }
}

extension PanelWidgetEvents {
    /// The `panel.*` keys this app holds on the LAYOUT (Opacity's New Opacity
    /// Masks preferences, ``opacityHeldPanelState``), taken from the scope the
    /// view rendered into the store before an event. A behavior reads
    /// `panel.*` from the store (``WidgetEvent/scopeLocals`` leaves `panel` to
    /// it), and the Mac's menu writes the layout, so without this Make Mask's
    /// `doc.op` read the bundle's default whatever the menu showed (row 169
    /// slice 1b). The engine's store holds these keys itself.
    static func seedLayoutHeldPanelState(scope: [String: Any], panelId: String,
                                         store: StateStore) {
        guard panelId == "opacity_panel_content",
              let shown = scope["panel"] as? [String: Any] else { return }
        for key in opacityHeldPanelState(OpacityPanelState()).keys.sorted() {
            if let v = shown[key] { store.setPanel(panelId, key, v) }
        }
    }
}

// MARK: - The panel-write host and the panel action dispatcher

/// Commit a write to the panel state: store → bump version →
/// fire the `notify_panel_state_changed` hook. `mirror` is the global the
/// field is two-way bound to, written right after the field.
///
/// The Character panel used to PUSH `characterPanelLiveOverrides` into
/// the store here, so that the apply pipeline — which rebuilt the whole
/// attribute set from panel state — saw the selection's values for the
/// fields the user had not touched. That mitigation is gone: the apply is
/// field-scoped and reads a multi-field group's siblings from the ELEMENT
/// (CHARPANEL, `characterWithGroup`). Keeping the push would have left
/// this port with preservation semantics the law never stated and the Rust
/// port never had — which is how the two ports came to disagree about what
/// the same click meant. The live overrides remain a PULL, merged into the
/// panel's render scope by `DockPanelView.buildPanelCtx`.
/// `terminal` marks a finished edit (slider pointer-up, Enter / blur in a
/// value box) as opposed to a live drag tick; it is passed straight through
/// to ``notifyPanelStateChanged``, whose Color branch is the only reader.
/// The Properties field an Opacity panel key writes, or nil.
func opacityPropertiesField(_ key: String) -> String? {
    switch key {
    case "opacity": return "opacity"
    case "blend_mode": return "blend"
    default: return nil
    }
}

func commitPanelField(
    model: Model, panelId pid: String, key: String, value: Any?,
    terminal: Bool = false, mirror: String? = nil
) {
    // Paragraph panel — Phase 4. Sync the live wrapper attrs
    // first so untouched fields hold the selection's current
    // values, then apply mutual exclusion side effects (clear
    // sibling alignment radios; clear bullets / numbered_list
    // sibling) so the panel state is internally coherent before
    // the apply pipeline writes it back to the wrappers.
    if pid == "paragraph_panel_content" {
        let overrides = paragraphPanelLiveOverrides(model: model)
        for (k, v) in overrides where !(v is NSNull) { model.stateStore.setPanel(pid, k, v) }
        applyParagraphPanelMutualExclusion(
            store: model.stateStore, key: key, value: value)
    }
    model.stateStore.setPanel(pid, key, value)
    // The two-way bind (WIDGET_EVENTS.md, "The bound target"): the global
    // this field is one value with, written in the same step, so the
    // apply below reads both halves fresh.
    if let mirror { model.stateStore.set(mirror, value) }
    // LINKSCALE: the Stroke arrowhead-scale combos bind `panel.<field>`
    // only, but applyStrokePanelToSelection reads the scale from the
    // GLOBAL `stroke_<field>`. Mirror the committed scale into the
    // global (matching Rust's unified two-way write) BEFORE the
    // notify/apply below so the fresh value reaches the selection.
    if pid == "stroke_panel_content" {
        mirrorStrokeScaleCommitToGlobal(
            store: model.stateStore, key: key, value: value)
    }
    // Properties panel field edit → apply to the selection (Part B.2).
    // Per-field: the key tells us which (prop_x moves, prop_w scales, …).
    // The display is pull (propertiesPanelLiveOverrides), so the mutated
    // selection re-renders the new value — no sync↔apply loop.
    if pid == "properties_panel_content", key.hasPrefix("prop_") {
        applyPropertiesField(controller: Controller(model: model),
                             field: String(key.dropFirst("prop_".count)),
                             value: value)
    }
    // The Opacity panel's two inputs write the SAME two element attributes
    // the Properties panel writes, so they run the SAME law (Rust's engine:
    // `panel_behavior::opacity_prop_key`, W2b-8). `panel.opacity` is PERCENT,
    // which `applyPropertiesField` divides by 100 and clamps. Until
    // 2026-10-17 nothing here mapped them, so in this app the blend-mode
    // select and the opacity field changed the panel and never the
    // selection; the `opacity.blend_mode` input script found it.
    if pid == "opacity_panel_content", let field = opacityPropertiesField(key) {
        applyPropertiesField(controller: Controller(model: model), field: field, value: value)
    }
    model.panelStateVersion &+= 1
    // Name the committed field: the Stroke panel's apply is
    // field-scoped (it writes only that field's group and preserves
    // the rest from the element). See applyStrokePanelToSelection.
    notifyPanelStateChanged(pid, store: model.stateStore, model: model,
                            edited: key, terminal: terminal)
}

/// A panel widget's edit: ``commitPanelField``, plus the Color panel's
/// channel and hex rules. (A dialog edit goes to the dialog overlay's
/// write closure instead, which the caller owns.)
func commitPanelWidgetValue(
    model: Model, panelId: String, key: String, value: Any?, mirror: String? = nil
) {
    // The HEX field is not a channel: the typed string is the whole colour,
    // and a hex edit does not ripple back into h/s/b/r/g/bl, so the channel
    // reader would answer with the PREVIOUS colour. The word itself is read,
    // snapped in Web Safe RGB mode, and one that names no colour writes nothing.
    if panelId == "color_panel_content", key == "hex" {
        let mode = model.stateStore.getPanel(panelId, "mode") as? String
        guard let word = value as? String,
              let (r, g, b) = typedHex(word, webSafe: mode == "web_safe_rgb") else { return }
        // Do NOT call commitPanelField here: its notifyPanelStateChanged calls
        // ColorPanel.setActiveColorLive with the pre-edit rounded/mode channels,
        // overwriting the document before setActiveColor snapshots it for Undo
        // (Row 692). Write panel state directly and commit via setActiveColor.
        let normalized = String(format: "%02x%02x%02x", r, g, b)
        model.stateStore.setPanel(panelId, key, normalized)
        if let mirror { model.stateStore.set(mirror, normalized) }
        model.panelStateVersion &+= 1
        ColorPanel.setActiveColor(Color.rgb(r: Double(r) / 255.0, g: Double(g) / 255.0,
                                            b: Double(b) / 255.0, a: 1.0), model: model)
        return
    }
    // A Color panel channel box (H / S / B / R / G / Bl / C / M / Y / K)
    // commits on Enter / blur, which is a TERMINAL write: the store
    // holds the typed value, and commitPanelField's notify hook
    // recomputes the paint through the one overlaid reader and pushes it
    // with `setActiveColor` (one undo step, recent strip, app tier).
    // Mirrors Rust's `PanelKind::Color` arm in render_number_input's
    // onchange handler, which likewise computes from the overlaid panel
    // map and calls `set_active_color`.
    let colorChannelKeys: Set<String> = [
        "h", "s", "b", "r", "g", "bl", "c", "m", "y", "k",
    ]
    let isColorChannel = panelId == "color_panel_content"
        && colorChannelKeys.contains(key)
    commitPanelField(model: model, panelId: panelId, key: key, value: value,
                     terminal: isColorChannel, mirror: mirror)
}

/// Whether `effects` name a `doc.*` effect that `table` has no handler for,
/// at any depth: inside an `if:` branch, a `foreach`'s body, or any other
/// nested effect list (row 283). Such an action must run through the Layers
/// registry, which holds the `doc.*` handlers.
func effectsNeedDocRegistry(_ effects: Any?, table: [String: PlatformEffect]) -> Bool {
    if let d = effects as? [String: Any] {
        return d.contains { k, v in
            (k.hasPrefix("doc.") && table[k] == nil) || effectsNeedDocRegistry(v, table: table)
        }
    }
    if let a = effects as? [Any] { return a.contains { effectsNeedDocRegistry($0, table: table) } }
    return false
}

/// Dispatch a YAML action by looking it up in the actions catalog
/// and running its effects. Actions whose effects need the Layers platform
/// table (the `doc.*` handlers, `apply_active_color`, `list_push`) go to
/// ``LayersPanel/dispatchYamlAction`` by name. Mirrors
/// run_yaml_effects in the Rust port. `onDialogOpened` bridges a dialog the
/// action opened to the SwiftUI overlay.
func dispatchPanelAction(
    _ name: String, params: [String: Any],
    actions: [String: Any]?, ctx: [String: Any],
    store: StateStore, model: Model, onDialogOpened: (() -> Void)?
) {
    switch name {
    // The Color panel's two colour actions run their YAML (row 403), through
    // the dispatcher whose platform table holds `apply_active_color` (both
    // default tiers and the selection, a colour or None) and `list_push` (the
    // recent strip). The native copies that stood here predated both, and a
    // parity test showed them equivalent before they went. They must not fall
    // through to the generic catalog below: its table has no `list_push`.
    case "set_active_color", "set_active_color_none":
        LayersPanel.dispatchYamlAction(name, model: model, params: params)
        return
    case "place_instance", "new_symbol":
        // Their YAML says what they do (`doc.place_instance`,
        // `doc.new_symbol`), through the dispatcher that holds the `doc.*`
        // handlers.
        LayersPanel.dispatchYamlAction(name, model: model)
        return
    case "delete_symbol_action":
        // Symbols panel footer button: its YAML, with the confirm presented
        // as the Mac's NSAlert (``SymbolsPanel/runDeleteSymbol(_:confirm:)``).
        SymbolsPanel.runDeleteSymbol(model)
        return
    case "place_concept_instance", "set_concept_param", "apply_concept_operation":
        // Their YAML says what they do (`doc.place_concept_instance`,
        // `doc.set_concept_param`, `doc.apply_concept_operation`), through the
        // dispatcher that holds the `doc.*` handlers; the widget's `params`
        // ride as `param.*`.
        LayersPanel.dispatchYamlAction(name, model: model, params: params)
        return
    case "promote_to_concept":
        // Its YAML says what it does (`doc.promote_to_concept`), through the
        // dispatcher that holds the `doc.*` handlers.
        LayersPanel.dispatchYamlAction(name, model: model)
        return
    // `delete_layer_selection` asks in its own YAML since row 327 (through
    // `active_document.layers_panel_selection_orphan_count`), so it runs the
    // generic catalog below like any action; the native gate that stood here
    // (row 141 part 2b) is retired.
    default:
        break
    }
    // Fall through to the generic YAML actions catalog.
    guard let actions = actions,
          let actionDef = actions[name] as? [String: Any],
          let effects = actionDef["effects"] as? [Any] else {
        return
    }
    var ctxWithParams = ctx
    // Row 210: the `panel.*` keys this app holds on the MODEL (the Layers
    // `isolation_stack`, ``modelHeldPanelState``). A behavior's ctx comes from
    // ``WidgetEvent/scopeLocals``, which drops the render scope's `panel` in
    // favour of the store's, so the action read the store's `[]` and the
    // declared breadcrumb's `exit_isolation_to_level` popped nothing while
    // reporting committed. Overlay them on the active panel, as
    // ``LayersPanel/dispatchYamlAction`` builds its own `panel`.
    if let pid = store.getActivePanelId() {
        let held = modelHeldPanelState(pid, model: model)
        if !held.isEmpty {
            var panel = (ctx["panel"] as? [String: Any]) ?? store.getActivePanelState()
            for (k, v) in held { panel[k] = v }
            ctxWithParams["panel"] = panel
        }
    }
    // Declared param defaults under the caller's params, same law as the
    // other two generic dispatchers (``LayersPanel/dispatchYamlAction``,
    // ``runYamlActionByName``) and as Rust's `dispatch_action`. Stated once
    // in ``mergeDeclaredParamDefaults``.
    ctxWithParams["param"] = mergeDeclaredParamDefaults(
        params, actionDef: actionDef)
    let platformEffects = alignPlatformEffects(model: model)
    // Thread the dialogs catalog so open_dialog effects can
    // resolve their target id (e.g. swatch_options); without
    // this, double-clicking a swatch fired the action but the
    // dialog never opened.
    let ws = WorkspaceData.load()
    let dialogs = ws?.data["dialogs"] as? [String: Any]
    let beforeDlg = store.getDialogId()
    // An effect Align's table cannot run goes to the Layers registry, in this
    // caller's scope (the row it was pressed in). The test is the EFFECTS, not
    // the category label: until row 179 only `category: layers` went there, so
    // the Artboards panel's rename confirm (`doc.set_artboard_field`) and its
    // Move Up / Down (`doc.move_artboards_*`) ran their YAML here, found no
    // handler, and changed nothing. And at ANY DEPTH (row 283): New Artboard
    // and Delete Artboards hold `doc.create_artboard` / `doc.delete_artboard_by_id`
    // inside an `if:`, so a top-level test sent them to Align's table, and the
    // Mac's `ap_new` and `ap_delete` reported committed and did nothing.
    let needsDocRegistry = effectsNeedDocRegistry(effects, table: platformEffects)
    if actionDef["category"] as? String == "layers" || needsDocRegistry {
        // A Layers action writes the document (`snapshot`, `doc.op`), and
        // Align's table holds no `doc.*` handler, so run it through the
        // Layers registry, in this caller's scope (the row it was pressed in).
        LayersPanel.runEffectsInScope(actionName: name, effects: effects, ctx: ctxWithParams,
                                      model: model, actions: actions, dialogs: dialogs)
    } else {
        let run = {
            runEffects(effects, ctx: ctxWithParams, store: store,
                       actions: actions, dialogs: dialogs,
                       platformEffects: platformEffects)
        }
        // `snapshot` says that the action is one undo step. In Align's table it
        // does nothing, for each handler there brackets its own write, so an
        // action of several writes was a step for each: Swap Arrowheads was
        // four. The brackets inside join this one, and a run that changed
        // nothing leaves no step (``Model/commitTxn()``).
        let oneStep = effects.contains {
            $0 as? String == "snapshot" || ($0 as? [String: Any])?["snapshot"] != nil
        }
        if oneStep { model.withTxn(run) } else { run() }
    }
    // Bridge a store-level dialog transition to the SwiftUI
    // overlay — without this, open_dialog effects from widget
    // clicks left the dialog state in the store but nothing
    // surfaced. Mirrors `dispatchWithDialogBridge` in
    // DockPanelView (used for hamburger-menu dispatches).
    if store.getDialogId() != beforeDlg {
        // No anchor: widget-action opens (e.g. swatch options) are
        // modal and stay centered.
        onDialogOpened?()
    }
}
