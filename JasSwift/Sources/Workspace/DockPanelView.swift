/// SwiftUI views for rendering dock panels.

import SwiftUI
import UniformTypeIdentifiers

// MARK: - Drag Payload Encoding

// `internal` (default) so the canvas-level drop-to-detach handler in
// ContentView.swift can decode the same payload format the dock-tab
// `.onDrag` modifier writes.
let dockDragUTType = UTType.plainText

func encodeGroupDrag(_ addr: GroupAddr) -> String {
    "group:\(addr.dockId.value):\(addr.groupIdx)"
}

func encodePanelDrag(_ addr: PanelAddr) -> String {
    "panel:\(addr.group.dockId.value):\(addr.group.groupIdx):\(addr.panelIdx)"
}

enum DecodedDrag {
    case group(GroupAddr)
    case panel(PanelAddr)
}

func decodeDrag(_ s: String) -> DecodedDrag? {
    let parts = s.split(separator: ":")
    if parts.count == 3, parts[0] == "group",
       let did = Int(parts[1]), let gi = Int(parts[2]) {
        return .group(GroupAddr(dockId: DockId(did), groupIdx: gi))
    }
    if parts.count == 4, parts[0] == "panel",
       let did = Int(parts[1]), let gi = Int(parts[2]), let pi = Int(parts[3]) {
        return .panel(PanelAddr(group: GroupAddr(dockId: DockId(did), groupIdx: gi), panelIdx: pi))
    }
    return nil
}

// MARK: - Tab drop position (row 129)

/// The insertion slot for a panel dropped at `point` on a group, where
/// `tabFrames[i]` is tab `i`'s frame in the same coordinate space. On a
/// tab, the left half inserts before it and the right half (from the
/// midpoint on) after it, as the web's tab `ondragover` does
/// (WORKSPACE.md "Moving a Panel to Another Group"). Anywhere else (the
/// grip, the bar's empty space, the panel body) appends. Both shells
/// split at the tab's own midpoint (the web's `tab_drop_slot`, row 131).
func dockTabDropSlot(at point: CGPoint, tabFrames: [CGRect]) -> Int {
    for (i, f) in tabFrames.enumerated() where f.contains(point) {
        return point.x < f.midX ? i : i + 1
    }
    return tabFrames.count
}

/// The `reorder_panel` `to` for a panel at `from` dropped at tab-bar `slot`
/// in its own group (row 130). A slot counts the gaps between tabs with the
/// dragged panel still in place, while `to` is an index after it is removed,
/// so a slot past the panel drops by one. The twin of Rust's
/// `reorder_to_for_drop_slot`; WORKSPACE.md "Moving a Panel to Another Group".
func reorderToForDropSlot(from: Int, slot: Int) -> Int {
    slot > from ? slot - 1 : slot
}

/// The layout op for a panel dropped at `slot` on group `target`, as the
/// web's `ondrop`: within one group a `reorder_panel` to the converted
/// index; across groups `move_panel_to_group` with the slot as `to_index`.
func dockPanelDropOp(from: PanelAddr, onto target: GroupAddr, slot: Int) -> [String: Any] {
    from.group == target
        ? opReorderPanel(target, from: from.panelIdx, to: reorderToForDropSlot(from: from.panelIdx, slot: slot))
        : opMovePanelToGroup(from, to: target, at: slot)
}

/// Where a drop on a dock group lands (row 132): a tab drop at a slot of the
/// group's tab bar, or a new group at a dock index.
enum DockGroupDropTarget: Equatable {
    case tab(slot: Int)
    case newGroup(at: Int)
}

/// The target for a drop at `point` on group `groupIdx`, in the group's own
/// coordinate space: inside the tab bar (`point.y < barHeight`) it is a tab
/// drop at ``dockTabDropSlot``; on the body it makes a new group, above the
/// group in the upper half of the GROUP's height and below it from the
/// midpoint on (WORKSPACE.md "Moving a Panel to Another Group"). The twin of
/// the web's `group_body_slot`.
func dockGroupDropTarget(at point: CGPoint, tabFrames: [CGRect], barHeight: CGFloat,
                         groupHeight: CGFloat, groupIdx: Int) -> DockGroupDropTarget {
    if point.y < barHeight {
        return .tab(slot: dockTabDropSlot(at: point, tabFrames: tabFrames))
    }
    return .newGroup(at: point.y < groupHeight / 2 ? groupIdx : groupIdx + 1)
}

/// Apply a drop on group `groupIdx` of dock `dockId`, as the web's dock
/// `ondrop` does. A panel drag is a tab drop or a new group, per `target`
/// (rows 129, 132). A whole-group drag on a BODY lands at the dock slot where
/// the bar is drawn, converted to the index after the dragged group is removed
/// when it stays in its dock (row 133); on a TAB BAR it takes the target's index.
func applyDockGroupDrop(_ layout: inout WorkspaceLayout, _ decoded: DecodedDrag,
                        target: DockGroupDropTarget, dockId: DockId, groupIdx: Int) {
    let targetGroup = GroupAddr(dockId: dockId, groupIdx: groupIdx)
    switch decoded {
    case .group(let from):
        // Deferred (OP_LOG 3d-2): the dock GROUP-MOVE verbs
        // (moveGroupWithinDock / moveGroupToDock) are NOT in the
        // 15-verb dispatcher vocabulary, so they stay direct.
        let slot: Int
        if case .newGroup(let at) = target { slot = at } else { slot = groupIdx }
        if from.dockId == dockId {
            let to: Int
            if case .newGroup = target { to = reorderToForDropSlot(from: from.groupIdx, slot: slot) } else { to = slot }
            layout.moveGroupWithinDock(dockId, from: from.groupIdx, to: to)
        } else {
            layout.moveGroupToDock(from, toDock: dockId, toIdx: slot)
        }
    case .panel(let from):
        switch target {
        case .tab(let slot):
            // reorder_panel / move_panel_to_group ARE dispatcher verbs;
            // route through the shared layout-op runtime (OP_LOG 3d-2).
            // The panel lands at the hovered tab (row 129).
            layoutApply(&layout, dockPanelDropOp(from: from, onto: targetGroup, slot: slot))
        case .newGroup(let at):
            // Direct, as the web's drop calls the layout method (row 132).
            layout.insertPanelAsNewGroup(from, toDock: dockId, atIdx: at)
        }
    }
}

/// The coordinate space a dock group's drop point and tab frames share.
private let dockGroupSpace = "dockGroupSpace"

/// A dock group's tab-bar height and its whole height (row 132).
private struct DockBarHeightKey: PreferenceKey {
    static let defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}
private struct DockGroupHeightKey: PreferenceKey {
    static let defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}

/// Each tab's frame in its group's `dockGroupSpace`, keyed by tab index.
private struct DockTabFramesKey: PreferenceKey {
    static let defaultValue: [Int: CGRect] = [:]
    static func reduce(value: inout [Int: CGRect], nextValue: () -> [Int: CGRect]) {
        value.merge(nextValue()) { $1 }
    }
}

/// The drop delegate on a dock group: it reads the drop point so a
/// panel lands at the hovered tab (row 129).
private struct DockGroupDropDelegate: DropDelegate {
    let target: (CGPoint) -> DockGroupDropTarget
    let onDrop: (DecodedDrag, DockGroupDropTarget) -> Void

    func validateDrop(info: DropInfo) -> Bool {
        info.hasItemsConforming(to: [dockDragUTType])
    }

    func performDrop(info: DropInfo) -> Bool {
        guard let provider = info.itemProviders(for: [dockDragUTType]).first else { return false }
        let target = target(info.location)
        provider.loadObject(ofClass: NSString.self) { obj, _ in
            guard let s = obj as? String, let decoded = decodeDrag(s) else { return }
            DispatchQueue.main.async { onDrop(decoded, target) }
        }
        return true
    }
}

// MARK: - Dock Panel View (anchored dock)

public struct DockPanelView: View {
    @Binding var workspaceLayout: WorkspaceLayout
    let dockId: DockId
    let edge: DockEdge
    let theme: Theme
    var model: Model?
    /// Binding used to surface YAML dialogs that open via the
    /// ``open_dialog`` effect (e.g., the Artboard Options Dialogue).
    /// Optional so other call sites that don't care about dialogs
    /// can pass ``.constant(nil)``.
    var yamlDialogState: Binding<YamlDialogState?>? = nil

    private var dock: Dock? { workspaceLayout.dock(dockId) }
    /// The groups as of the last layout change, for `revealTarget` (row 111).
    @State private var revealBefore: [PanelGroup] = []

    public var body: some View {
        if let dock = dock {
            VStack(spacing: 0) {
                if dock.collapsed {
                    collapsedView(dock)
                } else {
                    expandedView(dock)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .background(SwiftUI.Color(nsColor: theme.paneBg))
        }
    }

    @ViewBuilder
    private func collapsedView(_ dock: Dock) -> some View {
        // A Bottom dock is a row (WORKSPACE.md "Anchored Docks by Edge",
        // rule 6), so its collapsed icon strip runs left to right.
        if edge == .bottom {
            HStack(spacing: 2) {
                collapsedIcons(dock)
                Spacer()
            }
            .padding(.leading, 4)
            .frame(maxHeight: .infinity)
        } else {
            VStack(spacing: 2) {
                collapsedIcons(dock)
                Spacer()
            }
            .padding(.top, 4)
        }
    }

    private func collapsedIcons(_ dock: Dock) -> some View {
        ForEach(Array(dock.groups.enumerated()), id: \.offset) { gi, group in
            ForEach(Array(group.panels.enumerated()), id: \.offset) { pi, kind in
                collapsedIcon(kind: kind, gi: gi, pi: pi)
            }
        }
    }

    private func collapsedIcon(kind: PanelKind, gi: Int, pi: Int) -> some View {
        let label = panelLabel(kind)
        let first = String(label.prefix(1))
        return Button(first) {
            // toggleDockCollapsed is not in the 15-verb dispatcher vocabulary,
            // so it stays direct; the set_active_panel verb routes through the
            // shared layout-op runtime (OP_LOG 3d-2).
            workspaceLayout.toggleDockCollapsed(dockId)
            layoutApply(&workspaceLayout, opSetActivePanel(PanelAddr(
                group: GroupAddr(dockId: dockId, groupIdx: gi),
                panelIdx: pi
            )))
            workspaceLayout.saveIfNeeded()
        }
        .font(.system(size: 12, weight: .bold))
        .foregroundColor(SwiftUI.Color(nsColor: theme.textDim))
        .frame(width: 28, height: 28)
        .background(SwiftUI.Color(nsColor: theme.buttonChecked))
        .cornerRadius(3)
        .buttonStyle(.plain)
        .help(label)
    }

    @ViewBuilder
    private func expandedView(_ dock: Dock) -> some View {
        // Rule 6: a Left or Right dock stacks its groups top to bottom; a
        // Bottom dock lays them out left to right in equal shares of the
        // row, and a group's height does not apply.
        if edge == .bottom {
            HStack(alignment: .top, spacing: 0) {
                ForEach(Array(dock.groups.enumerated()), id: \.offset) { gi, group in
                    groupView(gi, group)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                }
            }
        } else {
            // A side dock SCROLLS (row 111): its groups can be taller than the
            // window, and a group below the edge was unreachable. A raise
            // scrolls the raised group into view by the smallest scroll
            // (`scrollTo` with no anchor), the web's `nearest_scroll_delta`
            // rule and the Windows shell's.
            ScrollViewReader { proxy in
                ScrollView(.vertical) {
                    VStack(spacing: 0) {
                        ForEach(Array(dock.groups.enumerated()), id: \.offset) { gi, group in
                            groupView(gi, group).id(gi)
                        }
                    }
                }
                .onAppear { revealBefore = dock.groups }
                .onChange(of: dock.groups.map {
                    GroupFace(active: $0.activePanel(), collapsed: $0.collapsed, count: $0.panels.count)
                }) { _ in
                    let now = dock.groups
                    if let target = Self.revealTarget(before: revealBefore, after: now) {
                        proxy.scrollTo(target)
                    }
                    revealBefore = now
                }
            }
        }
    }

    /// The group a layout change RAISED, which the side dock scrolls into view
    /// (row 111): an expanded group whose active panel changed, that was
    /// collapsed before, or that is new. When several qualify, the last. A
    /// change that REMOVED a group raises nothing (the indices after it shift,
    /// and a close is not a reveal). The Captain's Mac reading on 11-20:
    /// Window ▸ Layers raised the tab in the bottom group and the window's
    /// edge hid it.
    static func revealTarget(before: [PanelGroup], after: [PanelGroup]) -> Int? {
        if after.count < before.count { return nil }
        var hit: Int? = nil
        for (i, a) in after.enumerated() where !a.collapsed {
            guard i < before.count else { hit = i; continue }
            let b = before[i]
            if b.collapsed || b.activePanel() != a.activePanel() { hit = i }
        }
        return hit
    }

    /// What `revealTarget` compares, as an Equatable key for `onChange`.
    private struct GroupFace: Equatable {
        let active: PanelKind?
        let collapsed: Bool
        let count: Int
    }

    private func groupView(_ gi: Int, _ group: PanelGroup) -> some View {
        PanelGroupView(
            workspaceLayout: $workspaceLayout,
            dockId: dockId,
            groupIdx: gi,
            group: group,
            theme: theme,
            model: model,
            yamlDialogState: yamlDialogState
        )
    }

}

// MARK: - Panel Group View

public struct PanelGroupView: View {
    @Binding var workspaceLayout: WorkspaceLayout
    let dockId: DockId
    let groupIdx: Int
    let group: PanelGroup
    let theme: Theme
    var model: Model?
    /// Binding used to surface YAML dialogs opened via the
    /// ``open_dialog`` effect. Nil when the enclosing dock doesn't
    /// forward one (e.g., the floating-dock variant).
    var yamlDialogState: Binding<YamlDialogState?>? = nil
    /// Each tab's frame in `dockGroupSpace`, read by the drop delegate (row 129).
    @State private var tabFrames: [Int: CGRect] = [:]
    /// The tab bar's height and the whole group's height, for the body drop (row 132).
    @State private var barHeight: CGFloat = 0
    @State private var groupHeight: CGFloat = 0

    public var body: some View {
        VStack(spacing: 0) {
            // Tab bar
            HStack(spacing: 0) {
                // Grip handle (drag to reorder/detach group)
                SwiftUI.Text(verbatim: "\u{2801}\u{2801}")
                    .font(.system(size: 10))
                    .lineLimit(1)
                    .foregroundColor(SwiftUI.Color(nsColor: theme.textHint))
                    .padding(.horizontal, 4)
                    .fixedSize()
                    .layoutPriority(1)
                    .onDrag {
                        NSItemProvider(object: encodeGroupDrag(GroupAddr(dockId: dockId, groupIdx: groupIdx)) as NSString)
                    }

                // Tab buttons (drag to reorder/move panels)
                ForEach(Array(group.panels.enumerated()), id: \.offset) { pi, kind in
                    tabButton(pi: pi, kind: kind)
                        .background(GeometryReader { geo in
                            SwiftUI.Color.clear.preference(
                                key: DockTabFramesKey.self,
                                value: [pi: geo.frame(in: .named(dockGroupSpace))])
                        })
                        .onDrag {
                            NSItemProvider(object: encodePanelDrag(PanelAddr(group: GroupAddr(dockId: dockId, groupIdx: groupIdx), panelIdx: pi)) as NSString)
                        }
                }

                Spacer(minLength: 0)

                // Collapse chevron
                chevronButton()
                    .fixedSize()
                    .layoutPriority(1)

                // Hamburger menu button — hidden when collapsed
                if !group.collapsed, let activeKind = group.activePanel() {
                    hamburgerButton(activeKind: activeKind)
                        .fixedSize()
                        .layoutPriority(1)
                }
            }
            .frame(maxWidth: .infinity)
            .background(GeometryReader { geo in
                SwiftUI.Color.clear.preference(key: DockBarHeightKey.self, value: geo.size.height)
            })
            .background(SwiftUI.Color(nsColor: theme.paneBgDark))
            .overlay(alignment: .bottom) {
                Rectangle().fill(SwiftUI.Color(nsColor: theme.border)).frame(height: 1)
            }

            // Panel body
            if !group.collapsed {
                if let kind = group.activePanel() {
                    let contentId = panelKindToContentId(kind)
                    if let ws = WorkspaceData.load(),
                       let content = ws.panelContent(contentId) {
                        // Wrap in a model-observing view so widget
                        // edits (which bump model.panelStateVersion
                        // via commitPanelWrite) trigger a re-render
                        // of the body. Without this the slider's
                        // sibling number_input never refreshes after
                        // the user drags.
                        // The body is one accessibility element CONTAINING its
                        // widgets, identified by the panel content id: the id
                        // the widget-tree pass emits and an input script's panel
                        // step names (docs/TESTING.md section 6).
                        SwiftUI.Group {
                        if let m = model {
                            PanelBodyObserver(
                                model: m,
                                contentSpec: content,
                                panelId: contentId,
                                theme: theme,
                                contextProvider: { buildPanelCtx(ws: ws, contentId: contentId) },
                                yamlDialogState: yamlDialogState,
                                menuLayout: workspaceLayout
                            )
                        } else {
                            let ctx = buildPanelCtx(ws: ws, contentId: contentId)
                            YamlPanelBodyView(contentSpec: content, context: ctx, model: nil, panelId: contentId, theme: theme)
                        }
                        }
                        .accessibilityElement(children: .contain)
                        .accessibilityIdentifier(contentId)
                    } else {
                        SwiftUI.Text(verbatim: panelLabel(kind))
                            .font(.system(size: 12))
                            .foregroundColor(SwiftUI.Color(nsColor: theme.textBody))
                            .frame(maxWidth: .infinity, minHeight: 60, alignment: .topLeading)
                            .padding(12)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity)
        .overlay(alignment: .bottom) {
            Rectangle().fill(SwiftUI.Color(nsColor: theme.border)).frame(height: 1)
        }
        .background(GeometryReader { geo in
            SwiftUI.Color.clear.preference(key: DockGroupHeightKey.self, value: geo.size.height)
        })
        .coordinateSpace(name: dockGroupSpace)
        .onPreferenceChange(DockTabFramesKey.self) { tabFrames = $0 }
        .onPreferenceChange(DockBarHeightKey.self) { barHeight = $0 }
        .onPreferenceChange(DockGroupHeightKey.self) { groupHeight = $0 }
        .onDrop(of: [dockDragUTType], delegate: DockGroupDropDelegate(
            target: { point in
                dockGroupDropTarget(at: point,
                                    tabFrames: (0..<group.panels.count).compactMap { tabFrames[$0] },
                                    barHeight: barHeight, groupHeight: groupHeight, groupIdx: groupIdx)
            },
            onDrop: handleDrop))
    }

    /// Build the evaluation context for a panel body. Ensures the
    /// StateStore has a scope for this panel (seeded from yaml
    /// defaults on first render) and marks it active so `panel.X`
    /// resolves here. When no model is present (unit tests) falls
    /// back to fresh yaml defaults.
    private func buildPanelCtx(ws: WorkspaceData, contentId: String) -> [String: Any] {
        buildPanelBodyContext(ws: ws, model: model, contentId: contentId,
                              opacityPanel: workspaceLayout.opacityPanel)
    }

    private func handleDrop(_ decoded: DecodedDrag, target: DockGroupDropTarget) {
        applyDockGroupDrop(&workspaceLayout, decoded, target: target, dockId: dockId, groupIdx: groupIdx)
        workspaceLayout.saveIfNeeded()
    }

    private func tabButton(pi: Int, kind: PanelKind) -> some View {
        let isActive = pi == group.active
        let label = panelLabel(kind)
        let bg = isActive ? theme.tabActive : theme.tabInactive
        // SwiftUI's Button consumes the mouse-down phase before
        // .onDrag has a chance to recognize a drag, so attaching
        // .onDrag to a Button silently never fires. Render the tab
        // as a plain Text + onTapGesture; the gesture order
        // (TapGesture < drag) lets .onDrag at the call site work
        // while still treating a click without a drag as a tab
        // selection.
        return SwiftUI.Text(label)
            .font(.system(size: 11, weight: isActive ? .bold : .regular))
            .lineLimit(1)
            .truncationMode(.tail)
            .foregroundColor(SwiftUI.Color(nsColor: theme.text))
            .padding(.horizontal, 6)
            .padding(.vertical, 3)
            .background(SwiftUI.Color(nsColor: bg))
            .help(label)
            .contentShape(Rectangle())
            .onTapGesture { selectTab(pi) }
            // A tab is a Text (see above), so it is not a button to
            // accessibility on its own. It gets the button trait, the press
            // action a tap performs, and the identifier `<panel content
            // id>_tab`, so a level-2 harness shows a panel the way a person
            // does (docs/TESTING.md section 6), as the Windows hand does with
            // the pane selector.
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier(panelKindToContentId(kind) + "_tab")
            .accessibilityAction { selectTab(pi) }
            // Row 358 (layout.yaml dock_view): the tab is a button to the
            // keyboard too, reached by Tab while keyboard navigation is on
            // and pressed by Space. It stays a Text for the drag (above).
            // The harness's `keyboard` verb (DOCKTAB, DOCKSPACE) is its arm.
            .buttonKeyPress { selectTab(pi) }
    }

    private func selectTab(_ pi: Int) {
        // OP_LOG 3d-2: route through the shared layout-op runtime.
        layoutApply(&workspaceLayout, opSetActivePanel(PanelAddr(
            group: GroupAddr(dockId: dockId, groupIdx: groupIdx),
            panelIdx: pi
        )))
        workspaceLayout.saveIfNeeded()
    }

    private func chevronButton() -> some View {
        // Right-edge dock convention: when expanded, the chevron
        // points toward the dock edge (»); when collapsed, it points
        // away (« — "expand back out"). The previous mapping was
        // inverted, so the arrow looked wrong.
        let label = group.collapsed ? "\u{00AB}" : "\u{00BB}"
        return Button(label) {
            // OP_LOG 3d-2: route through the shared layout-op runtime.
            layoutApply(&workspaceLayout,
                        opToggleGroupCollapsed(GroupAddr(dockId: dockId, groupIdx: groupIdx)))
            workspaceLayout.saveIfNeeded()
        }
        .font(.system(size: 18))
        .foregroundColor(SwiftUI.Color(nsColor: theme.textButton))
        .padding(.horizontal, 6)
        .padding(.vertical, 3)
        .buttonStyle(.plain)
    }

    private func hamburgerButton(activeKind: PanelKind) -> some View {
        let addr = PanelAddr(
            group: GroupAddr(dockId: dockId, groupIdx: groupIdx),
            panelIdx: group.active
        )
        let items = panelMenu(activeKind)
        // Run a menu command, then bridge any store dialog transition
        // to the overlay binding so `open_dialog` effects become a
        // visible modal. Captures the pre-dispatch dialog id on the
        // active model's store and compares against the post-dispatch
        // id; an edge from nil to something triggers the binding
        // update. No-op for models without a store dialog change.
        let capturedModel = model
        let capturedDialog = yamlDialogState
        let dispatchWithDialogBridge: (String) -> Void = { command in
            let beforeDlg = capturedModel?.stateStore.getDialogId()
            panelDispatch(activeKind, cmd: command, addr: addr,
                          layout: &workspaceLayout, model: capturedModel)
            workspaceLayout.saveIfNeeded()
            if let m = capturedModel,
               let binding = capturedDialog,
               m.stateStore.getDialogId() != beforeDlg,
               let newState = yamlDialogStateFromStore(m.stateStore) {
                binding.wrappedValue = newState
            }
        }
        // SwiftUI's `Menu` primitive ignores `foregroundColor` on its
        // label and reserves space for an indicator chevron we can't
        // suppress, so the hamburger came out dark and over-wide
        // (pushing the dock chevron off the edge). Build it from a
        // plain Button that pops an NSMenu programmatically; that
        // gives full control over color and width.
        let capturedKind = activeKind
        let capturedLabelModel = model
        return HamburgerMenuButton(
            axId: panelMenuButtonId(activeKind),
            items: items,
            color: theme.text,
            // A label's `{{expr}}` regions (Layers' Hide/Show All Layers)
            // are evaluated in the panel menu's own context.
            displayLabel: { _, label in
                panelMenuLabel(capturedKind, label: label,
                               layout: workspaceLayout, model: capturedLabelModel)
            },
            isChecked: { cmd in
                panelIsChecked(activeKind, cmd: cmd,
                               layout: workspaceLayout, model: model)
            },
            isEnabled: { cmd in
                panelIsEnabled(activeKind, cmd: cmd,
                               layout: workspaceLayout, model: model)
            },
            onSelect: dispatchWithDialogBridge,
            submenuRows: { spec in
                panelSubmenuRows(capturedKind, spec: spec,
                                 layout: workspaceLayout, model: capturedModel)
            },
            onSelectRow: { action, params in
                panelDispatchRow(capturedKind, action: action, params: params,
                                 addr: addr, layout: &workspaceLayout, model: capturedModel)
                workspaceLayout.saveIfNeeded()
            }
        )
    }
}

/// Where a dock panel's hamburger menu is popped. The button's own view
/// wins whenever it is known (in a window), so a click, an accessibility
/// press and a press after a dock scroll all open the same menu in the
/// same place. Without it, a mouse event is the fallback; anything else
/// pops nothing rather than a menu at an arbitrary point.
enum PanelMenuPlacement: Equatable { case belowAnchor, atEvent, none }

func panelMenuPlacement(hasAnchor: Bool, eventType: NSEvent.EventType?) -> PanelMenuPlacement {
    if hasAnchor { return .belowAnchor }
    switch eventType {
    case .leftMouseDown?, .leftMouseUp?, .rightMouseDown?, .rightMouseUp?,
         .otherMouseDown?, .otherMouseUp?:
        return .atEvent
    default:
        return .none
    }
}

/// The point, in the anchor view's own coordinates, at which the menu's
/// top-left goes so that it drops below the view: its bottom edge, which
/// is y = height in a flipped view and y = 0 in an unflipped one.
func panelMenuAnchorPoint(width: CGFloat, height: CGFloat, isFlipped: Bool) -> NSPoint {
    NSPoint(x: 0, y: isFlipped ? height : 0)
}

/// A reference box for the anchor view, so the SwiftUI button can read the
/// view its background adapter captured without re-rendering on capture.
final class MenuAnchorBox {
    weak var view: NSView?
}

/// A thin AppKit adapter: an empty NSView behind the hamburger button (and
/// behind a widget whose click requests a menu, row 282), whose only job is
/// to be the view the menu is popped in.
struct MenuAnchorView: NSViewRepresentable {
    let anchor: MenuAnchorBox
    func makeNSView(context: Context) -> NSView {
        let v = NSView()
        anchor.view = v
        return v
    }
    func updateNSView(_ nsView: NSView, context: Context) {
        anchor.view = nsView
    }
}

/// Hamburger menu button used in the panel-group header. Built from
/// a plain SwiftUI Button + native NSMenu so we can force the color
/// (theme.text) and keep the hit area tight to the glyph — SwiftUI's
/// own `Menu` primitive overrode both. The NSMenu is rebuilt on each
/// click so toggle/radio checkmarks reflect the current layout state.
private struct HamburgerMenuButton: View {
    /// `<active panel content id>_menu` (panelMenuButtonId): the id a level-2
    /// driver presses this menu by, as a tab is pressed by `<id>_tab`.
    let axId: String
    let items: [PanelMenuItem]
    let color: NSColor
    /// Resolve an item's display label from its (command, YAML label).
    /// Lets dynamic `{{if …}}` labels render their resolved text.
    let displayLabel: (String, String) -> String
    let isChecked: (String) -> Bool
    let isEnabled: (String) -> Bool
    let onSelect: (String) -> Void
    /// The rows of an `items_from` submenu, evaluated as the menu is built.
    let submenuRows: ([String: Any]) -> [MenuState.ItemsFromRow]
    /// Run a selected `items_from` row: its action with its params.
    let onSelectRow: (String, [String: Any]) -> Void

    var body: some View {
        Button(action: showMenu) {
            SwiftUI.Image(systemName: "line.3.horizontal")
                .font(.system(size: 14, weight: .medium))
                .foregroundColor(SwiftUI.Color(nsColor: color))
                .padding(.horizontal, 6)
                .padding(.vertical, 3)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .background(MenuAnchorView(anchor: anchor))
        .accessibilityIdentifier(axId)
    }

    /// The button's own NSView, captured by `MenuAnchorView`, so the menu
    /// is popped below the button however it was pressed.
    @State private var anchor = MenuAnchorBox()

    private func showMenu() {
        let menu = NSMenu()
        // Without this, NSMenu auto-enables items whose target
        // responds to the selector and overrides our explicit
        // `isEnabled = false` for disabled commands like Invert /
        // Complement when the active attribute is none.
        menu.autoenablesItems = false
        for item in items {
            switch item {
            case .action(let label, let command, _):
                menu.addItem(buildItem(label: displayLabel(command, label),
                                       command: command,
                                       checked: false, enabled: isEnabled(command)))
            case .toggle(let label, let command):
                menu.addItem(buildItem(label: displayLabel(command, label),
                                       command: command,
                                       checked: isChecked(command),
                                       enabled: isEnabled(command)))
            case .radio(let label, let command, _):
                menu.addItem(buildItem(label: displayLabel(command, label),
                                       command: command,
                                       checked: isChecked(command),
                                       enabled: isEnabled(command)))
            case .separator:
                menu.addItem(NSMenuItem.separator())
            case .submenu(let label, let spec):
                menu.addItem(buildSubmenu(label: label, rows: submenuRows(spec)))
            }
        }
        // Drop the menu below the button's own view (panelMenuPlacement):
        // anchoring to NSApp.currentEvent alone popped nothing for an
        // AXPress and nothing after a dock scroll (measured, row 275).
        let event = NSApp.currentEvent
        switch panelMenuPlacement(hasAnchor: anchor.view?.window != nil, eventType: event?.type) {
        case .belowAnchor:
            if let view = anchor.view {
                let at = panelMenuAnchorPoint(width: view.bounds.width, height: view.bounds.height,
                                              isFlipped: view.isFlipped)
                menu.popUp(positioning: nil, at: at, in: view)
            }
        case .atEvent:
            if let event {
                NSMenu.popUpContextMenu(menu, with: event, for: NSApp.keyWindow?.contentView ?? NSView())
            }
        case .none:
            break
        }
    }

    private func buildItem(label: String, command: String,
                           checked: Bool, enabled: Bool) -> NSMenuItem {
        let item = NSMenuItem(
            title: label,
            action: #selector(MenuActionTarget.fire(_:)),
            keyEquivalent: ""
        )
        let target = MenuActionTarget(callback: { onSelect(command) })
        item.target = target
        item.representedObject = target  // retain
        item.state = checked ? .on : .off
        item.isEnabled = enabled
        return item
    }

    /// An `items_from` submenu: one item per evaluated row, a check where the
    /// row declares one, and the parent disabled when there are no rows (the
    /// design's empty-source rule).
    private func buildSubmenu(label: String, rows: [MenuState.ItemsFromRow]) -> NSMenuItem {
        let parent = NSMenuItem(title: label, action: nil, keyEquivalent: "")
        let sub = NSMenu(title: label)
        sub.autoenablesItems = false
        for row in rows {
            let item = NSMenuItem(title: row.label ?? "",
                                  action: #selector(MenuActionTarget.fire(_:)),
                                  keyEquivalent: "")
            let (action, params) = (row.action, row.params)
            let target = MenuActionTarget(callback: { onSelectRow(action, params) })
            item.target = target
            item.representedObject = target  // retain
            item.state = (row.checked ?? false) ? .on : .off
            item.isEnabled = row.enabled
            sub.addItem(item)
        }
        parent.submenu = sub
        parent.isEnabled = !rows.isEmpty
        return parent
    }
}

/// Retained target for NSMenuItem callbacks — NSMenuItem holds a weak
/// `target`, so without an external owner the action target would
/// deallocate before the click fires. Stored in `representedObject`
/// to extend its lifetime to the menu's.
private final class MenuActionTarget: NSObject {
    let callback: () -> Void
    init(callback: @escaping () -> Void) { self.callback = callback }
    @objc func fire(_ sender: Any) { callback() }
}

// MARK: - Floating Dock View

public struct FloatingDockView: View {
    @Binding var workspaceLayout: WorkspaceLayout
    let floatingDock: FloatingDock
    let theme: Theme
    var model: Model?
    @State private var dragOffset: CGSize = .zero
    @State private var isDragging = false

    public var body: some View {
        let fid = floatingDock.dock.id
        let x = floatingDock.x + (isDragging ? Double(dragOffset.width) : 0)
        let y = floatingDock.y + (isDragging ? Double(dragOffset.height) : 0)
        let w = floatingDock.dock.width
        let zIdx = workspaceLayout.zIndexFor(fid)

        VStack(spacing: 0) {
            // Title bar
            HStack {
                Spacer()
            }
            .frame(height: 20)
            .background(SwiftUI.Color(nsColor: theme.titleBarBg))
            .gesture(
                DragGesture()
                    .onChanged { value in
                        isDragging = true
                        dragOffset = value.translation
                    }
                    .onEnded { value in
                        isDragging = false
                        dragOffset = .zero
                        workspaceLayout.setFloatingPosition(fid,
                            x: floatingDock.x + Double(value.translation.width),
                            y: floatingDock.y + Double(value.translation.height))
                        workspaceLayout.saveIfNeeded()
                    }
            )
            .onTapGesture(count: 2) {
                // OP_LOG 3d-2: route through the shared layout-op runtime.
                layoutApply(&workspaceLayout, opRedock(fid))
                workspaceLayout.saveIfNeeded()
            }

            // Panel groups
            ForEach(Array(floatingDock.dock.groups.enumerated()), id: \.offset) { gi, group in
                PanelGroupView(
                    workspaceLayout: $workspaceLayout,
                    dockId: fid,
                    groupIdx: gi,
                    group: group,
                    theme: theme,
                    model: model
                )
            }
        }
        .frame(width: w)
        .background(SwiftUI.Color(nsColor: theme.paneBg))
        .cornerRadius(4)
        .shadow(color: .black.opacity(0.2), radius: 6, x: 2, y: 2)
        .overlay(RoundedRectangle(cornerRadius: 4).stroke(SwiftUI.Color.gray.opacity(0.4), lineWidth: 1))
        .position(x: x + w / 2, y: y + 50)
        .zIndex(Double(900 + zIdx))
        .onTapGesture {
            workspaceLayout.bringToFront(fid)
            workspaceLayout.saveIfNeeded()
        }
    }
}

/// Wraps `YamlPanelBodyView` with `@ObservedObject` model so widget
/// writes that bump `model.panelStateVersion` re-render the body —
/// otherwise a slider's sibling number_input wouldn't refresh after
/// the user drags. Rebuilds the eval context on every render so the
/// new panel state is reflected in `bind.value` lookups.
private struct PanelBodyObserver: View {
    @ObservedObject var model: Model
    let contentSpec: [String: Any]
    let panelId: String
    let theme: Theme
    let contextProvider: () -> [String: Any]
    /// Forwarded from PanelGroupView so a widget-level `open_dialog`
    /// effect (e.g., double-clicking a library swatch) can copy the
    /// store dialog state into the SwiftUI overlay binding owned by
    /// ContentView. Mirrors the menu-path bridge in
    /// ``PanelGroupView/hamburgerButton``.
    var yamlDialogState: Binding<YamlDialogState?>? = nil
    /// The layout a popped-up menu's rows read (``popUpMenuRequest``).
    var menuLayout: WorkspaceLayout? = nil

    var body: some View {
        // Read panelStateVersion so SwiftUI re-evaluates this view
        // whenever a widget commits a panel-state write.
        _ = model.panelStateVersion
        let ctx = contextProvider()
        let capturedModel = model
        let capturedDialog = yamlDialogState
        let onStoreDialogOpened: (CGPoint?) -> Void = { anchor in
            if let binding = capturedDialog,
               var newState = yamlDialogStateFromStore(capturedModel.stateStore) {
                // Panel-opened dialogs are modal (anchor is nil here);
                // the field is carried through for type parity with the
                // toolbar long-press path.
                newState.anchor = anchor
                binding.wrappedValue = newState
            }
        }
        let layout = menuLayout ?? WorkspaceLayout.defaultLayout()
        return YamlPanelBodyView(
            contentSpec: contentSpec, context: ctx,
            model: model, panelId: panelId, theme: theme,
            onStoreDialogOpened: onStoreDialogOpened
        )
        .environment(\.onMenuRequest) { id, anchor in
            popUpMenuRequest(id, anchor: anchor, layout: layout, model: capturedModel)
        }
    }
}

/// The AppKit adapter for an `open_menu` request (STATUS-jas row 8): the named
/// item's `items_from` rows (``panelMenuRequest``, ``panelSubmenuRows``) as a
/// menu below the requesting widget's own view (``panelMenuPlacement``, the
/// hamburger's rule), each row running its action with its params
/// (``panelDispatchRow(_:action:params:model:)``). An empty source pops one
/// disabled "(none)" item; an id no panel menu declares pops nothing.
private func popUpMenuRequest(_ id: String, anchor: NSView?, layout: WorkspaceLayout, model: Model) {
    guard let hit = panelMenuRequest(id) else { return }
    let rows = panelSubmenuRows(hit.kind, spec: hit.spec, layout: layout, model: model)
    let menu = NSMenu(title: hit.label)
    menu.autoenablesItems = false
    for row in rows {
        let item = NSMenuItem(title: row.label ?? "",
                              action: #selector(MenuActionTarget.fire(_:)), keyEquivalent: "")
        let (kind, action, params) = (hit.kind, row.action, row.params)
        let target = MenuActionTarget(callback: {
            panelDispatchRow(kind, action: action, params: params, model: model)
        })
        item.target = target
        item.representedObject = target  // retain
        item.state = (row.checked ?? false) ? .on : .off
        item.isEnabled = row.enabled
        menu.addItem(item)
    }
    if rows.isEmpty {
        let none = NSMenuItem(title: "(none)", action: nil, keyEquivalent: "")
        none.isEnabled = false
        menu.addItem(none)
    }
    // Row 282: placing it only at NSApp.currentEvent, in the KEY window,
    // popped nothing for an accessibility press or a real click (measured
    // live 11-26). The widget's own view wins whenever it is in a window.
    let event = NSApp.currentEvent
    switch panelMenuPlacement(hasAnchor: anchor?.window != nil, eventType: event?.type) {
    case .belowAnchor:
        if let view = anchor {
            let at = panelMenuAnchorPoint(width: view.bounds.width, height: view.bounds.height,
                                          isFlipped: view.isFlipped)
            menu.popUp(positioning: nil, at: at, in: view)
        }
    case .atEvent:
        if let event, let view = event.window?.contentView ?? NSApp.keyWindow?.contentView {
            NSMenu.popUpContextMenu(menu, with: event, for: view)
        }
    case .none:
        break
    }
}

// MARK: - Canvas-level drop-to-detach

/// SwiftUI DropDelegate bound to the canvas root. Catches dock-tab /
/// dock-grip drags that release outside any dock area and converts the
/// drop into a detach-into-floating-dock at the cursor position.
///
/// The dock's own `.onDrop` handles tab-into-tab reordering and group
/// movement; this delegate fires only when the drop lands on the
/// canvas (an area with no dock-side drop handler), giving the
/// "drag a tab onto the canvas to float it" gesture.
struct DockDetachDropDelegate: DropDelegate {
    @Binding var workspaceLayout: WorkspaceLayout

    func validateDrop(info: DropInfo) -> Bool {
        info.hasItemsConforming(to: [dockDragUTType])
    }

    func performDrop(info: DropInfo) -> Bool {
        guard let provider = info.itemProviders(for: [dockDragUTType]).first else {
            return false
        }
        let location = info.location
        // Capture a binding to the workspace layout so the async
        // load-completion handler can mutate it back on the main
        // thread; SwiftUI bindings are not thread-safe.
        let layoutBinding = $workspaceLayout
        provider.loadObject(ofClass: NSString.self) { item, _ in
            guard let payload = item as? String,
                  let decoded = decodeDrag(payload) else { return }
            DispatchQueue.main.async {
                // Deferred (OP_LOG 3d-2, mirrors the Rust detach deferral): the
                // detach verbs are NOT routed through `layoutApply` here.
                // `detachGroup` returns the new floating-dock id (which the
                // edge-snap path consumes in the Rust reference), and the
                // dispatcher arm discards that return; promoting it would need an
                // op-return pattern, so it stays direct with the drag sites.
                // `detachPanel` is intentionally not a dispatcher verb at all.
                detachDroppedOnCanvas(&layoutBinding.wrappedValue, decoded,
                                      x: Double(location.x), y: Double(location.y))
            }
        }
        return true
    }
}

/// A dock tab or grip dropped on the canvas: detach it into a floating dock
/// at the drop point, then, if the drop is within `snapDistance` of a window
/// edge, snap the new dock to that edge (WORKSPACE.md "Anchored Docks by
/// Edge", "Snapping onto an edge"; `isNearEdge` picks left, then right, then
/// bottom). Rust's dock-tab dragend does the same (`is_near_edge`, then
/// `snap_to_edge`). The drop point is in the pane container's coordinates,
/// which are the viewport's. With no pane layout there is no viewport, and
/// the dock floats.
@discardableResult
func detachDroppedOnCanvas(_ layout: inout WorkspaceLayout, _ decoded: DecodedDrag,
                           x: Double, y: Double) -> DockId? {
    let fid: DockId?
    switch decoded {
    case .panel(let addr): fid = layout.detachPanel(addr, x: x, y: y)
    case .group(let addr): fid = layout.detachGroup(addr, x: x, y: y)
    }
    if let fid, let pl = layout.panes(),
       let edge = WorkspaceLayout.isNearEdge(x: x, y: y, viewportW: pl.viewportWidth,
                                             viewportH: pl.viewportHeight) {
        layout.snapToEdge(fid, edge: edge)
    }
    return fid
}

/// The evaluation context a docked panel body renders and acts with: the
/// stored panel state with the selection's live values merged in, the live
/// `state` map, and the active document. The dock builds every panel body's
/// context here, and the level-1 script runner builds its panel steps' scope
/// here too, so a widget's `disabled` is the one the app evaluates. (The
/// runner used the stored state alone, and applied a commit the app refuses.)
/// Ensures the StateStore has a scope for this panel (seeded from yaml
/// defaults on first render) and marks it active so `panel.X` resolves here.
/// When no model is present (unit tests) falls back to fresh yaml defaults.
func buildPanelBodyContext(ws: WorkspaceData, model: Model?, contentId: String,
                       opacityPanel: OpacityPanelState) -> [String: Any] {
    // The `state` scope is the workspace defaults with the LIVE app-level
    // facts overlaid — the active fill / stroke colour (with an explicit
    // null for "none") and which of the two is on top. Every panel gets
    // them, exactly as the Rust dock's `build_live_state_map` does: the
    // Color panel's `disabled` / `enabled_when` guards are the loudest
    // readers, but any panel may test `state.fill_color`. Before this the
    // scope was the static defaults alone, so `state.fill_color` was
    // always `"#ffffff"` and `state.fill_color == null` could never be
    // true no matter what the user had chosen (CPTRIAGE).
    var stateMap = buildLiveStateMap(ws: ws, model: model)
    let icons = ws.icons()
    // The MUTABLE tier, falling back to the shipped bundle only when there
    // is no model. Reading `ws.swatchLibraries()` here is what made every
    // swatch mutation invisible: the verbs would edit app state and the
    // panel would keep rendering the 216 shipped colours forever.
    let swatchLibs = model?.swatchLibraries.libs ?? ws.swatchLibraries()
    var panelMap: [String: Any]
    if let store = model?.stateStore {
        if !store.hasPanel(contentId) {
            store.initPanel(contentId, defaults: ws.panelStateDefaults(contentId))
        }
        store.setActivePanel(contentId)
        panelMap = store.getPanelState(contentId)
    } else {
        panelMap = ws.panelStateDefaults(contentId)
    }
    // The `panel.*` keys this app holds on the Model (the Layers isolation
    // stack), overlaid as ``panelMenuContext`` overlays them. Without this the
    // body read the store's copy, which nothing writes, so every body read of
    // `panel.isolation_stack` was `[]` (STATUS-jas row 141; the store-keyed
    // reader of row 139).
    for (k, v) in modelHeldPanelState(contentId, model: model) { panelMap[k] = v }
    // The Opacity `panel.*` keys this app holds on the layout
    // (``OpacityPanelState``), overlaid as ``panelMenuContext`` overlays them,
    // so Make Mask's `doc.op` reads the menu's New Opacity Masks preferences
    // (row 169 slice 1b). The store's copy is never written here.
    if contentId == "opacity_panel_content" {
        for (k, v) in opacityHeldPanelState(opacityPanel) { panelMap[k] = v }
    }
    // Selection-driven overrides: when a Text / TextPath is
    // selected, the Character panel reflects its attributes rather
    // than the stored panel defaults. Mirrors the Rust dock
    // `build_live_panel_overrides` block.
    if contentId == "character_panel_content", let m = model,
       let overrides = characterPanelLiveOverrides(model: m) {
        for (k, v) in overrides { panelMap[k] = v }
    }
    // Paragraph panel — Phase 3a text-kind gating. Always emits
    // text_selected / area_text_selected (even false / false for
    // an empty selection) so the bind.disabled expressions in
    // paragraph.yaml resolve to the live values rather than the
    // YAML defaults of true.
    if contentId == "paragraph_panel_content", let m = model {
        let overrides = paragraphPanelLiveOverrides(model: m)
        for (k, v) in overrides { panelMap[k] = v }
    }
    // Color panel — sliders / hex must reflect the active color
    // (selection's fill/stroke or tab default), not the stored
    // panel state. Without this, switching to a differently-
    // coloured selection leaves the sliders stuck on the YAML
    // init values from first open. Mirrors the Rust dock's
    // build_live_panel_overrides color block.
    if contentId == "color_panel_content", let m = model,
       let overrides = colorPanelLiveOverrides(model: m) {
        for (k, v) in overrides { panelMap[k] = v }
    }
    // Stroke panel — the Weight field must reflect the selection's
    // stroke width (its baked / effective width after the scale
    // counter-scale work), not the stored panel default. Mirrors the
    // color block above and the Rust dock build_live_panel_overrides
    // stroke block. Display-only: merged into the render scope, never
    // written to the selection, so it can't clobber other stroke props.
    if contentId == "stroke_panel_content", let m = model {
        let overrides = strokePanelLiveOverrides(model: m)
        for (k, v) in overrides { panelMap[k] = v }
        // Overlay the live `state.stroke_*` toggle values so the
        // Dashed-Line / Link-scales / Flip-profile toggles'
        // `set: { stroke_X: "not state.stroke_X" }` effects read the
        // current value rather than the static workspace default —
        // otherwise the box latches checked (DASHFIX). Must land after
        // the panel is initialised (above) so the panel scope exists.
        for (k, v) in strokePanelStateOverrides(store: m.stateStore) {
            stateMap[k] = v
        }
    }
    // Gradient panel — type, angle, stops and the rest reflect the
    // selection's active attribute (flask STATUS 495: the slider drew the
    // YAML's black→white over a selected blue radial). Over the stored panel,
    // as the Rust dock and the engine lay it, because `grad_dither_checkbox`
    // negates what it reads (W2b-7).
    if contentId == "gradient_panel_content", let m = model {
        for (k, v) in gradientPanelLiveOverrides(model: m) { panelMap[k] = v }
    }
    // Properties panel — X/Y/W/H reflect the selection's evaluated
    // bounding box (document space, post-transform), decision-5 Part B.1.
    // Display-only merge into the render scope; never written to the
    // selection. prop_-prefixed keys match properties.yaml.
    if contentId == "properties_panel_content", let m = model {
        let overrides = propertiesPanelLiveOverrides(model: m)
        for (k, v) in overrides { panelMap[k] = v }
    }
    // Render-time layers-panel selection, through the ONE reader the
    // panel-menu context uses (`layersPanelSelection(model:)`): the store
    // key layers.yaml declares, mirrored from the tree view's selection.
    // This used to read `"layers" / "layers_panel_selection"`, a scope
    // and key nothing in this app ever wrote, so
    // `active_document.layers_panel_selection_count` was 0 in every body
    // context regardless of what the artist had selected.
    let layersPanelSelection: [[Int]] = JasLib.layersPanelSelection(model: model)
    // theme.colors namespace — the active theme's colors map.
    // YAML expressions like `style: { color: "{{theme.colors.text}}" }`
    // resolve through this. Without it, panel labels have no
    // explicit foreground color and SwiftUI's default Text color
    // washes out against the dark pane background.
    let themeColors: [String: Any] = {
        guard let theme = ws.theme(),
              let base = theme["base"] as? [String: Any],
              let colors = base["colors"] as? [String: Any] else {
            return [:]
        }
        return colors
    }()
    var ctx: [String: Any] = [
        "state": stateMap,
        "panel": panelMap,
        "icons": icons,
        // `gradient_libraries`: the Gradient preset strip's, the app tier
        // (``AppGradientLibraries``, design 2026-11-17 §1).
        "data": ["swatch_libraries": swatchLibs, "brush_libraries": (model?.stateStore.getDataPath("brush_libraries") as? [String: Any]) ?? ws.brushLibraries(), "gradient_libraries": model?.gradientLibraries.libs ?? ws.data["gradient_libraries"] ?? [String: Any](), "concepts": ws.conceptsList()] as [String: Any],
        // The Artboards panel selection too (row 283): without it the body's
        // `active_document.artboards_panel_selection_ids` was always `[]`, so
        // Delete Artboards stayed disabled with rows selected and New Artboard
        // never offset from the selected one. The menu route always passed it
        // (``ViewActions``).
        "active_document": buildActiveDocumentView(
            model: model,
            layersPanelSelection: layersPanelSelection,
            artboardsPanelSelection: model.map(artboardsPanelSelectionIds) ?? []
        ),
        "theme": ["colors": themeColors] as [String: Any]
    ]
    // OPACITY.md § States predicates at top level so yaml
    // expressions like `bind.disabled: "!selection_has_mask"` and
    // `bind.checked: "selection_mask_clip"` resolve uniformly.
    // Mirrors `build_selection_predicates` in jas_dioxus.
    for (k, v) in buildSelectionPredicates(model: model) { ctx[k] = v }
    return ctx
}
