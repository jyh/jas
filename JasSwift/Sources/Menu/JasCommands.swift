import SwiftUI
import AppKit
import UniformTypeIdentifiers

// MARK: - FocusedValue for model access from commands

public struct FocusedModelKey: FocusedValueKey {
    public typealias Value = Model
}

public struct FocusedHasSelectionKey: FocusedValueKey {
    public typealias Value = Bool
}

/// What the menu asks about the box with handles and about snapping
/// (``buildMenuContext``). A
/// selection that changes from one element to another keeps `hasSelection`, so
/// these say for themselves when the menu is to be asked again.
public struct BoxFacts: Equatable {
    let drawnShape: Bool, turnedBox: Bool, shown: Bool, snapping: Bool

    init(_ doc: Document) {
        (drawnShape, turnedBox, shown) = (hasDrawnShape(doc), hasTurnedBox(doc), showsBoundingBox())
        snapping = Snapping.isOn()
    }
}

public struct FocusedBoxFactsKey: FocusedValueKey {
    public typealias Value = BoxFacts
}

public struct FocusedCanUndoKey: FocusedValueKey {
    public typealias Value = Bool
}

public struct FocusedCanRedoKey: FocusedValueKey {
    public typealias Value = Bool
}

public struct FocusedAddCanvasKey: FocusedValueKey {
    public typealias Value = (Model) -> Void
}

public struct FocusedWorkspaceKey: FocusedValueKey {
    public typealias Value = WorkspaceState
}

public struct FocusedActiveAppearanceKey: FocusedValueKey {
    public typealias Value = String
}

/// Whether a YAML dialog is open: the menu is behind it (``menuItemIsOn``).
public struct FocusedDialogIsOpenKey: FocusedValueKey {
    public typealias Value = Bool
}

/// Closure that opens a YAML dialog by id. Published from ContentView
/// so JasCommands menu items can route to dialogs without owning the
/// dialog-state binding directly.
public struct FocusedOpenYamlDialogKey: FocusedValueKey {
    public typealias Value = (String) -> Void
}

/// Closure that opens a YAML dialog by id with explicit params (e.g.
/// `open_unread_notice` on File > Open).
public struct FocusedOpenYamlDialogWithParamsKey: FocusedValueKey {
    public typealias Value = (String, [String: Any]) -> Void
}

public extension FocusedValues {
    var workspace: WorkspaceState? {
        get { self[FocusedWorkspaceKey.self] }
        set { self[FocusedWorkspaceKey.self] = newValue }
    }
    var jasModel: Model? {
        get { self[FocusedModelKey.self] }
        set { self[FocusedModelKey.self] = newValue }
    }
    var hasSelection: Bool? {
        get { self[FocusedHasSelectionKey.self] }
        set { self[FocusedHasSelectionKey.self] = newValue }
    }
    var boxFacts: BoxFacts? {
        get { self[FocusedBoxFactsKey.self] }
        set { self[FocusedBoxFactsKey.self] = newValue }
    }
    var canUndo: Bool? {
        get { self[FocusedCanUndoKey.self] }
        set { self[FocusedCanUndoKey.self] = newValue }
    }
    var canRedo: Bool? {
        get { self[FocusedCanRedoKey.self] }
        set { self[FocusedCanRedoKey.self] = newValue }
    }
    var addCanvas: ((Model) -> Void)? {
        get { self[FocusedAddCanvasKey.self] }
        set { self[FocusedAddCanvasKey.self] = newValue }
    }
    var activeAppearance: String? {
        get { self[FocusedActiveAppearanceKey.self] }
        set { self[FocusedActiveAppearanceKey.self] = newValue }
    }
    var dialogIsOpen: Bool? {
        get { self[FocusedDialogIsOpenKey.self] }
        set { self[FocusedDialogIsOpenKey.self] = newValue }
    }
    var openYamlDialog: ((String) -> Void)? {
        get { self[FocusedOpenYamlDialogKey.self] }
        set { self[FocusedOpenYamlDialogKey.self] = newValue }
    }
    var openYamlDialogWithParams: ((String, [String: Any]) -> Void)? {
        get { self[FocusedOpenYamlDialogWithParamsKey.self] }
        set { self[FocusedOpenYamlDialogWithParamsKey.self] = newValue }
    }
}

/// Custom menu commands for Jas app (File, Edit, View menus).
public struct JasCommands: Commands {
    @FocusedValue(\.jasModel) private var model
    @FocusedValue(\.hasSelection) private var hasSelection
    @FocusedValue(\.boxFacts) private var boxFacts
    @FocusedValue(\.canUndo) private var canUndo
    @FocusedValue(\.canRedo) private var canRedo
    @FocusedValue(\.addCanvas) private var addCanvas
    @FocusedValue(\.workspace) private var workspace
    @FocusedValue(\.activeAppearance) private var activeAppearanceName
    @FocusedValue(\.dialogIsOpen) private var dialogIsOpen
    @ObservedObject private var caret = TextBoxCaret.shared
    @FocusedValue(\.openYamlDialog) private var openYamlDialog
    @FocusedValue(\.openYamlDialogWithParams) private var openYamlDialogWithParams

    public init() {}

    /// Top menu-bar entries projected from the compiled bundle `menubar`
    /// (menubar.yaml) — the single source of truth. The five top-level
    /// menus map onto macOS's fixed Commands DSL slots (File → newItem +
    /// saveItem, Edit → undoRedo + pasteboard, Object → CommandMenu, View →
    /// toolbar, Window → windowList): macOS pins these system slots, so the
    /// shells are static while their CONTENTS `ForEach` the projected
    /// entries. Mirrors the Rust reference `menu_bar.rs` (which projects the
    /// same model, then renders it).
    private var model_menus: [MenuModel] { menuBarModel() }

    /// Entries for one top-level menu by its bundle label, or `[]` if absent.
    private func entries(for label: String) -> [MenuEntry] {
        model_menus.first { $0.label == label }?.entries ?? []
    }

    public var body: some Commands {
        // File menu. macOS splits the File menu across two fixed slots:
        // `.newItem` (where New / Open live) and `.saveItem` (Save … Quit).
        // The bundle has one flat File list; we render its leading New/Open
        // pair into `.newItem` and the remainder into `.saveItem`. Splitting
        // by action keeps the projection authoritative without inventing a
        // second bundle menu.
        CommandGroup(replacing: .newItem) {
            renderEntries(entries(for: "&File").filter { isFileNewItem($0) })
        }
        CommandGroup(replacing: .saveItem) {
            renderEntries(entries(for: "&File").filter { !isFileNewItem($0) })
        }

        // Edit menu → undoRedo (Undo/Redo) + pasteboard (Cut … Select All).
        CommandGroup(replacing: .undoRedo) {
            renderEntries(entries(for: "&Edit").filter { isEditUndoRedo($0) })
        }
        CommandGroup(replacing: .pasteboard) {
            renderEntries(entries(for: "&Edit").filter { !isEditUndoRedo($0) })
        }

        // Object menu → its own CommandMenu (no fixed system slot).
        CommandMenu("Object") {
            renderEntries(entries(for: "&Object"))
        }

        // View menu → the `.toolbar` slot (zoom + fit items).
        CommandGroup(replacing: .toolbar) {
            renderEntries(entries(for: "&View"))
        }

        // Window menu → `.windowList`. The dynamic Workspace / Appearance
        // submenus stay bespoke (runtime-populated); the projected entries
        // (Tile, pane toggles, panel toggles) flow through renderEntries.
        CommandGroup(replacing: .windowList) {
            renderWindowEntries(entries(for: "&Window"))
        }
    }

    /// The File entries that belong in the `.newItem` slot (New, Open): the
    /// leading run of actions before the first separator. Everything after
    /// (Save, Save As, Revert, Document Setup, Print, Export, Quit) goes in
    /// `.saveItem`.
    private func isFileNewItem(_ entry: MenuEntry) -> Bool {
        if case .action(_, let action, _, _, _, _) = entry {
            return action == "new_document" || action == "open_file"
        }
        return false
    }

    /// The Edit entries that belong in the `.undoRedo` slot (Undo, Redo).
    private func isEditUndoRedo(_ entry: MenuEntry) -> Bool {
        if case .action(_, let action, _, _, _, _) = entry {
            return action == "undo" || action == "redo"
        }
        return false
    }

    /// Render a flat list of projected entries (separators + actions) into
    /// the SwiftUI Commands DSL. Mixing `Divider` and `Button` from one list
    /// is the main DSL friction; emitting one view per entry (separator →
    /// `Divider`, action → `Button`) keeps it inside a single `ForEach`.
    @ViewBuilder
    private func renderEntries(_ entries: [MenuEntry]) -> some View {
        ForEach(Array(entries.enumerated()), id: \.offset) { _, entry in
            entryView(entry)
        }
    }

    /// Window menu renderer: like ``renderEntries`` but routes
    /// `.dynamicSubmenu` entries to the bespoke Workspace / Appearance
    /// builders (runtime-populated, with check-mark machinery) and gates the
    /// whole dynamic block + pane toggles behind a live `workspace`.
    @ViewBuilder
    private func renderWindowEntries(_ entries: [MenuEntry]) -> some View {
        ForEach(Array(entries.enumerated()), id: \.offset) { _, entry in
            windowEntryView(entry)
        }
    }

    /// A single non-Window entry → its SwiftUI view. Mnemonic markers are
    /// stripped for display (macOS has no `&` mnemonics); the shortcut is
    /// parsed from the bundle string; the enabled / checked state is driven by
    /// the bundle `enabled_when` / `checked_when` predicates, evaluated through
    /// the shared expression evaluator against the live menu ctx (the same
    /// evaluation the cross-app `menu_state` gate pins).
    @ViewBuilder
    private func entryView(_ entry: MenuEntry) -> some View {
        switch entry {
        case .separator:
            Divider()
        case .dynamicSubmenu:
            // No dynamic submenus outside Window today; render nothing.
            EmptyView()
        case .action(let label, let action, let params, let shortcut,
                     let enabledWhen, let checkedWhen):
            actionButton(label: label, action: action, params: params,
                         shortcut: shortcut, enabledWhen: enabledWhen,
                         checkedWhen: checkedWhen)
        }
    }

    /// A single Window-menu entry → its SwiftUI view, including the bespoke
    /// dynamic submenus.
    @ViewBuilder
    private func windowEntryView(_ entry: MenuEntry) -> some View {
        switch entry {
        case .separator:
            Divider()
        case .dynamicSubmenu(_, let kind):
            switch kind {
            case .workspace: workspaceSubmenu().disabled(dialogIsOpen ?? false)
            case .appearance: appearanceSubmenu().disabled(dialogIsOpen ?? false)
            }
        case .action(let label, let action, let params, let shortcut,
                     let enabledWhen, let checkedWhen):
            actionButton(label: label, action: action, params: params,
                         shortcut: shortcut, enabledWhen: enabledWhen,
                         checkedWhen: checkedWhen)
        }
    }

    /// Build one action Button: stripped label (+ check-mark prefix when a
    /// `checked_when` predicate evaluates true), parsed keyboard shortcut, the
    /// `enabled_when`-driven disabled state, and the dispatch to the bespoke
    /// handler / generic route. `enabled_when` / `checked_when` are evaluated
    /// through the shared expression evaluator against ``menuCtx`` — the SAME
    /// evaluation the cross-app `menu_state` gate pins (so per-item enabled /
    /// checked equals ``MenuState/menuState(_:_:)`` by construction). SwiftUI
    /// re-renders the menu body reactively (focused model / selection / undo
    /// signals), so evaluating inline keeps the grays-out / check-mark state
    /// live. Mirrors the Python jas `_sync_menu`.
    @ViewBuilder
    private func actionButton(label: String, action: String,
                              params: [String: Any], shortcut: String,
                              enabledWhen: String?, checkedWhen: String?) -> some View {
        let ctx = menuCtx
        let display = stripMnemonic(label)
        // checked_when present (non-empty) → drive the check-mark prefix from
        // its evaluated bool (✓ for true, aligned spaces for false, keeping
        // unchecked rows flush with checked ones). Absent → no prefix. This is
        // exactly MenuState's `checked` projection (null when absent).
        let prefix: String? = checkedWhen.flatMap { cw in
            cw.isEmpty ? nil
                : (evaluate(cw, context: ctx).toBool() ? "\u{2713} " : "    ")
        }
        let prefixed = prefix.map { $0 + display } ?? display
        // enabled_when present (non-empty) → evaluate it; absent → enabled
        // (matches MenuState's `enabled` default).
        let byItsRule: Bool = {
            guard let ew = enabledWhen, !ew.isEmpty else { return true }
            return evaluate(ew, context: ctx).toBool()
        }()
        let enabled = menuItemIsOn(action, byItsRule: byItsRule, dialogOpen: dialogIsOpen ?? false,
                                   boxHasTheCaret: caret.isInABox)
        let btn = Button(prefixed) {
            dispatchMenuAction(action, params: params)
        }
        .disabled(!enabled)
        if let parsed = parseShortcut(shortcut) {
            btn.keyboardShortcut(KeyEquivalent(parsed.key), modifiers: parsed.modifiers)
        } else {
            btn
        }
    }

    /// The menu evaluation context (TESTING_STRATEGY.md chrome seam): the exact
    /// namespaces the bundle `enabled_when` / `checked_when` predicates read,
    /// built from the live focused model + workspace. Delegates to the testable
    /// free function ``buildMenuContext(model:tabCount:hasSelection:canUndo:canRedo:workspace:)``.
    private var menuCtx: [String: Any] {
        buildMenuContext(model: model, tabCount: workspace?.canvases.count ?? 0,
                         hasSelection: hasSelection, canUndo: canUndo,
                         canRedo: canRedo, workspace: workspace)
    }

    /// Dispatch a bundle action to the EXISTING bespoke handler or generic
    /// route. Every historical handler (file dialogs, clipboard, orphan
    /// NSAlert, withTxn bracketing, dynamic-submenu helpers) is preserved
    /// verbatim — only the DATA SOURCE + wiring changed. Mirrors the Rust
    /// reference `menu_bar.rs` dispatch.
    private func dispatchMenuAction(_ action: String, params: [String: Any]) {
        // Row 694: with the caret in a panel's text box an Edit command is the box's.
        if TextBoxCommands.run(action, in: NSApp.keyWindow?.firstResponder) { return }
        // Row 735: an Undo that the box had nothing for is not the drawing's behind a dialog.
        if dialogIsOpen ?? false { return }
        // Row 532: while text is being typed an Edit command is the session's,
        // as its key is (TYPE_TOOL.md).
        if let model, MenuActions.runInTextSession(action, model: model) { return }
        switch action {
        // File
        case "new_document":
            // Document() defaults artboards: []; newEmptyDocument() seeds the
            // at-least-one-artboard invariant so the new canvas isn't a
            // featureless white plane.
            addCanvas?(Model(document: Document.newEmptyDocument()))
        case "open_file":
            openFile()
        case "save":
            save()
        case "save_as":
            saveAs()
        case "revert":
            revert()
        case "open_document_setup":
            openYamlDialog?("document_setup")
        case "open_snapping_distance":
            openYamlDialog?("snapping_distance")
        case "open_print_dialog":
            openYamlDialog?("print")
        case "export_to_pdf":
            exportToPdf()
        case "quit":
            // Genuinely-new File action: terminate the app (no bespoke
            // handler existed before — the menu had no Quit item).
            NSApplication.shared.terminate(nil)
        // Edit
        case "cut":
            cutSelection()
        case "copy":
            copySelection()
        // Each runs its action's YAML (`doc.paste`), which holds the offset and
        // the layer choice. R2: plain Paste FLATTENS into the active layer; R3
        // (LAYER_STRUCTURE.md), the separate, explicit command, is menu-only by
        // design (see workspace/shortcuts.yaml for why it takes no chord).
        case "paste", "paste_in_place", "paste_preserving_layers":
            if let model = model {
                EditClipboard.paste(action: action, model: model) { dialogId, params in
                    openYamlDialogWithParams?(dialogId, params)
                }
            }
        // The Edit / Object model verbs run their declared action (`doc.op`,
        // or `doc.make_instance`), as the engine's door and the web menu do.
        case _ where MenuActions.yamlVerbs.contains(action):
            if let model = model {
                LayersPanel.dispatchYamlAction(action, model: model)
                // A preference is not the model's: the canvas and the menu look again.
                if action == "toggle_bounding_box" || action == "toggle_smart_snapping" { model.objectWillChange.send() }
            }
        // View — the six zoom / fit verbs go through the ONE seam the canvas
        // keyboard chords and the toolbar double-click also use
        // (``ViewActions``), so all three surfaces agree with each other and
        // with the workspace. Each arm used to call a native `Model` method
        // carrying Swift-side copies of zoom_step / min_zoom / max_zoom /
        // fit_padding_px (RULED 2026-07-27, transcripts/ZOOM_TOOL.md).
        case "zoom_in", "zoom_out", "zoom_to_actual_size",
             "fit_active_artboard", "fit_all_artboards", "fit_in_window", "fit_selection":
            guard let model = model else { return }
            ViewActions.dispatch(action, model: model)
        // Window: Toolbar, Panels and every panel item run their action's YAML
        // (WindowLayoutRoute, row 386); Tile applies its shared op
        // (WindowLayoutVerb). The FIFO takes the same two paths.
        default:
            guard let ws = workspace else { return }
            let applyAndSave = WindowLayoutRoute.applyAndSave(ws)
            if WindowLayoutRoute.dispatch(action, params: params, model: model, apply: applyAndSave) {
                return
            }
            if let op = WindowLayoutVerb.op(action, params: params) { applyAndSave(op) }
        }
    }

    /// The bespoke dynamic Workspace submenu (runtime-populated, with the
    /// active-layout check mark + Save As / Reset / Revert). Unchanged from
    /// the prior native version; only its trigger moved to a `.dynamicSubmenu`
    /// projected entry.
    @ViewBuilder
    private func workspaceSubmenu() -> some View {
        SwiftUI.Group {
            if let ws = workspace {
                Menu("Workspace \u{25B6}") {
                    // One rule, pinned by submenu_entries.json.
                    ForEach(MenuState.workspaceEntries(saved: ws.appConfig.savedLayouts,
                                                       active: ws.appConfig.activeLayout), id: \.name) { entry in
                        let prefix = entry.checked ? "\u{2713} " : "    "
                        Button(prefix + entry.label) {
                            ws.switchLayout(entry.name)
                        }
                    }

                    Divider()

                    Button("Save As\u{2026}") {
                        let alert = NSAlert()
                        alert.messageText = "Save Workspace As"
                        alert.informativeText = "Enter a name for the workspace:"
                        let input = NSTextField(frame: NSRect(x: 0, y: 0, width: 250, height: 24))
                        let prefill = ws.appConfig.activeLayout != workspaceLayoutName
                            ? ws.appConfig.activeLayout : ""
                        input.stringValue = prefill
                        input.placeholderString = "Workspace name"
                        alert.accessoryView = input
                        alert.addButton(withTitle: "Save")
                        alert.addButton(withTitle: "Cancel")
                        alert.window.initialFirstResponder = input
                        let response = alert.runModal()
                        if response == .alertFirstButtonReturn {
                            let name = input.stringValue.whiteSpaceTrimmed()
                            guard !name.isEmpty else { return }
                            // Reject "Workspace" name
                            if name.caseInsensitiveCompare(workspaceLayoutName) == .orderedSame {
                                let info = NSAlert()
                                info.messageText = "\u{201C}Workspace\u{201D} is a system workspace that is saved automatically."
                                info.addButton(withTitle: "OK")
                                info.runModal()
                                return
                            }
                            // Confirm overwrite
                            if ws.appConfig.savedLayouts.contains(name) {
                                let confirm = NSAlert()
                                confirm.messageText = "Layout \u{201C}\(name)\u{201D} already exists. Overwrite?"
                                confirm.addButton(withTitle: "Overwrite")
                                confirm.addButton(withTitle: "Cancel")
                                let confirmResponse = confirm.runModal()
                                guard confirmResponse == .alertFirstButtonReturn else { return }
                            }
                            ws.saveLayoutAs(name)
                        }
                    }

                    Divider()

                    Button("Reset to Default") {
                        ws.resetToDefault()
                    }

                    Button("Revert to Saved") {
                        ws.revertToSaved()
                    }
                    .disabled(ws.appConfig.activeLayout == workspaceLayoutName)
                }
            }
        }
    }

    /// The bespoke dynamic Appearance submenu (runtime-populated, with the
    /// active-appearance check mark). Unchanged from the prior native version;
    /// only its trigger moved to a `.dynamicSubmenu` projected entry.
    @ViewBuilder
    private func appearanceSubmenu() -> some View {
        if let ws = workspace {
            Menu("Appearance \u{25B6}") {
                // One rule, pinned by submenu_entries.json.
                ForEach(MenuState.appearanceEntries(predefinedAppearances.map { ($0.name, $0.label) },
                                                    active: activeAppearanceName), id: \.name) { entry in
                    let prefix = entry.checked ? "\u{2713} " : "    "
                    Button(prefix + entry.label) {
                        ws.switchAppearance(entry.name)
                    }
                }
            }
        }
    }

    private func save() {
        guard let model = model else { return }
        JasCommands.saveModel(model)
    }

    /// Save a model to disk (named file) or present Save As for untitled.
    /// Shared between JasCommands menu and ContentView close-tab prompt.
    public static func saveModel(_ model: Model) {
        if !model.hasFilename {
            saveModelAs(model)
            return
        }
        let svg = documentToSvg(model.document)
        do {
            try svg.write(toFile: model.filename, atomically: true, encoding: .utf8)
            model.markSaved()
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }

    private func openFile() {
        let panel = NSOpenPanel()
        panel.title = "Open"
        panel.allowedContentTypes = [.svg]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let attrs = try FileManager.default.attributesOfItem(atPath: url.path)
            if let size = attrs[.size] as? Int, size > 100 * 1024 * 1024 {
                let alert = NSAlert()
                alert.messageText = "File too large (over 100 MB)."
                alert.alertStyle = .critical
                alert.runModal()
                return
            }
            let svg = try String(contentsOf: url, encoding: .utf8)
            // A file that is not well-formed XML opens no canvas, and says so.
            let document: Document
            switch openSvgOrRefuse(svg, filename: url.lastPathComponent) {
            case .document(let opened): document = opened
            case .refused(let params):
                openYamlDialogWithParams?("open_refused_notice", params)
                return
            }
            let newModel = Model(document: document, filename: url.path)
            addCanvas?(newModel)
            // Row 552: notify once on open when the file holds unread features.
            // File > Save on the Mac overwrites the opened file on disk, so
            // `canOverwrite` is true.
            if let noticeParams = svgUnreadNoticeParams(svg, canOverwrite: true) {
                openYamlDialogWithParams?("open_unread_notice", noticeParams)
            }
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }

    private func saveAs() {
        guard let model = model else { return }
        JasCommands.saveModelAs(model)
    }

    /// Present Save As panel and save to chosen location.
    public static func saveModelAs(_ model: Model) {
        let panel = NSSavePanel()
        panel.title = "Save As"
        panel.nameFieldStringValue = (model.filename as NSString).lastPathComponent
        panel.allowedContentTypes = [.svg]
        panel.allowsOtherFileTypes = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let svg = documentToSvg(model.document)
        do {
            try svg.write(to: url, atomically: true, encoding: .utf8)
            model.markSaved()
            model.filename = url.path
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }

    private func exportToPdf() {
        guard let model = model else { return }
        let bytes = documentToPdf(model.document)
        let panel = NSSavePanel()
        panel.title = "Export to PDF"
        panel.nameFieldStringValue = pdfFilenameForModel(model)
        panel.allowedContentTypes = [.pdf]
        panel.allowsOtherFileTypes = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            try bytes.write(to: url)
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }

    private func revert() {
        guard let model = model, MenuActions.canRevert(model) else { return }
        let alert = NSAlert()
        alert.messageText = "Revert to the saved version of \"\(model.filename)\"?"
        alert.informativeText = "All current modifications will be lost."
        alert.alertStyle = .warning
        alert.addButton(withTitle: "Revert")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        // The Mac's confirm is its native chrome, BEFORE the action; the
        // action runs its YAML (`doc.revert`, row 374), and the file read
        // (with its size check and error alert) is the `HostDocument` seam's.
        LayersPanel.dispatchYamlAction("revert", model: model)
    }

    /// The reference-aware delete every Swift Delete route runs (the canvas's
    /// Delete key and context menu, a YAML tool's `dispatch: delete_selection`;
    /// the menubar has no Delete item):
    /// actions.yaml `delete_selection`. Nothing selected changes nothing; a
    /// delete that would strand a live reference leaves `delete_orphan_confirm`
    /// open in the store, which the Mac presents AS its NSAlert (`confirm`,
    /// injectable for tests): the dialog is closed there, and a Delete runs
    /// `delete_orphan_confirm_ok`'s YAML. Otherwise ONE undo step.
    static func runDeleteSelection(_ model: Model,
                                   confirm: (Int) -> Bool = JasCommands.confirmOrphaningDelete) {
        LayersPanel.dispatchYamlAction("delete_selection", model: model)
        guard model.stateStore.getDialogId() == "delete_orphan_confirm" else { return }
        let count = (model.stateStore.getDialogParams()?["count"] as? Int) ?? 0
        model.stateStore.closeDialog()
        if confirm(count) {
            LayersPanel.dispatchYamlAction("delete_orphan_confirm_ok", model: model)
        }
    }

    /// Present the synchronous warn-then-orphan confirm (mirrors `revert()`'s
    /// `NSAlert` precedent). Returns `true` if the user confirmed the delete.
    /// "Cancel" is the default/escape button (the safe choice); "Delete" is the
    /// destructive confirming button. Verbatim title/body/buttons are
    /// cross-language-pinned. Shared by the three Swift delete entry points.
    static func confirmOrphaningDelete(_ orphanCount: Int) -> Bool {
        confirmOrphaning(orphanCount, action: "Delete", verb: "Deleting")
    }

    /// Present the synchronous warn-then-orphan confirm for Cut. Returns `true`
    /// if the user confirmed. Same dialog shape as the delete confirm; only the
    /// title/confirming-button label and the body verb differ.
    static func confirmOrphaningCut(_ orphanCount: Int) -> Bool {
        confirmOrphaning(orphanCount, action: "Cut", verb: "Cutting")
    }

    /// Generalized warn-then-orphan confirm shared by Delete and Cut. `action`
    /// labels the title and the destructive confirming button ("Delete" /
    /// "Cut"); `verb` is the gerund passed to the cross-language-pinned body
    /// (`"Deleting"` / `"Cutting"`). "Cancel" is the default/escape button (the
    /// safe choice) per the spec.
    private static func confirmOrphaning(_ orphanCount: Int, action: String, verb: String) -> Bool {
        let alert = NSAlert()
        alert.messageText = action
        alert.informativeText = DependencyIndex.orphanWarningBody(orphanCount, verb: verb)
        alert.alertStyle = .warning
        // Order matters: the destructive action first, then the safe default.
        // Making "Cancel" the key-equivalent default keeps the safe choice as
        // the focused button per the spec.
        let confirmButton = alert.addButton(withTitle: action)
        let cancelButton = alert.addButton(withTitle: "Cancel")
        confirmButton.keyEquivalent = ""
        cancelButton.keyEquivalent = "\r"
        return alert.runModal() == .alertFirstButtonReturn
    }

    private func cutSelection() {
        guard let model = model else { return }
        // Shared with the canvas context menu — see ``EditClipboard``. The
        // reference-aware orphan-confirm NSAlert is injected so the menu keeps
        // its exact confirm UI.
        EditClipboard.cutSelection(model, confirmOrphaning: JasCommands.confirmOrphaningCut)
    }

    private func copySelection() {
        guard let model = model else { return }
        // As the canvas context menu: the action's YAML (``EditClipboard/copy(model:pasteboard:)``).
        EditClipboard.copy(model: model)
    }
}

// MARK: - Menu evaluation context (chrome seam)

/// The Window-menu panel ids whose visibility populates the `panels.*`
/// namespace of the menu ctx. All 16 have a ``PanelKind`` case now, so each
/// check mark tracks live on-screen state; `brushes`, `gradient`, and
/// `concepts` are toggle-only panels (not in the default layout) whose
/// checkmark must reflect on-screen state once summoned.
let menuPanelIds: [String] = [
    "artboards", "layers", "color", "swatches", "stroke", "properties",
    "character", "paragraph", "align", "boolean", "magic_wand", "opacity",
    "symbols", "brushes", "gradient", "concepts",
]

/// The Window menu's Toolbar, Panels and panel rows run their ACTIONS' YAML
/// (row 386): `toggle_pane` and `toggle_panel` each hold one
/// `layout: {op: ..., kind: param.X}` effect, which the Layers table's `layout`
/// arm evaluates and hands to `apply`, so the op comes from the YAML's own
/// expression, as on the engine. The menu and the test FIFO both call this.
/// `false` means "not mine": the action has no `layout` effect, or a param is
/// outside the action's declared enum (a layout parser reads an unknown panel
/// as Layers, so an unchecked typo would toggle the wrong panel).
public enum WindowLayoutRoute {
    /// Apply a layout op to the workspace's layout and save the layout at once.
    /// The Window menu, the pane title bar (row 396), the dock and the pane
    /// drags all save after a layout change; nothing saves the layout at quit,
    /// so a site that applied without saving was kept only if a later change
    /// happened to save it.
    public static func applyAndSave(_ ws: WorkspaceState) -> ([String: Any]) -> Void {
        { op in
            layoutApply(&ws.workspaceLayout, op)
            ws.workspaceLayout.saveIfNeeded()
        }
    }

    public static func dispatch(_ action: String, params: [String: Any], model: Model?,
                                apply: @escaping ([String: Any]) -> Void) -> Bool {
        guard let ws = WorkspaceData.load(),
              let actions = ws.data["actions"] as? [String: Any],
              let def = actions[action] as? [String: Any],
              let effects = def["effects"] as? [Any],
              effects.contains(where: { ($0 as? [String: Any])?["layout"] != nil }),
              paramsHoldDeclaredValues(params, def: def)
        else { return false }
        // The three Window actions' effects read only `param`, so a menu with
        // no document runs them on a blank model.
        LayersPanel.dispatchYamlAction(action, model: model ?? Model(), params: params,
                                       onLayoutOp: apply)
        return true
    }

    /// Every param the action declares as an enum holds one of its values.
    static func paramsHoldDeclaredValues(_ params: [String: Any], def: [String: Any]) -> Bool {
        for (name, specAny) in def["params"] as? [String: Any] ?? [:] {
            guard let spec = specAny as? [String: Any], spec["type"] as? String == "enum",
                  let values = spec["values"] as? [Any] else { continue }
            guard let v = params[name] as? String,
                  values.contains(where: { ($0 as? String) == v }) else { return false }
        }
        return true
    }
}

/// The pane title bar's canvas double-click (row 396): it runs
/// `toggle_canvas_maximize`'s YAML, as the Window menu does, through the
/// caller's `apply`, which in the app is ``WindowLayoutRoute/applyAndSave(_:)``.
/// The YAML's one effect reads only `param`, so no document is needed.
public enum PaneTitleBarRoute {
    public static func toggleMaximize(apply: @escaping ([String: Any]) -> Void) {
        _ = WindowLayoutRoute.dispatch("toggle_canvas_maximize", params: [:], model: nil, apply: apply)
    }
}

/// The Window menu's Tile: its shared layout op. The menu applies the op (and
/// saves the layout); the test FIFO applies the same op, so a harness drives the
/// menu's own path. Tile's YAML is the host verb `tile`, which no interpreter
/// runs. The Toolbar, Panels and panel rows run their YAML instead
/// (``WindowLayoutRoute``, row 386). nil means the action is not Tile.
public enum WindowLayoutVerb {
    public static func op(_ action: String, params: [String: Any]) -> [String: Any]? {
        switch action {
        case "tile_panes":
            // Swift's menu Tile neither clears canvas maximization nor applies
            // a collapsed-dock override, so both params are omitted (OP_LOG
            // 3d-2: byte-identical to the bare corpus `tile_panes` path).
            return opTilePanes(setCanvasMaximized: nil, overridePane: nil)
        default:
            return nil
        }
    }
}

/// Map a bundle pane id (`"toolbar"`, `"dock"`) to ``PaneKind``. Free function
/// used by the menu-ctx builder.
func paneKindForId(_ id: String) -> PaneKind? {
    switch id {
    case "toolbar": return .toolbar
    case "dock": return .dock
    case "canvas": return .canvas
    default: return nil
    }
}

/// Map a bundle Window-menu panel id to ``PanelKind``. Complete over all 16
/// dock panels (gradient / concepts included); returns nil only for an
/// unknown id. Free function used by the menu-ctx builder.
func panelKindForMenuId(_ id: String) -> PanelKind? {
    switch id {
    case "layers": return .layers
    case "color": return .color
    case "swatches": return .swatches
    case "stroke": return .stroke
    case "properties": return .properties
    case "character": return .character
    case "paragraph": return .paragraph
    case "artboards": return .artboards
    case "align": return .align
    case "boolean": return .boolean
    case "opacity": return .opacity
    case "magic_wand": return .magicWand
    case "symbols": return .symbols
    case "brushes": return .brushes
    case "gradient": return .gradient
    case "concepts": return .concepts
    default: return nil
    }
}

/// Build the menu evaluation context (TESTING_STRATEGY.md chrome seam): the
/// exact namespaces the bundle's `enabled_when` / `checked_when` predicates
/// read. Its shape matches the seeded contexts in
/// `test_fixtures/algorithms/menu_state.json` so the live menu evaluates exactly
/// what the cross-app `menu_state` gate pins; per-item enabled / checked then
/// equals ``MenuState/menuState(_:_:)``. Mirrors the Python jas `_build_menu_ctx`.
///
/// - `state.tab_count` — the open-document/tab count.
/// - `active_document` — has_selection / selection_count / can_undo / can_redo /
///   is_modified / has_filename (has_filename = filename does NOT start with
///   `Untitled-`) / active_layer_locked / has_drawn_shape / has_turned_box; all-false when no document is active.
/// - `workspace.has_saved_layout` — the active layout is not the system
///   "Workspace" layout.
/// - `panels` — `panelOnScreen(kind)` for each of the 14 ids (concepts → false).
/// - `panes` — `isPaneVisible(kind)` for `toolbar` / `dock`.
func buildMenuContext(model: Model?, tabCount: Int, hasSelection: Bool?,
                      canUndo: Bool?, canRedo: Bool?,
                      workspace: WorkspaceState?) -> [String: Any] {
    let activeDocument: [String: Any]
    if let model = model {
        let doc = model.document
        activeDocument = [
            "has_selection": hasSelection ?? !doc.selection.isEmpty,
            "selection_count": doc.selection.count,
            "can_undo": canUndo ?? model.editHistory.canUndo,
            "can_redo": canRedo ?? model.editHistory.canRedo,
            "is_modified": model.isModified,
            "has_filename": model.hasFilename,
            // §15's VISIBLE HALF: `paste` and `paste_in_place` grey out while
            // the active layer is locked, so the refusal the paste body
            // enforces is seen BEFORE the artist presses Cmd+V rather than
            // experienced as a key that does nothing. It reads
            // ``Document/activeLayerLocked`` — the very property the refusal
            // reads — so the menu and the code cannot disagree.
            "active_layer_locked": doc.activeLayerLocked,
            "has_drawn_shape": hasDrawnShape(doc),
            "has_turned_box": hasTurnedBox(doc),
        ]
    } else {
        activeDocument = [
            "has_selection": false, "selection_count": 0,
            "can_undo": false, "can_redo": false,
            "is_modified": false, "has_filename": false,
            // No document: paste is already disabled by `state.tab_count > 0`,
            // and "the active layer of no document" is not locked.
            "active_layer_locked": false,
            "has_drawn_shape": false,
            "has_turned_box": false,
        ]
    }
    var hasSavedLayout = false
    var panels: [String: Any] = [:]
    var panes: [String: Any] = [:]
    if let ws = workspace {
        hasSavedLayout = ws.appConfig.activeLayout != workspaceLayoutName
        let layout = ws.workspaceLayout
        for pid in menuPanelIds {
            // All 16 ids map to a PanelKind now; the checkmark tracks live
            // on-screen state (unknown id would defensively resolve to false).
            panels[pid] = panelKindForMenuId(pid).map { layout.panelOnScreen($0) } ?? false
        }
        let paneLayout = layout.panes()
        for pnid in ["toolbar", "dock"] {
            if let kind = paneKindForId(pnid), let pl = paneLayout {
                panes[pnid] = pl.isPaneVisible(kind)
            } else {
                panes[pnid] = false
            }
        }
    } else {
        for pid in menuPanelIds { panels[pid] = false }
        for pnid in ["toolbar", "dock"] { panes[pnid] = false }
    }
    return [
        "state": ["tab_count": tabCount],
        "active_document": activeDocument,
        "workspace": ["has_saved_layout": hasSavedLayout],
        "panels": panels,
        "panes": panes,
        "preferences": Preferences.current() ?? [:],
    ]
}
