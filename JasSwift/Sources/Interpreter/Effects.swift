/// Effects interpreter for the workspace YAML schema.
///
/// Executes effect lists from actions and behaviors. Each effect is a
/// dict with a single key identifying the effect type. Pure Swift,
/// no SwiftUI dependency. Port of workspace_interpreter/effects.py.

import Foundation

/// Platform-specific effect handler (Phase 3). Key is effect name
/// (e.g. "snapshot"). Called with (effect_value, ctx, store). Registered
/// by the calling app — e.g. LayersPanel wires snapshot/doc.set to the
/// active Model. Return value (if non-nil) is bound to the effect's
/// optional `as: <name>` field for subsequent effects in the same list.
typealias PlatformEffect = (Any, [String: Any], StateStore) -> Any?

/// Execute a list of effects.
///
/// - Parameters:
///   - effects: Array of effect dicts.
///   - ctx: Additional evaluation context (params, event, etc.).
///   - store: The state store to read from and mutate.
///   - actions: The actions catalog for dispatch effects.
///   - dialogs: Dialog definitions dict for open_dialog effects.
///   - platformEffects: Map of effect name to handler for app-specific
///     primitives (snapshot, doc.set, etc.) that operate on the Model.
func runEffects(
    _ effects: [Any],
    ctx: [String: Any],
    store: StateStore,
    actions: [String: Any]? = nil,
    dialogs: [String: Any]? = nil,
    platformEffects: [String: PlatformEffect] = [:],
    schema: Bool = false,
    model: Model? = nil,
    actionName: String? = nil,
    diagnostics: inout [Diagnostic]
) {
    // OP_LOG.md §9 (Increment 3b-B): this batch OWNS the journal transaction
    // only if none was open when it started — so a reentrant nested runEffects
    // (let/in, then/else, foreach, dispatch, on_change) does NOT name or commit
    // the outer's transaction. The owner commits once at the end, spanning every
    // effect in this batch into a single undo step. `model` is nil on the
    // resolver-unaware call paths (panels that don't journal, the convenience
    // overload), where this whole bracket is inert. Mirrors Rust's `owns_txn`.
    let ownsTxn = model.map { !$0.isInTxn } ?? false
    // A transaction a host opens and closes inside this batch, by any bracket
    // (``Model/editDocument(_:)``, ``Model/withTxn(_:)``), is named with the
    // action too, at ``Model/beginTxn()`` (rows 155, 415).
    let priorBatchName = model?.batchActionName
    if ownsTxn, let m = model, let an = actionName { m.batchActionName = an }
    defer { if ownsTxn, let m = model { m.batchActionName = priorBatchName } }
    // Thread ctx through sibling effects: `let:` extends ctx for
    // subsequent siblings; nested lists (then/else/do) recurse with
    // their own ctx so bindings don't leak back.
    var threadedCtx = ctx
    for effectAny in effects {
        // Bare-string effects (e.g. `- snapshot`, `- close_dialog`) normalize
        // to {name: nil}. Platform handlers take priority; otherwise the
        // effect is re-entered as a dict-form so the built-in cases below
        // (close_dialog, clear_dialog_snapshot, reset, ...) fire. Matches
        // the Python reference interpreter's bare-string normalization.
        var effect: [String: Any]
        if let effectStr = effectAny as? String {
            if let handler = platformEffects[effectStr] {
                _ = handler(NSNull(), threadedCtx, store)
                continue
            }
            effect = [effectStr: NSNull()]
        } else if let dict = effectAny as? [String: Any] {
            effect = dict
        } else {
            continue
        }
        // let: { name: expr, ... } — PHASE3 §5.1
        //
        // Two supported shapes:
        //   Sibling-threading: `let: { x: expr }` without `in:` extends
        //       the context for all later sibling effects in the same list.
        //   Scoped: `let: { x: expr } in: [...]` runs the nested effects
        //       with x bound, then drops the binding. Matches the form
        //       used in workspace/tools/*.yaml (e.g. selection's
        //       `let: { hit: hit_test(...) } in: [...]`).
        if let bindings = effect["let"] as? [String: Any] {
            // Store `.null` bindings as NSNull so the key survives the
            // dict round-trip — `dict[key] = nil` removes the entry,
            // which would make `x == null` fail to resolve downstream.
            func bind(_ extended: inout [String: Any], _ name: String, _ val: Value) {
                if case .closure = val {
                    extended[name] = val
                } else if case .null = val {
                    extended[name] = NSNull()
                } else {
                    extended[name] = valueToAny(val)
                }
            }
            if let inEffects = effect["in"] as? [Any] {
                var extended = threadedCtx
                for (name, exprV) in bindings {
                    let val = evalExpr(exprV, store: store, ctx: extended)
                    bind(&extended, name, val)
                }
                // Nested runEffects (let/in): `model` rides along so an op
                // applied here records into the owner's open transaction
                // (`ownsTxn == false` here, so the owner names + commits it). A
                // transaction that opens INSIDE this branch is the branch's to
                // commit, so it is named with the action (row 327). OP_LOG.md §9.
                runEffects(inEffects, ctx: extended, store: store,
                           actions: actions, dialogs: dialogs,
                           platformEffects: platformEffects,
                           schema: schema, model: model, actionName: actionName,
                           diagnostics: &diagnostics)
                continue
            }
            for (name, exprV) in bindings {
                let val = evalExpr(exprV, store: store, ctx: threadedCtx)
                bind(&threadedCtx, name, val)
            }
            continue
        }
        // foreach: { source, as } do: [...] — PHASE3 §5.3
        if let spec = effect["foreach"] as? [String: Any] {
            let sourceExpr = spec["source"] ?? ""
            let varName = (spec["as"] as? String) ?? "item"
            let body = (effect["do"] as? [Any]) ?? []
            let itemsVal = evalExpr(sourceExpr, store: store, ctx: threadedCtx)
            guard case .list(let items) = itemsVal else { continue }
            for (i, item) in items.enumerated() {
                var iterCtx = threadedCtx
                iterCtx[varName] = item.value
                iterCtx["_index"] = i
                // Nested runEffects (foreach body): under an open transaction
                // the owner keeps naming/commit; one opened here is named with
                // the action (row 327).
                runEffects(body, ctx: iterCtx, store: store,
                           actions: actions, dialogs: dialogs,
                           platformEffects: platformEffects,
                           schema: schema, model: model, actionName: actionName,
                           diagnostics: &diagnostics)
            }
            continue
        }
        // Platform-specific effects (snapshot, doc.set, etc.)
        // `as: <name>` binds the handler's return value in threadedCtx.
        let asName = effect["as"] as? String
        var handled = false
        for (key, value) in effect {
            if key == "as" { continue }
            if let handler = platformEffects[key] {
                let returned = handler(value, threadedCtx, store)
                if let name = asName, let r = returned {
                    threadedCtx[name] = r
                }
                handled = true
                break
            }
        }
        if handled { continue }
        runOne(effect, ctx: threadedCtx, store: store, actions: actions,
               dialogs: dialogs, platformEffects: platformEffects,
               schema: schema, model: model, actionName: actionName,
               diagnostics: &diagnostics)
    }
    // Dialog on_change post-batch hook. Fires the action declared on
    // the open dialog's on_change field whenever this batch mutated
    // dialog state. Per-batch debounced (one fire per UI tick batch).
    // Re-entrancy guarded so the action's effects do not re-fire.
    // See SCALE_TOOL.md §Preview.
    if !store.isFiringOnChange() && store.takeDialogDirty() {
        if let onChangeAction = store.getDialogOnChange() {
            store.setFiringOnChange(true)
            let dispatchEffect: [String: Any] = ["dispatch": onChangeAction]
            // on_change runs inside the owning batch's transaction (model rides
            // along); it does not name/commit (ownsTxn is false in the nested
            // dispatch).
            runOne(dispatchEffect, ctx: threadedCtx, store: store,
                   actions: actions, dialogs: dialogs,
                   platformEffects: platformEffects,
                   schema: schema, model: model, diagnostics: &diagnostics)
            store.setFiringOnChange(false)
        }
    }
    // OP_LOG.md §9 (Increment 3b-B): commit the transaction this batch opened
    // (if any), making the whole action one undo step and stamping it with its
    // action/event verb so the journal's `name=None` legibility hole is closed
    // for ALL actions, not just the three op-journaled verbs. `nameTxn` /
    // `commitTxn` are no-ops if no transaction was opened in this batch (a
    // no-edit gesture stays anonymous), and inert when `model` is nil.
    if ownsTxn, let m = model {
        if let an = actionName { m.nameTxn(an) }
        // A pointer gesture's transaction outlives this event: the gesture
        // commits it at its end (``Model/gestureEvent(_:)``).
        if !m.txnIsHeld { m.commitTxn() }
    }
}

/// Convenience overload for callers that don't need diagnostics. `model` /
/// `actionName` thread the OP_LOG.md §9 journal owner-bracket: the owning batch
/// (a tool gesture or a panel action dispatch) passes the live Model and the
/// gesture/action verb so the production transaction is journaled + named; all
/// other callers default to nil (no journaling, no behavior change).
func runEffects(
    _ effects: [Any],
    ctx: [String: Any],
    store: StateStore,
    actions: [String: Any]? = nil,
    dialogs: [String: Any]? = nil,
    platformEffects: [String: PlatformEffect] = [:],
    model: Model? = nil,
    actionName: String? = nil
) {
    var diags: [Diagnostic] = []
    runEffects(effects, ctx: ctx, store: store, actions: actions, dialogs: dialogs,
               platformEffects: platformEffects, schema: false,
               model: model, actionName: actionName, diagnostics: &diags)
}

// MARK: - Internal

/// Route a `set:` target to the right scope in the StateStore.
///
/// Target shapes (leading `$` stripped):
///   `tool.<id>.<key>[.<more>]` → `store.setTool(id, combined_key, value)`
///   `panel.<key>`              → active panel's scope
///   `state.<key>`              → global state (explicit scope)
///   `<key>`                    → global state (implicit scope, legacy)
///
/// Mirrors `set_by_scoped_target` in
/// `jas_dioxus/src/interpreter/effects.rs`.
private func setByScopedTarget(store: StateStore, rawTarget: String, value: Any?) {
    let target: String = rawTarget.hasPrefix("$")
        ? String(rawTarget.dropFirst())
        : rawTarget
    let segs = target.split(separator: ".", maxSplits: 1,
                            omittingEmptySubsequences: false)
        .map(String.init)
    guard let first = segs.first else { return }
    switch first {
    case "tool":
        guard segs.count == 2 else { return }
        let inner = segs[1].split(separator: ".", maxSplits: 1,
                                  omittingEmptySubsequences: false)
            .map(String.init)
        guard inner.count == 2 else { return }
        store.setTool(inner[0], inner[1], value)
    case "panel":
        guard segs.count == 2 else { return }
        if let panelId = store.getActivePanelId() {
            store.setPanel(panelId, segs[1], value)
        }
    case "dialog":
        // Dialog-scope write (e.g. a SCALE/SHEAR radio's on_check
        // `set: { dialog.uniform }`). setDialog no-ops when no dialog
        // is open; these targets only occur in dialog content so that
        // is the correct guard. Without this arm the write fell through
        // to the `default:` branch and landed in the GLOBAL state map
        // under a bogus key "dialog.<key>" that nothing reads back
        // (eval resolves `dialog.*` from the dialog scope), so the
        // radio's mode never switched. Mirrors the Python / Rust /
        // OCaml set_by_scoped_target dialog arm.
        guard segs.count == 2 else { return }
        store.setDialog(segs[1], value)
    case "state":
        guard segs.count == 2 else { return }
        store.set(segs[1], value)
    default:
        store.set(target, value)
    }
}

private func evalExpr(_ expr: Any?, store: StateStore, ctx: [String: Any]) -> Value {
    let exprStr: String
    if let s = expr as? String {
        exprStr = s
    } else if let n = expr as? NSNumber {
        // A JSON `true` / `false` is an NSNumber too, and its `stringValue` is
        // "1" / "0": `reset_stroke_profile`'s `value: false` evaluated as the
        // NUMBER 0 and the panel published `0` where the reference holds
        // `false` (`stroke_profile_actions.json`, 2026-10-11).
        exprStr = CFGetTypeID(n) == CFBooleanGetTypeID()
            ? (n.boolValue ? "true" : "false") : n.stringValue
    } else {
        exprStr = ""
    }
    let evalCtx = store.evalContext(extra: ctx)
    return evaluate(exprStr, context: evalCtx)
}

/// A bare identifier: non-empty, letters, digits and `_` only (Rust's
/// `dispatch_param_value` test, `char::is_alphanumeric`).
func isBareIdentifier(_ s: String) -> Bool {
    !s.isEmpty && s.allSatisfy { $0.isLetter || $0.isNumber || $0 == "_" }
}

/// A value as the store and a dispatch hold it (a path is the `__path__`
/// marker), for callers outside this file: the panel-key resolver
/// (`resolvePanelKey`). Rust's `value_to_json`.
func storedValue(_ v: Value) -> Any? { valueToAny(v) }

private func valueToAny(_ v: Value) -> Any? {
    switch v {
    case .null: return nil
    case .bool(let b): return b
    case .number(let n):
        // See intIfIntegral: the old `n == Double(Int(n))` guard evaluated the
        // trapping cast inside its own predicate (risk R9).
        if let i = intIfIntegral(n) { return i }
        return n
    case .string(let s): return s
    case .color(let c): return c
    // A list literal can hold evaluated values (`[as_path(param.path)]`): a
    // path element becomes the `__path__` marker the store holds, as the other
    // runners' `value_to_json` writes it (STATUS-jas item 38 step 3c).
    // At any depth: a list of [path, visibility] pairs (the Layers solo's
    // `solo_saved`) held raw `Value.path`s one level down until 2026-10-28.
    case .list(let l): return l.map { storableListElement($0.value) }
    case .path(let p): return ["__path__": p]
    case .closure: return v  // keep as Value for closure dispatch
    }
}

/// One element of an evaluated list, as the store holds it: an evaluated
/// `Value` through ``valueToAny`` (a path becomes its marker), a nested list
/// element by element, anything else as it is.
private func storableListElement(_ x: Any) -> Any {
    if let v = x as? Value { return valueToAny(v) ?? NSNull() }
    if let arr = x as? [Any] { return arr.map(storableListElement) }
    return x
}

/// Extract default values from a dialog state definition dict.
private func stateDefaults(_ stateDefs: [String: Any]) -> [String: Any] {
    var defaults: [String: Any] = [:]
    for (key, defn) in stateDefs {
        if let d = defn as? [String: Any] {
            defaults[key] = d["default"] ?? NSNull()
        } else {
            defaults[key] = defn
        }
    }
    return defaults
}

private func runOne(
    _ effect: [String: Any],
    ctx: [String: Any],
    store: StateStore,
    actions: [String: Any]?,
    dialogs: [String: Any]?,
    platformEffects: [String: PlatformEffect] = [:],
    schema: Bool = false,
    model: Model? = nil,
    // The enclosing action's verb, handed to a nested `if` branch so a
    // transaction that opens INSIDE the branch is named with it when the
    // branch's batch commits it (row 327; Rust's `run_one` the same).
    actionName: String? = nil,
    diagnostics: inout [Diagnostic]
) {
    // STATUS-jas item 37: toggle `value` (an expression) in the LIST
    // preference at `key` (a literal dotted path), as a user override.
    if let args = effect["preferences.toggle_member"] as? [String: Any] {
        if let key = args["key"] as? String, !key.isEmpty,
           let value = valueToAny(evalExpr(args["value"], store: store, ctx: ctx)),
           !(value is NSNull) {
            Preferences.toggleMember(key, value)
        }
        return
    }
    // set: { key: expr, ... }
    //
    // YAML authors target state scopes via dotted paths with optional
    // `$` prefix: `$tool.selection.mode`, `$state.fill_color`,
    // `$panel.mode`. The non-schema branch strips `$`, then dispatches
    // on the first segment so writes land in the matching store
    // section. Unscoped keys (no leading `state.`/`panel.`/`tool.`)
    // continue to write to the global state map — preserves
    // call-site behavior from before the tool-state scope was
    // introduced.
    if let pairs = effect["set"] as? [String: Any] {
        // Evaluate every right-hand side ONCE, keeping an explicit YAML `null`
        // as `NSNull()` rather than as a Swift `nil`.
        //
        // The distinction cannot survive the store: `StateStore.set(k, nil)`
        // assigns nil into a `[String: Any]`, which DELETES the key, so a
        // write of null and a key nobody ever wrote read back identically.
        // Anything downstream that needs to know which of the two happened
        // must be told here, while the difference still exists — see the
        // colour hook below. The two writer branches unwrap NSNull back to nil
        // before they touch the store, so what the store holds is byte-for-byte
        // what it held before.
        var evaluated: [String: Any] = [:]
        for (key, expr) in pairs {
            // A list or a map is a YAML literal and is stored as itself,
            // unwalked, as the reference and Rust take it (SET_EFFECT.md
            // section 4; the shared corpus test_fixtures/set_literals,
            // STATUS-jas row 442). `evalExpr` reads anything but a string
            // or a number as the empty expression, so it stored null.
            if expr is [Any] || expr is [String: Any] {
                evaluated[key] = expr
                continue
            }
            evaluated[key] = valueToAny(evalExpr(expr, store: store, ctx: ctx))
                ?? NSNull()
        }
        if schema {
            // Schema-driven: coerce + validate. Null-valued keys were never
            // present in this dict (the old code built it with `nil` values,
            // which a Swift dictionary drops), so filter them back out.
            applySetSchemadriven(evaluated.filter { !($0.value is NSNull) },
                                 store: store, diagnostics: &diagnostics)
        } else {
            for (key, value) in evaluated {
                setByScopedTarget(store: store, rawTarget: key,
                                  value: value is NSNull ? nil : value)
            }
        }
        // Fire the panel-write hook if any `panel.X` key was touched.
        // The schema-driven writer resolves `panel.X` against the
        // active panel; non-schema writes don't touch panel scope.
        // Silent no-op when the host hasn't registered the effect.
        let panelKeys = pairs.keys.filter { $0.hasPrefix("panel.") }
        if !panelKeys.isEmpty,
           let panelId = store.getActivePanelId(),
           let hook = platformEffects["notify_panel_state_changed"] {
            // One notify per written field, each naming its own key so a
            // field-scoped apply writes the right group.
            for k in panelKeys.sorted() {
                _ = hook(notifyPayload(panelId,
                                       field: String(k.dropFirst("panel.".count))),
                         ctx, store)
            }
        }
        // Phase 5 follow-up: gradient_* writes trigger the apply
        // pipeline. Host provides "apply_gradient_panel" in its
        // platformEffects map pointing at applyGradientPanelToSelection.
        // Once per gradient key written, naming it, as the Rust engine's
        // `global_written` applies one key per write.
        if let hook = platformEffects["apply_gradient_panel"] {
            for k in pairs.keys.filter({ isGradientRenderKey($0) || gradientStopKeys[$0] != nil
                                         || $0 == gradientStopsKey || $0 == gradientMidpointKey }).sorted() {
                _ = hook(k, ctx, store)
            }
        }
        // Active-color writes (set_active_color YAML action et al.)
        // need to propagate to the selected canvas element — the
        // Color Panel does this directly via ColorPanel.setActiveColor;
        // the YAML route writes through set: which lands here. Host
        // registers "apply_active_color" if it wants the propagation.
        //
        // The hook is fired ONCE PER COLOUR KEY WRITTEN, and is handed that
        // key together with the value just written, so it applies exactly the
        // attribute the effect named. It used to fire once, with nothing, and
        // apply whichever attribute `fill_on_top` pointed at after re-reading
        // the store — three ways wrong at once:
        //
        //   * `set_stroke_none` writes stroke_color, but with the fill on top
        //     the hook applied the FILL, so asking for no stroke removed the
        //     fill instead;
        //   * the re-read of a key the effect had just set to null came back
        //     ABSENT (the store deletes on a nil write) and the old code read
        //     absent as "none" — which is also what it read for a key nobody
        //     had ever written;
        //   * `reset_fill_stroke` writes both keys in one `set:` and had only
        //     one of them applied.
        //
        // Rust's `set_app_state_field` has always been called per key with the
        // value in hand; this is Swift agreeing (CPTRIAGE). Sorted so a
        // multi-key write applies in a deterministic order.
        let wroteColorKeys = evaluated.keys
            .filter { colorStateKey($0) != nil }
            .sorted()
        if !wroteColorKeys.isEmpty,
           let hook = platformEffects["apply_active_color"] {
            for key in wroteColorKeys {
                _ = hook(ColorWrite(key: colorStateKey(key)!,
                                    value: evaluated[key]!), ctx, store)
            }
        }
        // Active-tool writes (the tool-alternates flyout's
        // `set: { active_tool }`) must switch the live canvas tool.
        // The store now holds the new tool string; the host registers
        // "apply_active_tool" to mirror it into the native Tool binding
        // (ContentView's currentTool @State). Silent no-op when unset.
        let wroteActiveTool = pairs.keys.contains { $0 == "active_tool" }
        if wroteActiveTool,
           let hook = platformEffects["apply_active_tool"] {
            _ = hook("", ctx, store)
        }
        // A `fill_on_top` write (toggle_fill_on_top) moves which swatch is in
        // front; the host mirrors it into `model.fillOnTop`, which every later
        // action's `state.fill_on_top` reads (Rust's `set_app_state_field`).
        if pairs.keys.contains("fill_on_top"),
           let hook = platformEffects["apply_fill_on_top"] {
            _ = hook("", ctx, store)
        }
        // Stroke render-key writes also trigger the stroke apply
        // pipeline. The notify hook uses stroke_panel_content as the
        // panel id; notifyPanelStateChanged dispatches to
        // applyStrokePanelToSelection (mirrors OCaml's
        // subscribe_stroke_panel which fires on every stroke_* global
        // write).
        let strokeKeys = pairs.keys.filter { isStrokeRenderKey($0) }
        if !strokeKeys.isEmpty,
           let hook = platformEffects["notify_panel_state_changed"] {
            // One notify per written stroke key, each naming itself: the
            // apply is field-scoped, so the key that changed is the key
            // whose group gets written.
            for k in strokeKeys.sorted() {
                _ = hook(notifyPayload("stroke_panel_content", field: k),
                         ctx, store)
            }
        }
        return
    }

    // pop: panel.field_name  or  pop: global_field_name
    if let target = effect["pop"] as? String {
        genericPop(target, store: store)
        return
    }

    // toggle / swap ARE a `set:` -- `toggle: k` is `set: {k: "not state.k"}`
    // and `swap: [a, b]` is `set: {a: "state.b", b: "state.a"}` (a set
    // evaluates every right-hand side before it writes). Run as one, they read
    // the SELECTION-AWARE `state.*` the action ctx carries and fire the same
    // apply hooks a set does. Written directly to the store, they read the
    // store's defaults and reached nothing: `toggle_fill_on_top` never moved
    // `model.fillOnTop`, and `swap_fill_stroke` left the selection unchanged
    // (`color_actions.json`, 2026-10-11). Rust's runner agrees. A constructed
    // `{{...}}` key keeps the store path below.
    if let key = effect["toggle"] as? String, !key.contains("{{") {
        runOne(["set": [key: "not state.\(key)"]], ctx: ctx, store: store,
               actions: actions, dialogs: dialogs, platformEffects: platformEffects,
               schema: schema, model: model, diagnostics: &diagnostics)
        return
    }
    if let keys = effect["swap"] as? [String], keys.count == 2,
       !keys.contains(where: { $0.contains("{{") }) {
        runOne(["set": [keys[0]: "state.\(keys[1])", keys[1]: "state.\(keys[0])"]],
               ctx: ctx, store: store, actions: actions, dialogs: dialogs,
               platformEffects: platformEffects, schema: schema, model: model,
               diagnostics: &diagnostics)
        return
    }

    // toggle: state_key
    if let key = effect["toggle"] as? String {
        let current = jsonBool(store.get(key)) ?? false
        store.set(key, !current)
        return
    }

    // swap: [key_a, key_b]
    if let keys = effect["swap"] as? [String], keys.count == 2 {
        let a = store.get(keys[0])
        let b = store.get(keys[1])
        store.set(keys[0], b)
        store.set(keys[1], a)
        return
    }

    // increment: { key, by }
    if let inc = effect["increment"] as? [String: Any] {
        let key = inc["key"] as? String ?? ""
        let by = jsonNumber(inc["by"]) ?? 1.0
        let current = jsonNumber(store.get(key)) ?? 0.0
        store.set(key, current + by)
        return
    }

    // decrement: { key, by }
    if let dec = effect["decrement"] as? [String: Any] {
        let key = dec["key"] as? String ?? ""
        let by = jsonNumber(dec["by"]) ?? 1.0
        let current = jsonNumber(store.get(key)) ?? 0.0
        store.set(key, current - by)
        return
    }

    // if: two supported shapes
    //
    //   Flat (tool-YAML authoring convention):
    //     if: "<expr>"
    //     then: [...]
    //     else: [...]
    //
    //   Nested (legacy actions.yaml):
    //     if:
    //       condition: "<expr>"
    //       then: [...]
    //       else: [...]
    //
    // Both accepted so selection.yaml + action fixtures coexist.
    if let ifVal = effect["if"] {
        let condExpr: String
        let thenEffects: [Any]
        let elseEffects: [Any]
        if let s = ifVal as? String {
            condExpr = s
            thenEffects = (effect["then"] as? [Any]) ?? []
            elseEffects = (effect["else"] as? [Any]) ?? []
        } else if let cond = ifVal as? [String: Any] {
            condExpr = cond["condition"] as? String ?? "false"
            thenEffects = (cond["then"] as? [Any]) ?? []
            elseEffects = (cond["else"] as? [Any]) ?? []
        } else {
            return
        }
        let evalCtx = store.evalContext(extra: ctx)
        let result = evaluate(condExpr, context: evalCtx)
        if result.toBool() {
            if !thenEffects.isEmpty {
                // Nested branch: model rides along (ops join the owner's txn,
                // and the owner names/commits it). A transaction that opens
                // INSIDE the branch (its `snapshot`) is the branch's to commit,
                // so it carries the action's name (row 327). OP_LOG.md §9.
                runEffects(thenEffects, ctx: ctx, store: store,
                           actions: actions, dialogs: dialogs,
                           platformEffects: platformEffects,
                           schema: schema, model: model, actionName: actionName,
                           diagnostics: &diagnostics)
            }
        } else if !elseEffects.isEmpty {
            runEffects(elseEffects, ctx: ctx, store: store,
                       actions: actions, dialogs: dialogs,
                       platformEffects: platformEffects,
                       schema: schema, model: model, actionName: actionName,
                       diagnostics: &diagnostics)
        }
        return
    }

    // select: { target, list, scope, scope_value, mode } — generic
    // tile-selection effect for swatch / brush / row panels. Plain
    // click replaces panel.{list} with [target] and resets
    // panel.{scope} to scope_value. Mode "auto" reads
    // event.shift / event.ctrl / event.meta from the click ctx for
    // shift-extend / ctrl-toggle behaviors. Mirrors the Rust
    // apply_select_effect.
    if let spec = effect["select"] as? [String: Any] {
        applySelectEffect(spec, ctx: ctx, store: store)
        return
    }

    // list_toggle: { target, value, panel?, key?, insert?, flip? }: with `key`,
    // membership is `item[key] == value` over a list of objects (Brushes'
    // open_libraries). Without it: set membership (the Layers type
    // filter, the Layers twirl's collapsed_paths). `panel.<key>` on the named
    // panel when `panel` is given (as set_panel_state), else the active one,
    // as the reference's arm.
    if let lt = effect["list_toggle"] as? [String: Any] {
        let target = lt["target"] as? String ?? ""
        let parts = target.split(separator: ".", maxSplits: 1).map(String.init)
        if parts.count == 2, parts[0] == "panel",
           let panel = (lt["panel"] as? String) ?? store.getActivePanelId() {
            let value = evalExpr(lt["value"], store: store, ctx: ctx)
            store.listToggle(panel, parts[1], valueToAny(value) ?? NSNull(),
                             keyField: lt["key"] as? String, insert: lt["insert"] as? [String: Any],
                             flip: lt["flip"] as? String)
        }
        return
    }

    // set_panel_state: { key, value, panel? }
    if let sps = effect["set_panel_state"] as? [String: Any] {
        let key = sps["key"] as? String ?? ""
        // `panel.*` in the value means the NAMED panel's fields (Rust evaluates
        // against that panel's own state). The action route's ctx carries a
        // `panel` dict for the Layers and Artboards selections only, so
        // `not panel.profile_flipped` read null and Flip Profile could never
        // unflip (`stroke_profile_actions.json`, 2026-10-11). The named panel's
        // stored fields fill only the keys the ctx lacks, so a dock panel's
        // live display values still win.
        var valueCtx = ctx
        if let raw = sps["panel"] as? String {
            var p = ctx["panel"] as? [String: Any] ?? [:]
            for (k, v) in store.getPanelState(StateStore.panelContentId(raw)) where p[k] == nil {
                p[k] = v
            }
            valueCtx["panel"] = p
        }
        // A list or a map is a YAML literal and is stored as itself, unwalked,
        // as `set:` takes it (SET_EFFECT.md section 4) and as the reference
        // and Rust take it here (G41). `evalExpr` reads anything but a string
        // or a number as the empty expression, so it stored null (STATUS-jas
        // row 444).
        let rawValue = sps["value"]
        let written: Any? = (rawValue is [Any] || rawValue is [String: Any])
            ? rawValue
            : valueToAny(evalExpr(rawValue, store: store, ctx: valueCtx))
        let writtenPanel: String?
        if let rawPanelId = sps["panel"] as? String {
            // YAML actions name panels by their short kind ("swatches",
            // "color", "stroke"); the store canonicalises every spelling
            // to the content id at its boundary (`StateStore.panelContentId`),
            // so this write and a native verb's write on the short name
            // land in ONE bucket. The rule used to live here alone, which
            // is how the artboards selection came to have two.
            let panelId = StateStore.panelContentId(rawPanelId)
            store.setPanel(panelId, key, written)
            writtenPanel = panelId
        } else if let activeId = store.getActivePanelId() {
            store.setPanel(activeId, key, written)
            writtenPanel = activeId
        } else {
            writtenPanel = nil
        }
        // Fire the panel-write hook so the host can re-sync any
        // derived state (e.g. Character / Stroke panels pushing their
        // attributes onto the selected element). Silent no-op if
        // the host hasn't registered the effect.
        if let name = writtenPanel, let hook = platformEffects["notify_panel_state_changed"] {
            _ = hook(notifyPayload(name, field: key), ctx, store)
        }
        return
    }

    // dispatch: action_name or { action, params }
    if let dispatch = effect["dispatch"] {
        let actionName: String
        var params: [String: Any] = [:]
        if let s = dispatch as? String {
            actionName = s
        } else if let d = dispatch as? [String: Any] {
            actionName = d["action"] as? String ?? ""
            params = d["params"] as? [String: Any] ?? [:]
        } else {
            return
        }
        // A host that RUNS this action natively registers it as
        // `action:<name>` (a YAML tool's `delete_selection`, whose own body is
        // the menu's `log`); it runs instead of the YAML. Rust
        // `EffectHost::run_action`.
        if let native = platformEffects["action:\(actionName)"] {
            _ = native(params, ctx, store)
            return
        }
        if let actionsDef = actions, let actionDef = actionsDef[actionName] as? [String: Any] {
            // The action's `effects:` is a heterogeneous YAML list — bare
            // string entries (`- snapshot`) coexist with map entries
            // (`- align_left: true`, `- dispatch: ...`). The previous
            // `as? [[String: Any]]` cast required every element to be a
            // dict and silently produced an empty array on mixed lists,
            // which is why dispatching the Align panel actions did
            // nothing despite resolving correctly.
            let actionEffects = actionDef["effects"] as? [Any] ?? []
            var dispatchCtx = ctx
            if !params.isEmpty {
                var resolved: [String: Any] = [:]
                for (k, v) in params {
                    let val = evalExpr(v, store: store, ctx: ctx)
                    if let any = valueToAny(val) {
                        resolved[k] = any
                    } else if let exprStr = v as? String, isBareIdentifier(exprStr) {
                        // A BARE identifier that evaluates to null is its own
                        // name: `{ target: artboard }` is the string
                        // "artboard" (Rust `dispatch_param_value`, the
                        // reference's `_dispatch_param`). Until 2026-10-13
                        // ANY null fell back to its text, so a null path
                        // (`state.absent`) dispatched as "state.absent".
                        resolved[k] = exprStr
                    } else {
                        // A null is kept as NSNull: assigning nil would
                        // remove the key, and the other ports keep it.
                        resolved[k] = NSNull()
                    }
                }
                dispatchCtx["param"] = resolved
            }
            // OP_LOG.md §9: name the transaction with the dispatched
            // actions.yaml verb. If this dispatch is the owner (no outer
            // transaction open), the inner runEffects' owner-bracket stamps the
            // verb; if it is nested under an outer owner, that bracket sees
            // ownsTxn == false and skips, so the outer owner names it.
            runEffects(actionEffects, ctx: dispatchCtx, store: store, actions: actions, dialogs: dialogs,
                       platformEffects: platformEffects,
                       schema: schema, model: model, actionName: actionName,
                       diagnostics: &diagnostics)
        }
        return
    }

    // open_menu: { id } -- ask the host to pop up the declared menu item
    // `id`'s submenu (the 2026-10-28 jas brush-library design, A.3). The id
    // is a LITERAL, as open_dialog's is; it is recorded as the store's
    // `pendingMenu`, the latest request winning. An empty or non-string id
    // records nothing. Mirrors the reference's `open_menu`.
    if let om = effect["open_menu"] {
        let menuId = (om as? [String: Any]).map { $0["id"] } ?? om
        if let id = menuId as? String, !id.isEmpty { store.pendingMenu = id }
        return
    }

    // open_dialog: { id, params }
    if let od = effect["open_dialog"] {
        let dlgId: String
        var rawParams: [String: Any] = [:]
        if let odDict = od as? [String: Any] {
            dlgId = odDict["id"] as? String ?? ""
            rawParams = odDict["params"] as? [String: Any] ?? [:]
        } else if let s = od as? String {
            dlgId = s
        } else {
            return
        }
        guard let dialogsDef = dialogs, let dlgDef = dialogsDef[dlgId] as? [String: Any] else { return }

        // Extract state defaults
        let stateDefs = dlgDef["state"] as? [String: Any] ?? [:]
        let defaults = stateDefaults(stateDefs)

        // Resolve params
        var resolvedParams: [String: Any] = [:]
        for (k, v) in rawParams {
            let val = evalExpr(v, store: store, ctx: ctx)
            // A null param is KEPT as NSNull: assigning nil would remove the
            // key, and the reference's `open_dialog` keeps it as None.
            resolvedParams[k] = valueToAny(val) ?? NSNull()
        }

        // Extract per-state get / set props so dialog widget edits
        // route through the YAML setters (color picker channel
        // setters: `fun v -> color <- hsb(v, ...)`). Without this,
        // typing into H / S / B fields wrote h=N directly into the
        // dialog state map but never updated `color`, and the next
        // re-render evaluated `dialog.h` against the stored map
        // — which had no `h` entry, so the field snapped back to 0.
        var props: [String: [String: Any]] = [:]
        for (key, defn) in stateDefs {
            guard let d = defn as? [String: Any] else { continue }
            var p: [String: Any] = [:]
            if let g = d["get"] { p["get"] = g }
            if let s = d["set"] { p["set"] = s }
            if !p.isEmpty { props[key] = p }
        }
        // `result_to`: a field of the dialog that is OPEN now, as
        // `dialog.<key>`. The new dialog is then pushed over it (nested), and
        // its `close_dialog: {result: ...}` writes that field after returning.
        // Anything else opens it in place of an open one (the reference's
        // `open_dialog`).
        if let odDict = od as? [String: Any], let rtExpr = odDict["result_to"],
           store.getDialogId() != nil,
           let rt = valueToAny(evalExpr(rtExpr, store: store, ctx: ctx)) as? String,
           rt.hasPrefix("dialog."), rt.count > "dialog.".count {
            store.pushDialog(resultTo: String(rt.dropFirst("dialog.".count)))
        } else if let odDict = od as? [String: Any], jsonBool(odDict["nested"]) == true,
                  store.getDialogId() != nil {
            // Row 324: `nested: true` pushes the new dialog over the open one
            // with NO result field, so Cancel and a close return to the parent
            // unchanged (the Apply to Strokes confirm over Brush Options). The
            // reference's `open_dialog` does the same.
            store.pushDialog(resultTo: nil)
        }
        // Init dialog
        store.initDialog(dlgId, defaults: defaults,
                         params: resolvedParams.isEmpty ? nil : resolvedParams,
                         props: props.isEmpty ? nil : props)

        // Evaluate init expressions.
        // Two passes: Swift Dictionary doesn't preserve insertion order,
        // but later inits may reference dialog.* values set by earlier ones
        // (e.g. h: "hsb_h(dialog.color)" depends on color being set first).
        // Pass 1: expressions not referencing dialog.*
        // Pass 2: expressions referencing dialog.*
        if let initMap = dlgDef["init"] as? [String: Any] {
            // The dialog's own params must win over the outer action's: init
            // expressions read `param.*` as the DIALOG's params, which the
            // store binds as `param` once `initDialog` has run. The outer ctx
            // carries the ACTION's params under the same key and would shadow
            // them, so it is dropped here, as the reference's `open_dialog`
            // drops it (`init_ctx`). Until 2026-10-13 New Swatch opened Swatch
            // Options with no colour, mode or name: every `param.*` read the
            // action's empty params, and `setDialog(key, nil)` removed the key.
            var initCtx = ctx
            initCtx.removeValue(forKey: "param")
            var deferred: [(String, Any)] = []
            for (key, expr) in initMap {
                let exprStr = expr as? String ?? ""
                if exprStr.contains("dialog.") {
                    deferred.append((key, expr))
                } else {
                    let value = evalExpr(expr, store: store, ctx: initCtx)
                    store.setDialog(key, valueToAny(value))
                }
            }
            for (key, expr) in deferred {
                let value = evalExpr(expr, store: store, ctx: initCtx)
                store.setDialog(key, valueToAny(value))
            }
        }
        // Capture preview snapshot if the dialog declares preview_targets.
        // Restored on close_dialog unless first cleared by an OK action via
        // clear_dialog_snapshot.
        if let targetsObj = dlgDef["preview_targets"] as? [String: Any] {
            var targets: [String: String] = [:]
            for (k, v) in targetsObj {
                if let s = v as? String { targets[k] = s }
            }
            store.captureDialogSnapshot(targets)
        }
        // Document-level preview snapshot for transform-tool dialogs
        // (Scale Options / Rotate Options / Shear Options). Fired
        // through the doc.preview.capture platform effect to avoid
        // a direct Model handle in the interpreter.
        // See SCALE_TOOL.md §Preview.
        if let docPreview = jsonBool(dlgDef["doc_preview"]), docPreview {
            if let cap = platformEffects["doc.preview.capture"] {
                _ = cap([:], ctx, store)
            }
        }
        // Wire the dialog's on_change action — fired by runEffects
        // after any batch that mutated dialog state.
        store.setDialogOnChange(dlgDef["on_change"] as? String)
        // Clear any leftover dirty flag from prior dialog sessions.
        _ = store.takeDialogDirty()
        return
    }

    // close_dialog: null or dialog_id
    if effect.keys.contains("close_dialog") {
        // `close_dialog: {result: <expr>}` returns a value to the field the
        // opener named (`open_dialog`'s `result_to`), written into the PARENT
        // after the pop. It is evaluated now, in the closing dialog.
        let cd = effect["close_dialog"] as? [String: Any]
        let resultExpr = cd?["result"]
        let result: Any? = resultExpr.map { valueToAny(evalExpr($0, store: store, ctx: ctx)) ?? NSNull() }
        let resultTo = store.getDialogResultTo()
        // Preview restore: if a snapshot survived (i.e., no OK action
        // cleared it), revert each target to its captured original value.
        // Phase 0 handles only top-level state keys.
        if let snapshot = store.getDialogSnapshot() {
            for (key, value) in snapshot {
                if !key.contains(".") {
                    store.set(key, value)
                }
            }
            store.clearDialogSnapshot()
        }
        // Document-level preview restore (Cancel path). Fired through
        // platform effects; the platform side is responsible for
        // checking has_preview_snapshot before doing work.
        if let restore = platformEffects["doc.preview.restore"] {
            _ = restore([:], ctx, store)
        }
        if let clear = platformEffects["doc.preview.clear"] {
            _ = clear([:], ctx, store)
        }
        store.closeDialog()
        if let result, let resultTo, store.getDialogId() != nil {
            store.setDialog(resultTo, result)
        }
        return
    }

    // clear_dialog_snapshot: drop the preview snapshot so close_dialog
    // does not restore. OK actions emit this before close_dialog to commit.
    if effect.keys.contains("clear_dialog_snapshot") {
        store.clearDialogSnapshot()
        return
    }

    // start_timer: { id, delay_ms, effects }
    if let st = effect["start_timer"] as? [String: Any] {
        let timerId = st["id"] as? String ?? ""
        let delayMs = jsonInt(st["delay_ms"]) ?? 250
        let nestedEffects = st["effects"] as? [Any] ?? []
        TimerManager.shared.startTimer(id: timerId, delayMs: delayMs) {
            var timerDiags: [Diagnostic] = []
            runEffects(nestedEffects, ctx: ctx, store: store, actions: actions, dialogs: dialogs,
                       platformEffects: platformEffects,
                       schema: schema, diagnostics: &timerDiags)
        }
        return
    }

    // cancel_timer: id
    if let ct = effect["cancel_timer"] {
        let timerId = ct as? String ?? ""
        TimerManager.shared.cancelTimer(id: timerId)
        return
    }

    // toggle_paragraph_field: <field> and reset_paragraph_panel: the Paragraph
    // panel menu's Hanging Punctuation and Reset Panel, run from the actions'
    // YAML (row 389) as the engine's shared runner runs them (Rust
    // `effects.rs`). Until row 389 the Mac ran both natively, keyed by command
    // name in `ParagraphPanel.dispatch`, and neither verb had an arm here. The
    // panel is synced from the SELECTION before the one field flips, so the
    // fields the menu does not touch keep the selected paragraph's values; the
    // panel store is written as well as the document, because the menu's check
    // mark reads `panel.hanging_punctuation`. A field the panel has no flag for
    // is named unknown under Rust's key, `toggle_paragraph_field:<field>`.
    // Without a model there is no selection to write, and both do nothing.
    if let field = effect["toggle_paragraph_field"] as? String {
        guard let m = model else { return }
        guard field == "hanging_punctuation" || field == "hyphenate" else {
            diagnostics.append(Diagnostic(level: "warning", key: "toggle_paragraph_field:\(field)",
                                          reason: "unknown_effect"))
            return
        }
        let pstore = m.stateStore
        seedParagraphPanelScope(pstore)
        for (k, v) in paragraphPanelLiveOverrides(model: m) {
            pstore.setPanel(paragraphPanelScopeId, k, v)
        }
        let cur = jsonBool(pstore.getPanel(paragraphPanelScopeId, field)) ?? false
        pstore.setPanel(paragraphPanelScopeId, field, !cur)
        applyParagraphPanelToSelection(store: pstore, controller: Controller(model: m), edited: field)
        return
    }
    if effect.keys.contains("reset_paragraph_panel") {
        guard let m = model else { return }
        seedParagraphPanelScope(m.stateStore)
        resetParagraphPanel(store: m.stateStore, controller: Controller(model: m))
        return
    }

    // app.close_window / app.save_all_then_close: the two window requests the
    // HOST carries out (row 374), through the `HostWindow` seam. The operand
    // is ignored, and the second never runs the first.
    if effect.keys.contains("app.close_window") {
        HostWindow.closeWindow()
        return
    }
    if effect.keys.contains("app.save_all_then_close") {
        HostWindow.saveAllThenClose()
        return
    }

    // log: message (no-op)
    if effect.keys.contains("log") {
        return
    }

    // No branch above took it, and no platform handler did: say so, by name,
    // instead of skipping it without a word (STATUS-jas row 288; the class of
    // #1143, where a click's nested `doc.*` effect met a table with no handler).
    // The reason is the reference's, `unknown_effect` (row 381; the web's too).
    for key in effect.keys.sorted() where key != "as" {
        diagnostics.append(Diagnostic(level: "warning", key: key, reason: "unknown_effect"))
    }
}

// MARK: - Stroke panel state binding

/// Rendering-affecting stroke state keys — the flat GLOBAL spellings, which
/// are what a `set:` effect writes. Mirrors the reference
/// `STROKE_RENDER_KEYS` (effects.py) key for key.
///
/// Two of them used to be spellings nothing in workspace/ ever writes:
/// `stroke_weight` (the weight global is `stroke_width`) and
/// `stroke_align_stroke` (the align global is `stroke_align`). Both are
/// written by `reset_fill_stroke` and by the panel's own align buttons, so
/// the apply simply never fired for them.
private let strokeRenderKeys: Set<String> = [
    "stroke_cap", "stroke_join", "stroke_width", "stroke_miter_limit",
    "stroke_dashed", "stroke_dash_1", "stroke_gap_1",
    "stroke_dash_2", "stroke_gap_2", "stroke_dash_3", "stroke_gap_3",
    "stroke_dash_align_anchors",
    "stroke_align", "stroke_start_arrowhead", "stroke_end_arrowhead",
    "stroke_start_arrowhead_scale", "stroke_end_arrowhead_scale",
    "stroke_arrow_align", "stroke_profile", "stroke_profile_flipped",
]

/// Apply ONE Stroke-panel edit to the selected element(s).
///
/// `edited` is the panel field key the user just committed (`"cap"`,
/// `"end_arrowhead"`, `"weight"`, … — or the flat `"stroke_cap"` global
/// form). Only that field's ``StrokeEditGroup`` is taken from panel state;
/// every other stroke attribute is preserved from the element being
/// edited, per element. It is REQUIRED: a caller that cannot name the
/// field it committed has nothing to apply, and defaulting it to nil made
/// a forgotten argument a silent no-op (Rust's is required too).
///
/// Why field-scoped: this used to rebuild the whole Stroke from panel
/// state on every edit and take `width` from the panel `weight` key
/// (stale until the weight input is committed), so picking an arrowhead on
/// a selected 5pt line snapped it back to 1pt (JYH, 2026-07-24). Cap /
/// join were the same shape — the panel DISPLAYS them from the selected
/// element via `strokePanelLiveOverrides`, so re-imposing panel state on
/// an unrelated edit contradicted what the user saw — and the dash /
/// arrowhead / profile groups were re-stamped from stale panel state on
/// every edit. Gating the width write to the weight edit removes the
/// ordering problem entirely: nothing else reads the committed weight, so
/// nothing else can clobber the element's own width. Mirrors the Rust
/// reference `apply_stroke_panel_to_selection` (app_state.rs).
func applyStrokePanelToSelection(
    store: StateStore, controller: Controller, edited: String
) {
    guard let group = StrokeEditGroup.fromField(edited) else { return }
    let doc = controller.model.document
    let selStroke = doc.selection.first
        .flatMap { doc.tryGetElement($0.path) }
        .flatMap { $0.stroke }
        ?? selectionEffectiveStrokes(doc).strokes.compactMap({ $0 }).first
    let defaultStroke = controller.model.defaultStroke
    // Nothing to build on: no selected stroke and no default.
    guard let fallback = selStroke ?? defaultStroke else { return }
    // The weight input's committed value lives in the panel scope (the
    // length_input commits it there via commitPanelWrite). Read ONLY for a
    // weight edit; numeric values arrive as Int / Double / NSNumber
    // depending on the commit path, which strokePanelNumber covers.
    // Rust reads the same panel-committed value from `StrokePanelState.weight`
    // (STROKEWIDTH repair 3 gave it a real field; it used to read the tab /
    // app default stroke width, which made a weight edit a silent no-op when
    // there was no default while this port applied it).
    let committedWidth = strokePanelNumber(store, "weight")
        ?? defaultStroke?.width
        ?? fallback.width
    if !doc.selection.isEmpty {
        // Width profiles are re-derived only when the edit can change
        // them: the profile shape / flip, or the weight they scale with.
        let profileEdit = group == .width || group == .profile
        // A weight edit gives every leaf the committed width, so the profile
        // scales by it; any other edit leaves each leaf its own width, so the
        // profile scales by THAT (per leaf, in the setter). Mirrors Rust.
        let widthOverride: Double? = group == .width ? committedWidth : nil
        let fallbackWidth = selStroke?.width ?? committedWidth
        // Stroke + width-profile as ONE undo step: withTxn opens the
        // bracket, each Controller mutator's editDocument joins it.
        controller.model.withTxn {
            controller.mapSelectionStroke { elStroke in
                strokeWithGroup(elStroke ?? fallback, store: store, group: group,
                                committedWidth: committedWidth)
            }
            if profileEdit {
                let profile = strokePanelField(store, "profile") as? String ?? "uniform"
                let flipped = jsonBool(strokePanelField(store, "profile_flipped")) ?? false
                controller.setSelectionWidthProfile { leaf in
                    profileToWidthPoints(
                        profile: profile,
                        width: widthOverride ?? leaf.stroke?.width ?? fallbackWidth,
                        flipped: flipped)
                }
            }
        }
    }
    // The new-element default takes the SAME field-scoped edit, built on
    // the default stroke — never on the selected element, whose width /
    // colour must not leak into what the next element gets.
    // It is the app's too, as a colour is: the next document takes it.
    let next = strokeWithGroup(
        defaultStroke ?? fallback, store: store, group: group,
        committedWidth: committedWidth)
    controller.model.defaultStroke = next
    controller.model.appDefaultStroke = next
}

/// Sync stroke panel state from the first selected element's stroke.
///
/// Writes the flat GLOBAL spellings (`stroke_width`, `stroke_align`), the
/// same ones `strokePanelField` reads back and `set:` effects write. It used
/// to write `stroke_weight` / `stroke_align_stroke`, which nothing read.
func syncStrokePanelFromSelection(store: StateStore, controller: Controller) {
    let doc = controller.model.document
    guard let first = doc.selection.first else { return }
    guard let el = doc.tryGetElement(first.path), let s = el.stroke else { return }

    store.set("stroke_cap", s.linecap == .butt ? "butt" : s.linecap == .round ? "round" : "square")
    store.set("stroke_join", s.linejoin == .miter ? "miter" : s.linejoin == .round ? "round" : "bevel")
    store.set("stroke_width", s.width)
    store.set("stroke_miter_limit", s.miterLimit)
    let alignStr: String
    switch s.align { case .center: alignStr = "center"; case .inside: alignStr = "inside"; case .outside: alignStr = "outside" }
    store.set("stroke_align", alignStr)
    store.set("stroke_dashed", !s.dashPattern.isEmpty)
    if s.dashPattern.count >= 2 {
        store.set("stroke_dash_1", s.dashPattern[0])
        store.set("stroke_gap_1", s.dashPattern[1])
    }
    if s.dashPattern.count >= 4 {
        store.set("stroke_dash_2", s.dashPattern[2])
        store.set("stroke_gap_2", s.dashPattern[3])
    }
    if s.dashPattern.count >= 6 {
        store.set("stroke_dash_3", s.dashPattern[4])
        store.set("stroke_gap_3", s.dashPattern[5])
    }
    store.set("stroke_dash_align_anchors", s.dashAlignAnchors)
    store.set("stroke_start_arrowhead", s.startArrow.name)
    store.set("stroke_end_arrowhead", s.endArrow.name)
    store.set("stroke_start_arrowhead_scale", s.startArrowScale)
    store.set("stroke_end_arrowhead_scale", s.endArrowScale)
    store.set("stroke_arrow_align", s.arrowAlign == .tipAtEnd ? "tip_at_end" : "center_at_end")
}

/// Check if a state key is a rendering-affecting stroke key.
func isStrokeRenderKey(_ key: String) -> Bool {
    strokeRenderKeys.contains(key)
}

// MARK: - Gradient panel render-key predicate (Phase 5 follow-up)

public let gradientRenderKeys: Set<String> = [
    "gradient_type", "gradient_angle", "gradient_aspect_ratio",
    "gradient_method", "gradient_dither", "gradient_stroke_sub_mode",
]

/// The key whose value is a whole gradient, as a library holds it: its stops too,
/// and where a radial stands (GRADIENT.md, GRADIENT_TILE). A library's tile sets it.
/// It is apart from the six, which a caller with no single key applies together.
/// Mirrors `gradient_host::VALUE_KEY`.
public let gradientValueKey = "gradient_value"

public func isGradientRenderKey(_ key: String) -> Bool {
    gradientRenderKeys.contains(key) || key == gradientValueKey
}

/// A library's gradient: the canonical form but for its colours, which are the
/// YAML's `#rrggbb`. As a `set` writes it: a whole object is its JSON text in the
/// expression language. Nil without two stops. One from before there was a radius
/// reads as such a document does. Mirrors `gradient_host::gradient_from_library`.
func gradientFromLibrary(_ value: Any?) -> Gradient? {
    let object: Any? = (value as? String).map { try? JSONSerialization.jsonObject(with: Data($0.utf8)) } ?? value
    guard let said = object as? [String: Any],
          let stops = gradientStopsFromJSON(said["stops"]), stops.count >= 2 else { return nil }
    return parseGradient(said)?.with(stops: stops)
}

/// The global keys the two stop combos and the trash button `set`, with the
/// stop field each edits. Not render keys: they need the selected stop's
/// index. Mirrors `gradient_host::STOP_KEYS`.
public let gradientStopKeys: [String: String] = [
    "gradient_stop_opacity": "opacity",
    "gradient_stop_location": "location",
    // The trash button (GRADIENT.md TRASH_BUTTON): its value is not read.
    "gradient_stop_delete": "delete",
    // The colour picker's OK for a stop, and the eyedropper (row 198).
    "gradient_stop_color": "color",
]

/// A ``gradientStopKeys`` write on `stops` at the selected `index`: `delete`
/// is ``deleteStop(_:index:)`` (the value is not read), any other field
/// ``editStop(_:index:field:value:)``. Mirrors `gradient_host::stop_key_edit`.
public func stopKeyEdit(_ stops: [GradientStop], index: Int, field: String,
                        value: Any?) -> ([GradientStop], Int)? {
    switch field {
    case "delete": return deleteStop(stops, index: index)
    case "color": return setStopColor(stops, index: index, color: value)
    default: return editStop(stops, index: index, field: field, value: value)
    }
}

/// The stop-colour law (row 198; reference `gradient_law.set_stop_color`,
/// pinned by `test_fixtures/gradient_stop/stop_color.json`): stop `index`
/// takes `color`, a `#rrggbb` string with six hex digits, stored lowercase,
/// and the index stays. A plain set: no re-sort, no midpoint reset. Nil when
/// `index` names no stop or `color` is anything else. Mirrors
/// `gradient_host::set_stop_color`.
public func setStopColor(_ stops: [GradientStop], index: Int, color: Any?) -> ([GradientStop], Int)? {
    guard stops.indices.contains(index), let hex = color as? String, hex.count == 7,
          hex.first == "#", hex.dropFirst().allSatisfy({ $0.isASCII && $0.isHexDigit }) else { return nil }
    var out = stops
    let s = out[index]
    out[index] = GradientStop(color: hex.lowercased(), opacity: s.opacity, location: s.location,
                              midpointToNext: s.midpointToNext)
    return (out, index)
}

/// The Gradient panel's stop-edit law (GRADIENT.md STOP_OPACITY_COMBO,
/// STOP_LOCATION_COMBO; reference `gradient_law.edit_stop`, pinned by
/// `test_fixtures/gradient_stop/stop_edit.json`). `stops` with stop `index`'s
/// `field` set to `value` and the index that stop now sits at, or nil
/// (nothing written) when `index` names no stop, `field` is not `opacity` or
/// `location`, or `value` is not a number in [0, 100]. `location` re-sorts
/// STABLY (a tie does not cross); the index follows the moved stop, and every
/// stop whose NEXT stop changed resets its midpoint to 50. Mirrors
/// `gradient_host::edit_stop`.
public func editStop(_ stops: [GradientStop], index: Int, field: String,
                     value: Any?) -> ([GradientStop], Int)? {
    guard stops.indices.contains(index), let v = sliderNumber(value),
          (0...100).contains(v) else { return nil }
    var out = stops
    let s = out[index]
    switch field {
    case "opacity":
        out[index] = GradientStop(color: s.color, opacity: v, location: s.location,
                                  midpointToNext: s.midpointToNext)
        return (out, index)
    case "location":
        out[index] = GradientStop(color: s.color, opacity: s.opacity, location: v,
                                  midpointToNext: s.midpointToNext)
    default:
        return nil
    }
    // Sort positions, not stops, so "the next stop changed" compares
    // identities. Swift's sort is not stable, so ties break on position.
    let order = out.indices.sorted {
        (out[$0].location, $0) < (out[$1].location, $1)
    }
    for (k, p) in order.enumerated() {
        let oldNext: Int? = p + 1 < out.count ? p + 1 : nil
        let newNext: Int? = k + 1 < order.count ? order[k + 1] : nil
        if oldNext != newNext {
            let t = out[p]
            out[p] = GradientStop(color: t.color, opacity: t.opacity, location: t.location,
                                  midpointToNext: 50)
        }
    }
    guard let moved = order.firstIndex(of: index) else { return nil }
    return (order.map { out[$0] }, moved)
}

/// The global key the slider's `commit` behavior sets: the whole stops list
/// (WIDGET_EVENTS.md §The stops kind; `gradient_host::STOPS_KEY`).
public let gradientStopsKey = "gradient_stops"

/// The global key the Location combo sets with a MIDPOINT selected (GRADIENT.md
/// STOP_LOCATION_COMBO): the midpoint's absolute location, applied to the
/// selected pair by ``dragMidpoint(_:pair:location:)``. Mirrors
/// `gradient_host::MIDPOINT_KEY`.
public let gradientMidpointKey = "gradient_midpoint_location"

/// Stops in the YAML's shape (`{color, opacity, location, midpoint_to_next}`);
/// nil when any stop does not parse. A missing midpoint reads as 50. Mirrors
/// `gradient_host::stops_from_json`.
public func gradientStopsFromJSON(_ v: Any?) -> [GradientStop]? {
    guard let list = v as? [Any] else { return nil }
    var out: [GradientStop] = []
    for item in list {
        guard let s = item as? [String: Any], let color = s["color"] as? String,
              let opacity = sliderNumber(s["opacity"]), let location = sliderNumber(s["location"])
        else { return nil }
        out.append(GradientStop(color: color, opacity: opacity, location: location,
                                midpointToNext: sliderNumber(s["midpoint_to_next"]) ?? 50))
    }
    return out
}

/// The inverse of `gradientStopsFromJSON`.
public func gradientStopsToJSON(_ stops: [GradientStop]) -> [[String: Any]] {
    stops.map { ["color": $0.color, "opacity": $0.opacity, "location": $0.location,
                 "midpoint_to_next": $0.midpointToNext] }
}

// MARK: - The slider law (GRADIENT.md, "The slider law (precisely)")
//
// The Gradient panel menu's three stop transforms (GRADIENT.md §Panel menu):
// Reverse Gradient, Distribute Stops Evenly, Reset Midpoints. They mirror
// `gradient_law.reverse_stops` / `distribute_stops` / `reset_midpoints` and
// `gradient_host.rs`, pinned by `test_fixtures/gradient_stop/menu_transform.json`.
// They work on the YAML's JSON stops so a colour string passes through
// verbatim; the expression builtins `gradient_reversed` /
// `gradient_distributed` / `gradient_midpoints_reset` call them.

private typealias TransformRow = (color: String, opacity: Double, location: Double, mid: Double)

/// The rows the transforms accept: `nil` unless `stops` is a list of at least
/// two objects each with a string `color` and a numeric `opacity` and
/// `location`. A missing or non-numeric `midpoint_to_next` reads as 50.
private func transformRows(_ stops: Any?) -> [TransformRow]? {
    guard let arr = stops as? [Any], arr.count >= 2 else { return nil }
    var out: [TransformRow] = []
    for item in arr {
        guard let s = item as? [String: Any], let c = s["color"] as? String,
              let o = sliderNumber(s["opacity"]), let l = sliderNumber(s["location"]) else { return nil }
        out.append((c, o, l, sliderNumber(s["midpoint_to_next"]) ?? 50))
    }
    return out
}

private func transformStop(_ c: String, _ o: Double, _ l: Double, _ m: Double) -> [String: Any] {
    ["color": c, "opacity": o, "location": l, "midpoint_to_next": m]
}

/// `rows` in location order; ties keep their stored order (a stable sort).
private func byLocation(_ rows: [TransformRow]) -> [TransformRow] {
    rows.enumerated().sorted { ($0.element.location, $0.offset) < ($1.element.location, $1.offset) }
        .map(\.element)
}

/// Reverse Gradient: the stops in location order, reversed, each at
/// `100 - location`. The midpoint between new neighbours `j` and `j+1` is
/// that pair's old midpoint from the other end, `100 - m`; the new last
/// stop's midpoint is 50.
public func gradientReverseStops(_ stops: Any?) -> [[String: Any]]? {
    guard let rows = transformRows(stops) else { return nil }
    let s = byLocation(rows), n = s.count
    return (0..<n).map { j in
        let r = s[n - 1 - j]
        return transformStop(r.color, r.opacity, 100 - r.location, j < n - 1 ? 100 - s[n - 2 - j].mid : 50)
    }
}

/// Distribute Stops Evenly: the stops in location order, stop `i` of `n` at
/// `100 * i / (n - 1)`, every midpoint 50.
public func gradientDistributeStops(_ stops: Any?) -> [[String: Any]]? {
    guard let rows = transformRows(stops) else { return nil }
    let s = byLocation(rows), n = s.count
    return s.enumerated().map { i, r in
        transformStop(r.color, r.opacity, 100.0 * Double(i) / Double(n - 1), 50)
    }
}

/// Reset Midpoints: every midpoint is 50; the stored order and the locations
/// are unchanged.
public func gradientResetMidpoints(_ stops: Any?) -> [[String: Any]]? {
    transformRows(stops)?.map { transformStop($0.color, $0.opacity, $0.location, 50) }
}

// The GRADIENT_SLIDER's five gestures, mirroring `gradient_law.py` and
// `gradient_host.rs`, pinned by `test_fixtures/gradient_stop/slider.json`.
// They share `editStop`'s two rules: a sort is stable, and a midpoint resets
// to 50 exactly when its stop's NEXT stop changed, compared by identity.

/// A stop drag released further than this from the bar's centre line, in
/// pixels, deletes the stop. Strict: exactly this far is still on the bar.
public let gradientOffBarPx: Double = 20

/// `value` as a number, refusing a Bool as the reference does. Not `value is
/// Bool`: a JSON 0 or 1 arrives as an NSNumber that answers `is Bool` true, so
/// that test refused an opacity of 0. `isBool` reads the box's own type.
private func sliderNumber(_ value: Any?) -> Double? {
    guard let n = value as? NSNumber, !n.isBool else { return nil }
    return n.doubleValue
}

private func clampPercent(_ v: Double) -> Double { min(max(v, 0), 100) }

private func withMidpoint(_ s: GradientStop, _ m: Double) -> GradientStop {
    GradientStop(color: s.color, opacity: s.opacity, location: s.location, midpointToNext: m)
}

/// `#rrggbb` as three 0–255 channels.
private func hexChannels(_ hex: String) -> [Double]? {
    guard hex.count == 7, hex.hasPrefix("#"), isAsciiHex(String(hex.dropFirst())) else { return nil }
    let body = Array(hex.dropFirst())
    var out: [Double] = []
    for i in stride(from: 0, to: 6, by: 2) {
        guard let v = UInt8(String(body[i..<i + 2]), radix: 16) else { return nil }
        out.append(Double(v))
    }
    return out
}

/// The output stops for `order` (each output position's index in `old`, or
/// nil for a new stop, left as a placeholder for the caller to replace), with
/// every OLD stop whose next stop changed reset to 50. A new stop as the next
/// stop is always a change, even for the old last stop.
private func resetChangedNexts(_ old: [GradientStop], _ order: [Int?]) -> [GradientStop] {
    order.enumerated().map { k, src in
        guard let p = src else { return old[0] }
        let oldNext: Int? = p + 1 < old.count ? p + 1 : nil
        let hasNext = k + 1 < order.count
        let newNext: Int? = hasNext ? order[k + 1] : nil
        let gainedNew = hasNext && newNext == nil
        return gainedNew || oldNext != newNext ? withMidpoint(old[p], 50) : old[p]
    }
}

/// Positions of `stops` in STABLE location order (Swift's sort is not
/// stable, so ties break on position).
private func locationOrder(_ stops: [GradientStop]) -> [Int] {
    stops.indices.sorted { (stops[$0].location, $0) < (stops[$1].location, $1) }
}

/// The gradient's colour and opacity at `location`, over `stops` in location
/// order, with the midpoint honoured and classic sRGB interpolation (channels
/// rounded half UP). Mirrors `gradient_law.value_at`.
public func gradientValueAt(_ stops: [GradientStop], _ location: Double) -> (String, Double)? {
    let s = locationOrder(stops).map { stops[$0] }
    guard let first = s.first else { return nil }
    let below = s.filter { $0.location <= location }.count
    let a: GradientStop, b: GradientStop?, u: Double
    if below == 0 {
        (a, b, u) = (first, nil, 0)
    } else if below == s.count {
        (a, b, u) = (s[s.count - 1], nil, 0)
    } else {
        a = s[below - 1]; b = s[below]
        let t = (location - a.location) / (b!.location - a.location)
        let m = a.midpointToNext / 100
        u = t < m ? 0.5 * (t / m) : 0.5 + 0.5 * ((t - m) / (1 - m))
    }
    guard let ca = hexChannels(a.color) else { return nil }
    guard let b else {
        return (String(format: "#%02x%02x%02x", Int(ca[0]), Int(ca[1]), Int(ca[2])), a.opacity)
    }
    guard let cb = hexChannels(b.color) else { return nil }
    let ch = (0..<3).map { Int((ca[$0] + u * (cb[$0] - ca[$0]) + 0.5).rounded(.down)) }
    return (String(format: "#%02x%02x%02x", ch[0], ch[1], ch[2]),
            a.opacity + u * (b.opacity - a.opacity))
}

/// A click on the empty bar: `stops` sorted stably by location, with a new
/// stop inserted after every stop at or below `location`, carrying the
/// gradient's value there and midpoint 50; and the new stop's index. Nil when
/// `location` is not a number in [0, 100] or there are no stops.
public func addStop(_ stops: [GradientStop], location: Any?) -> ([GradientStop], Int)? {
    guard let loc = sliderNumber(location), (0...100).contains(loc),
          let (color, opacity) = gradientValueAt(stops, loc) else { return nil }
    let sorted = locationOrder(stops)
    let at = sorted.filter { stops[$0].location <= loc }.count
    var order: [Int?] = sorted.map { $0 }
    order.insert(nil, at: at)
    var out = resetChangedNexts(stops, order)
    out[at] = GradientStop(color: color, opacity: opacity, location: loc, midpointToNext: 50)
    return (out, at)
}

/// The trash button, Delete, or a drag off the bar: `stops` without stop
/// `index` (stored order, no sort) and the selected stop afterwards, the
/// deleted stop's left neighbour or 0. Nil at the two-stop floor.
public func deleteStop(_ stops: [GradientStop], index: Int) -> ([GradientStop], Int)? {
    guard stops.indices.contains(index), stops.count > 2 else { return nil }
    let order: [Int?] = stops.indices.filter { $0 != index }
    return (resetChangedNexts(stops, order), max(index - 1, 0))
}

/// A stop drag, computed from the stops at the PRESS: a delete when `|dy|`
/// exceeds `gradientOffBarPx` and three or more stops remain, else the
/// location (clamped to [0, 100]) applied by `editStop`.
public func dragStop(_ pressStops: [GradientStop], index: Int, location: Any?,
                     dy: Any?) -> ([GradientStop], Int)? {
    guard pressStops.indices.contains(index), let loc = sliderNumber(location),
          let d = sliderNumber(dy) else { return nil }
    if abs(d) > gradientOffBarPx && pressStops.count > 2 {
        return deleteStop(pressStops, index: index)
    }
    return editStop(pressStops, index: index, field: "location", value: clampPercent(loc))
}

/// `stops[pair].midpointToNext` set to `value` clamped to [0, 100]. Nil when
/// `pair` names no stop with a next stop.
public func setMidpoint(_ stops: [GradientStop], pair: Int, value: Any?) -> [GradientStop]? {
    guard pair >= 0, pair + 1 < stops.count, let v = sliderNumber(value) else { return nil }
    var out = stops
    out[pair] = withMidpoint(stops[pair], clampPercent(v))
    return out
}

/// A midpoint drag to absolute `location`: the pair's midpoint set to
/// `(location - a) / (b - a) * 100`, clamped, for `a`, `b` the pair's two
/// stops in stored order. Nil for a zero-width pair.
public func dragMidpoint(_ stops: [GradientStop], pair: Int, location: Any?) -> [GradientStop]? {
    guard pair >= 0, pair + 1 < stops.count, let loc = sliderNumber(location) else { return nil }
    let (a, b) = (stops[pair].location, stops[pair + 1].location)
    guard a != b else { return nil }
    return setMidpoint(stops, pair: pair, value: ((loc - a) / (b - a)) * 100)
}


// MARK: - Gradient panel writeback (Phase 5)

/// A gradient render key as a Double. A `set:` stores a whole number as an
/// Int, which `as? Double` does not match: an angle of 45 applied as 0, from
/// a widget commit and from a library tile alike. Same reading as
/// ``strokePanelNumber``.
private func gradientNumber(_ store: StateStore, _ key: String) -> Double? {
    jsonNumber(store.get(key))
}

/// What the selection's active attribute holds, per GRADIENT.md
/// §Multi-selection. Mirrors jas_dioxus `gradient_host::SelectionGradient`.
public enum SelectionGradient: Equatable {
    /// Nothing is selected.
    case empty
    /// Two distinct gradients, or some gradient and some solid/none.
    case mixed
    /// Every selected element carries this gradient.
    case uniform(Gradient)
    /// Every selected element is solid or none; the FIRST element's solid
    /// colour (nil for none) is the seed's first stop.
    case solid(Color?)
}

/// Read the active attribute (`fillOnTop` ⇒ fill, else stroke) of every
/// selected element. A selected container speaks for its paintable members at
/// any depth (the read twin of the write, which recurses into members), and an
/// empty one contributes nothing. Mirrors `gradient_host::selection_gradient`.
public func selectionGradient(_ doc: Document, fillOnTop: Bool) -> SelectionGradient {
    var first: Gradient?? = nil
    var firstSolid: Color? = nil
    var mixed = false
    for es in doc.selection {
        guard let elem = doc.tryGetElement(es.path) else { continue }
        elem.forEachPaintable { leaf in
            if mixed { return }
            let g = fillOnTop ? leaf.fillGradient : leaf.strokeGradient
            if firstSolid == nil && g == nil {
                firstSolid = fillOnTop ? leaf.fill?.color : leaf.stroke?.color
            }
            switch first {
            case .none: first = .some(g)
            case .some(let prev): if prev != g { mixed = true }
            }
        }
        if mixed { return .mixed }
    }
    switch first {
    case .none: return .empty
    case .some(.some(let g)): return .uniform(g)
    case .some(.none): return .solid(firstSolid)
    }
}

/// The seed table's gradient (GRADIENT.md §Promotion): from a solid colour
/// `C`, `[C@0, #ffffff@100]`; from none, `[#000000@0, #ffffff@100]`; linear,
/// 0°, 100 %, classic, no dither, within. Mirrors `gradient_host::seed_gradient`.
public func seedGradient(_ solid: Color?) -> Gradient {
    Gradient(stops: [
        GradientStop(color: "#" + (solid ?? .black).toHex(), location: 0),
        GradientStop(color: "#ffffff", location: 100),
    ])
}

/// The one op the fill/stroke widget's Gradient button applies
/// (`doc.promote_to_gradient`): `promote_to_gradient` of the active attribute,
/// or none when promoting would change no selected element (nothing selected,
/// every member already a gradient, or no member able to carry one). Mirrors
/// `gradient_host::promote_to_gradient_ops`.
public func promoteToGradientOps(_ doc: Document, fillOnTop: Bool) -> [[String: Any]] {
    let changes = doc.selection.contains { es in
        guard let elem = doc.tryGetElement(es.path) else { return false }
        return elem.mapPaintable { promoteLeafToGradient($0, fillOnTop: fillOnTop) } != elem
    }
    return changes ? [["op": "promote_to_gradient", "fill_on_top": fillOnTop]] : []
}

/// The one op the fill/stroke widget's Color button applies after its null
/// guard (`doc.demote_to_solid`): `demote_to_solid` of the active attribute,
/// or none when no selected member holds a gradient there. Mirrors
/// `gradient_host::demote_to_solid_ops`.
public func demoteToSolidOps(_ doc: Document, fillOnTop: Bool) -> [[String: Any]] {
    let changes = doc.selection.contains { es in
        guard let elem = doc.tryGetElement(es.path) else { return false }
        return elem.mapPaintable { demoteLeafToSolid($0, fillOnTop: fillOnTop) } != elem
    }
    return changes ? [["op": "demote_to_solid", "fill_on_top": fillOnTop]] : []
}

/// `g` with the field a render key names set from a stored value, or nil
/// when the value is outside its set or of the wrong type. Mirrors
/// `gradient_host::set_render_field`.
func settingGradientField(_ g: Gradient, _ key: String, _ value: Any?) -> Gradient? {
    func num(_ v: Any?) -> Double? {
        jsonNumber(v)
    }
    var out = g
    switch key {
    case "gradient_type":
        guard let v = (value as? String).flatMap(GradientType.init(rawValue:)) else { return nil }; out.type = v
    case "gradient_angle":
        guard let v = num(value) else { return nil }; out.angle = v
    case "gradient_aspect_ratio":
        guard let v = num(value) else { return nil }; out.aspectRatio = v
    case "gradient_method":
        guard let v = (value as? String).flatMap(GradientMethod.init(rawValue:)) else { return nil }; out.method = v
    case "gradient_dither":
        guard let v = jsonBool(value) else { return nil }; out.dither = v
    case "gradient_stroke_sub_mode":
        guard let v = (value as? String).flatMap(StrokeSubMode.init(rawValue:)) else { return nil }; out.strokeSubMode = v
    case gradientValueKey: return gradientFromLibrary(value)
    default: return nil
    }
    return out
}

/// The Gradient panel's fields as the SELECTION holds them, for the dock's
/// panel scope (the role `strokePanelLiveOverrides` plays for Stroke). A
/// uniform gradient reads as itself; a solid/none selection reads as the seed
/// its first edit will promote from; nothing selected contributes nothing, so
/// the stored panel stands; a mixed selection contributes only `stops`, the
/// first member's (GRADIENT.md §Multi-selection). Mirrors
/// `gradient_host::live_values`.
public func gradientPanelLiveOverrides(model: Model) -> [String: Any] {
    let fillOnTop = jsonBool(model.stateStore.get("fill_on_top")) ?? true
    let g: Gradient
    let preview: Bool
    switch selectionGradient(model.document, fillOnTop: fillOnTop) {
    case .empty: return [:]
    case .mixed:
        guard let first = firstMemberGradient(model.document, fillOnTop: fillOnTop) else {
            return ["preview_state": false]
        }
        return ["preview_state": false, "stops": first.stops.map { s -> [String: Any] in
            ["color": s.color, "opacity": s.opacity, "location": s.location,
             "midpoint_to_next": s.midpointToNext]
        }]
    // `preview_state`: the panel shows a SEED when the active attribute is
    // solid or none (gradient.yaml), which the Gradient menu's transforms are
    // disabled on (row 147).
    case .uniform(let u): g = u; preview = false
    case .solid(let c): g = seedGradient(c); preview = true
    }
    var out = gradientPanelValues(g)
    out["preview_state"] = preview
    return out
}

/// The panel's fields that show `g`. Mirrors `gradient_host::panel_values`.
func gradientPanelValues(_ g: Gradient) -> [String: Any] {
    [
        "type": g.type.rawValue,
        "angle": g.angle,
        "aspect_ratio": g.aspectRatio,
        "method": g.method.rawValue,
        "dither": g.dither,
        "stroke_sub_mode": g.strokeSubMode.rawValue,
        "stops": g.stops.map { s -> [String: Any] in
            ["color": s.color, "opacity": s.opacity, "location": s.location,
             "midpoint_to_next": s.midpointToNext]
        },
    ]
}

/// Apply a Gradient panel write to the selected element(s), per GRADIENT.md
/// §Fill-type coupling. The base is what the selection holds — its shared
/// gradient, or the seed when it is solid/none (the promotion) — and the
/// written key is applied on top. On a MIXED selection (GRADIENT.md
/// §Multi-selection, "each control is evaluated independently") a render key
/// sets that field on each member's own gradient, and the slider and the stop
/// combos start from the first member's stops and overwrite only the members'
/// stops. Nothing selected writes nothing. `key` names the render
/// key just written; nil applies every render key the store holds (a caller
/// with no single key). Mirrors `gradient_host::apply_render_key`, which the
/// Rust engine and web app both call.
///
/// Until 2026-10-18 this built its gradient from the store alone with NO
/// stops, so a first edit on a solid element wrote a gradient with an empty
/// stop list, against the spec's seed table.
public func applyGradientPanelToSelection(store: StateStore, controller: Controller, key: String? = nil) {
    let fillOnTop = jsonBool(store.get("fill_on_top")) ?? true
    // The panel shows a tile's gradient also where nothing is selected, and
    // before the Gradient panel has first rendered (`setPanel` is a no-op on
    // an uninitialised scope).
    if key == gradientValueKey, let whole = gradientFromLibrary(store.get(gradientValueKey)) {
        if !store.hasPanel("gradient_panel_content") {
            store.initPanel("gradient_panel_content",
                            defaults: WorkspaceData.load()?.panelStateDefaults("gradient_panel_content") ?? [:])
        }
        for (field, value) in gradientPanelValues(whole) { store.setPanel("gradient_panel_content", field, value) }
    }
    var g: Gradient
    switch selectionGradient(controller.model.document, fillOnTop: fillOnTop) {
    case .empty: return
    case .uniform(let held): g = held
    case .solid(let c): g = seedGradient(c)
    case .mixed:
        applyGradientPanelToMixed(store: store, controller: controller, fillOnTop: fillOnTop, key: key)
        return
    }
    if key == gradientStopsKey {
        // The slider's finished gesture: the whole list (WIDGET_EVENTS.md
        // §The stops kind), as `gradient_host::apply_stops`.
        guard let stops = gradientStopsFromJSON(store.get(gradientStopsKey)), stops.count >= 2 else { return }
        g = g.with(stops: stops)
    } else if let key = key, let field = gradientStopKeys[key] {
        // A stop combo: the selected stop of the same base, by the stop-edit
        // law; the panel's selected index follows the stop.
        let index = jsonInt(store.getPanel("gradient_panel_content", "selected_stop_index")) ?? -1
        guard let (stops, moved) = stopKeyEdit(g.stops, index: index, field: field,
                                            value: store.get(key)) else { return }
        g = g.with(stops: stops)
        store.setPanel("gradient_panel_content", "selected_stop_index", moved)
    } else if key == gradientMidpointKey {
        // The Location combo on a midpoint: the selected pair, by the slider
        // law's drag_midpoint; the selection does not move.
        let pair = jsonInt(store.getPanel("gradient_panel_content", "selected_midpoint_index")) ?? -1
        guard let stops = dragMidpoint(g.stops, pair: pair, location: store.get(gradientMidpointKey)) else { return }
        g = g.with(stops: stops)
    } else {
        let keys = key.map { [$0] } ?? gradientRenderKeys.sorted().filter { store.get($0) != nil }
        for k in keys {
            if let next = settingGradientField(g, k, store.get(k)) { g = next }
        }
    }
    if fillOnTop {
        controller.setSelectionFillGradient(g)
    } else {
        controller.setSelectionStrokeGradient(g)
    }
}

/// A member's active-attribute gradient: its own, or the seed its solid
/// colour (or none) promotes to. Mirrors `gradient_host::member_gradient`.
func memberGradient(_ leaf: Element, fillOnTop: Bool) -> Gradient {
    (fillOnTop ? leaf.fillGradient : leaf.strokeGradient)
        ?? seedGradient(fillOnTop ? leaf.fill?.color : leaf.stroke?.color)
}

/// The first selected member's gradient (selection order, then paint order in
/// a container). Mirrors `gradient_host::first_member_gradient`.
func firstMemberGradient(_ doc: Document, fillOnTop: Bool) -> Gradient? {
    var first: Gradient? = nil
    for es in doc.selection {
        guard let elem = doc.tryGetElement(es.path) else { continue }
        elem.forEachPaintable { leaf in
            if first == nil { first = memberGradient(leaf, fillOnTop: fillOnTop) }
        }
        if first != nil { break }
    }
    return first
}

/// The MIXED arm of ``applyGradientPanelToSelection(store:controller:key:)``:
/// each member's own gradient takes the written field, or the stops the first
/// member's take. Mirrors the Mixed arms of `gradient_host`'s three writes.
private func applyGradientPanelToMixed(store: StateStore, controller: Controller, fillOnTop: Bool, key: String?) {
    let edit: (Gradient) -> Gradient
    if key == gradientStopsKey {
        guard let stops = gradientStopsFromJSON(store.get(gradientStopsKey)), stops.count >= 2 else { return }
        edit = { g in g.with(stops: stops) }
    } else if let key = key, let field = gradientStopKeys[key] {
        guard let first = firstMemberGradient(controller.model.document, fillOnTop: fillOnTop) else { return }
        let index = jsonInt(store.getPanel("gradient_panel_content", "selected_stop_index")) ?? -1
        guard let (stops, moved) = stopKeyEdit(first.stops, index: index, field: field, value: store.get(key)) else { return }
        store.setPanel("gradient_panel_content", "selected_stop_index", moved)
        edit = { g in g.with(stops: stops) }
    } else if key == gradientMidpointKey {
        guard let first = firstMemberGradient(controller.model.document, fillOnTop: fillOnTop) else { return }
        let pair = jsonInt(store.getPanel("gradient_panel_content", "selected_midpoint_index")) ?? -1
        guard let stops = dragMidpoint(first.stops, pair: pair, location: store.get(gradientMidpointKey)) else { return }
        edit = { g in g.with(stops: stops) }
    } else {
        let keys = key.map { [$0] } ?? gradientRenderKeys.sorted().filter { store.get($0) != nil }
        guard keys.contains(where: { settingGradientField(seedGradient(nil), $0, store.get($0)) != nil }) else { return }
        edit = { g in
            var out = g
            for k in keys { if let next = settingGradientField(out, k, store.get(k)) { out = next } }
            return out
        }
    }
    var doc = controller.model.document
    for es in doc.selection {
        guard let elem = doc.tryGetElement(es.path) else { continue }
        doc = doc.replaceElement(es.path, with: elem.mapPaintable { leaf in
            let g = edit(memberGradient(leaf, fillOnTop: fillOnTop))
            return fillOnTop ? withFillGradient(leaf, fillGradient: g) : withStrokeGradient(leaf, strokeGradient: g)
        })
    }
    controller.model.editDocument(doc)
}

/// Demote the selection's active-attribute gradient back to a solid.
/// The underlying solid Fill / Stroke value is left untouched.
public func demoteGradientPanelSelection(store: StateStore, controller: Controller) {
    let fillOnTop = jsonBool(store.get("fill_on_top")) ?? true
    if fillOnTop {
        controller.setSelectionFillGradient(nil)
    } else {
        controller.setSelectionStrokeGradient(nil)
    }
}

// MARK: - Character panel state binding

/// Character-panel state keys stored under the `character_panel`
/// scope in the StateStore. Used by
/// `applyCharacterPanelToSelection` to build the attribute dict
/// that gets pushed onto selected Text / TextPath elements.
private let characterPanelKeys: Set<String> = [
    "font_family", "style_name", "font_size", "leading", "kerning",
    "tracking", "vertical_scale", "horizontal_scale",
    "baseline_shift", "character_rotation",
    "all_caps", "small_caps", "superscript", "subscript",
    "underline", "strikethrough",
    "language", "anti_aliasing",
]

/// Build the Text-attribute dict from the current Character-panel
/// state and apply it to every selected Text / TextPath. Mirrors the
/// Rust `apply_character_panel_to_selection` pipeline — for an
/// object-level selection (whole element), writes the panel's current
/// attributes directly to the parent element's fields.
///
/// Field mapping follows CHARACTER.md's SVG-attribute table:
/// - underline + strikethrough combine into `text_decoration`
///   (`"line-through underline"`, alphabetical).
/// - all_caps → `text_transform: uppercase`; small_caps
///   (when All Caps is off) → `font_variant: small-caps`.
/// - superscript / subscript → `baseline_shift: super/sub`; the
///   super/sub toggles take precedence over the numeric pt value.
/// - style_name parses into font_weight + font_style
///   (Regular / Italic / Bold / Bold Italic).
/// - Leading → line_height (`Npt`, empty at the 120% Auto default),
///   Tracking → letter_spacing (`Nem` from N/1000).
///
/// Called after any write to a character-panel key so the two
/// surfaces (in-panel controls and the selected element) stay in
/// sync.
/// Build a `Tspan` override template from the Character panel state
/// that forces every panel-scoped field onto the targeted tspans
/// regardless of the element-level defaults. Used by the per-range
/// Character-panel write path. Scope matches
/// `buildPanelPendingTemplate`: font-family, font-size, font-weight,
/// font-style, text-decoration, text-transform, font-variant,
/// xml-lang, rotate.
///
/// Unlike the pending template, this builder does NOT diff against
/// element values — clicking Regular with a bold range should clear
/// the bold explicitly, which requires emitting `"normal"`, not
/// "nothing changed".
func buildPanelFullOverrides(_ panel: [String: Any], base: CharacterAttrs? = nil) -> Tspan {
    let fontFamily = (panel["font_family"] as? String) ?? "sans-serif"
    let fontSize = jsonNumber(panel["font_size"]) ?? 12.0
    var fw: String? = nil
    var fst: String? = nil
    if let style = panel["style_name"] as? String {
        switch style.trimmingCharacters(in: .whitespaces) {
        case "Regular":       fw = "normal"; fst = "normal"
        case "Italic":        fw = "normal"; fst = "italic"
        case "Bold":          fw = "bold";   fst = "normal"
        case "Bold Italic", "Italic Bold": fw = "bold"; fst = "italic"
        default: break
        }
    }
    let underline = jsonBool(panel["underline"]) ?? false
    let strikethrough = jsonBool(panel["strikethrough"]) ?? false
    let td: [String] = textDecorationWithFlags(
        existing: base?.textDecoration ?? "",
        underline: underline,
        strikethrough: strikethrough
    )
    .split(whereSeparator: { $0.isWhitespace })
    .map(String.init)
    .filter { $0 != "none" && !$0.isEmpty }
    let allCaps = jsonBool(panel["all_caps"]) ?? false
    let smallCaps = jsonBool(panel["small_caps"]) ?? false
    let tt: String = {
        if allCaps { return "uppercase" }
        guard let b = base else { return "" }
        return b.textTransform == "uppercase" ? "" : b.textTransform
    }()
    let fv: String = {
        if smallCaps && !allCaps { return "small-caps" }
        guard let b = base else { return "" }
        return b.fontVariant == "small-caps" ? "" : b.fontVariant
    }()
    let lang = panel["language"] as? String ?? ""
    let rot = jsonNumber(panel["character_rotation"]) ?? 0.0
    // Leading → line_height (pt). Always emitted; identity-omission TBD.
    let leading = jsonNumber(panel["leading"]) ?? (fontSize * 1.2)
    // Tracking → letter_spacing (em); sub-4dp rounds to +0.0 (Item 269/271).
    let tracking = jsonNumber(panel["tracking"]) ?? 0.0
    let rawLs = tracking / 1000.0
    let letterSpacing = abs(rawLs) < 0.00005 ? 0.0 : rawLs
    // Super/sub on a range can't ride as a "super"/"sub" keyword on
    // the tspan (Tspan.baselineShift is Double pt only), so encode the
    // same visual the canvas applies at element level: shrink fontSize
    // to 70%, shift baseline by ±35%/20% of the parent fontSize.
    // Numeric baseline_shift wins when super/sub is off; unreadable
    // element shifts (4px/30%) stay untouched when numeric shift is 0 (Item 271).
    let superOn = jsonBool(panel["superscript"]) ?? false
    let subOn = jsonBool(panel["subscript"]) ?? false
    let bsNum = jsonNumber(panel["baseline_shift"]) ?? 0.0
    let effFontSize: Double = (superOn || subOn) ? fontSize * 0.7 : fontSize
    // + = up (CHARACTER.md:434, CanvasSubwindow.swift:434/1419/1610/2356,
    // Rust build_panel_full_overrides, and Swift caret route — Item 288).
    let baselineShift: Double? = {
        if superOn { return fontSize * 0.35 }
        if subOn { return -fontSize * 0.20 }
        if bsNum == 0.0, let b = base, !isKnownBaselineShift(b.baselineShift) {
            return nil
        }
        return bsNum == 0.0 ? 0.0 : bsNum
    }()
    // Anti-aliasing → jas_aa_mode. "Sharp" / empty are the defaults.
    let aaRaw = (panel["anti_aliasing"] as? String) ?? "Sharp"
    let aaMode = (aaRaw == "Sharp" || aaRaw.isEmpty) ? "" : aaRaw
    return Tspan(
        id: 0, content: "",
        baselineShift: baselineShift,
        fontFamily: fontFamily, fontSize: effFontSize,
        fontStyle: fst, fontVariant: fv,
        fontWeight: fw,
        jasAaMode: aaMode,
        letterSpacing: letterSpacing,
        lineHeight: leading,
        rotate: rot,
        textDecoration: td,
        textTransform: tt,
        xmlLang: lang)
}

/// Drop any tspan override field that matches the parent element's
/// effective value (TSPAN.md "Character attribute writes (from
/// panels)" step 3). After this pass, the tspan only retains
/// overrides whose stored value differs from what the element would
/// render on its own; mergeTspans can then collapse same-override
/// neighbours more aggressively.
func identityOmitTspan(_ t: Tspan, _ elem: Element) -> Tspan {
    let elemFill: Fill?
    let elemStroke: Stroke?
    let (ff, fs, fw, fst, td, tt, fv, xl, rot, lh, ls, bs, aa):
        (String, Double, String, String, String, String, String, String,
         String, String, String, String, String)
    switch elem {
    case .text(let te):
        elemFill = te.fill
        elemStroke = te.stroke
        (ff, fs, fw, fst, td, tt, fv, xl, rot, lh, ls, bs, aa) =
            (te.fontFamily, te.fontSize, te.fontWeight, te.fontStyle,
             te.textDecoration, te.textTransform, te.fontVariant,
             te.xmlLang, te.rotate, te.lineHeight, te.letterSpacing,
             te.baselineShift, te.aaMode)
    case .textPath(let tp):
        elemFill = tp.fill
        elemStroke = tp.stroke
        (ff, fs, fw, fst, td, tt, fv, xl, rot, lh, ls, bs, aa) =
            (tp.fontFamily, tp.fontSize, tp.fontWeight, tp.fontStyle,
             tp.textDecoration, tp.textTransform, tp.fontVariant,
             tp.xmlLang, tp.rotate, tp.lineHeight, tp.letterSpacing,
             tp.baselineShift, tp.aaMode)
    default:
        return t
    }
    var fill = t.fill
    if fill != nil && t.effectiveFill(elemFill) == elemFill {
        fill = nil
    }
    var stroke = t.stroke
    if stroke != nil && t.effectiveStroke(elemStroke) == elemStroke {
        stroke = nil
    }
    var fontFamily = t.fontFamily
    if fontFamily == ff { fontFamily = nil }
    var fontSize = t.fontSize
    if let v = fontSize, abs(v - fs) < 1e-6 { fontSize = nil }
    var fontWeight = t.fontWeight
    if fontWeight == fw { fontWeight = nil }
    var fontStyle = t.fontStyle
    if fontStyle == fst { fontStyle = nil }
    // text-decoration: compare sorted parsed sets so "none" and ""
    // collapse, and token order doesn't matter.
    var textDecoration = t.textDecoration
    if let tokens = textDecoration {
        let a = tokens.sorted()
        let b = td.split(separator: " ")
            .map(String.init)
            .filter { $0 != "none" && !$0.isEmpty }
            .sorted()
        if a == b { textDecoration = nil }
    }
    var textTransform = t.textTransform
    if textTransform == tt { textTransform = nil }
    var fontVariant = t.fontVariant
    if fontVariant == fv { fontVariant = nil }
    var xmlLang = t.xmlLang
    if xmlLang == xl { xmlLang = nil }
    var rotate = t.rotate
    if let v = rotate {
        let elemRot = Double(rot) ?? 0.0
        if abs(v - elemRot) < 1e-6 { rotate = nil }
    }
    var lineHeight = t.lineHeight
    if let v = lineHeight {
        // Empty element line_height = Auto = 120% of font_size.
        let elemLh = _parsePtValue(lh) ?? (fs * 1.2)
        if abs(v - elemLh) < 1e-6 { lineHeight = nil }
    }
    var letterSpacing = t.letterSpacing
    if let v = letterSpacing {
        let elemLs = _parseEmValue(ls) ?? 0.0
        if abs(v - elemLs) < 1e-6 { letterSpacing = nil }
    }
    var baselineShift = t.baselineShift
    if let v = baselineShift {
        if let elemBs = _parsePtValue(bs) {
            if abs(v - elemBs) < 1e-6 { baselineShift = nil }
        } else if bs.isEmpty && v == 0.0 {
            baselineShift = nil
        }
    }
    var jasAaMode = t.jasAaMode
    if let v = jasAaMode {
        let elemAa = aa == "Sharp" ? "" : aa
        if v == elemAa { jasAaMode = nil }
    }
    var out = t
    out.baselineShift = baselineShift
    out.fill = fill
    out.stroke = stroke
    out.fontFamily = fontFamily
    out.fontSize = fontSize
    out.fontStyle = fontStyle
    out.fontVariant = fontVariant
    out.fontWeight = fontWeight
    out.jasAaMode = jasAaMode
    out.letterSpacing = letterSpacing
    out.lineHeight = lineHeight
    out.rotate = rotate
    out.textDecoration = textDecoration
    out.textTransform = textTransform
    out.xmlLang = xmlLang
    return out
}

/// Apply `overrides` to every tspan covered by `[charStart, charEnd)`
/// of `tspans`. Runs TSPAN.md's per-range algorithm: splitTspanRange
/// to isolate the targeted tspans, mergeTspanOverrides to copy the
/// override fields onto each one, mergeTspans to collapse adjacent-
/// equal tspans. If `elem` is supplied, runs identity-omission
/// (TSPAN.md step 3) between the merge-overrides and merge steps so
/// fields matching the parent's effective value get dropped.
func applyOverridesToTspanRange(
    _ tspans: [Tspan], charStart: Int, charEnd: Int, overrides: Tspan,
    elem: Element? = nil
) -> [Tspan] {
    // An empty, inverted, or OVERRUNNING range passes through unchanged. The
    // range comes from the live edit session and the tspans from the
    // document, and `splitTspanRange` preconditions on an overrun, so a
    // document shortened under a session would trap here. Twin: Rust
    // `apply_overrides_to_tspan_range_with_elem`.
    let total = tspans.reduce(0) { $0 + $1.content.unicodeScalars.count }
    guard charStart < charEnd, charEnd <= total else { return tspans }
    let (split, first, last) = splitTspanRange(tspans,
                                                 charStart: charStart,
                                                 charEnd: charEnd)
    guard let f = first, let l = last else { return split }
    var out = split
    // Not a paragraph's marker inside the range: it is empty.
    for i in f...l where !out[i].content.isEmpty {
        var merged = mergeTspanOverrides(out[i], overrides)
        if let e = elem {
            merged = identityOmitTspan(merged, e)
        }
        out[i] = merged
    }
    return mergeTspans(out)
}

/// Build a `Tspan` override template from the Character panel state
/// that contains only the fields where the panel differs from the
/// currently-edited element. Returns `nil` when everything matches.
/// Scope (Phase 3 MVP, mirrors Rust 390513e): font-family, font-size,
/// font-weight, font-style, text-decoration, text-transform,
/// font-variant, xml-lang, rotate. Complex attributes (baseline-shift
/// with super/sub, kerning modes, scales, line-height) aren't yet
/// supported as pending overrides and are left out of the template.
func buildPanelPendingTemplate(_ panel: [String: Any], _ elem: Element) -> Tspan? {
    let (elemFF, elemFS, elemFW, elemFSt, elemTD, elemTT, elemFV, elemXL,
         elemRot, elemLH, elemLS, elemBS, elemAA):
        (String, Double, String, String, String, String, String, String,
         String, String, String, String, String)
    switch elem {
    case .text(let t):
        (elemFF, elemFS, elemFW, elemFSt, elemTD, elemTT, elemFV, elemXL,
         elemRot, elemLH, elemLS, elemBS, elemAA) =
            (t.fontFamily, t.fontSize, t.fontWeight, t.fontStyle,
             t.textDecoration, t.textTransform, t.fontVariant,
             t.xmlLang, t.rotate, t.lineHeight, t.letterSpacing,
             t.baselineShift, t.aaMode)
    case .textPath(let tp):
        (elemFF, elemFS, elemFW, elemFSt, elemTD, elemTT, elemFV, elemXL,
         elemRot, elemLH, elemLS, elemBS, elemAA) =
            (tp.fontFamily, tp.fontSize, tp.fontWeight, tp.fontStyle,
             tp.textDecoration, tp.textTransform, tp.fontVariant,
             tp.xmlLang, tp.rotate, tp.lineHeight, tp.letterSpacing,
             tp.baselineShift, tp.aaMode)
    default:
        return nil
    }
    var any = false
    var fontFamily: String? = nil
    var fontSize: Double? = nil
    var fontWeight: String? = nil
    var fontStyle: String? = nil
    var textDecoration: [String]? = nil
    var textTransform: String? = nil
    var fontVariant: String? = nil
    var xmlLang: String? = nil
    var rotate: Double? = nil
    var lineHeight: Double? = nil
    var letterSpacing: Double? = nil
    var baselineShift: Double? = nil
    var jasAaMode: String? = nil

    if let v = panel["font_family"] as? String, v != elemFF {
        fontFamily = v; any = true
    }
    if let v = jsonNumber(panel["font_size"]),
       abs(v - elemFS) > 1e-6 {
        fontSize = v; any = true
    }
    if let style = panel["style_name"] as? String {
        let (fw, fst): (String?, String?) = {
            switch style.trimmingCharacters(in: .whitespaces) {
            case "Regular":      return ("normal", "normal")
            case "Italic":       return ("normal", "italic")
            case "Bold":         return ("bold",   "normal")
            case "Bold Italic", "Italic Bold": return ("bold", "italic")
            default: return (nil, nil)
            }
        }()
        if let fw = fw, fw != elemFW { fontWeight = fw; any = true }
        if let fst = fst, fst != elemFSt { fontStyle = fst; any = true }
    }
    // text-decoration: preserve foreign element tokens (e.g. `overline`)
    // via `textDecorationWithFlags`, splitting on whitespace (Item 271).
    let underline = jsonBool(panel["underline"]) ?? false
    let strikethrough = jsonBool(panel["strikethrough"]) ?? false
    let panelTdOrdered: [String] = textDecorationWithFlags(
        existing: elemTD,
        underline: underline,
        strikethrough: strikethrough
    )
    .split(whereSeparator: { $0.isWhitespace })
    .map(String.init)
    .filter { $0 != "none" && !$0.isEmpty }
    let panelTd = panelTdOrdered.sorted()
    let elemTdParsed: [String] = elemTD
        .split(whereSeparator: { $0.isWhitespace })
        .map(String.init)
        .filter { $0 != "none" && !$0.isEmpty }
        .sorted()
    if panelTd != elemTdParsed {
        textDecoration = panelTdOrdered; any = true
    }
    // text-transform: preserve foreign values (e.g. `lowercase`/`capitalize`).
    let allCaps = jsonBool(panel["all_caps"]) ?? false
    let tt = allCaps ? "uppercase" : (elemTT == "uppercase" ? "" : elemTT)
    if tt != elemTT { textTransform = tt; any = true }
    // font-variant: preserve foreign values (e.g. `petite-caps`).
    let smallCaps = jsonBool(panel["small_caps"]) ?? false
    let fv = (smallCaps && !allCaps) ? "small-caps" : (elemFV == "small-caps" ? "" : elemFV)
    if fv != elemFV { fontVariant = fv; any = true }
    if let v = panel["language"] as? String, v != elemXL {
        xmlLang = v; any = true
    }
    // Character rotation: Double on the panel, string on the element.
    let rot = jsonNumber(panel["character_rotation"]) ?? 0.0
    let rotStr = rot == 0.0 ? "" : _fmtNum(rot)
    if rotStr != elemRot {
        rotate = rot == 0.0 ? nil : rot
        if rotate != nil { any = true }
    }
    // Leading → line_height (pt). Element stores as CSS length
    // string; empty round-trips to auto (120% of font_size).
    let leading = jsonNumber(panel["leading"])
    let elemLhVal = _parsePtValue(elemLH) ?? (elemFS * 1.2)
    if let leading = leading, abs(leading - elemLhVal) > 1e-6 {
        lineHeight = leading; any = true
    }
    // Tracking → letter_spacing (em). Leave untouched element letter-spacing
    // alone (including sub-4dp values on unrelated presses); when changed,
    // clamp sub-4dp values to +0.0 (Item 269/271).
    let tracking = jsonNumber(panel["tracking"]) ?? 0.0
    let elemTracking = (_parseEmValue(elemLS) ?? 0.0) * 1000.0
    if abs(tracking - elemTracking) > 1e-6 {
        let rawLs = tracking / 1000.0
        let panelLs = abs(rawLs) < 0.00005 ? 0.0 : rawLs
        let elemLsVal = elemTracking / 1000.0
        if abs(panelLs - elemLsVal) > 1e-9 {
            letterSpacing = panelLs; any = true
        }
    }
    // Baseline shift numeric: preserve unreadable element shifts (4px/30%)
    // when numeric shift is 0 and super/sub are off (Item 271).
    let superOn = jsonBool(panel["superscript"]) ?? false
    let subOn = jsonBool(panel["subscript"]) ?? false
    if !superOn && !subOn {
        let bs = jsonNumber(panel["baseline_shift"]) ?? 0.0
        if bs != 0.0 || isKnownBaselineShift(elemBS) {
            let elemBsVal = _parsePtValue(elemBS) ?? 0.0
            if abs(bs - elemBsVal) > 1e-6 {
                baselineShift = bs; any = true
            }
        }
    }
    // Anti-aliasing → jas_aa_mode.
    let aaRaw = (panel["anti_aliasing"] as? String) ?? "Sharp"
    let aaMode = (aaRaw == "Sharp" || aaRaw.isEmpty) ? "" : aaRaw
    if aaMode != elemAA {
        jasAaMode = aaMode; any = true
    }

    if !any { return nil }
    return Tspan(
        id: 0, content: "",
        baselineShift: baselineShift,
        fontFamily: fontFamily, fontSize: fontSize,
        fontStyle: fontStyle, fontVariant: fontVariant,
        fontWeight: fontWeight,
        jasAaMode: jasAaMode,
        letterSpacing: letterSpacing,
        lineHeight: lineHeight,
        rotate: rotate,
        textDecoration: textDecoration,
        textTransform: textTransform,
        xmlLang: xmlLang
    )
}

/// Parse a CSS pt-length ("5pt") into a Double. Empty → nil.
private func _parsePtValue(_ s: String) -> Double? {
    let trimmed = s.trimmingCharacters(in: .whitespaces)
    if trimmed.isEmpty { return nil }
    if trimmed.hasSuffix("pt") {
        return Double(trimmed.dropLast(2))
    }
    return Double(trimmed)
}

/// Parse a CSS em-length ("0.025em") into a Double. Empty → nil.
private func _parseEmValue(_ s: String) -> Double? {
    let trimmed = s.trimmingCharacters(in: .whitespaces)
    if trimmed.isEmpty { return nil }
    if trimmed.hasSuffix("em") {
        return Double(trimmed.dropLast(2))
    }
    return Double(trimmed)
}

/// Push the Character panel state to the selected text element(s) —
/// FIELD-SCOPED.
///
/// `edited` names the panel field the user just committed. Only the
/// `CharacterEditGroup` that field owns is taken from panel state; every
/// other character attribute is preserved from the element being edited, per
/// element. A field that owns no element attribute (the seven `snap_*` flags,
/// the section-visibility flags) writes NOTHING — not even an undo step.
///
/// This is the law because the panel is not a picture of the selection:
/// nudging Tracking on a 30pt bold italic underlined Georgia run used to
/// reset it to the panel's 12pt sans-serif defaults — sixteen attributes
/// clobbered by one edit. The panel view's live-override push
/// (`commitPanelWrite`) mitigated that for edits arriving through the panel
/// widgets, but it is not the same thing as a field-scoped apply: it does
/// nothing for the per-range route or for any caller that applies without
/// going through the view. See `transcripts/CHARACTER.md` "The field-scoped
/// apply law"; the reference states the field → group table in
/// `workspace_interpreter/character_law.py`.
func applyCharacterPanelToSelection(
    store: StateStore, controller: Controller, edited: String
) {
    // A field owning no element attribute must not reach the document.
    guard let group = CharacterEditGroup.fromField(edited) else { return }
    applyCharacterPanelGroupToSelection(store: store, controller: controller,
                                        group: group)
}

private func applyCharacterPanelGroupToSelection(
    store: StateStore, controller: Controller, group: CharacterEditGroup
) {
    // Caret-only edit session: prime the session's pending override so
    // the next-typed character picks up the new attrs, then return
    // WITHOUT rewriting the element. A bare caret has no character range
    // to restyle, so the panel click is purely "set the next-typed
    // style"; the existing text in the element is left untouched.
    // Mirrors Rust apply_character_panel_to_selection's caret route,
    // which returns early after priming the pending override.
    if let session = controller.model.currentEditSession,
       !session.hasSelection {
        var p = store.getPanelState("character_panel_content")
        let doc = controller.model.document
        if pathIsValid(doc, session.path) {
            let elem = doc.getElement(session.path)
            // The group's SIBLING fields come from the element here too (see
            // characterPanelWithElementSiblings), so priming the next-typed
            // character cannot drop a decoration token the element has.
            // Restricting the template to the edited group is banked in
            // CHARACTER.md's follow-ups: replacing the WHOLE template is this
            // route's existing semantic.
            if let base = CharacterAttrs(element: elem) {
                p = characterPanelWithElementSiblings(p, base: base, group: group)
            }
            let template = buildPanelPendingTemplate(p, elem)
            // Preserve any pending fill override from the Color panel (TSPAN.md,
            // Row 623): the Character panel owns typographic fields, not fill.
            let preservedFill = session.pendingOverride?.fill
            session.clearPendingOverride()
            if let tpl = template {
                let merged = (tpl.fill == nil && preservedFill != nil)
                    ? mergeFields(tpl, fill: preservedFill)
                    : tpl
                session.setPendingOverride(merged)
            } else if let fill = preservedFill {
                session.setPendingOverride(mergeFields(Tspan.defaultTspan(), fill: fill))
            }
            return
        }
    }

    // Per-range write: when the active edit session has a range
    // selection, apply the panel state to that range only via
    // splitTspanRange + mergeTspanOverrides + mergeTspans. The
    // rest of the edited element is left untouched.
    if let session = controller.model.currentEditSession,
       session.hasSelection {
        // A group with no tspan-level representation can express nothing on a
        // range, so it must not push an undo step that changes nothing — the
        // same clause a UI-only field gets.
        if !group.writesTspanField { return }
        var p = store.getPanelState("character_panel_content")
        let doc = controller.model.document
        if pathIsValid(doc, session.path) {
            let elem = doc.getElement(session.path)
            let (lo, hi) = session.selectionRange
            // Field-scoped here too: build the panel's override template,
            // then clear every field outside the edited group so
            // mergeTspanOverrides leaves the range's other attributes alone.
            // Without the restriction a Tracking edit on a selected range
            // stamped the panel's family / size / weight / decoration over
            // it — the same clobber as the whole-element route. The edited
            // group's SIBLING fields come from the ELEMENT, never from panel
            // state (characterPanelWithElementSiblings).
            let baseOpt = CharacterAttrs(element: elem)
            if let base = baseOpt {
                p = characterPanelWithElementSiblings(p, base: base, group: group)
            }
            let overrides = restrictTspanOverrides(buildPanelFullOverrides(p, base: baseOpt),
                                                   to: group)
            let newElem: Element?
            switch elem {
            case .text(let t):
                let newTspans = applyOverridesToTspanRange(
                    t.tspans, charStart: lo, charEnd: hi,
                    overrides: overrides, elem: elem)
                newElem = .text(t.withTspans(newTspans))
            case .textPath(let tp):
                let newTspans = applyOverridesToTspanRange(
                    tp.tspans, charStart: lo, charEnd: hi,
                    overrides: overrides, elem: elem)
                newElem = .textPath(tp.withTspans(newTspans))
            default:
                newElem = nil
            }
            if let ne = newElem {
                // controller.setDocument -> editDocument self-brackets one step.
                controller.setDocument(doc.replaceElement(session.path, with: ne))
            }
            return
        }
    }

    // Whole-element route. PER ELEMENT: the group's attributes come from
    // panel state and every other attribute is lifted from THIS element, so
    // a multi-element selection keeps each element's own values (and the
    // Leading group's Auto test reads each element's own font size).
    // setSelectionTextAttributes -> editDocument self-brackets one undo step,
    // and is a no-op when nothing in the selection is text.
    if !controller.model.document.selection.isEmpty {
        controller.setSelectionTextAttributes(perElement: { elem in
            guard let base = CharacterAttrs(element: elem) else { return [:] }
            return characterAttrsForGroup(base, store: store, group: group)
        })
    }
}

/// Check if a state key lives under the Character-panel scope.
func isCharacterPanelKey(_ key: String) -> Bool {
    characterPanelKeys.contains(key)
}

/// Push the YAML-stored paragraph panel state onto every paragraph
/// wrapper tspan inside the selection. Per the identity-value rule,
/// attrs equal to their default are *omitted* (set to nil) rather
/// than written. The seven alignment radio bools collapse to one
/// `(text-align, text-align-last)` pair per the §Alignment
/// sub-mapping; bullets and numbered_list both write the single
/// `jasListStyle` attribute. Phase 4.
public func applyParagraphPanelToSelection(store: StateStore, controller: Controller, edited: String? = nil) {
    let p = store.getPanelState("paragraph_panel_content")
    let pid = "paragraph_panel_content"
    _ = pid

    func optD(_ v: Double) -> Double? { v == 0 ? nil : v }
    func optB(_ v: Bool) -> Bool? { v ? true : nil }

    let model = controller.model
    let doc = model.document
    let targetPaths = doc.selection.compactMap { es -> [Int]? in
        guard let el = doc.tryGetElement(es.path) else { return nil }
        switch el {
        case .text, .textPath: return es.path
        default: return nil
        }
    }
    if targetPaths.isEmpty { return }

    if let key = edited {
        let storedVal = store.getPanel(pid, key)
        let rawVal: Any?
        if storedVal == nil || storedVal is NSNull {
            switch key {
            case "align_left": rawVal = true
            case "align_center", "align_right",
                 "justify_left", "justify_center", "justify_right", "justify_all",
                 "hyphenate", "hanging_punctuation": rawVal = false
            case "bullets", "numbered_list": rawVal = ""
            case "left_indent", "right_indent", "first_line_indent",
                 "space_before", "space_after": rawVal = 0.0
            default: return
            }
        } else {
            rawVal = storedVal
        }
        enum FieldEdit {
            case align(textAlign: String?, textAlignLast: String?, textAnchor: String)
            case listStyle(String?)
            case leftIndent(Double?)
            case rightIndent(Double?)
            case firstLineIndent(Double?)
            case spaceBefore(Double?)
            case spaceAfter(Double?)
            case hyphenate(Bool?)
            case hangingPunctuation(Bool?)
        }
        let fieldEdit: FieldEdit
        switch key {
        case "align_left":
            guard jsonBool(rawVal) == true else { return }
            fieldEdit = .align(textAlign: nil, textAlignLast: nil, textAnchor: "")
        case "align_center":
            guard jsonBool(rawVal) == true else { return }
            fieldEdit = .align(textAlign: "center", textAlignLast: nil, textAnchor: "middle")
        case "align_right":
            guard jsonBool(rawVal) == true else { return }
            fieldEdit = .align(textAlign: "right", textAlignLast: nil, textAnchor: "end")
        case "justify_left":
            guard jsonBool(rawVal) == true else { return }
            fieldEdit = .align(textAlign: "justify", textAlignLast: "left", textAnchor: "")
        case "justify_center":
            guard jsonBool(rawVal) == true else { return }
            fieldEdit = .align(textAlign: "justify", textAlignLast: "center", textAnchor: "")
        case "justify_right":
            guard jsonBool(rawVal) == true else { return }
            fieldEdit = .align(textAlign: "justify", textAlignLast: "right", textAnchor: "")
        case "justify_all":
            guard jsonBool(rawVal) == true else { return }
            fieldEdit = .align(textAlign: "justify", textAlignLast: "justify", textAnchor: "")
        case "bullets", "numbered_list":
            guard let s = rawVal as? String else { return }
            fieldEdit = .listStyle(s.isEmpty ? nil : s)
        case "left_indent":
            guard let n = jsonNumber(rawVal) else { return }
            fieldEdit = .leftIndent(optD(n))
        case "right_indent":
            guard let n = jsonNumber(rawVal) else { return }
            fieldEdit = .rightIndent(optD(n))
        case "first_line_indent":
            guard let n = jsonNumber(rawVal) else { return }
            fieldEdit = .firstLineIndent(optD(n))
        case "space_before":
            guard let n = jsonNumber(rawVal) else { return }
            fieldEdit = .spaceBefore(optD(n))
        case "space_after":
            guard let n = jsonNumber(rawVal) else { return }
            fieldEdit = .spaceAfter(optD(n))
        case "hyphenate":
            guard let b = jsonBool(rawVal) else { return }
            fieldEdit = .hyphenate(optB(b))
        case "hanging_punctuation":
            guard let b = jsonBool(rawVal) else { return }
            fieldEdit = .hangingPunctuation(optB(b))
        default:
            return
        }

        func applyOne(_ w: Tspan) -> Tspan {
            switch fieldEdit {
            case .align(let ta, let tal, _):
                return withParagraphAttrs(
                    w, textAlign: ta, textAlignLast: tal,
                    textIndent: w.textIndent,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: w.jasListStyle)
            case .listStyle(let ls):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: w.textIndent,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: ls)
            case .leftIndent(let v):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: w.textIndent,
                    jasLeftIndent: v, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: w.jasListStyle)
            case .rightIndent(let v):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: w.textIndent,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: v,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: w.jasListStyle)
            case .firstLineIndent(let v):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: v,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: w.jasListStyle)
            case .spaceBefore(let v):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: w.textIndent,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: v, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: w.jasListStyle)
            case .spaceAfter(let v):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: w.textIndent,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: v,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: w.jasListStyle)
            case .hyphenate(let v):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: w.textIndent,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: v, jasHangingPunctuation: w.jasHangingPunctuation,
                    jasListStyle: w.jasListStyle)
            case .hangingPunctuation(let v):
                return withParagraphAttrs(
                    w, textAlign: w.textAlign, textAlignLast: w.textAlignLast,
                    textIndent: w.textIndent,
                    jasLeftIndent: w.jasLeftIndent, jasRightIndent: w.jasRightIndent,
                    jasSpaceBefore: w.jasSpaceBefore, jasSpaceAfter: w.jasSpaceAfter,
                    jasHyphenate: w.jasHyphenate, jasHangingPunctuation: v,
                    jasListStyle: w.jasListStyle)
            }
        }

        var newDoc = doc
        for path in targetPaths {
            let elem = newDoc.getElement(path)
            let newElem: Element?
            switch elem {
            case .text(let t):
                var tspans = t.tspans
                for i in ensureParagraphWrapper(&tspans) {
                    tspans[i] = applyOne(tspans[i])
                }
                var nt = t.withTspans(tspans)
                if case .align(_, _, let ta) = fieldEdit, !nt.isAreaText {
                    nt.textAnchor = ta
                }
                newElem = .text(nt)
            case .textPath(let tp):
                var tspans = tp.tspans
                for i in ensureParagraphWrapper(&tspans) {
                    tspans[i] = applyOne(tspans[i])
                }
                newElem = .textPath(tp.withTspans(tspans))
            default:
                newElem = nil
            }
            if let ne = newElem {
                newDoc = newDoc.replaceElement(path, with: ne)
            }
        }
        controller.setDocument(newDoc)
        return
    }

    let leftIndent = jsonNumber(p["left_indent"]) ?? 0
    let rightIndent = jsonNumber(p["right_indent"]) ?? 0
    let firstLineIndent = jsonNumber(p["first_line_indent"]) ?? 0
    let spaceBefore = jsonNumber(p["space_before"]) ?? 0
    let spaceAfter = jsonNumber(p["space_after"]) ?? 0
    let hyph = jsonBool(p["hyphenate"]) ?? false
    let hangPunct = jsonBool(p["hanging_punctuation"]) ?? false
    let bullets = (p["bullets"] as? String) ?? ""
    let numbered = (p["numbered_list"] as? String) ?? ""
    let listStyle: String? = !bullets.isEmpty ? bullets
        : (!numbered.isEmpty ? numbered : nil)

    // Alignment radio → (text-align, text-align-last). Default
    // ALIGN_LEFT_BUTTON omits both attrs per identity rule.
    let alignCenter = jsonBool(p["align_center"]) ?? false
    let alignRight = jsonBool(p["align_right"]) ?? false
    let justifyLeft = jsonBool(p["justify_left"]) ?? false
    let justifyCenter = jsonBool(p["justify_center"]) ?? false
    let justifyRight = jsonBool(p["justify_right"]) ?? false
    let justifyAll = jsonBool(p["justify_all"]) ?? false
    let textAlign: String?
    let textAlignLast: String?
    if alignCenter { textAlign = "center"; textAlignLast = nil }
    else if alignRight { textAlign = "right"; textAlignLast = nil }
    else if justifyLeft { textAlign = "justify"; textAlignLast = "left" }
    else if justifyCenter { textAlign = "justify"; textAlignLast = "center" }
    else if justifyRight { textAlign = "justify"; textAlignLast = "right" }
    else if justifyAll { textAlign = "justify"; textAlignLast = "justify" }
    else { textAlign = nil; textAlignLast = nil }
    // POINT text's alignment is `text-anchor` on the <text>, never the wrapper
    // (PARAGRAPH.md §Storage): centre -> middle, right -> end, everything else
    // -> start, the identity value, stored as "". Mirrors Rust
    // `paragraph_host::paragraph_text_anchor`; vector
    // test_fixtures/paragraph_apply/text_anchor.json.
    let textAnchor = alignCenter ? "middle" : (alignRight ? "end" : "")

    // controller.setDocument below -> editDocument self-brackets one undo step.
    var newDoc = doc
    for path in targetPaths {
        let elem = newDoc.getElement(path)
        let newElem: Element?
        switch elem {
        case .text(let t):
            var tspans = t.tspans
            // Insert empty wrapper (or repair a wrapper that has
            // accidentally accumulated body content) — see
            // `ensureParagraphWrapper` for rationale.
            let wrapperIdx = ensureParagraphWrapper(&tspans)
            for i in wrapperIdx {
                tspans[i] = withParagraphAttrs(
                    tspans[i],
                    textAlign: textAlign, textAlignLast: textAlignLast,
                    textIndent: firstLineIndent == 0 ? nil : firstLineIndent,
                    jasLeftIndent: optD(leftIndent),
                    jasRightIndent: optD(rightIndent),
                    jasSpaceBefore: optD(spaceBefore),
                    jasSpaceAfter: optD(spaceAfter),
                    jasHyphenate: optB(hyph),
                    jasHangingPunctuation: optB(hangPunct),
                    jasListStyle: listStyle)
            }
            var nt = t.withTspans(tspans)
            // Area text's anchor is inert (`anchorShift`), so it keeps the
            // file's; text on a path has no anchor field.
            if !nt.isAreaText { nt.textAnchor = textAnchor }
            newElem = .text(nt)
        case .textPath(let tp):
            var tspans = tp.tspans
            let wrapperIdx = ensureParagraphWrapper(&tspans)
            for i in wrapperIdx {
                tspans[i] = withParagraphAttrs(
                    tspans[i],
                    textAlign: textAlign, textAlignLast: textAlignLast,
                    textIndent: firstLineIndent == 0 ? nil : firstLineIndent,
                    jasLeftIndent: optD(leftIndent),
                    jasRightIndent: optD(rightIndent),
                    jasSpaceBefore: optD(spaceBefore),
                    jasSpaceAfter: optD(spaceAfter),
                    jasHyphenate: optB(hyph),
                    jasHangingPunctuation: optB(hangPunct),
                    jasListStyle: listStyle)
            }
            newElem = .textPath(tp.withTspans(tspans))
        default:
            newElem = nil
        }
        if let ne = newElem {
            newDoc = newDoc.replaceElement(path, with: ne)
        }
    }
    controller.setDocument(newDoc)
}

/// The Paragraph panel's store scope.
let paragraphPanelScopeId = "paragraph_panel_content"

/// Give the Paragraph panel's scope its YAML defaults if it has none yet, so a
/// first menu command on a fresh model reads defaults, not absences.
func seedParagraphPanelScope(_ store: StateStore) {
    if !store.hasPanel(paragraphPanelScopeId), let ws = WorkspaceData.load() {
        store.initPanel(paragraphPanelScopeId, defaults: ws.panelStateDefaults(paragraphPanelScopeId))
    }
}

/// Reset every Paragraph panel control to its default per
/// PARAGRAPH.md §Reset Panel and remove the corresponding
/// `jas:*` / `text-*` attributes from every paragraph wrapper tspan
/// in the selection (defaults appear as absence, identity rule).
public func resetParagraphPanel(store: StateStore, controller: Controller) {
    let pid = "paragraph_panel_content"
    // Reset panel-local fields to their YAML defaults.
    store.setPanel(pid, "align_left", true)
    store.setPanel(pid, "align_center", false)
    store.setPanel(pid, "align_right", false)
    store.setPanel(pid, "justify_left", false)
    store.setPanel(pid, "justify_center", false)
    store.setPanel(pid, "justify_right", false)
    store.setPanel(pid, "justify_all", false)
    store.setPanel(pid, "bullets", "")
    store.setPanel(pid, "numbered_list", "")
    store.setPanel(pid, "left_indent", 0.0)
    store.setPanel(pid, "right_indent", 0.0)
    store.setPanel(pid, "first_line_indent", 0.0)
    store.setPanel(pid, "space_before", 0.0)
    store.setPanel(pid, "space_after", 0.0)
    store.setPanel(pid, "hyphenate", false)
    store.setPanel(pid, "hanging_punctuation", false)
    applyParagraphPanelToSelection(store: store, controller: controller)
}

/// 11 Justification-dialog field values, packed for one commit pass.
/// `nil` means the field was blank (mixed selection) and should not
/// write — the existing wrapper attr stays. Phase 8.
public struct JustificationDialogValues {
    public var wordSpacingMin: Double?
    public var wordSpacingDesired: Double?
    public var wordSpacingMax: Double?
    public var letterSpacingMin: Double?
    public var letterSpacingDesired: Double?
    public var letterSpacingMax: Double?
    public var glyphScalingMin: Double?
    public var glyphScalingDesired: Double?
    public var glyphScalingMax: Double?
    public var autoLeading: Double?
    public var singleWordJustify: String?

    public init(wordSpacingMin: Double? = nil, wordSpacingDesired: Double? = nil,
                wordSpacingMax: Double? = nil,
                letterSpacingMin: Double? = nil, letterSpacingDesired: Double? = nil,
                letterSpacingMax: Double? = nil,
                glyphScalingMin: Double? = nil, glyphScalingDesired: Double? = nil,
                glyphScalingMax: Double? = nil,
                autoLeading: Double? = nil, singleWordJustify: String? = nil) {
        self.wordSpacingMin = wordSpacingMin
        self.wordSpacingDesired = wordSpacingDesired
        self.wordSpacingMax = wordSpacingMax
        self.letterSpacingMin = letterSpacingMin
        self.letterSpacingDesired = letterSpacingDesired
        self.letterSpacingMax = letterSpacingMax
        self.glyphScalingMin = glyphScalingMin
        self.glyphScalingDesired = glyphScalingDesired
        self.glyphScalingMax = glyphScalingMax
        self.autoLeading = autoLeading
        self.singleWordJustify = singleWordJustify
    }
}

/// Commit the 11 Justification-dialog fields onto every paragraph
/// wrapper tspan in the selection. Per the identity-value rule each
/// value at its spec default (word-spacing 80/100/133, letter-
/// spacing 0/0/0, glyph-scaling 100/100/100, auto-leading 120,
/// single-word-justify 'justify') writes nil so the wrapper attr is
/// omitted. Phase 8.
public func applyJustificationDialogToSelection(
    _ v: JustificationDialogValues, controller: Controller
) {
    func optN(_ value: Double?, default def: Double) -> Double? {
        value.flatMap { abs($0 - def) < 1e-6 ? nil : $0 }
    }
    let wsMin = optN(v.wordSpacingMin, default: 80)
    let wsDes = optN(v.wordSpacingDesired, default: 100)
    let wsMax = optN(v.wordSpacingMax, default: 133)
    let lsMin = optN(v.letterSpacingMin, default: 0)
    let lsDes = optN(v.letterSpacingDesired, default: 0)
    let lsMax = optN(v.letterSpacingMax, default: 0)
    let gsMin = optN(v.glyphScalingMin, default: 100)
    let gsDes = optN(v.glyphScalingDesired, default: 100)
    let gsMax = optN(v.glyphScalingMax, default: 100)
    let auto = optN(v.autoLeading, default: 120)
    let swj = v.singleWordJustify.flatMap { $0 == "justify" ? nil : $0 }
    // A nil field was BLANK in the dialog (the paragraphs differ) and leaves
    // each wrapper's own value; a given value writes, omitted at its identity.
    func write(_ t: Tspan) -> Tspan {
        func pick<T>(_ given: T?, _ written: T?, _ existing: T?) -> T? { given == nil ? existing : written }
        return withJustificationAttrs(
            t,
            wsMin: pick(v.wordSpacingMin, wsMin, t.jasWordSpacingMin),
            wsDes: pick(v.wordSpacingDesired, wsDes, t.jasWordSpacingDesired),
            wsMax: pick(v.wordSpacingMax, wsMax, t.jasWordSpacingMax),
            lsMin: pick(v.letterSpacingMin, lsMin, t.jasLetterSpacingMin),
            lsDes: pick(v.letterSpacingDesired, lsDes, t.jasLetterSpacingDesired),
            lsMax: pick(v.letterSpacingMax, lsMax, t.jasLetterSpacingMax),
            gsMin: pick(v.glyphScalingMin, gsMin, t.jasGlyphScalingMin),
            gsDes: pick(v.glyphScalingDesired, gsDes, t.jasGlyphScalingDesired),
            gsMax: pick(v.glyphScalingMax, gsMax, t.jasGlyphScalingMax),
            autoLeading: pick(v.autoLeading, auto, t.jasAutoLeading),
            swj: pick(v.singleWordJustify, swj, t.jasSingleWordJustify))
    }

    let model = controller.model
    let doc = model.document
    let targetPaths = doc.selection.compactMap { es -> [Int]? in
        guard let el = doc.tryGetElement(es.path) else { return nil }
        switch el {
        case .text, .textPath: return es.path
        default: return nil
        }
    }
    if targetPaths.isEmpty { return }
    // controller.setDocument below -> editDocument self-brackets one undo step.
    var newDoc = doc
    for path in targetPaths {
        let elem = newDoc.getElement(path)
        let newElem: Element?
        switch elem {
        case .text(let t):
            var tspans = t.tspans
            let wrapperIdx = ensureParagraphWrapper(&tspans)
            for i in wrapperIdx {
                tspans[i] = write(tspans[i])
            }
            newElem = .text(t.withTspans(tspans))
        case .textPath(let tp):
            var tspans = tp.tspans
            let wrapperIdx = ensureParagraphWrapper(&tspans)
            for i in wrapperIdx {
                tspans[i] = write(tspans[i])
            }
            newElem = .textPath(tp.withTspans(tspans))
        default:
            newElem = nil
        }
        if let ne = newElem {
            newDoc = newDoc.replaceElement(path, with: ne)
        }
    }
    controller.setDocument(newDoc)
}

/// 8 Hyphenation-dialog field values (master + 7 sub-controls).
/// `nil` means the dialog field was blank (mixed selection) and
/// should not write. Phase 9.
public struct HyphenationDialogValues {
    public var hyphenate: Bool?
    public var minWord: Double?
    public var minBefore: Double?
    public var minAfter: Double?
    public var limit: Double?
    public var zone: Double?
    public var bias: Double?
    public var capitalized: Bool?

    public init(hyphenate: Bool? = nil,
                minWord: Double? = nil, minBefore: Double? = nil,
                minAfter: Double? = nil, limit: Double? = nil,
                zone: Double? = nil, bias: Double? = nil,
                capitalized: Bool? = nil) {
        self.hyphenate = hyphenate
        self.minWord = minWord
        self.minBefore = minBefore
        self.minAfter = minAfter
        self.limit = limit
        self.zone = zone
        self.bias = bias
        self.capitalized = capitalized
    }
}

/// Commit the master + 7 Hyphenation-dialog fields onto every paragraph
/// wrapper tspan in the selection. Per the identity-value rule each
/// value at its spec default (master off, 3/1/1, 0, 0, 0, off) writes
/// nil so the wrapper attr is omitted. Also mirrors the master toggle
/// to the panel.hyphenate state so the main panel checkbox reflects
/// the dialog commit immediately. Phase 9.
public func applyHyphenationDialogToSelection(
    _ v: HyphenationDialogValues, controller: Controller, store: StateStore
) {
    func optN(_ value: Double?, default def: Double) -> Double? {
        value.flatMap { abs($0 - def) < 1e-6 ? nil : $0 }
    }
    func optB(_ value: Bool?) -> Bool? {
        value.flatMap { $0 ? true : nil }
    }
    let hyph = optB(v.hyphenate)
    // Ruled 2026-10-15 (A2): what the layout reads an absent attribute as.
    let minWord = optN(v.minWord, default: 6)
    let minBefore = optN(v.minBefore, default: 2)
    let minAfter = optN(v.minAfter, default: 2)
    let limit = optN(v.limit, default: 0)
    let zone = optN(v.zone, default: 0)
    let bias = optN(v.bias, default: 0)
    let cap = optB(v.capitalized)
    // A nil field was BLANK in the dialog (the paragraphs differ) and leaves
    // each wrapper's own value; a given value writes, omitted at its identity.
    func writeHyphenation(_ t: Tspan) -> Tspan {
        func pick<T>(_ given: T?, _ written: T?, _ existing: T?) -> T? { given == nil ? existing : written }
        return withHyphenationAttrs(
            t,
            hyphenate: pick(v.hyphenate, hyph, t.jasHyphenate),
            minWord: pick(v.minWord, minWord, t.jasHyphenateMinWord),
            minBefore: pick(v.minBefore, minBefore, t.jasHyphenateMinBefore),
            minAfter: pick(v.minAfter, minAfter, t.jasHyphenateMinAfter),
            limit: pick(v.limit, limit, t.jasHyphenateLimit),
            zone: pick(v.zone, zone, t.jasHyphenateZone),
            bias: pick(v.bias, bias, t.jasHyphenateBias),
            capitalized: pick(v.capitalized, cap, t.jasHyphenateCapitalized))
    }

    let model = controller.model
    let doc = model.document
    let targetPaths = doc.selection.compactMap { es -> [Int]? in
        guard let el = doc.tryGetElement(es.path) else { return nil }
        switch el {
        case .text, .textPath: return es.path
        default: return nil
        }
    }
    if targetPaths.isEmpty { return }
    // controller.setDocument below -> editDocument self-brackets one undo step.
    var newDoc = doc
    for path in targetPaths {
        let elem = newDoc.getElement(path)
        let newElem: Element?
        switch elem {
        case .text(let t):
            var tspans = t.tspans
            let wrapperIdx = ensureParagraphWrapper(&tspans)
            for i in wrapperIdx {
                tspans[i] = writeHyphenation(tspans[i])
            }
            newElem = .text(t.withTspans(tspans))
        case .textPath(let tp):
            var tspans = tp.tspans
            let wrapperIdx = ensureParagraphWrapper(&tspans)
            for i in wrapperIdx {
                tspans[i] = writeHyphenation(tspans[i])
            }
            newElem = .textPath(tp.withTspans(tspans))
        default:
            newElem = nil
        }
        if let ne = newElem {
            newDoc = newDoc.replaceElement(path, with: ne)
        }
    }
    controller.setDocument(newDoc)
    if let h = v.hyphenate {
        store.setPanel("paragraph_panel_content", "hyphenate", h)
    }
}

/// Replace the master + 7 Hyphenation-dialog attrs on a Tspan;
/// preserve all other fields. Phase 9 helper.
private func withHyphenationAttrs(
    _ t: Tspan,
    hyphenate: Bool?,
    minWord: Double?, minBefore: Double?, minAfter: Double?,
    limit: Double?, zone: Double?, bias: Double?, capitalized: Bool?
) -> Tspan {
    Tspan(
        id: t.id, content: t.content,
        baselineShift: t.baselineShift, dx: t.dx,
        fill: t.fill,
        stroke: t.stroke,
        fontFamily: t.fontFamily, fontSize: t.fontSize,
        fontStyle: t.fontStyle, fontVariant: t.fontVariant,
        fontWeight: t.fontWeight,
        jasAaMode: t.jasAaMode, jasFractionalWidths: t.jasFractionalWidths,
        jasKerningMode: t.jasKerningMode, jasNoBreak: t.jasNoBreak,
        jasRole: t.jasRole,
        jasLeftIndent: t.jasLeftIndent, jasRightIndent: t.jasRightIndent,
        jasHyphenate: hyphenate,
        jasHangingPunctuation: t.jasHangingPunctuation,
        jasListStyle: t.jasListStyle,
        textAlign: t.textAlign, textAlignLast: t.textAlignLast,
        textIndent: t.textIndent,
        jasSpaceBefore: t.jasSpaceBefore, jasSpaceAfter: t.jasSpaceAfter,
        jasWordSpacingMin: t.jasWordSpacingMin,
        jasWordSpacingDesired: t.jasWordSpacingDesired,
        jasWordSpacingMax: t.jasWordSpacingMax,
        jasLetterSpacingMin: t.jasLetterSpacingMin,
        jasLetterSpacingDesired: t.jasLetterSpacingDesired,
        jasLetterSpacingMax: t.jasLetterSpacingMax,
        jasGlyphScalingMin: t.jasGlyphScalingMin,
        jasGlyphScalingDesired: t.jasGlyphScalingDesired,
        jasGlyphScalingMax: t.jasGlyphScalingMax,
        jasAutoLeading: t.jasAutoLeading,
        jasSingleWordJustify: t.jasSingleWordJustify,
        jasHyphenateMinWord: minWord,
        jasHyphenateMinBefore: minBefore,
        jasHyphenateMinAfter: minAfter,
        jasHyphenateLimit: limit,
        jasHyphenateZone: zone,
        jasHyphenateBias: bias,
        jasHyphenateCapitalized: capitalized,
        letterSpacing: t.letterSpacing, lineHeight: t.lineHeight,
        rotate: t.rotate, styleName: t.styleName,
        textDecoration: t.textDecoration, textRendering: t.textRendering,
        textTransform: t.textTransform, transform: t.transform,
        xmlLang: t.xmlLang)
}

/// Replace the 11 Justification-dialog attrs on a Tspan; preserve all
/// other fields. Phase 8 helper.
private func withJustificationAttrs(
    _ t: Tspan,
    wsMin: Double?, wsDes: Double?, wsMax: Double?,
    lsMin: Double?, lsDes: Double?, lsMax: Double?,
    gsMin: Double?, gsDes: Double?, gsMax: Double?,
    autoLeading: Double?, swj: String?
) -> Tspan {
    Tspan(
        id: t.id, content: t.content,
        baselineShift: t.baselineShift, dx: t.dx,
        fill: t.fill,
        stroke: t.stroke,
        fontFamily: t.fontFamily, fontSize: t.fontSize,
        fontStyle: t.fontStyle, fontVariant: t.fontVariant,
        fontWeight: t.fontWeight,
        jasAaMode: t.jasAaMode, jasFractionalWidths: t.jasFractionalWidths,
        jasKerningMode: t.jasKerningMode, jasNoBreak: t.jasNoBreak,
        jasRole: t.jasRole,
        jasLeftIndent: t.jasLeftIndent, jasRightIndent: t.jasRightIndent,
        jasHyphenate: t.jasHyphenate,
        jasHangingPunctuation: t.jasHangingPunctuation,
        jasListStyle: t.jasListStyle,
        textAlign: t.textAlign, textAlignLast: t.textAlignLast,
        textIndent: t.textIndent,
        jasSpaceBefore: t.jasSpaceBefore, jasSpaceAfter: t.jasSpaceAfter,
        jasWordSpacingMin: wsMin, jasWordSpacingDesired: wsDes,
        jasWordSpacingMax: wsMax,
        jasLetterSpacingMin: lsMin, jasLetterSpacingDesired: lsDes,
        jasLetterSpacingMax: lsMax,
        jasGlyphScalingMin: gsMin, jasGlyphScalingDesired: gsDes,
        jasGlyphScalingMax: gsMax,
        jasAutoLeading: autoLeading, jasSingleWordJustify: swj,
        jasHyphenateMinWord: t.jasHyphenateMinWord,
        jasHyphenateMinBefore: t.jasHyphenateMinBefore,
        jasHyphenateMinAfter: t.jasHyphenateMinAfter,
        jasHyphenateLimit: t.jasHyphenateLimit,
        jasHyphenateZone: t.jasHyphenateZone,
        jasHyphenateBias: t.jasHyphenateBias,
        jasHyphenateCapitalized: t.jasHyphenateCapitalized,
        letterSpacing: t.letterSpacing, lineHeight: t.lineHeight,
        rotate: t.rotate, styleName: t.styleName,
        textDecoration: t.textDecoration, textRendering: t.textRendering,
        textTransform: t.textTransform, transform: t.transform,
        xmlLang: t.xmlLang)
}

/// The payload the `notify_panel_state_changed` platform effect carries.
///
/// Either a bare panel id (the caller does not know which field changed) or
/// `["panel": id, "field": key]` when it does. The FIELD matters: the Stroke
/// panel's apply is field-scoped, so a write must be attributed to the key
/// it actually wrote — the linked arrowhead-scale mirror writes the SIBLING
/// scale, and blaming the committed field instead applied the wrong group.
/// Mirrors Rust's `apply_set_panel_state_with_ctx`, which re-applies with
/// its own `key`.
public func notifyPayload(_ panelId: String, field: String?) -> Any {
    guard let field else { return panelId }
    return ["panel": panelId, "field": field]
}

/// Unpack a `notify_panel_state_changed` payload into (panel id, field).
public func parseNotifyPayload(_ arg: Any?) -> (panel: String, field: String?)? {
    if let s = arg as? String { return (s, nil) }
    if let d = arg as? [String: Any], let p = d["panel"] as? String {
        return (p, d["field"] as? String)
    }
    return nil
}

/// Dispatch a panel-state change to the matching apply-to-selection
/// pipeline. Called after any widget write-back or `set: panel.X`
/// batch so the downstream surface (selected element, other views)
/// re-syncs. Silent no-op for panels without a subscriber.
///
/// `edited` names the panel field that just changed. The Stroke panel's
/// apply is field-scoped — it writes only that field's group and preserves
/// the rest from the element — so callers that know the key must pass it;
/// see `applyStrokePanelToSelection`.
///
/// `terminal` says the write is a finished edit (slider pointer-up, Enter or
/// blur in a value box) rather than a live drag tick. Only the Color branch
/// reads it: the two arms are `setActiveColor` (one undo step, pushes to the
/// recent strip, writes the app tier) and `setActiveColorLive`. Every other
/// panel's apply is the same either way, so they ignore it.
public func notifyPanelStateChanged(
    _ panelId: String, store: StateStore, model: Model, edited: String? = nil,
    terminal: Bool = false
) {
    switch panelId {
    case "character_panel_content":
        // Without a named field there is nothing to apply: the Character
        // apply is field-scoped, and guessing which control changed is
        // exactly what clobbered the element's font, size and decoration.
        if let edited {
            // Auto-leading is a DISPLAY concern, and it runs BEFORE the apply
            // — the same position Rust gives it (`set_character_field` →
            // `character_panel_post_write` → `apply_character_panel_to_
            // selection`, renderer.rs). It only ever rewrites stored
            // `leading`, which the FONT_SIZE group does not read, so the
            // order is observable in panel state and nowhere else.
            characterPanelPostWrite(store: store, model: model, key: edited)
            applyCharacterPanelToSelection(
                store: store, controller: Controller(model: model),
                edited: edited)
        }
    case "paragraph_panel_content":
        // Without a named field there is nothing to apply: Paragraph panel
        // writes are single-field-scoped so disagreeing fields on a mixed
        // selection are preserved. Reset Panel routes through `resetParagraphPanel`.
        if let edited {
            applyParagraphPanelToSelection(
                store: store, controller: Controller(model: model),
                edited: edited)
        }
    case "stroke_panel_content":
        // Without a named field there is nothing to apply: the Stroke
        // apply is field-scoped, and guessing which control changed is
        // exactly what clobbered the element's width.
        if let edited {
            StrokePanelDashes.becomeOwn(store, edited: edited)
            applyStrokePanelToSelection(store: store,
                                        controller: Controller(model: model),
                                        edited: edited)
        }
    case "color_panel_content":
        // Hex / sliders / mode all write to the same panel state; re-derive the
        // colour through ``colorPanelWriteColor`` — the store's channels with
        // the active paint's own channels overlaid, minus the one just edited —
        // and apply it. `terminal` picks the arm: a drag tick applies LIVE (no
        // push to recent, so dragging doesn't churn the strip), a pointer-up /
        // Enter commits (one undo step, pushes to recent, writes the app tier).
        //
        // Rust's twin is `compute_color_from_panel` over `ctx.get("panel")`,
        // with `set_active_color_live` on `oninput` and `set_active_color` on
        // `onchange` (renderer.rs render_slider / render_number_input).
        if let color = colorPanelWriteColor(store: store, model: model,
                                            edited: edited) {
            if terminal {
                ColorPanel.setActiveColor(color, model: model)
            } else {
                ColorPanel.setActiveColorLive(color, model: model)
            }
        }
    default:
        break
    }
}

/// Format a number for CSS length / value output: integers have no
/// decimal, fractions drop trailing zeros. Matches the Rust
/// `fmt_num` helper.
/// Internal rather than private so `R9GuardedCastTests` can hold it to that
/// mirror. (A verbatim second copy of CharacterPanelSync's `fmtNum`.)
func _fmtNum(_ n: Double) -> String {
    // saturatingInt mirrors Rust's `n as i64` — see fmtNum (risk R9).
    if n == n.rounded(.towardZero) {
        return String(saturatingInt(n))
    }
    var s = String(format: "%.4f", n)
    while s.hasSuffix("0") { s.removeLast() }
    if s.hasSuffix(".") { s.removeLast() }
    return s
}

// MARK: - Align panel

/// Reset the four Align panel state fields to their defaults per
/// ALIGN.md §Panel menu Reset Panel. Writes through both the
/// global `state.align_*` surface (StateStore.set) and the
/// panel-local mirrors (StateStore.setPanel).
/// Apply a `select: { target, list, scope, scope_value, mode }` effect
/// to the active panel's state. Used by tile-style panels (swatches,
/// brushes) for click-to-select semantics with optional shift / ctrl
/// modifiers. Writes through `store.setPanel(activePanelId, ...)`;
/// mirrors the Rust `apply_select_effect`.
public func applySelectEffect(_ spec: [String: Any], ctx: [String: Any], store: StateStore) {
    guard let panelId = store.getActivePanelId() else { return }
    let listField = spec["list"] as? String ?? ""
    guard !listField.isEmpty else { return }
    let scopeField = spec["scope"] as? String ?? ""
    let mode = spec["mode"] as? String ?? "auto"

    let target = valueToAny(evalExpr(spec["target"], store: store, ctx: ctx))
    let scopeValue = valueToAny(evalExpr(spec["scope_value"], store: store, ctx: ctx))

    // Read modifier state from the event ctx for mode "auto".
    let event = ctx["event"] as? [String: Any]
    let shift = jsonBool(event?["shift"]) ?? false
    let ctrlOrMeta = (jsonBool(event?["ctrl"]) ?? false)
        || (jsonBool(event?["meta"]) ?? false)
    let effectiveMode: String
    switch mode {
    case "auto":
        if shift { effectiveMode = "extend" }
        else if ctrlOrMeta { effectiveMode = "toggle" }
        else { effectiveMode = "single" }
    default: effectiveMode = mode
    }

    // Scope check — clicking into a different scope clears and resets.
    if !scopeField.isEmpty {
        let curScope = store.getPanel(panelId, scopeField)
        if !anyEqual(curScope, scopeValue) {
            store.setPanel(panelId, scopeField, scopeValue)
            store.setPanel(panelId, listField, [target as Any])
            return
        }
    }

    let curList = (store.getPanel(panelId, listField) as? [Any]) ?? []
    let newList: [Any]
    switch effectiveMode {
    case "toggle":
        if curList.contains(where: { anyEqual($0, target) }) {
            newList = curList.filter { !anyEqual($0, target) }
        } else {
            newList = curList + [target as Any]
        }
    case "extend":
        if let anchor = curList.first, let a = jsonInt(anchor), let t = jsonInt(target) {
            let lo = min(a, t), hi = max(a, t)
            newList = (lo...hi).map { $0 as Any }
        } else {
            newList = [target as Any]
        }
    default: newList = [target as Any]
    }
    store.setPanel(panelId, listField, newList)
}

/// Loose equality for `Any` values used in select-effect comparisons —
/// covers the common types stored in panel state (strings, ints, doubles,
/// bools, NSNull).
private func anyEqual(_ a: Any?, _ b: Any?) -> Bool {
    if a == nil && b == nil { return true }
    if a is NSNull && b is NSNull { return true }
    if let x = a as? String, let y = b as? String { return x == y }
    if let x = jsonBool(a), let y = jsonBool(b) { return x == y }
    if let x = jsonNumber(a), let y = jsonNumber(b) { return x == y }
    return false
}

/// One app-level colour write, as handed to the `apply_active_color` hook.
///
/// A struct rather than a dictionary so the key cannot be misspelled and the
/// `value`'s "NSNull means the user chose None" convention has one documented
/// home. `value` is the EVALUATED right-hand side of the `set:` pair — a hex
/// string, or `NSNull()` for an explicit null.
public struct ColorWrite {
    /// `"fill_color"` or `"stroke_color"`.
    public let key: String
    /// Hex string, or `NSNull()` for "no paint".
    public let value: Any
    public init(key: String, value: Any) {
        self.key = key
        self.value = value
    }
}

/// The app-level colour key a `set:` target names, or nil when it names
/// something else. Accepts the scoped spellings a YAML author may write
/// (`$state.fill_color`, `state.fill_color`) alongside the bare global, matching
/// what ``setByScopedTarget`` actually writes.
func colorStateKey(_ rawTarget: String) -> String? {
    var t = rawTarget
    if t.hasPrefix("$") { t = String(t.dropFirst()) }
    if t.hasPrefix("state.") { t = String(t.dropFirst("state.".count)) }
    return (t == "fill_color" || t == "stroke_color") ? t : nil
}

/// Apply ONE app-level colour write to both default tiers and the selection.
///
/// This is the propagation half of `set: { fill_color: … }` — the store holds
/// the value for expressions to read, and the paint has to reach the document.
/// Used by the `apply_active_color` platform-effect hook, so the YAML
/// `set_active_color` / `set_fill_none` / `set_stroke_none` /
/// `reset_fill_stroke` actions all land. Mirrors the inline behavior of
/// `ColorPanel.setActiveColor` and, key-for-key, the Rust
/// `set_app_state_field` `"fill_color"` / `"stroke_color"` arms.
///
/// The attribute comes from `write.key` — the key the effect WROTE. It used to
/// come from `fill_on_top`, which answers a different question (which swatch
/// the user is editing), and the value used to be re-read from the store, which
/// cannot report an explicit null. See the `apply_active_color` fan-out in
/// ``runOne`` for what that cost (CPTRIAGE).
public func applyActiveColorWrite(model: Model, write: ColorWrite) {
    let ctrl = Controller(model: model)
    let isFill = write.key == "fill_color"
    let color: Color? = (write.value as? String).flatMap(Color.fromHex)
    if color == nil && !(write.value is NSNull) {
        // Neither a parseable colour nor an explicit null — say nothing rather
        // than clear the paint. Matches Rust's "unparseable hex: leave
        // everything alone" arm.
        return
    }
    if isFill {
        if applyFillToEditSession(model: model, color: color, live: false) {
            return
        }
        if let color = color {
            // Colour-ONLY, exactly like ColorPanel.setActiveColor: the
            // element's fill opacity is preserved (STROKEWIDTH).
            model.appDefaultFill = ColorPanel.recolorFill(model.appDefaultFill, color)
            model.defaultFill = ColorPanel.recolorFill(model.defaultFill, color)
            if !model.document.selection.isEmpty {
                ctrl.mapSelectionFill { ColorPanel.recolorFill($0, color) }
            }
        } else {
            // BOTH tiers, as Rust's `fill_color` arm clears both: the app tier
            // is what a no-selection read falls back to, so leaving it standing
            // would answer the user's None with the seeded white.
            model.appDefaultFill = nil
            model.defaultFill = nil
            if !model.document.selection.isEmpty {
                ctrl.setSelectionFill(nil)
            }
        }
    } else {
        if let color = color {
            // Colour-ONLY: width / cap / join / dash / arrowheads and the
            // stroke opacity all stay as they are, per element.
            model.appDefaultStroke = ColorPanel.recolorStroke(model.appDefaultStroke, color)
            model.defaultStroke = ColorPanel.recolorStroke(model.defaultStroke, color)
            if !model.document.selection.isEmpty {
                ctrl.mapSelectionStrokeColor { ColorPanel.recolorStroke($0, color) }
            }
        } else {
            model.appDefaultStroke = nil
            model.defaultStroke = nil
            if !model.document.selection.isEmpty {
                ctrl.setSelectionStroke(nil)
            }
        }
    }
}

public func resetAlignPanel(store: StateStore) {
    let pid = "align_panel_content"
    store.set("align_to", "selection")
    store.set("align_key_object_path", NSNull())
    store.set("align_distribute_spacing", 0.0)
    store.set("align_use_preview_bounds", false)
    store.setPanel(pid, "align_to", "selection")
    store.setPanel(pid, "key_object_path", NSNull())
    store.setPanel(pid, "distribute_spacing_value", 0.0)
    store.setPanel(pid, "use_preview_bounds", false)
}

/// A box as an element the align algorithm can measure. Mirrors Rust
/// `align_host::plain_rect`.
private func plainRect(_ box: BBox) -> Element {
    let (x, y, width, height) = box
    return .rect(Rect(x: x, y: y, width: width, height: height))
}

/// Execute one of the 14 Align panel operations by name. The
/// operation reads the current selection, builds an
/// `AlignReference` from the store's `align_*` keys, calls the
/// algorithm, and applies the resulting translations to each
/// moved element's transform.
///
/// Zero-delta outputs are discarded. The caller is responsible
/// for taking a snapshot first — the yaml-emitted `snapshot`
/// effect runs before this handler per ALIGN.md Undo semantics.
public func applyAlignOperation(model: Model, store: StateStore, op: String) {
    let doc = model.document
    // Read the Align panel's own state by THE ALIGN INPUT LAW (AlignInput.swift),
    // as the reference and Rust do: never the mirrored globals.
    let input = AlignInput.fromPanelState(store)
    let usePreview = input.usePreviewBounds
    // Align works on the boxes the page shows: each element's own box through
    // its transform and its ancestors'. They go to the algorithm as plain
    // rectangles, so it needs no document. The leaf measurement follows Use
    // Preview Bounds, and the resolver answers for the kinds whose geometry
    // lives behind an id, in both modes.
    let leaf: (Element) -> BBox = usePreview ? alignPreviewBounds : alignGeometricBounds
    let resolver = IdIndexResolver(index: model.idIndex)
    var elements: [(ElementPath, Element)] = []
    for es in doc.selection where doc.tryGetElement(es.path) != nil {
        guard let b = elementBoxOnPage(doc, es.path, resolver, leaf) else { continue }
        elements.append((es.path, plainRect(b)))
    }
    if elements.count < 2 { return }
    let boundsFn: AlignBoundsFn = alignGeometricBounds
    let alignTo = input.alignTo

    // Build the reference.
    let reference: AlignReference
    switch alignTo {
    case "artboard":
        // ARTBOARDS.md §Selection semantics — current artboard =
        // topmost panel-selected, else first. The at-least-one
        // invariant guarantees doc.artboards[0] exists for any
        // loaded document; if the array is empty (pathological),
        // fall back to the selection union so the op still moves
        // elements.
        let selectedIds = (store.getPanel("artboards", "artboards_panel_selection") as? [String]) ?? []
        let currentAb = currentArtboard(doc.artboards, selection: selectedIds)
        if let ab = currentAb {
            reference = .artboard((ab.x, ab.y, ab.width, ab.height))
        } else {
            let refs = elements.map(\.1)
            reference = .artboard(alignUnionBounds(refs, boundsFn))
        }
    case "key_object":
        guard let kp = input.keyObjectPath else { return }
        // Guard the path is valid in the document.
        guard let _ = doc.selection.first(where: { $0.path == kp }) else { return }
        guard let key = elements.first(where: { $0.0 == kp }) else { return }
        reference = .keyObject(bbox: boundsFn(key.1), path: kp)
    default:
        let refs = elements.map(\.1)
        reference = .selection(alignUnionBounds(refs, boundsFn))
    }

    // Distribute Spacing explicit-gap: only in key-object mode with a
    // designated key, read from the panel's `distribute_spacing_value` (the
    // law reads no other spelling of the gap).
    let explicitGap = input.explicitGap

    // Dispatch to the algorithm.
    let translations: [AlignTranslation]
    switch op {
    case "align_left": translations = alignLeft(elements, reference, boundsFn)
    case "align_horizontal_center": translations = alignHorizontalCenter(elements, reference, boundsFn)
    case "align_right": translations = alignRight(elements, reference, boundsFn)
    case "align_top": translations = alignTop(elements, reference, boundsFn)
    case "align_vertical_center": translations = alignVerticalCenter(elements, reference, boundsFn)
    case "align_bottom": translations = alignBottom(elements, reference, boundsFn)
    case "distribute_left": translations = distributeLeft(elements, reference, boundsFn)
    case "distribute_horizontal_center": translations = distributeHorizontalCenter(elements, reference, boundsFn)
    case "distribute_right": translations = distributeRight(elements, reference, boundsFn)
    case "distribute_top": translations = distributeTop(elements, reference, boundsFn)
    case "distribute_vertical_center": translations = distributeVerticalCenter(elements, reference, boundsFn)
    case "distribute_bottom": translations = distributeBottom(elements, reference, boundsFn)
    case "distribute_vertical_spacing":
        translations = distributeVerticalSpacing(elements, reference, explicitGap, boundsFn)
    case "distribute_horizontal_spacing":
        translations = distributeHorizontalSpacing(elements, reference, explicitGap, boundsFn)
    default: return
    }
    if translations.isEmpty { return }

    // Apply translations to the document. Swift elements are value
    // types so each translation produces a new Document via
    // replaceElement; the outer loop updates model.document at the
    // end.
    var newDoc = model.document
    // One that stands right already goes nowhere, and has that to keep to.
    let shifted = Set(translations.map(\.path)), stay = elements.map(\.0).filter { !shifted.contains($0) }
    let moves = Moves(onPage: newDoc, translations.map { ($0.path, ($0.dx, $0.dy)) } + stay.map { ($0, (0, 0)) })
    for path in stay {
        guard let was = newDoc.tryGetElement(path) else { continue }
        let now = moves.settle(was)
        if now != was { newDoc = newDoc.replaceElement(path, with: now) }
    }
    for t in translations {
        // Bake the offset on the page into raw coords (vs `withTransformTranslated`,
        // which only updates the transform field). The bake keeps
        // `bounds`, hit-test, and selection-overlay consistent with
        // the rendered position — without it, a second align_left
        // click computes deltas off the original (un-aligned) bbox
        // and doubles the offset.
        guard let moved = elementMovedOnPage(newDoc, t.path, dx: t.dx, dy: t.dy) else { continue }
        newDoc = newDoc.replaceElement(t.path, with: moves.settle(moved))
    }
    // Undoable align. The snapshot effect already opened the txn, so
    // editDocument joins it (else it self-brackets one step). Mirrors Rust
    // apply_align_operation's edit_document.
    model.editDocument(newDoc)
}

/// Canvas-click intercept for key-object designation. Per
/// ALIGN.md §Align To target, when `align_to == "key_object"`
/// a canvas click at (x, y) designates the hit selected element
/// as the key, toggles off if it hits the current key, or clears
/// the key when the click falls outside any selected element.
///
/// Returns `true` when the click was consumed (the canvas tool
/// should not see it) and `false` when Align To is not in
/// key-object mode (click falls through).
public func tryDesignateAlignKeyObject(model: Model, store: StateStore,
                                        x: Double, y: Double) -> Bool {
    let alignTo = (store.get("align_to") as? String) ?? "selection"
    if alignTo != "key_object" { return false }
    let doc = model.document
    // Hit-test against the current selection using preview bounds
    // (matches what the user sees).
    var hit: ElementPath? = nil
    // RESOLVED: a symbol instance measures its TARGET, so the narrow form put
    // its box at the ORIGIN — Align To in key-object mode could not designate
    // a selected instance as the key, and a click near (0,0) designated one
    // that is drawn nowhere near there. Twin of Rust's
    // `try_designate_align_key_object`.
    let keyResolver = IdIndexResolver(index: rebuildIdIndex(doc))
    for es in doc.selection {
        guard let b = elementBoxOnPage(doc, es.path, keyResolver, { $0.bounds }) else { continue }
        if x >= b.x && x <= b.x + b.width && y >= b.y && y <= b.y + b.height {
            hit = es.path
            break
        }
    }
    let currentKey: ElementPath? = {
        if let dict = store.get("align_key_object_path") as? [String: Any],
           let rawArr = dict["__path__"] as? [Any] {
            let arr = rawArr.compactMap { jsonInt($0) }
            if arr.count == rawArr.count { return arr }
        }
        return nil
    }()
    let pid = "align_panel_content"
    if let p = hit {
        // Toggle: clicking the current key clears it.
        if let ck = currentKey, ck == p {
            store.set("align_key_object_path", NSNull())
            store.setPanel(pid, "key_object_path", NSNull())
        } else {
            let marker: [String: Any] = ["__path__": p]
            store.set("align_key_object_path", marker)
            store.setPanel(pid, "key_object_path", marker)
        }
    } else {
        // Click missed every currently-selected element: clear the
        // designation. Mirrors the Rust try_designate_align_key_object
        // `None` arm, which sets key_object_path = None and consumes
        // the click while in key-object mode.
        store.set("align_key_object_path", NSNull())
        store.setPanel(pid, "key_object_path", NSNull())
    }
    // Bump panelStateVersion so SwiftUI re-evaluates the align
    // button bind.disabled expressions — without this they
    // remained "disabled" until the next unrelated re-render.
    model.panelStateVersion &+= 1
    // While in key-object mode the intercept always consumes the click
    // (matches Rust: returns true once align_to == key_object).
    return true
}

/// The canvas press's Align key-object intercept, in the Rust engine's and
/// web canvas's order: a PLAIN press in key-object mode designates,
/// re-designates or clears the key and the tool never sees it; a Shift or
/// Alt press is a selection modifier and goes to the tool. `(docX, docY)` are
/// document coordinates. Returns true when the press was consumed. The canvas
/// (`CanvasSubwindow.mouseDown`) and the level-1 script runner both call it.
///
/// Until 2026-10-18 the canvas intercepted Shift and Alt presses too, and no
/// runner intercepted at all.
/// The global key the Gradient panel's eyedropper button sets (row 198,
/// step 4). Mirrors `gradient_host::PICKING_KEY`.
public let gradientPickingKey = "gradient_stop_picking"

/// The eyedropper's sample at DOCUMENT point (`docX`, `docY`): the colour, as
/// `#rrggbb`, of the topmost element there through groups (`docHitTestDeep`)
/// on the active attribute, its fill when `fillOnTop`, else its stroke. Nil
/// when nothing is hit or that attribute has no solid colour (none, or a
/// gradient over it). Mirrors `gradient_host::stop_colour_at`.
public func gradientStopColourAt(_ doc: Document, docX: Double, docY: Double, fillOnTop: Bool) -> String? {
    let registration = registerDocument(doc)
    let hit = withExtendedLifetime(registration) { docHitTestDeep(docX, docY) }
    guard case .path(let path) = hit, let e = doc.tryGetElement(path) else { return nil }
    if (fillOnTop ? e.fillGradient : e.strokeGradient) != nil { return nil }
    guard let c = fillOnTop ? e.fill?.color : e.stroke?.color else { return nil }
    return "#" + c.toHex()
}

/// The eyedropper's press, before the Align intercept and the tool (the
/// engine's and the web's order): when the pick is armed, disarm it and write
/// the sample to the selected stop of the selection's gradient through the
/// stop-colour key. True when the press was the pick's, hit or miss.
/// Mirrors `gradient_host::pick_stop_colour`.
public func gradientStopPickPressIntercept(model: Model, store: StateStore, docX: Double, docY: Double) -> Bool {
    let armed = jsonBool(store.get(gradientPickingKey)) ?? false
    guard armed else { return false }
    store.set(gradientPickingKey, false)
    let fillOnTop = jsonBool(store.get("fill_on_top")) ?? true
    guard let colour = gradientStopColourAt(model.document, docX: docX, docY: docY, fillOnTop: fillOnTop) else {
        return true
    }
    store.set("gradient_stop_color", colour)
    applyGradientPanelToSelection(store: store, controller: Controller(model: model), key: "gradient_stop_color")
    return true
}

/// The eyedropper's Escape, before every other Escape path (the engine's and
/// the web's order): when the pick is armed, disarm it. True when the Escape
/// was the pick's, so nothing else may see it. Mirrors
/// `gradient_host::cancel_pick`.
public func gradientStopPickEscapeIntercept(store: StateStore) -> Bool {
    let armed = jsonBool(store.get(gradientPickingKey)) ?? false
    guard armed else { return false }
    store.set(gradientPickingKey, false)
    return true
}

public func alignKeyObjectPressIntercept(model: Model, store: StateStore,
                                         docX: Double, docY: Double,
                                         shift: Bool, alt: Bool) -> Bool {
    if shift || alt { return false }
    return tryDesignateAlignKeyObject(model: model, store: store, x: docX, y: docY)
}

/// Clear the key object when a selection change leaves it out (ALIGN.md
/// §Panel state: "the selection changes and the previously-designated key is
/// no longer among the selected elements"). `Model.document`'s `didSet` calls
/// this whenever the selection changed, so every route reaches it: a canvas
/// click, Select All, Hide, the Layers panel, Group, undo and redo. The key is
/// an ELEMENT held as a path, so with `previous` (the document before the
/// change) it also clears when the element at that path is no longer the one
/// that was there: Group puts the new group at the key's path, and the group
/// is selected while the key is not. The key read is the panel's, the one the
/// Align operation reads (`AlignInput`), else the global copy; both are
/// cleared. Idempotent: safe to call when no key is designated.
public func syncAlignKeyObjectFromSelection(model: Model, store: StateStore,
                                            previous: Document? = nil,
                                            remaps: [PathRemap]? = nil) {
    let keyPath = alignPathValue(store.getPanel("align_panel_content", "key_object_path"))
        ?? alignPathValue(store.get("align_key_object_path"))
    guard let keyPath else { return }
    let doc = model.document
    if let rms = remaps {
        var cur = keyPath
        for rm in rms {
            guard let next = rm.mapPath(cur) else {
                store.set("align_key_object_path", NSNull())
                store.setPanel("align_panel_content", "key_object_path", NSNull())
                model.panelStateVersion &+= 1
                return
            }
            cur = next
        }
        let stillSelected = doc.selection.contains { $0.path == cur }
        let exists = doc.tryGetElement(cur) != nil
        if stillSelected && exists {
            if cur != keyPath {
                let marker: [String: Any] = ["__path__": cur]
                store.set("align_key_object_path", marker)
                store.setPanel("align_panel_content", "key_object_path", marker)
                model.panelStateVersion &+= 1
            }
        } else {
            store.set("align_key_object_path", NSNull())
            store.setPanel("align_panel_content", "key_object_path", NSNull())
            model.panelStateVersion &+= 1
        }
        return
    }
    let stillSelected = doc.selection.contains { $0.path == keyPath }
    let sameElement = previous.map { $0.tryGetElement(keyPath) == doc.tryGetElement(keyPath) } ?? true
    if !(stillSelected && sameElement) {
        store.set("align_key_object_path", NSNull())
        store.setPanel("align_panel_content", "key_object_path", NSNull())
        model.panelStateVersion &+= 1
    }
}

/// Build the platform-effects dictionary consumed by
/// `runEffects` when the Align panel fires operation or reset
/// actions. Registered per-call with a captured model reference.
func alignPlatformEffects(model: Model) -> [String: PlatformEffect] {
    let ops = [
        "align_left", "align_horizontal_center", "align_right",
        "align_top", "align_vertical_center", "align_bottom",
        "distribute_left", "distribute_horizontal_center", "distribute_right",
        "distribute_top", "distribute_vertical_center", "distribute_bottom",
        "distribute_vertical_spacing", "distribute_horizontal_spacing",
    ]
    var effects: [String: PlatformEffect] = [
        // THE GRADIENT PANEL'S WRITE PATH, and it was NEVER REGISTERED.
        //
        // `applySetEffects` looks up platformEffects["apply_gradient_panel"]
        // after any gradient_* render-key write. No site in JasSwift/Sources
        // registered that key, so the `if let` failed silently and EVERY
        // Gradient-panel edit was a no-op against the document — while
        // jas_dioxus wired the same path and applied it correctly, recursing
        // into group members. A prime-directive violation, and one that
        // presented as "the panel is wired" because nothing errored.
        //
        // `applyGradientPanelToSelection` already existed, already mirrored
        // Rust's `AppState::apply_gradient_panel_to_selection`, and was
        // reachable only from GradientPanelSyncTests — the FOURTH shape of the
        // same dead-code hazard found on 2026-07-29, and the subtlest: not "no
        // callers" but ONE CALLER BEHIND A HOOK NOBODY INSTALLS. Grepping the
        // function name finds the definition and its test and tells you nothing.
        //
        // Registered HERE because all four production panel-effect sites build
        // their map through this one function.
        "apply_gradient_panel": { key, _, store in
            let k = key as? String
            applyGradientPanelToSelection(store: store,
                                          controller: Controller(model: model),
                                          key: (k?.isEmpty ?? true) ? nil : k)
            return nil
        },
        // A panel body's `doc.op` (row 169 slice 1b): the Opacity mask column
        // declares its acts as document ops, and this table, which every
        // panel body's route builds, had no `doc.op`, so on the Mac those
        // clicks changed nothing behind native intercepts. The same law as
        // the Layers table's handler: the caller's scope over the store's.
        "doc.op": { value, callCtx, _ in
            guard let spec = value as? [String: Any], spec["op"] is String else { return nil }
            opApply(model, Controller(model: model),
                    docOpArgs(spec, context: model.stateStore.evalContext(extra: callCtx)))
            return nil
        },
        // The Opacity panel's two previews (row 169 slice 3): VIEW STATE on the
        // Model, never a document op, so neither journals. Rust's
        // `doc.set_editing_target` / `doc.toggle_mask_isolation` arms.
        "doc.set_editing_target": { value, callCtx, _ in
            let spec = value as? [String: Any] ?? [:]
            let mask: Bool = {
                if let e = spec["mask"] as? String {
                    return evaluate(e, context: model.stateStore.evalContext(extra: callCtx)).toBool()
                }
                return jsonBool(spec["mask"]) ?? false
            }()
            if mask, let path = model.document.selection.first?.path {
                model.editingTarget = .mask(path)
            } else {
                model.editingTarget = .content
            }
            return nil
        },
        "doc.toggle_mask_isolation": { _, _, _ in
            model.maskIsolationPath = model.maskIsolationPath == nil
                ? model.document.selection.first?.path : nil
            return nil
        },
        "snapshot": { _, _, _ in
            // OP_LOG.md Increment 1: NO-OP on this map. These panel actions
            // (align / boolean / swatch) are dispatched through `runEffects`
            // WITHOUT a `model:`, so the owner-commit bracket is inert — a
            // beginTxn here would never be committed (leaked-open txn). Instead
            // each doc-mutating effect below self-brackets its own one undo step
            // via the Controller's editDocument, so the explicit `- snapshot`
            // YAML step is redundant and must not push a second checkpoint.
            return nil
        },
        "reset_align_panel": { _, _, store in
            resetAlignPanel(store: store)
            return nil
        },
        // Triggered when a YAML set: writes fill_color or stroke_color
        // (e.g. via the set_active_color action dispatched from the
        // Swatches Panel). Pushes the active-color change to the
        // selected canvas element so the YAML route matches the
        // direct ColorPanel.setActiveColor path.
        // The hook value is a ``ColorWrite`` — the colour key the effect wrote
        // plus the value it wrote; runEffects fires it once per such key.
        "apply_active_color": { write, _, _ in
            if let write = write as? ColorWrite {
                applyActiveColorWrite(model: model, write: write)
            }
            return nil
        },
        // Mirror a YAML `set: { active_tool }` write (tool-alternates
        // flyout pick) into the live canvas tool. ContentView installs
        // model.onActiveToolChange to map the bundle tool string onto
        // its currentTool @State. See ContentView.toolFromYamlString.
        "apply_active_tool": { _, _, store in
            if let s = store.get("active_tool") as? String {
                model.onActiveToolChange?(s)
            }
            return nil
        },
        "apply_fill_on_top": { _, _, store in
            if let b = jsonBool(store.get("fill_on_top")) { model.fillOnTop = b }
            return nil
        },
    ]
    for op in ops {
        effects[op] = { _, _, store in
            applyAlignOperation(model: model, store: store, op: op)
            return nil
        }
    }
    // Boolean panel destructive ops. See BOOLEAN.md §Panel actions.
    let booleanOps = [
        "union", "intersection", "exclude",
        "subtract_front", "subtract_back", "crop",
        "divide", "trim", "merge",
    ]
    func booleanOptionsFromStore(_ store: StateStore) -> BooleanOptions {
        let def = BooleanOptions()
        let precision = jsonNumber(store.get("boolean_precision")) ?? def.precision
        let rrp = jsonBool(store.get("boolean_remove_redundant_points")) ?? def.removeRedundantPoints
        let drup = jsonBool(store.get("boolean_divide_remove_unpainted")) ?? def.divideRemoveUnpainted
        return BooleanOptions(precision: precision,
                              removeRedundantPoints: rrp,
                              divideRemoveUnpainted: drup)
    }
    for op in booleanOps {
        effects["boolean_\(op)"] = { _, _, store in
            let opts = booleanOptionsFromStore(store)
            Controller(model: model).applyDestructiveBoolean(op, options: opts)
            return nil
        }
    }
    // Boolean panel compound-shape menu actions (also dispatched by
    // the hamburger menu path, but yaml-driven menu items route here).
    effects["make_compound_shape"] = { _, _, _ in
        Controller(model: model).makeCompoundShape()
        return nil
    }
    effects["release_compound_shape"] = { _, _, _ in
        Controller(model: model).releaseCompoundShape()
        return nil
    }
    effects["release_transform"] = { _, _, _ in
        Controller(model: model).releaseTransform()
        return nil
    }
    effects["expand_compound_shape"] = { _, _, _ in
        Controller(model: model).expandCompoundShape()
        return nil
    }
    // Alt/Option+click compound-creating variants. See BOOLEAN.md
    // §Compound shapes. Each keyed effect creates a live compound
    // shape with the chosen operation instead of applying the
    // destructive equivalent.
    let compoundOps = ["union", "subtract_front", "intersection", "exclude"]
    for op in compoundOps {
        effects["boolean_\(op)_compound"] = { _, _, _ in
            Controller(model: model).applyCompoundCreation(op)
            return nil
        }
    }
    // Repeat Boolean Operation reads state.last_boolean_op (13-value
    // enum; see BOOLEAN.md §Repeat state) and re-dispatches via
    // applyRepeatBooleanOperation.
    effects["repeat_boolean_operation"] = { _, _, store in
        let last = store.get("last_boolean_op") as? String
        let opts = booleanOptionsFromStore(store)
        Controller(model: model).applyRepeatBooleanOperation(last, options: opts)
        return nil
    }
    // Reset Panel clears last_op only (handled by the yaml `set`
    // effect that pairs with this one); dialog defaults are not
    // reset here.
    effects["reset_boolean_panel"] = { _, _, _ in nil }

    // CAPREACH (2026-08-05): the panel-write hook belongs on the SHARED map,
    // not only on the text-input commit route.
    //
    // `set_panel_state` fires this hook so the host can push the written
    // attribute onto the selection, and its own comment warns it is a "silent
    // no-op if the host hasn't registered the effect". It was registered in
    // exactly ONE place — the input-commit route, since retired for
    // `PanelWidgetEvents`, which builds its map here — so typing a stroke weight
    // applied to the selected element and CLICKING A CAP BUTTON DID NOTHING.
    // Every route that runs a YAML action without going through an input
    // commit (`runYamlActionByName`, which is how the cap/join radios and the
    // panel hamburger dispatch) built its map here and got no hook.
    //
    // JYH found it at the canvas: "in the stroke panel it is round, but it
    // comes up a square. Clicking on a different cap does not do anything."
    // Rust has never had this shape — `panels/stroke_panel.rs` calls
    // `apply_stroke_panel_to_selection("cap")` directly from the dispatch.
    //
    // No `field` fallback here, deliberately: this route has no
    // "field being committed" to fall back TO. A write that names its key
    // applies; one that does not is not this hook's business, and inventing a
    // guess is what applied the wrong group in the linked-scale case.
    effects["notify_panel_state_changed"] = { arg, _, store in
        if let (panelId, wroteField) = parseNotifyPayload(arg), let edited = wroteField {
            notifyPanelStateChanged(panelId, store: store, model: model, edited: edited)
        }
        return nil
    }
    // THE BRUSHES PANEL'S LIBRARY EDITS, and they were NEVER REGISTERED here
    // (W2b-18). The `brush.*` handlers live in the tool table
    // (``buildYamlToolEffects``), and no production panel dispatcher built its
    // map from that table, so `delete_brush` and `duplicate_brush` from the
    // panel menu were skipped by `runEffects` without a word. Rust had the
    // same defect in another shape (its arms sat behind the `doc.*` route).
    // Lifted by key, as `LayersPanel` lifts the view keys, so no other tool
    // effect joins the panel path by accident.
    let toolEffects = buildYamlToolEffects(model: model)
    for key in ["brush.options_confirm", "brush.delete_selected", "brush.duplicate_selected",
                "brush.append", "brush.update", "brush.sort_by_name", "brush.select_unused",
                "brush.save_library", "swatch.save_library", "gradient.save_library",
                "swatch.duplicate_selected", "swatch.delete_selected", "swatch.sort_by_name",
                "swatch.select_unused", "swatch.add_used_colors", "swatch.store"] {
        guard let handler = toolEffects[key] else {
            assertionFailure("brush effect '\(key)' vanished from the tool table")
            continue
        }
        effects[key] = handler
    }
    return effects
}

/// The store's own `pop:` (the last item of a list key, in the active panel's
/// scope for `panel.<k>`, else a global key). Shared so a platform `pop`
/// handler that routes one target elsewhere (`layersStackEffects`) runs this
/// for every other target instead of dropping it.
func genericPop(_ target: String, store: StateStore) {
    let parts = target.split(separator: ".", maxSplits: 1).map(String.init)
    if parts.count == 2 && parts[0] == "panel" {
        if let panelId = store.getActivePanelId() {
            if var lst = store.getPanel(panelId, parts[1]) as? [Any], !lst.isEmpty {
                lst.removeLast()
                store.setPanel(panelId, parts[1], lst)
            }
        }
    } else {
        if var lst = store.get(target) as? [Any], !lst.isEmpty {
            lst.removeLast()
            store.set(target, lst)
        }
    }
}
