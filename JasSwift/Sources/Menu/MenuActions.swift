import Foundation

/// Model-pure Object / Edit menu verbs, extracted from ``JasCommands`` so the
/// SAME implementation is reachable from two callers: the live menu (which has
/// only a focused, optional ``Model``) and the cross-language ACTION corpus
/// runner (which drives a constructed ``Model`` directly). The menu and the
/// corpus MUST share one implementation — otherwise the corpus would gate a
/// reimplementation, not the production code path. Each handler takes a
/// non-optional ``Model`` and constructs its own ``Controller`` internally,
/// preserving the prior `withTxn` bracketing, controller calls, and id minting
/// verbatim. Mirrors the Python `menu.menu` free functions the
/// `_MENU_NATIVE_HANDLERS` intercept routes to.
enum MenuActions {
    /// The model verbs whose YAML says what they do (`doc.op`): the menu runs
    /// the declared action through ``LayersPanel/dispatchYamlAction``, as the
    /// engine's door and the web menu do.
    static let yamlVerbs = ["unlock_all", "hide_selection", "show_all", "lock", "select_all",
                            "group", "ungroup", "ungroup_all", "make_instance", "promote_to_concept",
                            "undo", "redo"]

    /// Items of the shared menu that this app does not show, because it cannot do
    /// yet what they say. Simplify here would lose the beginning of a path that
    /// starts with a curve (specification/BUGS.md, bug 57), so it is not offered.
    static let notShown: Set<String> = ["simplify"]

    /// A menu's entries as this app shows them: without ``notShown``, and without
    /// a separator that would then stand beside another one or at an end.
    static func shown(_ entries: [MenuEntry]) -> [MenuEntry] {
        var out: [MenuEntry] = []
        for entry in entries {
            switch entry {
            case .action(_, let action, _, _, _, _) where notShown.contains(action):
                continue
            case .separator:
                if case .separator? = out.last { continue }
                if out.isEmpty { continue }
            default:
                break
            }
            out.append(entry)
        }
        if case .separator? = out.last { out.removeLast() }
        return out
    }

    /// Row 532 (TYPE_TOOL.md, Edit commands while typing): run the Edit command
    /// `action` in the typing session open on `model`, as its key does. `false`,
    /// with nothing run, when no session is open, when no command chord is bound
    /// to `action`, or when the tool declines that chord (a Save): the command
    /// is then the document's, as ever. Rust `tools::run_in_text_session`.
    static func runInTextSession(_ action: String, model: Model) -> Bool {
        // Every Paste puts the clipboard's text at the caret, the one with no key too.
        let action = action == "paste_preserving_layers" ? "paste" : action
        guard let send = model.currentEditSession?.sendKey, let chord = commandChord(action) else { return false }
        return send(chord.key, KeyMods(shift: chord.shift, ctrl: false, alt: chord.alt, cmd: true))
    }

    /// Revert is offered only when there are changes AND a saved version to
    /// return to (an `Untitled-` document was never saved). Mirrors Rust
    /// `can_revert`, whose never-saved guard is "no saved SVG on the tab".
    static func canRevert(_ model: Model) -> Bool {
        model.isModified && model.hasFilename
    }

    /// File > Revert's one law, the effect `doc.revert` (STATUS-jas row 374):
    /// when the document is modified AND the host holds a saved version
    /// (`saved`, the text of the file it was last opened from or saved as;
    /// ``HostDocument/savedText`` in the app), install the document Open gives
    /// (the root's sheet, the artboard invariant, nothing selected), not the
    /// bare codec read, as ONE undoable step, then mark the document clean.
    /// Otherwise nothing changes, nor when that version is not well-formed XML
    /// (reverting to an empty drawing would lose this one). Returns whether it ran.
    ///
    /// THE ORDER, the same in every port (Rust `effects::revert_document`, the
    /// reference's `StateStore.revert_document`): a transaction still open
    /// holds an earlier edit and is committed first as its own step; then the
    /// modified flag; then the saved version, last, because here reading it is
    /// a disk read.
    @discardableResult
    static func revertDocument(_ model: Model, saved: () -> String?) -> Bool {
        if model.isInTransaction { model.commitTxn() }
        guard model.isModified, let version = saved().flatMap(tryDocumentForOpen) else { return false }
        // editDocument(_:remap:) self-brackets one undo step and closes open focus paths.
        model.editDocument(version, remap: .clearAll)
        model.markSaved()
        return true
    }

    /// A confirmed Revert to `svg`, under the menu's own guard
    /// (``canRevert(_:)``): ``revertDocument(_:saved:)`` with the text in hand.
    /// Mirrors Rust `apply_revert`.
    @discardableResult
    static func applyRevert(_ model: Model, svg: String) -> Bool {
        guard canRevert(model) else { return false }
        return revertDocument(model, saved: { svg })
    }

    /// Object > Make Instance's two value-in-op ops, or nil (a no-op) unless
    /// exactly ONE whole element (kind=.all) is selected and two ids could be
    /// minted. Make Instance is an OFFSET REFERENCE (SYMBOLS.md: "offset like
    /// Make Instance"), never Make Symbol: `create_reference` to the selected
    /// element, then `move_selection` by `offset` (the YAML's own number). The
    /// ids are minted HERE, before the ops, through THE ONE MINT LOOP, so the
    /// journal replays to the same ids. The YAML's `doc.make_instance` applies
    /// them (``LayersPanel``). Rust `menu_native::make_instance_ops`.
    static func makeInstanceOps(_ doc: Document, offset: Double) -> [[String: Any]]? {
        guard doc.selection.count == 1, let es = doc.selection.first, es.kind == .all else { return nil }
        // Two distinct ids, collision-free against every id already in the
        // document (see `Document.elementIds`).
        var existing = doc.elementIds
        guard let ids = mintUniqueIds(2, existing: &existing, mint: { generateElementId() })
        else { return nil }
        return [
            ["op": "create_reference", "target_path": es.path, "target_id": ids[0], "ref_id": ids[1]],
            ["op": "move_selection", "dx": offset, "dy": offset],
        ]
    }
}
