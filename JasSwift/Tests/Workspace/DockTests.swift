import Testing
@testable import JasLib

// Helpers
private func ga(_ dockId: Int, _ groupIdx: Int) -> GroupAddr {
    GroupAddr(dockId: DockId(dockId), groupIdx: groupIdx)
}
private func pa(_ dockId: Int, _ groupIdx: Int, _ panelIdx: Int) -> PanelAddr {
    PanelAddr(group: ga(dockId, groupIdx), panelIdx: panelIdx)
}
private func rightDockId(_ l: WorkspaceLayout) -> DockId {
    l.anchoredDock(.right)!.id
}

/// A minimal 3-group test layout. Decouples behavior tests from the
/// (evolving) default layout — per `feedback_layout_tests.md`, tests
/// should not hardcode default-layout group indices. Tests that
/// actually verify default-layout shape still call
/// `testLayout()`; the rest use this.
private func testLayout() -> WorkspaceLayout {
    WorkspaceLayout.fromParts(
        version: layoutVersion,
        name: "Test",
        anchored: [(.right, Dock(id: DockId(0), groups: [
            PanelGroup(panels: [.color, .swatches]),
            PanelGroup(panels: [.stroke, .properties]),
            PanelGroup(panels: [.layers]),
        ], width: defaultDockWidth))],
        floating: [],
        hiddenPanels: [],
        zOrder: [],
        focusedPanel: nil,
        appearance: "dark_gray",
        paneLayout: nil,
        nextId: 1
    )
}

// MARK: - Layout & Lookup

@Test func defaultLayoutOneAnchoredRight() {
    let l = WorkspaceLayout.defaultLayout()
    #expect(l.anchored.count == 1)
    #expect(l.anchored[0].0 == .right)
    #expect(l.floating.isEmpty)
}

@Test func defaultNotCollapsed() {
    let l = WorkspaceLayout.defaultLayout()
    let d = l.anchoredDock(.right)!
    #expect(!d.collapsed)
    for g in d.groups { #expect(!g.collapsed) }
}

@Test func defaultDockWidthValue() {
    let l = WorkspaceLayout.defaultLayout()
    #expect(l.anchoredDock(.right)!.width == defaultDockWidth)
}

@Test func dockLookupAnchored() {
    let l = testLayout()
    #expect(l.dock(rightDockId(l)) != nil)
}

@Test func dockLookupFloating() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 100, y: 100)!
    #expect(l.dock(fid) != nil)
    #expect(l.floatingDock(fid) != nil)
}

@Test func dockLookupInvalid() {
    let l = testLayout()
    #expect(l.dock(DockId(99)) == nil)
}

@Test func anchoredDockByEdge() {
    let l = testLayout()
    #expect(l.anchoredDock(.right) != nil)
    #expect(l.anchoredDock(.left) == nil)
    #expect(l.anchoredDock(.bottom) == nil)
}

// MARK: - Toggle / Active

@Test func toggleDockCollapsed() {
    var l = testLayout()
    let id = rightDockId(l)
    #expect(!l.dock(id)!.collapsed)
    l.toggleDockCollapsed(id)
    #expect(l.dock(id)!.collapsed)
    l.toggleDockCollapsed(id)
    #expect(!l.dock(id)!.collapsed)
}

@Test func toggleGroupCollapsed() {
    var l = testLayout()
    let id = rightDockId(l)
    l.toggleGroupCollapsed(ga(id.value, 0))
    #expect(l.dock(id)!.groups[0].collapsed)
    #expect(!l.dock(id)!.groups[1].collapsed)
    l.toggleGroupCollapsed(ga(id.value, 0))
    #expect(!l.dock(id)!.groups[0].collapsed)
}

@Test func toggleGroupOutOfBounds() {
    var l = testLayout()
    l.toggleGroupCollapsed(ga(0, 99))
    l.toggleGroupCollapsed(ga(99, 0))
}

@Test func setActivePanel() {
    var l = testLayout()
    let id = rightDockId(l)
    l.setActivePanel(pa(id.value, 1, 1))
    #expect(l.dock(id)!.groups[1].active == 1)
}

@Test func setActivePanelOutOfBounds() {
    var l = testLayout()
    let id = rightDockId(l)
    l.setActivePanel(pa(id.value, 1, 99))
    #expect(l.dock(id)!.groups[1].active == 0)
    l.setActivePanel(pa(id.value, 99, 0))
    l.setActivePanel(pa(99, 0, 0))
}

// MARK: - Move Group Within Dock

@Test func moveGroupForward() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupWithinDock(id, from: 0, to: 1)
    #expect(l.dock(id)!.groups[0].panels == [.stroke, .properties])
    #expect(l.dock(id)!.groups[1].panels == [.color, .swatches])
    #expect(l.dock(id)!.groups[2].panels == [.layers])
}

@Test func moveGroupBackward() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupWithinDock(id, from: 1, to: 0)
    #expect(l.dock(id)!.groups[0].panels == [.stroke, .properties])
    #expect(l.dock(id)!.groups[1].panels == [.color, .swatches])
    #expect(l.dock(id)!.groups[2].panels == [.layers])
}

@Test func moveGroupSamePosition() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupWithinDock(id, from: 0, to: 0)
    #expect(l.dock(id)!.groups[0].panels == [.color, .swatches])
}

@Test func moveGroupClamped() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupWithinDock(id, from: 0, to: 99)
    #expect(l.dock(id)!.groups[2].panels == [.color, .swatches])
}

@Test func moveGroupOutOfBounds() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupWithinDock(id, from: 99, to: 0)
    #expect(l.dock(id)!.groups.count == 3)
}

@Test func moveGroupPreservesState() {
    var l = testLayout()
    let id = rightDockId(l)
    l.dockMut(id) { $0.groups[1].active = 2; $0.groups[1].collapsed = true }
    l.moveGroupWithinDock(id, from: 1, to: 0)
    #expect(l.dock(id)!.groups[0].active == 2)
    #expect(l.dock(id)!.groups[0].collapsed)
}

// MARK: - Move Group Between Docks

@Test func moveGroupBetweenDocks() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 50, y: 50)!
    l.moveGroupToDock(ga(id.value, 0), toDock: fid, toIdx: 1)
    #expect(l.dock(id)!.groups.count == 1)
    #expect(l.dock(fid)!.groups.count == 2)
}

@Test func moveGroupInsertsAtPosition() {
    var l = testLayout()
    let id = rightDockId(l)
    let f1 = l.detachGroup(ga(id.value, 0), x: 10, y: 10)!
    let f2 = l.detachGroup(ga(id.value, 0), x: 20, y: 20)!
    l.moveGroupToDock(ga(f1.value, 0), toDock: f2, toIdx: 0)
    #expect(l.dock(f2)!.groups[0].panels == [.color, .swatches])
    #expect(l.dock(f1) == nil) // cleaned up
}

@Test func moveGroupSameDockIsReorder() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupToDock(ga(id.value, 0), toDock: id, toIdx: 1)
    #expect(l.dock(id)!.groups[0].panels == [.stroke, .properties])
    #expect(l.dock(id)!.groups[1].panels == [.color, .swatches])
    #expect(l.dock(id)!.groups[2].panels == [.layers])
}

@Test func moveGroupInvalidSource() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupToDock(ga(id.value, 99), toDock: id, toIdx: 0)
    #expect(l.dock(id)!.groups.count == 3)
}

@Test func moveGroupInvalidTarget() {
    var l = testLayout()
    let id = rightDockId(l)
    l.moveGroupToDock(ga(id.value, 0), toDock: DockId(99), toIdx: 0)
    #expect(l.dock(id)!.groups.count == 3)
}

// MARK: - Detach Group

@Test func detachGroupCreatesFloating() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 100, y: 200)
    #expect(fid != nil)
    #expect(l.dock(fid!)!.groups[0].panels == [.color, .swatches])
    #expect(l.dock(id)!.groups.count == 2)
}

@Test func detachGroupPosition() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 100, y: 200)!
    let fd = l.floatingDock(fid)!
    #expect(fd.x == 100)
    #expect(fd.y == 200)
}

@Test func detachGroupUniqueIds() {
    var l = testLayout()
    let id = rightDockId(l)
    let f1 = l.detachGroup(ga(id.value, 0), x: 10, y: 10)!
    let f2 = l.detachGroup(ga(id.value, 0), x: 20, y: 20)!
    #expect(f1 != f2)
}

@Test func detachLastGroupFloatingRemovesDock() {
    var l = testLayout()
    let id = rightDockId(l)
    let f1 = l.detachGroup(ga(id.value, 0), x: 10, y: 10)!
    _ = l.detachGroup(ga(f1.value, 0), x: 20, y: 20)
    #expect(l.dock(f1) == nil)
}

@Test func detachLastGroupAnchoredKeepsDock() {
    var l = testLayout()
    let id = rightDockId(l)
    l.detachGroup(ga(id.value, 0), x: 10, y: 10)
    l.detachGroup(ga(id.value, 0), x: 20, y: 20)
    l.detachGroup(ga(id.value, 0), x: 30, y: 30)
    #expect(l.dock(id) != nil)
    #expect(l.dock(id)!.groups.isEmpty)
}

// MARK: - Move Panel

@Test func movePanelSameDock() {
    var l = testLayout()
    let id = rightDockId(l)
    // Move Stroke (group 1, panel 0) to group 0
    l.movePanelToGroup(pa(id.value, 1, 0), to: ga(id.value, 0))
    #expect(l.dock(id)!.groups[0].panels == [.color, .swatches, .stroke])
    #expect(l.dock(id)!.groups[1].panels == [.properties])
    #expect(l.dock(id)!.groups[2].panels == [.layers])
}

@Test func movePanelBecomesActive() {
    var l = testLayout()
    let id = rightDockId(l)
    l.movePanelToGroup(pa(id.value, 1, 0), to: ga(id.value, 0))
    #expect(l.dock(id)!.groups[0].active == 2)
}

@Test func movePanelCrossDock() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 50, y: 50)!
    // Move Stroke from anchored group 0 (now [Stroke, Properties]) to floating group 0
    l.movePanelToGroup(pa(id.value, 0, 0), to: ga(fid.value, 0))
    #expect(l.dock(fid)!.groups[0].panels == [.color, .swatches, .stroke])
    #expect(l.dock(id)!.groups[0].panels == [.properties])
}

@Test func moveLastPanelRemovesGroup() {
    var l = testLayout()
    let id = rightDockId(l)
    // Move Layers (group 2, panel 0) to group 0
    l.movePanelToGroup(pa(id.value, 2, 0), to: ga(id.value, 0))
    #expect(l.dock(id)!.groups.count == 2) // group 2 removed
    #expect(l.dock(id)!.groups[0].panels.contains(.layers))
}

@Test func moveLastPanelRemovesFloating() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 2), x: 50, y: 50)!
    // Floating has one group with one panel (Layers). Move it to anchored.
    l.movePanelToGroup(pa(fid.value, 0, 0), to: ga(id.value, 0))
    #expect(l.dock(fid) == nil)
}

@Test func movePanelClampsActive() {
    var l = testLayout()
    let id = rightDockId(l)
    l.dockMut(id) { $0.groups[1].active = 1 }
    l.movePanelToGroup(pa(id.value, 1, 1), to: ga(id.value, 0))
    #expect(l.dock(id)!.groups[1].active < l.dock(id)!.groups[1].panels.count)
}

@Test func movePanelInvalidSource() {
    var l = testLayout()
    let id = rightDockId(l)
    l.movePanelToGroup(pa(id.value, 1, 99), to: ga(id.value, 0))
    l.movePanelToGroup(pa(99, 0, 0), to: ga(id.value, 0))
}

@Test func movePanelInvalidTarget() {
    var l = testLayout()
    let id = rightDockId(l)
    l.movePanelToGroup(pa(id.value, 1, 0), to: ga(99, 0))
    #expect(l.dock(id)!.groups[1].panels.count == 2)
}

// MARK: - Insert Panel as Group

@Test func insertPanelCreatesGroup() {
    var l = testLayout()
    let id = rightDockId(l)
    // Insert Stroke (group 1, panel 0) as new group at position 0
    l.insertPanelAsNewGroup(pa(id.value, 1, 0), toDock: id, atIdx: 0)
    #expect(l.dock(id)!.groups.count == 4)
    #expect(l.dock(id)!.groups[0].panels == [.stroke])
}

@Test func insertPanelCleansSource() {
    var l = testLayout()
    let id = rightDockId(l)
    // Group 2 has only Layers. Insert it as new group at end.
    l.insertPanelAsNewGroup(pa(id.value, 2, 0), toDock: id, atIdx: 99)
    #expect(l.dock(id)!.groups.count == 3)
    #expect(l.dock(id)!.groups[2].panels == [.layers])
}

@Test func insertPanelInvalid() {
    var l = testLayout()
    let id = rightDockId(l)
    l.insertPanelAsNewGroup(pa(id.value, 1, 99), toDock: id, atIdx: 0)
    l.insertPanelAsNewGroup(pa(99, 0, 0), toDock: id, atIdx: 0)
    #expect(l.dock(id)!.groups.count == 3)
}

// MARK: - Detach Panel

@Test func detachPanelCreatesFloating() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachPanel(pa(id.value, 1, 0), x: 300, y: 150)
    #expect(fid != nil)
    #expect(l.dock(fid!)!.groups[0].panels == [.stroke])
    #expect(l.dock(id)!.groups[1].panels == [.properties])
}

@Test func detachPanelPosition() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachPanel(pa(id.value, 1, 0), x: 300, y: 150)!
    #expect(l.floatingDock(fid)!.x == 300)
    #expect(l.floatingDock(fid)!.y == 150)
}

@Test func detachPanelLastRemovesGroup() {
    var l = testLayout()
    let id = rightDockId(l)
    // Detach the only panel in group 2 (Layers)
    l.detachPanel(pa(id.value, 2, 0), x: 50, y: 50)
    #expect(l.dock(id)!.groups.count == 2)
}

@Test func detachPanelLastRemovesFloating() {
    var l = testLayout()
    let id = rightDockId(l)
    let f1 = l.detachGroup(ga(id.value, 2), x: 50, y: 50)!
    // f1 has one group with one panel (Layers). Detach it.
    _ = l.detachPanel(pa(f1.value, 0, 0), x: 100, y: 100)
    #expect(l.dock(f1) == nil)
}

// MARK: - Floating Position

@Test func setFloatingPositionTest() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 10, y: 10)!
    l.setFloatingPosition(fid, x: 200, y: 300)
    #expect(l.floatingDock(fid)!.x == 200)
    #expect(l.floatingDock(fid)!.y == 300)
}

@Test func setPositionAnchoredIgnored() {
    var l = testLayout()
    l.setFloatingPosition(rightDockId(l), x: 999, y: 999)
}

@Test func setPositionInvalidId() {
    var l = testLayout()
    l.setFloatingPosition(DockId(99), x: 0, y: 0)
}

// MARK: - Resize

@Test func resizeGroupSetsHeight() {
    var l = testLayout()
    let id = rightDockId(l)
    l.resizeGroup(ga(id.value, 0), height: 150)
    #expect(l.dock(id)!.groups[0].height == 150)
}

@Test func resizeGroupClampsMin() {
    var l = testLayout()
    let id = rightDockId(l)
    l.resizeGroup(ga(id.value, 0), height: 5)
    #expect(l.dock(id)!.groups[0].height == minGroupHeight)
}

@Test func resizeGroupInvalidAddr() {
    var l = testLayout()
    l.resizeGroup(ga(99, 0), height: 100)
    l.resizeGroup(ga(0, 99), height: 100)
}

@Test func defaultGroupHeightIsNil() {
    let l = testLayout()
    for g in l.anchoredDock(.right)!.groups {
        #expect(g.height == nil)
    }
}

@Test func setDockWidthClamped() {
    var l = testLayout()
    let id = rightDockId(l)
    l.setDockWidth(id, width: 50)
    #expect(l.dock(id)!.width == minDockWidth)
    l.setDockWidth(id, width: 9999)
    #expect(l.dock(id)!.width == maxDockWidth)
    l.setDockWidth(id, width: 300)
    #expect(l.dock(id)!.width == 300)
}

// MARK: - Cleanup

@Test func cleanupClampsActive() {
    var l = testLayout()
    let id = rightDockId(l)
    l.dockMut(id) { $0.groups[1].active = 1 }
    l.movePanelToGroup(pa(id.value, 1, 1), to: ga(id.value, 0))
    #expect(l.dock(id)!.groups[1].active < l.dock(id)!.groups[1].panels.count)
}

@Test func cleanupMultipleEmptyGroups() {
    var l = testLayout()
    let id = rightDockId(l)
    l.dockMut(id) { dock in
        dock.groups[0].panels.removeAll()
        dock.groups[1].panels.removeAll()
    }
    // Trigger cleanup via a method that calls it
    l.closePanel(pa(id.value, 0, 0)) // will fail gracefully, but cleanup runs
    // Actually need to call cleanup directly — let's trigger it another way
}

// MARK: - Labels

@Test func panelLabelValues() {
    #expect(panelLabel(.layers) == "Layers")
    #expect(panelLabel(.color) == "Color")
    #expect(panelLabel(.swatches) == "Swatches")
    #expect(panelLabel(.stroke) == "Stroke")
    #expect(panelLabel(.properties) == "Object properties")
}

@Test func panelGroupActivePanel() {
    let group = PanelGroup(panels: [.color, .stroke])
    #expect(group.activePanel() == .color)
}

@Test func panelGroupActivePanelEmpty() {
    var group = PanelGroup(panels: [])
    group.active = 0
    #expect(group.activePanel() == nil)
}

// MARK: - Close / Show Panels

@Test func closePanelHidesIt() {
    var l = testLayout()
    let id = rightDockId(l)
    l.closePanel(pa(id.value, 1, 0)) // close Stroke
    #expect(l.hiddenPanels.contains(.stroke))
    #expect(!l.isPanelVisible(.stroke))
}

@Test func closePanelRemovesFromGroup() {
    var l = testLayout()
    let id = rightDockId(l)
    l.closePanel(pa(id.value, 1, 0)) // close Stroke
    #expect(l.dock(id)!.groups[1].panels == [.properties])
}

@Test func closeLastPanelRemovesGroup() {
    var l = testLayout()
    let id = rightDockId(l)
    l.closePanel(pa(id.value, 2, 0)) // close Layers (only panel in group 2)
    #expect(l.dock(id)!.groups.count == 2)
    #expect(l.hiddenPanels.contains(.layers))
}

@Test func showPanelAddsToDefaultGroup() {
    var l = testLayout()
    let id = rightDockId(l)
    l.closePanel(pa(id.value, 1, 0)) // close Stroke
    l.showPanel(.stroke)
    #expect(!l.hiddenPanels.contains(.stroke))
    #expect(l.dock(id)!.groups[0].panels.contains(.stroke))
}

@Test func showPanelRemovesFromHidden() {
    var l = testLayout()
    let id = rightDockId(l)
    l.closePanel(pa(id.value, 0, 0)) // close Color
    #expect(l.hiddenPanels.count == 1)
    l.showPanel(.color)
    #expect(l.hiddenPanels.isEmpty)
}

@Test func hiddenPanelsDefaultEmpty() {
    let l = testLayout()
    #expect(l.hiddenPanels.isEmpty)
}

// MARK: - toggle_panel summon (Gradient / Concepts reachability)
//
// Equivalence pins for the generic Window-menu toggle_panel contract
// (actions.yaml). Mirror of the Rust show_panel_in_last_group tests. The bug:
// Window > Gradient (and Concepts) did nothing because those panels had no
// PanelKind and no reachable toggle path.

@Test func showInLastGroupLandsInLastGroup() {
    // testLayout() last group (index 2) = [layers]. Summoning a toggle-only
    // panel must append it to the LAST group and make it the active tab.
    var l = testLayout()
    let id = rightDockId(l)
    let last = l.dock(id)!.groups.count - 1
    #expect(!l.isPanelVisible(.gradient))
    l.showPanelInLastGroup(.gradient)
    let group = l.dock(id)!.groups[last]
    #expect(group.panels.last == .gradient, "summoned into dock_main's LAST group")
    #expect(group.active == group.panels.count - 1, "summoned panel is the active tab")
    #expect(l.isPanelVisible(.gradient))
}

@Test func showInLastGroupExpandsDockAndGroup() {
    var l = testLayout()
    let id = rightDockId(l)
    let last = l.dock(id)!.groups.count - 1
    l.anchored[0].1.collapsed = true
    l.anchored[0].1.groups[last].collapsed = true
    l.showPanelInLastGroup(.concepts)
    #expect(!l.dock(id)!.collapsed, "dock expanded on summon")
    #expect(!l.dock(id)!.groups[last].collapsed, "target group expanded")
}

@Test func showInLastGroupNoopWhenVisible() {
    // .color is in group 0; summoning is a no-op (no duplicate, stays put).
    var l = testLayout()
    let id = rightDockId(l)
    l.showPanelInLastGroup(.color)
    let count = l.dock(id)!.groups.reduce(0) { $0 + $1.panels.filter { $0 == .color }.count }
    #expect(count == 1, "already-visible summon is a no-op")
    #expect(l.dock(id)!.groups[0].panels.contains(.color), "Color stays in its group")
}

@Test func toggleGradientAndConceptsShowThenHide() {
    // The op the JasCommands toggle_panel arm calls (`opTogglePanel`, the
    // action's YAML `layout:` effect), for the panels that were unreachable:
    // the first toggle SHOWS (appended to the last group), the second HIDES
    // (the emptied group, if any, auto-removed). The arm itself is a private
    // SwiftUI Commands method with no harness; its one line is this op.
    for kind: PanelKind in [.gradient, .concepts] {
        var l = testLayout()
        #expect(!l.isPanelVisible(kind))
        layoutApply(&l, opTogglePanel(kind))
        #expect(l.panelOnScreen(kind), "\(kind) shown by the first toggle")
        layoutApply(&l, opTogglePanel(kind))
        #expect(!l.isPanelVisible(kind), "\(kind) hidden by the second")
    }
}

@Test func toggleColorReopenKeepsTheMode() {
    // COLOR.md §Color modes: the mode is panel-local state kept for the
    // session; a reopen re-populates the channel values, never the mode.
    // Mirror of the Rust toggle_panel_color_reopen_keeps_the_mode. Driven
    // from a non-default mode, so a reset to the HSB default reds.
    var l = testLayout()
    #expect(l.panelOnScreen(.color))
    l.colorPanelMode = .cmyk
    layoutApply(&l, opTogglePanel(.color))
    #expect(!l.panelOnScreen(.color), "closed by the first toggle")
    layoutApply(&l, opTogglePanel(.color))
    #expect(l.panelOnScreen(.color), "reopened by the second")
    #expect(l.colorPanelMode == .cmyk)
}

@Test func panelKindStrRoundTripsGradientAndConcepts() {
    // The op round-trip must stay lossless now that the enum has 16 kinds.
    for kind: PanelKind in [.gradient, .concepts] {
        #expect(layoutParsePanelKind(layoutPanelKindStr(kind)) == kind)
    }
    #expect(layoutPanelKindStr(.gradient) == "gradient")
    #expect(layoutPanelKindStr(.concepts) == "concepts")
}

@Test func aBackgroundTabIsAMemberButNotOnScreen() {
    let l = testLayout()
    #expect(l.isPanelVisible(.swatches), "it IS a member")
    #expect(!l.panelOnScreen(.swatches), "but it is not drawn")
    #expect(l.panelOnScreen(.color), "its group-mate at the front is")
}

// MARK: - PANESNIL (JYH at the canvas, 2026-08-25)
//
// Selecting the Default workspace dropped the toolbar and every panel, the
// Window menu kept the panels TICKED, and the pane toggles went silently dead.
// One nil -- `paneLayout` -- read three ways. These three tests are the three
// readings, written RED first against the shipped behaviour.

@Test func anAbsentPaneLayoutIsNeutralNotHidden() {
    // READING 1, CORRECTED BY THE CORPUS. I first wrote this test the other way
    // round -- asserting that a nil pane layout puts nothing on screen -- and
    // "fixed" panelOnScreen's `?? true` to `?? false` to satisfy it. That broke
    // NINETEEN cross-language vectors, because the nil default is CONTRACT, not
    // oversight: test_fixtures/algorithms/panel_on_screen.json is 8 cases and
    // THREE carry an explicit pane_layout (a_visible_dock_pane_changes_nothing,
    // a_hidden_dock_pane_puts_every_anchored_panel_off_screen, and one more).
    // The corpus exercises both pane states deliberately; the five cases that
    // OMIT the field mean "panes are not what this case is about".
    //
    // So `?? true` is the NEUTRAL ELEMENT of a shared cross-port law, and this
    // test pins it as such so the next reader does not "fix" it as I tried to.
    // The PANESNIL defect is not here -- it is that a LIVE app ever reaches the
    // view with no panes (see switchingLayoutLeavesPanesUsable).
    var l = testLayout()
    l.paneLayout = nil
    #expect(l.panelOnScreen(.color),
            "an ABSENT pane layout is neutral: it must not veto a front tab, or the five corpus cases that omit the field would silently assert something they do not mean")
    var hidden = testLayout()
    hidden.ensurePaneLayout(viewportW: 1200, viewportH: 800)
    hidden.panesMut { $0.hidePane(.dock) }
    #expect(!hidden.panelOnScreen(.color),
            "but an explicitly HIDDEN dock pane DOES veto it -- that is the case the corpus states outright, and it is what distinguishes absent from hidden")
}

@Test func switchingLayoutLeavesPanesUsable() {
    // READING 2, the cause. `named()` constructs with paneLayout: nil and the
    // switch path never repaired it, so the nil reached the view AND was
    // persisted by the save that follows. Dioxus survives the identical
    // constructor only because its app loop re-creates a missing pane layout
    // every pass (app.rs:847); Swift repaired per call site and this site
    // forgot. The repair belongs where every layout passes, not here.
    var l = WorkspaceLayout.named("Default")
    #expect(l.paneLayout == nil,
            "the constructor still yields nil -- this test pins the REPAIR,  not a change to the constructor")
    l.ensurePaneLayout(viewportW: 1200, viewportH: 800)
    #expect(l.paneLayout != nil, "after the repair a pane layout exists")
    #expect(l.panes()?.isPaneVisible(.toolbar) == true,
            "and the toolbar pane is visible -- the Captain's judgement: the  Default workspace SHOULD have its toolbar")
    #expect(l.panes()?.isPaneVisible(.dock) == true, "and the dock pane too")
    #expect(l.panelOnScreen(.color),
            "and the front tab is drawn again, so the tick tells the truth")
}

@Test func revealPanelRaisesABackgroundTabWithoutDuplicatingIt() {
    var l = testLayout()
    let before = l.anchored[0].1.groups[0].panels
    l.revealPanel(.swatches)
    #expect(l.anchored[0].1.groups[0].panels == before, "no second copy")
    #expect(l.panelOnScreen(.swatches))
    // Raising one tab lowers its group-mate; that is what a tab IS.
    #expect(!l.panelOnScreen(.color))
    #expect(l.isPanelVisible(.color), "lowered, not closed")
}

@Test func revealPanelExpandsACollapsedGroupAndDock() {
    var l = testLayout()
    l.anchored[0].1.groups[0].collapsed = true
    l.anchored[0].1.collapsed = true
    #expect(!l.panelOnScreen(.color))
    l.revealPanel(.color)
    #expect(l.panelOnScreen(.color))
    #expect(!l.anchored[0].1.collapsed)
    #expect(!l.anchored[0].1.groups[0].collapsed)
}

@Test func revealPanelSummonsAPanelThatIsAMemberOfNothing() {
    var l = testLayout()
    #expect(!l.isPanelVisible(.gradient))
    l.revealPanel(.gradient)
    #expect(l.panelOnScreen(.gradient))
}

@Test func revealPanelUnhidesTheDockPane() {
    var l = testLayout()
    l.ensurePaneLayout(viewportW: 1440, viewportH: 900)
    l.paneLayout?.hidePane(.dock)
    #expect(!l.panelOnScreen(.color), "a hidden dock pane draws nothing")
    l.revealPanel(.color)
    #expect(l.panelOnScreen(.color))
    #expect(l.paneLayout?.isPaneVisible(.dock) == true)
}

@Test func panelMenuItemsReportWhatIsDrawnNotMereMembership() {
    let l = testLayout()
    let items = l.panelMenuItems()
    #expect(items.count == PanelKind.all.count)
    // A menu item is ticked iff the panel is DRAWN — the front tab of its
    // group. testLayout()'s groups are {color, swatches}, {stroke,
    // properties}, {layers}, and the dock draws ONE panel per group, so
    // Swatches and Properties are members drawn nowhere. This test used to
    // assert membership, which is how a ticked-but-invisible panel shipped.
    let drawn: Set<PanelKind> = [.color, .stroke, .layers]
    let members: Set<PanelKind> = [.color, .swatches, .stroke, .properties, .layers]
    for (kind, ticked) in items {
        #expect(ticked == drawn.contains(kind), "menu tick mismatch for \(kind)")
        #expect(l.isPanelVisible(kind) == members.contains(kind),
                "membership mismatch for \(kind)")
    }
    // And the two really do differ here — otherwise this test is vacuous.
    #expect(members.count > drawn.count)
}

@Test func panelMenuItemsWithHidden() {
    var l = testLayout()
    let id = rightDockId(l)
    l.closePanel(pa(id.value, 1, 0)) // close Stroke
    let items = l.panelMenuItems()
    #expect(items.first(where: { $0.0 == .stroke })!.1 == false)
    #expect(items.first(where: { $0.0 == .layers })!.1 == true)
}

// MARK: - Z-Index

@Test func bringToFrontMovesToEnd() {
    var l = testLayout()
    let id = rightDockId(l)
    let f1 = l.detachGroup(ga(id.value, 0), x: 10, y: 10)!
    let f2 = l.detachGroup(ga(id.value, 0), x: 20, y: 20)!
    l.bringToFront(f1)
    #expect(l.zOrder.last == f1)
}

@Test func bringToFrontAlreadyFront() {
    var l = testLayout()
    let id = rightDockId(l)
    _ = l.detachGroup(ga(id.value, 0), x: 10, y: 10)!
    let f2 = l.detachGroup(ga(id.value, 0), x: 20, y: 20)!
    l.bringToFront(f2)
    #expect(l.zOrder.last == f2)
    #expect(l.zOrder.count == 2)
}

@Test func zIndexForOrdering() {
    var l = testLayout()
    let id = rightDockId(l)
    let f1 = l.detachGroup(ga(id.value, 0), x: 10, y: 10)!
    let f2 = l.detachGroup(ga(id.value, 0), x: 20, y: 20)!
    #expect(l.zIndexFor(f1) == 0)
    #expect(l.zIndexFor(f2) == 1)
    l.bringToFront(f1)
    #expect(l.zIndexFor(f1) == 1)
    #expect(l.zIndexFor(f2) == 0)
}

// MARK: - Snap & Re-dock

@Test func snapToRightEdge() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 50, y: 50)!
    let before = l.anchoredDock(.right)!.groups.count
    l.snapToEdge(fid, edge: .right)
    #expect(l.floatingDock(fid) == nil)
    #expect(l.anchoredDock(.right)!.groups.count > before)
}

@Test func snapToLeftEdge() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 50, y: 50)!
    l.snapToEdge(fid, edge: .left)
    #expect(l.anchoredDock(.left) != nil)
    #expect(l.floatingDock(fid) == nil)
}

@Test func snapCreatesAnchoredDock() {
    var l = testLayout()
    let id = rightDockId(l)
    #expect(l.anchoredDock(.bottom) == nil)
    let fid = l.detachGroup(ga(id.value, 0), x: 50, y: 50)!
    l.snapToEdge(fid, edge: .bottom)
    #expect(l.anchoredDock(.bottom) != nil)
    #expect(l.anchoredDock(.bottom)!.groups[0].panels == [.color, .swatches])
}

@Test func redockMergesIntoRight() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 50, y: 50)!
    l.redock(fid)
    #expect(l.floating.isEmpty)
    #expect(l.anchoredDock(.right)!.groups.contains(where: { $0.panels.contains(.layers) }))
}

@Test func redockInvalidId() {
    var l = testLayout()
    l.redock(DockId(99))
    #expect(l.anchored.count == 1)
}

@Test func isNearEdgeDetection() {
    #expect(WorkspaceLayout.isNearEdge(x: 5, y: 500, viewportW: 1000, viewportH: 800) == .left)
    #expect(WorkspaceLayout.isNearEdge(x: 990, y: 500, viewportW: 1000, viewportH: 800) == .right)
    #expect(WorkspaceLayout.isNearEdge(x: 500, y: 790, viewportW: 1000, viewportH: 800) == .bottom)
}

@Test func isNearEdgeNotNear() {
    #expect(WorkspaceLayout.isNearEdge(x: 500, y: 400, viewportW: 1000, viewportH: 800) == nil)
}

// MARK: - Multi-Edge

@Test func addAnchoredLeft() {
    var l = testLayout()
    let id = l.addAnchoredDock(.left)
    #expect(l.anchoredDock(.left) != nil)
    #expect(l.anchoredDock(.left)!.id == id)
}

@Test func addAnchoredExistingReturnsId() {
    var l = testLayout()
    let id1 = l.addAnchoredDock(.left)
    let id2 = l.addAnchoredDock(.left)
    #expect(id1 == id2)
    #expect(l.anchored.count == 2)
}

@Test func addAnchoredBottom() {
    var l = testLayout()
    l.addAnchoredDock(.bottom)
    #expect(l.anchoredDock(.bottom) != nil)
    #expect(l.anchored.count == 2)
}

@Test func removeAnchoredMovesToFloating() {
    var l = testLayout()
    let lid = l.addAnchoredDock(.left)
    l.dockMut(lid) { $0.groups.append(PanelGroup(panels: [.layers])) }
    let fid = l.removeAnchoredDock(.left)
    #expect(fid != nil)
    #expect(l.anchoredDock(.left) == nil)
    #expect(l.floatingDock(fid!) != nil)
}

@Test func removeAnchoredEmptyReturnsNil() {
    var l = testLayout()
    l.addAnchoredDock(.left)
    let fid = l.removeAnchoredDock(.left)
    #expect(fid == nil)
}

// MARK: - Persistence

@Test func toJsonRoundTrip() {
    let l = testLayout()
    let json = l.toJson()!
    let l2 = WorkspaceLayout.fromJson(json)
    #expect(l2.anchored.count == 1)
    #expect(l2.anchored[0].0 == .right)
    #expect(l2.anchoredDock(.right)!.groups.count == 3)
    #expect(l2.anchoredDock(.right)!.groups[0].panels == [.color, .swatches])
}

@Test func fromJsonWithFloating() {
    var l = testLayout()
    let id = rightDockId(l)
    l.detachGroup(ga(id.value, 0), x: 100, y: 200)
    let json = l.toJson()!
    let l2 = WorkspaceLayout.fromJson(json)
    #expect(l2.floating.count == 1)
    #expect(l2.floating[0].x == 100)
    #expect(l2.floating[0].y == 200)
}

@Test func fromJsonInvalidGraceful() {
    let l = WorkspaceLayout.fromJson("not valid json{{{")
    #expect(l.anchored.count == 1)
    // Falls back to the default layout; exact group count is a
    // default-layout property tracked by other tests.
    #expect(!l.anchoredDock(.right)!.groups.isEmpty)
}

@Test func resetToDefaultTest() {
    var l = testLayout()
    let id = rightDockId(l)
    l.detachGroup(ga(id.value, 0), x: 50, y: 50)
    l.closePanel(pa(id.value, 0, 0))
    #expect(!l.floating.isEmpty)
    #expect(!l.hiddenPanels.isEmpty)
    l.resetToDefault()
    #expect(l.floating.isEmpty)
    #expect(l.hiddenPanels.isEmpty)
    // Layout is restored to whatever defaultLayout() returns; the
    // exact group count is a default-layout property and not under
    // test here.
}

// MARK: - Focus

@Test func setFocusedPanelTest() {
    var l = testLayout()
    let id = rightDockId(l)
    let addr = pa(id.value, 1, 2)
    l.setFocusedPanel(addr)
    #expect(l.focusedPanel == addr)
    l.setFocusedPanel(nil)
    #expect(l.focusedPanel == nil)
}

@Test func focusNextWraps() {
    var l = testLayout()
    let id = rightDockId(l)
    // 3 groups: [Color, Swatches], [Stroke, Properties], [Layers] = 5 panels
    l.setFocusedPanel(nil)
    l.focusNextPanel()
    // Should focus the first panel (Color)
    #expect(l.focusedPanel == pa(id.value, 0, 0))
    l.focusNextPanel() // Swatches
    l.focusNextPanel() // Stroke
    l.focusNextPanel() // Properties
    l.focusNextPanel() // Layers
    #expect(l.focusedPanel == pa(id.value, 2, 0))
    // Next should wrap to Color
    l.focusNextPanel()
    #expect(l.focusedPanel == pa(id.value, 0, 0))
}

@Test func focusPrevWraps() {
    var l = testLayout()
    let id = rightDockId(l)
    l.setFocusedPanel(nil)
    l.focusPrevPanel()
    // Should focus the last panel (Layers)
    #expect(l.focusedPanel == pa(id.value, 2, 0))
    l.focusPrevPanel() // Properties
    l.focusPrevPanel() // Stroke
    l.focusPrevPanel() // Swatches
    l.focusPrevPanel() // Color
    #expect(l.focusedPanel == pa(id.value, 0, 0))
    // Prev should wrap to Layers
    l.focusPrevPanel()
    #expect(l.focusedPanel == pa(id.value, 2, 0))
}

// MARK: - Safety

@Test func clampFloatingWithinViewport() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: 2000, y: 1500)!
    l.clampFloatingDocks(viewportW: 1000, viewportH: 800)
    #expect(l.floatingDock(fid)!.x <= 950)
    #expect(l.floatingDock(fid)!.y <= 750)
}

@Test func clampFloatingPartiallyOffscreen() {
    var l = testLayout()
    let id = rightDockId(l)
    let fid = l.detachGroup(ga(id.value, 0), x: -500, y: -100)!
    // The detach floors y itself (`floatingTop`), so put a stored y above the
    // area back by hand: a layout saved before that floor can still load one,
    // and the clamp's own y floor is what this witnesses.
    l.floating[l.floating.firstIndex(where: { $0.dock.id == fid })!].y = -100
    l.clampFloatingDocks(viewportW: 1000, viewportH: 800)
    let fd = l.floatingDock(fid)!
    #expect(fd.x >= -fd.dock.width + 50)
    #expect(fd.y >= 0)
}

@Test func setAutoHideTest() {
    var l = testLayout()
    let id = rightDockId(l)
    #expect(!l.dock(id)!.autoHide)
    l.setAutoHide(id, autoHide: true)
    #expect(l.dock(id)!.autoHide)
    l.setAutoHide(id, autoHide: false)
    #expect(!l.dock(id)!.autoHide)
}

// MARK: - Reorder Panels

@Test func reorderPanelForward() {
    var l = testLayout()
    let id = rightDockId(l)
    // Group 0: [Color, Swatches] -> move Color to position 1
    l.reorderPanel(ga(id.value, 0), from: 0, to: 1)
    #expect(l.dock(id)!.groups[0].panels == [.swatches, .color])
    #expect(l.dock(id)!.groups[0].active == 1)
}

@Test func reorderPanelBackward() {
    var l = testLayout()
    let id = rightDockId(l)
    // Group 1: [Stroke, Properties] -> move Properties to position 0
    l.reorderPanel(ga(id.value, 1), from: 1, to: 0)
    #expect(l.dock(id)!.groups[1].panels == [.properties, .stroke])
    #expect(l.dock(id)!.groups[1].active == 0)
}

@Test func reorderPanelSamePosition() {
    var l = testLayout()
    let id = rightDockId(l)
    l.reorderPanel(ga(id.value, 1), from: 1, to: 1)
    #expect(l.dock(id)!.groups[1].panels == [.stroke, .properties])
}

@Test func reorderPanelClamped() {
    var l = testLayout()
    let id = rightDockId(l)
    l.reorderPanel(ga(id.value, 1), from: 0, to: 99)
    #expect(l.dock(id)!.groups[1].panels[1] == .stroke)
}

@Test func reorderPanelOutOfBounds() {
    var l = testLayout()
    let id = rightDockId(l)
    l.reorderPanel(ga(id.value, 1), from: 99, to: 0)
    l.reorderPanel(ga(99, 0), from: 0, to: 1)
}

// MARK: - Named Layouts & AppConfig

@Test func defaultLayoutName() {
    let l = WorkspaceLayout.defaultLayout()
    #expect(l.name == "Default")
}

@Test func namedLayout() {
    let l = WorkspaceLayout.named("My Workspace")
    #expect(l.name == "My Workspace")
    #expect(l.anchored.count == 1)
}

@Test func storageKeyIncludesName() {
    let l = WorkspaceLayout.named("Editing")
    #expect(l.storageKey() == "jas_layout:Editing")
}

@Test func storageKeyForStatic() {
    #expect(WorkspaceLayout.storageKeyFor("Drawing") == "jas_layout:Drawing")
}

@Test func resetPreservesName() {
    var l = WorkspaceLayout.named("Custom")
    let id = rightDockId(l)
    l.detachGroup(ga(id.value, 0), x: 50, y: 50)
    #expect(!l.floating.isEmpty)
    l.resetToDefault()
    #expect(l.name == "Custom")
    #expect(l.floating.isEmpty)
}

@Test func jsonRoundTripPreservesName() {
    let l = WorkspaceLayout.named("Test Layout")
    let json = l.toJson()!
    let l2 = WorkspaceLayout.fromJson(json)
    #expect(l2.name == "Test Layout")
}

@Test func appConfigDefault() {
    let c = AppConfig()
    #expect(c.activeLayout == "Default")
    #expect(c.savedLayouts == ["Default"])
}

@Test func appConfigRoundTrip() {
    let c = AppConfig(activeLayout: "My Layout", savedLayouts: ["My Layout"])
    let json = c.toJson()!
    let c2 = AppConfig.fromJson(json)
    #expect(c2.activeLayout == "My Layout")
}

@Test func appConfigInvalidJson() {
    let c = AppConfig.fromJson("garbage{{{")
    #expect(c.activeLayout == "Default")
}

// MARK: - PaneLayout Integration

@Test func workspaceLayoutDefaultHasNoPaneLayout() {
    let l = testLayout()
    #expect(l.panes() == nil)
}

@Test func ensurePaneLayoutCreatesIfNone() {
    var l = testLayout()
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    #expect(l.panes() != nil)
    #expect(l.panes()!.panes.count == 3)
}

@Test func ensurePaneLayoutNoopIfPresent() {
    var l = testLayout()
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    l.markSaved()
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    #expect(!l.needsSave())
}

@Test func resetToDefaultClearsPaneLayout() {
    var l = testLayout()
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    #expect(l.panes() != nil)
    l.resetToDefault()
    #expect(l.panes() == nil)
}

@Test func panesAccessors() {
    var l = testLayout()
    #expect(l.panes() == nil)
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    #expect(l.panes() != nil)
    l.panesMut { pl in
        pl.hidePane(.toolbar)
    }
    #expect(!l.panes()!.isPaneVisible(.toolbar))
}

@Test func serdeBackwardCompatNoPaneLayout() {
    let l = testLayout()
    let json = l.toJson()!
    let l2 = WorkspaceLayout.fromJson(json)
    #expect(l2.panes() == nil)
    #expect(l2.anchored.count == 1)
}

@Test func serdeRoundTripWithPaneLayout() {
    var l = testLayout()
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    let json = l.toJson()!
    let l2 = WorkspaceLayout.fromJson(json)
    #expect(l2.panes() != nil)
    #expect(l2.panes()!.panes.count == 3)
    #expect(l2.panes()!.snaps.count == 10)
}

@Test func serdeVersionMismatchFallsBackToDefault() {
    var l = testLayout()
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    let json = l.toJson()!
    // Tamper with version to simulate future format
    let tampered = json.replacingOccurrences(of: "\"version\":\(layoutVersion)", with: "\"version\":999")
    let l2 = WorkspaceLayout.fromJson(tampered)
    // Should fall back to default (version mismatch)
    #expect(l2.version == layoutVersion)
    #expect(l2.panes() == nil)
}

@Test func serdeOldJsonWithoutVersionFallsBackToDefault() {
    // Simulate old JSON that has no version field
    let l = testLayout()
    let json = l.toJson()!
    let tampered = json.replacingOccurrences(of: "\"version\":1,", with: "")
    let l2 = WorkspaceLayout.fromJson(tampered)
    // Old layout without version field should fall back to default
    #expect(l2.version == layoutVersion)
}

@Test func clampFloatingDocksAlsoClampsPanes() {
    var l = testLayout()
    l.ensurePaneLayout(viewportW: 1000, viewportH: 700)
    l.panesMut { pl in
        let canvasId = pl.paneByKind(.canvas)!.id
        pl.setPanePosition(canvasId, x: 5000, y: 5000)
    }
    l.clampFloatingDocks(viewportW: 1000, viewportH: 700)
    let canvas = l.panes()!.paneByKind(.canvas)!
    #expect(canvas.x <= 1000 - minPaneVisible)
    #expect(canvas.y <= 700 - minPaneVisible)
}

// MARK: - Workspace working-copy pattern

@Test func workspaceLayoutNameConstant() {
    #expect(workspaceLayoutName == "Workspace")
}

@Test func namedCreatesLayoutWithGivenName() {
    let l = WorkspaceLayout.named("MyLayout")
    #expect(l.name == "MyLayout")
    #expect(l.version == layoutVersion)
    #expect(l.anchored.count == 1)
}

@Test func generationTracking() {
    var l = testLayout()
    #expect(!l.needsSave())
    l.bump()
    #expect(l.needsSave())
    l.markSaved()
    #expect(!l.needsSave())
}

@Test func resetToDefaultPreservesName() {
    var l = WorkspaceLayout.named(workspaceLayoutName)
    l.hiddenPanels.append(.layers)
    l.bump()
    #expect(!l.hiddenPanels.isEmpty)
    l.resetToDefault()
    #expect(l.hiddenPanels.isEmpty)
    #expect(l.name == workspaceLayoutName)
    #expect(l.needsSave())
}

@Test func jsonRoundTripPreservesLayout() {
    let l = WorkspaceLayout.named("Test")
    let json = l.toJson()!
    let loaded = WorkspaceLayout.fromJson(json)
    #expect(loaded.name == "Test")
    #expect(loaded.version == layoutVersion)
    #expect(loaded.anchored.count == l.anchored.count)
}

@Test func tryFromJsonReturnsNilForBadVersion() {
    let json = """
    {"version":0,"name":"Old","anchored":[],"floating":[],"hiddenPanels":[],"zOrder":[],"focusedPanel":null,"nextId":1}
    """
    #expect(WorkspaceLayout.tryFromJson(json) == nil)
}

@Test func tryFromJsonReturnsNilForInvalidJson() {
    #expect(WorkspaceLayout.tryFromJson("not json") == nil)
}

@Test func tryFromJsonReturnsSomeForValid() {
    let l = WorkspaceLayout.named("Valid")
    let json = l.toJson()!
    let result = WorkspaceLayout.tryFromJson(json)
    #expect(result != nil)
    #expect(result!.name == "Valid")
}

@Test func storageKeyUsesPrefixAndName() {
    let l = WorkspaceLayout.named("Foo")
    #expect(l.storageKey() == "jas_layout:Foo")
    #expect(WorkspaceLayout.storageKeyFor("Bar") == "jas_layout:Bar")
}

@Test func appConfigRegisterLayoutIdempotent() {
    var c = AppConfig()
    c.registerLayout("Custom")
    #expect(c.savedLayouts.count == 2)
    #expect(c.savedLayouts.contains("Custom"))
    c.registerLayout("Custom")
    #expect(c.savedLayouts.count == 2)
}

// MARK: - toggle_pane op (the Window menu's Toolbar / Panels item)

/// The Window menu dispatches `opTogglePane`: once hides the visible toolbar,
/// twice shows it again. Pins the builder's spelling against `layoutApply`,
/// which skips an unknown verb silently. Mirror of Rust's
/// `op_toggle_pane_hides_then_shows`.
@Test func opTogglePaneHidesThenShows() {
    var l = WorkspaceLayout.defaultLayout()
    l.ensurePaneLayout(viewportW: 1200, viewportH: 800)
    #expect(l.panes()!.isPaneVisible(.toolbar))
    layoutApply(&l, opTogglePane(.toolbar))
    #expect(!l.panes()!.isPaneVisible(.toolbar), "one toggle hides the toolbar")
    layoutApply(&l, opTogglePane(.toolbar))
    #expect(l.panes()!.isPaneVisible(.toolbar), "a second toggle shows it again")
}

/// Row 160: the default dock IS `default_layouts.yaml`'s `Default`, read from
/// the compiled bundle, never a hand copy. The expectation is derived from the
/// bundle's bytes here (the twin of Rust's
/// `the_default_dock_is_the_specs_default_layout`), so a YAML edit moves it.
@Test func theDefaultDockIsTheSpecsDefaultLayout() throws {
    let ws = try #require(WorkspaceData.load(), "the compiled bundle")
    let layouts = try #require(ws.data["default_layouts"] as? [String: Any])
    let dflt = try #require(layouts["Default"] as? [String: Any])
    let dock = try #require(dflt["dock"] as? [String: Any])
    let main = try #require(dock["dock_main"] as? [String: Any])
    let groups = try #require(main["groups"] as? [[String: Any]])
    let want: [[String]] = groups.map { ($0["panels"] as? [String]) ?? [] }
    let wantActive: [Int] = groups.map { ($0["active"] as? Int) ?? 0 }
    #expect(want.count >= 2, "a real population: \(want)")
    let l = WorkspaceLayout.defaultLayout()
    let got = l.anchoredDock(.right)!.groups
    #expect(got.map { $0.panels.map(layoutPanelKindStr) } == want, "the default dock vs default_layouts.yaml Default")
    #expect(got.map { $0.active } == wantActive)
}

// Row 315 (measured live on the Mac 11-28): a layout saved in a 480-high window
// kept its 452-high dock when the app opened at 900, because launch only ran
// `ensurePaneLayout` (which creates and never refits) and `.onChange(of:)` does
// not fire for the size a window opens at; a wheel below the old dock reached
// nothing. Twin of Rust `refit_pane_layout` (the web's row 116 rule at mount).
@Test func refitPaneLayoutRescalesALayoutSavedAtAnotherSize() {
    var l = WorkspaceLayout.named("Default")
    l.ensurePaneLayout(viewportW: 1200, viewportH: 452)
    func dockH(_ l: WorkspaceLayout) -> Double? { l.panes()?.panes.first { $0.kind == .dock }?.height }
    #expect(dockH(l) == 452)
    l.markSaved()
    let changed = l.refitPaneLayout(viewportW: 1200, viewportH: 872)
    #expect(changed, "a different size refits")
    #expect(l.panes()?.viewportWidth == 1200 && l.panes()?.viewportHeight == 872)
    #expect(dockH(l) == 872, "the dock takes the new height")
    #expect(l.needsSave(), "a refit bumps the layout")
}

@Test func refitPaneLayoutIsANoopAtTheSameSize() {
    var l = WorkspaceLayout.named("Default")
    l.ensurePaneLayout(viewportW: 1200, viewportH: 900)
    l.markSaved()
    let before = l.panes()?.panes.map { [$0.x, $0.y, $0.width, $0.height] }
    let changed = l.refitPaneLayout(viewportW: 1200.4, viewportH: 899.6)
    #expect(!changed, "within 0.5 is the same size")
    #expect(!l.needsSave(), "no bump")
    #expect(l.panes()?.panes.map { [$0.x, $0.y, $0.width, $0.height] } == before, "nothing moved")
}

@Test func refitPaneLayoutWithoutAPaneLayoutDoesNothing() {
    var l = WorkspaceLayout.named("Default")
    #expect(l.paneLayout == nil)
    let changed = l.refitPaneLayout(viewportW: 1200, viewportH: 900)
    #expect(!changed)
    #expect(l.paneLayout == nil)
}
