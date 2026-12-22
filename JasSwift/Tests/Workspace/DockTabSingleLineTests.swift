import AppKit
import Foundation
import SwiftUI
import Testing
@testable import JasLib

// Row 673: Mac dock tabs wrapped mid-word ("Swatch-es", "Brushe-s") when three
// panels stood in one group at the default 240 pt dock width. WORKSPACE.md
// ("A Group's Tab Bar"): every tab stays on one line and truncates with an
// ellipsis when the tabs exceed the remaining bar width; the grip, collapse
// chevron, and panel menu button stay whole and inside the dock's width.

/// Offers its one child `width` and takes whatever size the child answers, a wider one
/// too. A `.frame(width:)` round the group says its own width whatever is inside it.
private struct Offer: Layout {
    let width: CGFloat
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        subviews.first?.sizeThatFits(ProposedViewSize(width: width, height: nil)) ?? .zero
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(width: width, height: nil))
    }
}

@MainActor
private func measureExpandedGroupSize(
    panels: [PanelKind],
    width: CGFloat = CGFloat(defaultDockWidth)
) throws -> CGSize {
    let group = PanelGroup(panels: panels, active: 0, collapsed: false, height: nil)
    var layout = WorkspaceLayout.defaultLayout()
    let did = try #require(layout.anchoredDock(.right)?.id)
    layout.anchored[0].1.groups = [group]

    let ws = WorkspaceState()
    let theme = resolveAppearance("dark_gray")
    let binding = Binding<WorkspaceLayout>(
        get: { layout },
        set: { layout = $0 }
    )
    let view = Offer(width: width) {
        PanelGroupView(
            workspaceLayout: binding,
            dockId: did,
            groupIdx: 0,
            group: group,
            theme: theme,
            model: ws.dockModel
        )
    }

    let host = NSHostingView(rootView: view)
    host.frame = NSRect(x: 0, y: 0, width: width, height: 600)
    let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
    win.isReleasedWhenClosed = false
    win.contentView = host
    host.layoutSubtreeIfNeeded()
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    host.layoutSubtreeIfNeeded()
    return host.fittingSize
}

@MainActor
private func captureDockPhotosIfRequested(tag: String) throws {
    guard let dir = ProcessInfo.processInfo.environment["JAS_DOCK_PHOTO_DIR"] else { return }
    let layout = WorkspaceLayout.defaultLayout()
    let rightDock = try #require(layout.anchoredDock(.right))
    let ws = WorkspaceState()
    let theme = resolveAppearance("dark_gray")
    let dockW = CGFloat(rightDock.width)

    // 1. Full default right dock (includes [Color, Swatches, Brushes], [Align, Boolean], [Character, Paragraph])
    do {
        var live = layout
        let binding = Binding<WorkspaceLayout>(get: { live }, set: { live = $0 })
        let view = DockPanelView(
            workspaceLayout: binding,
            dockId: rightDock.id,
            edge: .right,
            theme: theme,
            model: ws.dockModel
        )
        .frame(width: dockW, height: 680)
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(x: 0, y: 0, width: dockW, height: 680)
        let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        win.isReleasedWhenClosed = false
        win.contentView = host
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        host.layoutSubtreeIfNeeded()
        if let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) {
            host.cacheDisplay(in: host.bounds, to: rep)
            if let png = rep.representation(using: .png, properties: [:]) {
                try png.write(to: URL(fileURLWithPath: dir).appendingPathComponent("mac_dock_\(tag).png"))
            }
        }
    }

    // 2. Crowded 5-tab group at default 240 pt width
    do {
        let panels: [PanelKind] = [.color, .swatches, .brushes, .character, .paragraph]
        let group = PanelGroup(panels: panels, active: 0, collapsed: false, height: nil)
        var live = layout
        live.anchored[0].1.groups = [group]
        let binding = Binding<WorkspaceLayout>(get: { live }, set: { live = $0 })
        let view = PanelGroupView(
            workspaceLayout: binding,
            dockId: rightDock.id,
            groupIdx: 0,
            group: group,
            theme: theme,
            model: ws.dockModel
        )
        .frame(width: dockW, height: 260, alignment: .top)
        .background(SwiftUI.Color(nsColor: theme.paneBg))
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(x: 0, y: 0, width: dockW, height: 260)
        let win = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        win.isReleasedWhenClosed = false
        win.contentView = host
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        host.layoutSubtreeIfNeeded()
        if let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) {
            host.cacheDisplay(in: host.bounds, to: rep)
            if let png = rep.representation(using: .png, properties: [:]) {
                try png.write(to: URL(fileURLWithPath: dir).appendingPathComponent("mac_dock_5tabs_\(tag).png"))
            }
        }
    }
}

@MainActor
@Test func defaultDockTabsStayOnOneLine() throws {
    let layout = WorkspaceLayout.defaultLayout()
    let rightDock = try #require(layout.anchoredDock(.right))
    let dockW = CGFloat(rightDock.width)

    try captureDockPhotosIfRequested(tag: ProcessInfo.processInfo.environment["JAS_DOCK_PHOTO_TAG"] ?? "dock")

    for (gi, group) in rightDock.groups.enumerated() {
        let activeKind = try #require(group.panels.first)
        // Baseline: same active panel body with a single tab (guaranteed 1-line bar).
        let singleTab = try measureExpandedGroupSize(panels: [activeKind], width: dockW)
        let measured = try measureExpandedGroupSize(panels: group.panels, width: dockW)
        #expect(
            measured.height <= singleTab.height + 1.0,
            "row 673: default dock group \(gi) (\(group.panels)) wrapped onto multiple lines (groupHeight=\(Double(measured.height)) > singleLineGroup=\(Double(singleTab.height)))"
        )
        #expect(
            measured.width <= dockW + 1.0,
            "row 673: default dock group \(gi) overflowed dock width (groupWidth=\(Double(measured.width)) > \(Double(dockW)))"
        )
    }
}

@MainActor
@Test func crowdedFiveTabGroupKeepsTabsSingleLineAndInsideDock() throws {
    let dockW = CGFloat(defaultDockWidth)
    let singleTab = try measureExpandedGroupSize(panels: [.color], width: dockW)
    let fiveTabs = try measureExpandedGroupSize(
        panels: [.color, .swatches, .brushes, .character, .paragraph],
        width: dockW
    )
    #expect(
        fiveTabs.height <= singleTab.height + 1.0,
        "5-tab group wrapped onto multiple lines (groupHeight=\(Double(fiveTabs.height)) > singleLineGroup=\(Double(singleTab.height)))"
    )
    #expect(
        fiveTabs.width <= dockW + 1.0,
        "5-tab group overflowed dock width (groupWidth=\(Double(fiveTabs.width)) > \(Double(dockW)))"
    )
}
