import Foundation

/// The Mac dialog overlay's acts on the store, lifted out of
/// ``YamlDialogView`` (2026-10-24) so the dialog action corpus
/// (`test_fixtures/dialog_actions/`) drives the code the overlay runs, not a
/// copy of it. The view keeps its SwiftUI binding sync; everything that
/// touches the store or the document is here.
enum DialogWidgetActions {
    /// Open a tool's options dialog, as the toolbar's double-click does
    /// (``ContentView``'s `dispatchToolOptions`, `tool_options_dialog`): the
    /// `open_dialog` effect in the model's store, with the tool table (its
    /// `doc.preview.capture`), as a menu or panel opener's dialog opens, and
    /// the view is handed the store's dialog. Until 2026-10-25 this opened the
    /// dialog as VIEW STATE only, so the store held no dialog: a typed field's
    /// write was dropped, `on_change` never fired and Cancel had no preview to
    /// restore (design `2026-10-24-jas-DESIGN-dialog-action-corpus` §1). With no
    /// document open there is no store, and the dialog opens as view state.
    static func openToolOptions(_ dialogId: String, model m: Model?) -> YamlDialogState? {
        guard let ws = WorkspaceData.load() else { return nil }
        guard let m = m else {
            return openYamlDialog(dialogId: dialogId, params: [:], liveState: ws.stateDefaults())
        }
        runEffects([["open_dialog": ["id": dialogId]]], ctx: [:], store: m.stateStore,
                   actions: ws.actions(), dialogs: ws.dialogs(),
                   platformEffects: buildYamlToolEffects(model: m), model: m)
        return yamlDialogStateFromStore(m.stateStore)
    }

    /// A widget's `params`, each string evaluated against the widget's render
    /// context (`params: { angle: "dialog.angle" }` sends the typed angle). A
    /// value that evaluates to null is dropped, as the view always did.
    static func resolveParams(_ raw: [String: Any], context: [String: Any]) -> [String: Any] {
        var resolved: [String: Any] = [:]
        for (k, v) in raw {
            if let exprStr = v as? String {
                if let any = evaluate(exprStr, context: context).toAny() {
                    resolved[k] = any
                }
            } else {
                resolved[k] = v
            }
        }
        return resolved
    }

    /// The dialog the view shows after an act that may have opened, closed or
    /// changed one: the store's, `shown` keeping its place on the page. A dialog
    /// that no store holds (none was open with it) stays as it is.
    static func openNow(_ shown: YamlDialogState?, model m: Model?) -> YamlDialogState? {
        guard let store = m?.stateStore else { return shown }
        guard var now = yamlDialogStateFromStore(store) else { return nil }
        if now.id == shown?.id { now.anchor = shown?.anchor }
        return now
    }

    /// A dialog that the app itself opens (a menu command, the toolbar's
    /// colour picker, a notice of File > Open), with its params' VALUES.
    /// When a document is open, opens via the `open_dialog` effect in the
    /// model's store (just like ``openToolOptions``), so typed fields,
    /// getters/setters, `on_change`, preview snapshots, and OK/Cancel act on
    /// the store instead of being dropped (row 871). No document need be open:
    /// the Mac starts with none, and a dialog opened then falls back to view
    /// state.
    static func openFromHost(_ dialogId: String, params: [String: Any], model m: Model?) -> YamlDialogState? {
        guard let m = m else {
            return openYamlDialogWithOuter(
                dialogId: dialogId,
                params: params,
                liveState: dialogStateScope(model: nil),
                outerScope: ["active_document": buildActiveDocumentView(model: nil)]
            )
        }
        guard let ws = WorkspaceData.load() else { return nil }
        // Publish live fill/stroke facts into the store before init runs so
        // dialogs like the toolbar's Color Picker seed from the live selection
        // or document/app default while preserving all other store keys.
        PanelWidgetEvents.publishLivePaint(model: m, store: m.stateStore, defaults: ws.stateDefaults())
        // The effect reads its params as expressions, and these are values (a
        // file's name): each is named in the scope, `host.<name>`.
        let named = Dictionary(uniqueKeysWithValues: params.keys.map { ($0, "host.\($0)") })
        runEffects(
            [["open_dialog": ["id": dialogId, "params": named] as [String: Any]]],
            ctx: ["active_document": buildActiveDocumentView(model: m), "host": params],
            store: m.stateStore,
            actions: ws.actions(),
            dialogs: ws.dialogs(),
            platformEffects: buildYamlToolEffects(model: m),
            model: m
        )
        return yamlDialogStateFromStore(m.stateStore)
    }

    /// Open the colour picker from the toolbar's fill/stroke widget, routing
    /// through ``openFromHost`` so the picker opens in the active model's store
    /// (row 871).
    static func openToolbarColorPicker(forFill: Bool, model m: Model?) -> YamlDialogState? {
        openFromHost("color_picker", params: ["target": forFill ? "fill" : "stroke"], model: m)
    }

    /// Whether an effect list contains a `close_dialog` effect (directly or
    /// inside an `if`/`let` branch). Used when no document is open so OK
    /// buttons still close view-only dialogs while non-closing actions stay
    /// open (row 871).
    static func effectsContainCloseDialog(_ effects: [Any]) -> Bool {
        for item in effects {
            if let s = item as? String, s == "close_dialog" {
                return true
            }
            guard let dict = item as? [String: Any] else { continue }
            if dict.keys.contains("close_dialog") {
                return true
            }
            if let ifSpec = dict["if"] as? [String: Any] {
                if let thenEffs = ifSpec["then"] as? [Any], effectsContainCloseDialog(thenEffs) {
                    return true
                }
                if let elseEffs = ifSpec["else"] as? [Any], effectsContainCloseDialog(elseEffs) {
                    return true
                }
            }
            if let letSpec = dict["let"] as? [String: Any],
               let inEffs = letSpec["in"] as? [Any],
               effectsContainCloseDialog(inEffs) {
                return true
            }
        }
        return false
    }

    /// Whether the named workspace action closes an open dialog.
    static func actionClosesDialog(_ actionName: String) -> Bool {
        guard let ws = WorkspaceData.load(),
              let actionDef = ws.actions()[actionName] as? [String: Any],
              let effects = actionDef["effects"] as? [Any] else {
            return false
        }
        return effectsContainCloseDialog(effects)
    }

    /// Whether a widget's declared `click` behavior closes an open dialog
    /// (e.g. `color_picker`'s `cp_ok` button when no document is open).
    static func clickBehaviorClosesDialog(_ element: [String: Any]) -> Bool {
        guard let behavior = element["behavior"] as? [[String: Any]] else { return false }
        for entry in behavior where (entry["event"] as? String) == "click" {
            if let effects = entry["effects"] as? [Any], effectsContainCloseDialog(effects) {
                return true
            }
            if let actionName = entry["action"] as? String, actionClosesDialog(actionName) {
                return true
            }
        }
        return false
    }

    /// A dialog's button: its node-level `action`, then the dialog that is shown
    /// after it. With no document open there is no store to act on, and the one
    /// act left is to close the dialog.
    static func press(_ actionName: String, params: [String: Any], _ shown: YamlDialogState?, model m: Model?) -> YamlDialogState? {
        let closed = run(actionName, params: params, model: m)
        return m == nil && closed ? nil : openNow(shown, model: m)
    }

    /// Close the topmost dialog, as Cancel does: a preview it drew is put back,
    /// and a nested dialog returns to its parent, which is answered.
    static func dismiss(_ shown: YamlDialogState?, model m: Model?) -> YamlDialogState? {
        guard let m else { return nil }
        run("dismiss_dialog", params: [:], model: m)
        return openNow(shown, model: m)
    }

    /// Run a dialog widget's node-level `action` with its resolved params.
    /// `dismiss_dialog` (Cancel) is the `close_dialog` effect, so a preview the
    /// dialog drew is put back (`doc.preview.restore`) as the engine's
    /// `close_dialog_in` does; until 2026-10-24 it was the store's bare
    /// `closeDialog()`, which left a live preview on the canvas. Any other
    /// action runs through ``LayersPanel/dispatchYamlAction``. Returns true
    /// when no dialog is open afterwards. With no document only a close acts.
    @discardableResult
    static func run(_ actionName: String, params: [String: Any], model m: Model?) -> Bool {
        if actionName == "dismiss_dialog" {
            guard let m else { return true }
            runEffects([["close_dialog": NSNull()]], ctx: [:], store: m.stateStore,
                       platformEffects: buildYamlToolEffects(model: m), model: m)
            return m.stateStore.getDialogId() == nil
        }
        guard let m else { return actionClosesDialog(actionName) }
        // The paragraph dialogs' OK (PARAGRAPH.md §Justification Dialog,
        // §Hyphenation Dialog) writes the fields to the selection's paragraph
        // wrappers HERE, before the action's YAML clears the preview snapshot
        // and closes the dialog: an intercept, as the engine's
        // `panel_behavior` does. Until 2026-10-24 nothing called these two
        // apply functions, so OK on the Mac closed and wrote nothing.
        if actionName == "paragraph_justification_confirm" {
            applyJustificationDialogToSelection(justificationValues(m.stateStore),
                                                controller: Controller(model: m))
        } else if actionName == "paragraph_hyphenation_confirm" {
            applyHyphenationDialogToSelection(hyphenationValues(m.stateStore),
                                              controller: Controller(model: m), store: m.stateStore)
        }
        let abSel = (m.stateStore.getPanelState("artboards")["artboards_panel_selection"] as? [Any])?
            .compactMap { $0 as? String } ?? []
        LayersPanel.dispatchYamlAction(
            actionName, model: m,
            artboardsPanelSelection: abSel,
            params: params
        )
        return m.stateStore.getDialogId() == nil
    }

    /// The Preview of the paragraph dialog named `dialog`: what its OK would
    /// write, on the document without an undo step. The caller has put back the
    /// document the dialog opened on. Rust `paragraph_host::preview_dialog`.
    static func previewParagraphDialog(_ dialog: String, model: Model, store: StateStore) {
        let shown = Model(document: model.document)
        switch dialog {
        case "paragraph_justification":
            applyJustificationDialogToSelection(justificationValues(store), controller: Controller(model: shown))
        case "paragraph_hyphenation":
            applyHyphenationDialogToSelection(hyphenationValues(store), controller: Controller(model: shown),
                                              store: StateStore())
        default: return
        }
        model.setDocumentUnbracketed(shown.document, intent: .previewReapply)
    }

    /// The open dialog's fields by their dialog keys; a null or absent field
    /// is blank (the paragraphs differ) and writes nothing. Rust
    /// `paragraph_host::JustificationDialogValues::from_dialog`.
    static func justificationValues(_ store: StateStore) -> JustificationDialogValues {
        let f = { (k: String) in dialogNumber(store.getDialog(k)) }
        return JustificationDialogValues(
            wordSpacingMin: f("word_spacing_min"), wordSpacingDesired: f("word_spacing_desired"),
            wordSpacingMax: f("word_spacing_max"),
            letterSpacingMin: f("letter_spacing_min"), letterSpacingDesired: f("letter_spacing_desired"),
            letterSpacingMax: f("letter_spacing_max"),
            glyphScalingMin: f("glyph_scaling_min"), glyphScalingDesired: f("glyph_scaling_desired"),
            glyphScalingMax: f("glyph_scaling_max"),
            autoLeading: f("auto_leading"),
            singleWordJustify: store.getDialog("single_word_justify") as? String)
    }

    /// Rust `paragraph_host::HyphenationDialogValues::from_dialog`.
    static func hyphenationValues(_ store: StateStore) -> HyphenationDialogValues {
        let f = { (k: String) in dialogNumber(store.getDialog(k)) }
        let b = { (k: String) in dialogBool(store.getDialog(k)) }
        return HyphenationDialogValues(
            hyphenate: b("hyphenate"),
            minWord: f("hyphenate_min_word"), minBefore: f("hyphenate_min_before"),
            minAfter: f("hyphenate_min_after"), limit: f("hyphenate_limit"),
            zone: f("hyphenate_zone"), bias: f("hyphenate_bias"),
            capitalized: b("hyphenate_capitalized"))
    }

    /// A number, never a bool (an NSNumber can be either; JSON's are distinct).
    private static func dialogNumber(_ v: Any?) -> Double? {
        guard let n = v as? NSNumber, !isBoolNumber(n) else { return nil }
        return n.doubleValue
    }

    private static func dialogBool(_ v: Any?) -> Bool? {
        guard let n = v as? NSNumber, isBoolNumber(n) else { return nil }
        return n.boolValue
    }

    private static func isBoolNumber(_ n: NSNumber) -> Bool {
        CFGetTypeID(n) == CFBooleanGetTypeID()
    }

    /// Write a dialog-body widget's bound `dialog.<key>`: through the store's
    /// setter (which runs a field's YAML `set` lambda), then the Color
    /// Picker's "Only Web Colors" snap.
    static func write(_ key: String, _ value: Any?, store: StateStore) {
        store.setDialog(key, value)
        // Color picker "Only Web Colors": when toggled on, snap each
        // RGB channel to multiples of 51 (0/51/102/153/204/255). The
        // r/g/bl setters route through the YAML lambdas which rebuild
        // dialog.color, so subsequent reads of h/s/b/r/g/bl/c/m/y/k/hex
        // see the snapped value.
        if key == "web_only", let on = jsonBool(value), on {
            // Rust clamps BEFORE its cast here (`v.clamp(0.0, 255.0) as i64`,
            // renderer.rs) and this port clamped after; the inputs are the
            // 0...255 r/g/bl getters so the two agree today, but the shape is
            // risk R9's and saturatingInt removes it either way.
            func snap(_ v: Int) -> Int {
                let n = (Double(v) / 51.0).rounded() * 51.0
                return min(max(saturatingInt(n), 0), 255)
            }
            func ival(_ k: String) -> Int {
                if let any = store.getDialog(k) {
                    if let i = jsonInt(any) { return i }
                    if let d = jsonNumber(any) { return saturatingInt(d.rounded()) }
                }
                return 0
            }
            store.setDialog("r", snap(ival("r")))
            store.setDialog("g", snap(ival("g")))
            store.setDialog("bl", snap(ival("bl")))
        }
    }
}
