import Testing
@testable import JasLib

// ── OpacityPanelState defaults ───────────────────────────────

@Test func opacityPanelStateDefaultBlendModeIsNormal() {
    let s = OpacityPanelState()
    #expect(s.blendMode == .normal)
}

@Test func opacityPanelStateDefaultOpacityIs100() {
    let s = OpacityPanelState()
    #expect(s.opacity == 100.0)
}

@Test func opacityPanelStateDefaultTogglesAreFalse() {
    let s = OpacityPanelState()
    #expect(s.thumbnailsHidden == false)
    #expect(s.optionsShown == false)
}

@Test func opacityPanelNewMaskPreferencesDefaultFromTheYaml() {
    // The document's (row 475): read from the menu context, which is the
    // declared defaults until a document's store holds a value.
    let (layout, _) = makeLayoutAndAddr()
    #expect(newMaskFlags(layout, Model()) == [true, false])
}

// ── Menu shape ───────────────────────────────────────────────

@Test func opacityPanelMenuHasSpecItemsPlusClose() {
    // Ten spec items (OPACITY.md panel menu) + Close Opacity = 11 non-separator
    // items. Three separators divide the spec groups; a fourth precedes Close.
    let items = OpacityPanel.menuItems()
    let seps = items.filter { if case .separator = $0 { return true }; return false }.count
    let others = items.count - seps
    #expect(seps == 4)
    #expect(others == 11)
}

@Test func opacityPanelMenuHasFourPanelLocalToggles() {
    let items = OpacityPanel.menuItems()
    var toggleCmds: [String] = []
    for item in items {
        if case .toggle(_, let cmd) = item {
            toggleCmds.append(cmd)
        }
    }
    #expect(toggleCmds.contains("toggle_opacity_thumbnails"))
    #expect(toggleCmds.contains("toggle_opacity_options"))
    #expect(toggleCmds.contains("toggle_new_masks_clipping"))
    #expect(toggleCmds.contains("toggle_new_masks_inverted"))
}

@Test func opacityPanelMenuHasFourMaskLifecycleActionsInOrder() {
    // The menu DATA now comes from workspace/panels/opacity.yaml
    // (review #15). A row with a `checked_when` is a toggle, so Page Isolated
    // Blending (checked from the document's flag since row 192) and Page
    // Knockout Group (since row 209, when every active renderer built the A7
    // bracket) are toggles, and `close_panel` follows the mask-lifecycle
    // group directly.
    let items = OpacityPanel.menuItems()
    var actionCmds: [String] = []
    var toggleCmds: [String] = []
    for item in items {
        if case .action(_, let cmd, _) = item {
            actionCmds.append(cmd)
        }
        if case .toggle(_, let cmd) = item {
            toggleCmds.append(cmd)
        }
    }
    #expect(actionCmds == [
        "make_opacity_mask",
        "release_opacity_mask",
        "disable_opacity_mask",
        "unlink_opacity_mask",
        "close_panel",
    ])
    #expect(toggleCmds.contains("toggle_page_isolated_blending"), "\(toggleCmds)")
    #expect(toggleCmds.contains("toggle_page_knockout_group"), "\(toggleCmds)")
}

// ── Dispatch toggles panel-local state ───────────────────────

private func makeLayoutAndAddr() -> (WorkspaceLayout, PanelAddr) {
    var layout = WorkspaceLayout.defaultLayout()
    // First panel of the first group in the first anchored dock. Opacity
    // tests only need a valid addr; close_panel isn't called in these.
    let addr = PanelAddr(
        group: GroupAddr(dockId: layout.anchored[0].1.id, groupIdx: 0),
        panelIdx: 0
    )
    return (layout, addr)
}

@Test func opacityPanelDispatchToggleThumbnailsFlipsField() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(layout.opacityPanel.thumbnailsHidden == false)
    OpacityPanel.dispatch("toggle_opacity_thumbnails", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.thumbnailsHidden == true)
    OpacityPanel.dispatch("toggle_opacity_thumbnails", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.thumbnailsHidden == false)
}

@Test func opacityPanelPreferencesToggleWithNoDocumentOpen() {
    // With no document open the dock passes no model; the two view toggles
    // are the layout's and still flip (the native route did). The new-mask
    // preferences are a document's: `newMaskPreferencesWithNoDocumentReadTheirDefaults`.
    var (layout, addr) = makeLayoutAndAddr()
    OpacityPanel.dispatch("toggle_opacity_thumbnails", addr: addr, layout: &layout)
    #expect(layout.opacityPanel.thumbnailsHidden == true)
}

@Test func opacityPanelDispatchToggleOptionsFlipsField() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(layout.opacityPanel.optionsShown == false)
    OpacityPanel.dispatch("toggle_opacity_options", addr: addr, layout: &layout, model: m)
    #expect(layout.opacityPanel.optionsShown == true)
}

@Test func opacityPanelDispatchToggleNewMasksClippingFlipsFromDefaultTrue() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(newMaskFlags(layout, m)[0] == true)
    OpacityPanel.dispatch("toggle_new_masks_clipping", addr: addr, layout: &layout, model: m)
    #expect(newMaskFlags(layout, m)[0] == false)
}

@Test func opacityPanelDispatchToggleNewMasksInvertedFlipsFromDefaultFalse() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(newMaskFlags(layout, m)[1] == false)
    OpacityPanel.dispatch("toggle_new_masks_inverted", addr: addr, layout: &layout, model: m)
    #expect(newMaskFlags(layout, m)[1] == true)
}

@Test func opacityPanelDispatchMaskLifecycleDoesNotTouchPanelState() {
    // Mask-lifecycle commands route to the Controller and operate on
    // the document; they must not mutate panel-local state (which
    // governs UI chrome).
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    let before = layout.opacityPanel
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: m)
    OpacityPanel.dispatch("release_opacity_mask", addr: addr, layout: &layout, model: m)
    OpacityPanel.dispatch("disable_opacity_mask", addr: addr, layout: &layout, model: m)
    OpacityPanel.dispatch("unlink_opacity_mask", addr: addr, layout: &layout, model: m)
    #expect(before == layout.opacityPanel)
}

// ── Integration: dispatch routes to Controller when model is passed ──

private func setupOneRectSelectionModel() -> Model {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [rect])
    let doc = Document(layers: [layer], selection: [
        ElementSelection.all([0, 0]),
    ])
    return Model(document: doc)
}

@Test func dispatchMakeOpacityMaskCreatesMaskOnSelection() {
    var (layout, addr) = makeLayoutAndAddr()
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(selectionHasMask(model.document) == true)
}

@Test func dispatchMakeUsesDocumentDefaultsForClipInvert() {
    var (layout, addr) = makeLayoutAndAddr()
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("toggle_new_masks_clipping", addr: addr, layout: &layout, model: model)
    OpacityPanel.dispatch("toggle_new_masks_inverted", addr: addr, layout: &layout, model: model)
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    let m = model.document.getElement([0, 0]).mask
    #expect(m?.clip == false)
    #expect(m?.invert == true)
}

@Test func dispatchReleaseClearsMaskOnSelection() {
    var (layout, addr) = makeLayoutAndAddr()
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    OpacityPanel.dispatch("release_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(selectionHasMask(model.document) == false)
}

@Test func dispatchDisableAndUnlinkToggleMaskFields() {
    var (layout, addr) = makeLayoutAndAddr()
    let model = setupOneRectSelectionModel()
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: model)
    OpacityPanel.dispatch("disable_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(model.document.getElement([0, 0]).mask?.disabled == true)
    OpacityPanel.dispatch("unlink_opacity_mask", addr: addr, layout: &layout, model: model)
    #expect(model.document.getElement([0, 0]).mask?.linked == false)
}

// ── isChecked ────────────────────────────────────────────────

@Test func opacityPanelIsCheckedReflectsPanelState() {
    var (layout, addr) = makeLayoutAndAddr()
    let m = Model()
    #expect(panelIsChecked(.opacity, cmd: "toggle_opacity_thumbnails", layout: layout) == false)
    #expect(panelIsChecked(.opacity, cmd: "toggle_new_masks_clipping", layout: layout, model: m) == true)
    layout.opacityPanel.thumbnailsHidden = true
    OpacityPanel.dispatch("toggle_new_masks_clipping", addr: addr, layout: &layout, model: m)
    #expect(panelIsChecked(.opacity, cmd: "toggle_opacity_thumbnails", layout: layout) == true)
    #expect(panelIsChecked(.opacity, cmd: "toggle_new_masks_clipping", layout: layout, model: m) == false)
}

@Test func opacityPanelIsCheckedReturnsFalseForUnknownCommand() {
    let layout = WorkspaceLayout.defaultLayout()
    #expect(panelIsChecked(.opacity, cmd: "nonexistent", layout: layout) == false)
    #expect(panelIsChecked(.opacity, cmd: "make_opacity_mask", layout: layout) == false)
}

// ── Row 475: the new-mask preferences are the DOCUMENT's ─────
//
// opacity.yaml declares `new_masks_clipping` and `new_masks_inverted`
// `per_document: true`; SCHEMA.md §Per-Document State keys such a field by the
// active document, and with no document it reads its default. The app's one
// layout is shared by every document a window shows, so a preference set
// while one document is shown must not shape a mask made in another.

private func newMaskFlags(_ layout: WorkspaceLayout, _ model: Model?) -> [Bool?] {
    let panel = panelMenuContext("opacity_panel_content", layout: layout, model: model)["panel"] as? [String: Any]
    return [panel?["new_masks_clipping"] as? Bool, panel?["new_masks_inverted"] as? Bool]
}

@Test func newMaskPreferencesSetInOneDocumentAreThatDocuments() {
    var (layout, addr) = makeLayoutAndAddr()
    let a = setupOneRectSelectionModel()
    let b = setupOneRectSelectionModel()
    #expect(newMaskFlags(layout, a) == [true, false], "the control: A reads the declared defaults")
    OpacityPanel.dispatch("toggle_new_masks_clipping", addr: addr, layout: &layout, model: a)
    OpacityPanel.dispatch("toggle_new_masks_inverted", addr: addr, layout: &layout, model: a)
    #expect(newMaskFlags(layout, a) == [false, true], "the two toggles took in A")
    #expect(newMaskFlags(layout, b) == [true, false], "B, another document, reads its own: the defaults")
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: b)
    #expect(b.document.getElement([0, 0]).mask.map { [$0.clip, $0.invert] } == [true, false],
            "B's new mask takes B's preferences")
    OpacityPanel.dispatch("make_opacity_mask", addr: addr, layout: &layout, model: a)
    #expect(a.document.getElement([0, 0]).mask.map { [$0.clip, $0.invert] } == [false, true],
            "A's new mask takes A's")
    #expect(newMaskFlags(layout, a) == [false, true], "A keeps its own after B's mask")
}

@Test func newMaskPreferencesWithNoDocumentReadTheirDefaults() {
    var (layout, addr) = makeLayoutAndAddr()
    OpacityPanel.dispatch("toggle_new_masks_clipping", addr: addr, layout: &layout)
    #expect(newMaskFlags(layout, nil) == [true, false], "no document: the declared defaults")
    #expect(newMaskFlags(layout, Model()) == [true, false], "a toggle with no document reaches no document")
}
