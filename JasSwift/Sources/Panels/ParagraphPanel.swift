/// Paragraph panel menu definition. Mirrors the yaml-side menu in
/// `workspace/panels/paragraph.yaml`. The Hanging Punctuation toggle
/// flips `panel.hanging_punctuation` and writes
/// `jas:hanging-punctuation` on every paragraph wrapper tspan in the
/// selection (omitted when toggled off, identity rule). Reset Panel
/// restores every Paragraph control to its default and removes the
/// corresponding paragraph attributes from the selection. Both run their
/// actions' YAML through the interpreter (row 389).

public enum ParagraphPanel {
    /// Source of truth is workspace/panels/paragraph.yaml's `menu:`
    /// block (review #15); the generic reader builds the items from the
    /// bundle.
    public static func menuItems() -> [PanelMenuItem] {
        menuItemsFromYaml("paragraph_panel_content")
    }

    public static func dispatch(_ cmd: String, addr: PanelAddr,
                                layout: inout WorkspaceLayout,
                                model: Model? = nil) {
        switch cmd {
        case "close_panel":
            layoutApply(&layout, opClosePanel(addr))
        // Hanging Punctuation and Reset Panel run their actions' YAML
        // (`toggle_paragraph_field: hanging_punctuation`,
        // `reset_paragraph_panel`; row 389), whose interpreter arms
        // sync the panel from the selection and apply it, as the engine does.
        // The batch names the undo step with the action.
        case "toggle_hanging_punctuation", "reset_paragraph_panel":
            guard let model = model else { return }
            LayersPanel.dispatchYamlAction(cmd, model: model)
        case "open_paragraph_justification":
            // Open the Justification dialog. The DockPanelView dispatch
            // wrapper compares store.getDialogId() before/after and
            // bridges the change to the SwiftUI overlay binding.
            guard let model = model, let ws = WorkspaceData.load() else { return }
            let store = model.stateStore
            store.initDialog("paragraph_justification",
                              defaults: ws.dialogStateDefaults("paragraph_justification"))
        case "open_paragraph_hyphenation":
            guard let model = model, let ws = WorkspaceData.load() else { return }
            let store = model.stateStore
            store.initDialog("paragraph_hyphenation",
                              defaults: ws.dialogStateDefaults("paragraph_hyphenation"))
        default:
            break
        }
    }
}
