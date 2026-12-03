/// Pane rendering helpers: pure functions that compute rendering data
/// from PaneLayout state, plus the PaneFrameView that wraps content
/// with a title bar and edge resize handles.

import SwiftUI

// ---------------------------------------------------------------------------
// CursorArea — NSView-based cursor region (reliable unlike SwiftUI onHover)
// ---------------------------------------------------------------------------

/// An NSViewRepresentable that sets the cursor via an NSTrackingArea.
struct CursorArea: NSViewRepresentable {
    let cursor: NSCursor

    func makeNSView(context: Context) -> NSView {
        let view = CursorNSView(cursor: cursor)
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}

    private class CursorNSView: NSView {
        let cursor: NSCursor

        init(cursor: NSCursor) {
            self.cursor = cursor
            super.init(frame: .zero)
        }

        required init?(coder: NSCoder) { fatalError() }

        override func resetCursorRects() {
            addCursorRect(bounds, cursor: cursor)
        }
    }
}

// ---------------------------------------------------------------------------
// Rendering state (pure data, testable without UI)
// ---------------------------------------------------------------------------

/// Computed geometry for a single pane.
public struct PaneGeometry: Identifiable {
    public let id: PaneId
    public let kind: PaneKind
    public let config: PaneConfig
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
    public let zIndex: Int
    public let visible: Bool
}

/// Computed geometry for a shared border handle.
public struct SharedBorder: Identifiable {
    public var id: Int { snapIdx }
    public let snapIdx: Int
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
    public let isVertical: Bool
}

/// Computed geometry for a snap preview line.
public struct SnapLine: Identifiable {
    public let id: Int
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
}

/// All rendering data extracted from PaneLayout.
public struct RenderingState {
    public let panes: [PaneGeometry]
    public let borders: [SharedBorder]
    public let canvasMaximized: Bool

    public static func from(_ pl: PaneLayout?, dockCollapsed: Bool = false, activeBorderSnap: Int? = nil) -> RenderingState {
        guard let pl = pl else {
            return RenderingState(panes: [], borders: [], canvasMaximized: false)
        }

        let maximized = pl.canvasMaximized

        // Build pane geometries
        var paneGeos: [PaneGeometry] = []
        for p in pl.panes {
            let visible = pl.isPaneVisible(p.kind)

            let (px, py, pw, ph, pz): (Double, Double, Double, Double, Int)
            if p.config.doubleClickAction == .maximize && maximized {
                (px, py, pw, ph, pz) = (0, 0, pl.viewportWidth, pl.viewportHeight, 0)
            } else if maximized {
                (px, py, pw, ph, pz) = (p.x, p.y, p.width, p.height, pl.paneZIndex(p.id) + 50)
            } else if dockCollapsed, let cw = p.config.collapsedWidth {
                (px, py, pw, ph, pz) = (p.x + p.width - cw, p.y, cw, p.height, pl.paneZIndex(p.id))
            } else {
                (px, py, pw, ph, pz) = (p.x, p.y, p.width, p.height, pl.paneZIndex(p.id))
            }

            paneGeos.append(PaneGeometry(
                id: p.id, kind: p.kind, config: p.config,
                x: px, y: py, width: pw, height: ph,
                zIndex: pz, visible: visible
            ))
        }

        // Build shared border handles
        var borders: [SharedBorder] = []
        if !maximized {
            for (i, snap) in pl.snaps.enumerated() {
                guard case .pane(let otherId, let otherEdge) = snap.target else { continue }
                let isVert = snap.edge == .right && otherEdge == .left
                let isHoriz = snap.edge == .bottom && otherEdge == .top
                if !isVert && !isHoriz { continue }

                guard let paneA = pl.pane(snap.pane), let paneB = pl.pane(otherId) else { continue }
                // Skip borders involving collapsed panes
                if dockCollapsed && (paneA.config.collapsedWidth != nil || paneB.config.collapsedWidth != nil) { continue }
                // Skip stale snaps where edges have separated (but keep active drag border)
                if activeBorderSnap != i {
                    if isVert && abs(paneA.x + paneA.width - paneB.x) > 1.0 { continue }
                    if isHoriz && abs(paneA.y + paneA.height - paneB.y) > 1.0 { continue }
                }

                if isVert {
                    let bx = paneA.x + paneA.width
                    let by = max(paneA.y, paneB.y)
                    let bh = min(paneA.y + paneA.height, paneB.y + paneB.height) - by
                    if bh > 0 {
                        borders.append(SharedBorder(snapIdx: i, x: bx - 3, y: by, width: 6, height: bh, isVertical: true))
                    }
                } else {
                    let by2 = paneA.y + paneA.height
                    let bx2 = max(paneA.x, paneB.x)
                    let bw = min(paneA.x + paneA.width, paneB.x + paneB.width) - bx2
                    if bw > 0 {
                        borders.append(SharedBorder(snapIdx: i, x: bx2, y: by2 - 3, width: bw, height: 6, isVertical: false))
                    }
                }
            }
        }

        return RenderingState(panes: paneGeos, borders: borders, canvasMaximized: maximized)
    }

    /// Compute snap preview lines from active snap constraints.
    public static func snapLines(from preview: [SnapConstraint], paneLayout pl: PaneLayout?) -> [SnapLine] {
        guard let pl = pl else { return [] }
        var lines: [SnapLine] = []
        for (i, snap) in preview.enumerated() {
            guard let pane = pl.pane(snap.pane) else { continue }
            let coord = PaneLayout.paneEdgeCoord(pane, snap.edge)
            switch snap.edge {
            case .left, .right:
                lines.append(SnapLine(id: i, x: coord - 2, y: pane.y, width: 4, height: pane.height))
            case .top, .bottom:
                lines.append(SnapLine(id: i, x: pane.x, y: coord - 2, width: pane.width, height: 4))
            }
        }
        return lines
    }
}

// ---------------------------------------------------------------------------
// Theme constants
// ---------------------------------------------------------------------------

let paneTitleBarHeight: Double = 20
let paneEdgeHandleSize: Double = 6
let paneBorderHandleSize: Double = 6

// These are fallback defaults; views should use theme colors from WorkspaceState.
let paneTitleBgColor = NSColor(hex: "#2a2a2a")
let paneTitleTextColor = NSColor(hex: "#d9d9d9")
let paneButtonColor = NSColor(hex: "#888888")
let snapLineColor = NSColor(red: 50/255, green: 120/255, blue: 220/255, alpha: 0.8)

// ---------------------------------------------------------------------------
// BorderHandleView — shared border between snapped panes
// ---------------------------------------------------------------------------

struct BorderHandleView: View {
    let border: SharedBorder
    let isDragging: Bool
    @Binding var hoveredBorder: Int?

    var body: some View {
        let fillColor: SwiftUI.Color = isDragging
            ? SwiftUI.Color(red: 74/255, green: 144/255, blue: 217/255).opacity(0.5)
            : SwiftUI.Color.clear

        Rectangle()
            .fill(fillColor)
            .contentShape(Rectangle())
            .onHover { hovering in
                hoveredBorder = hovering ? border.snapIdx : nil
                if hovering {
                    (border.isVertical ? NSCursor.resizeLeftRight : NSCursor.resizeUpDown).set()
                } else {
                    NSCursor.arrow.set()
                }
            }
    }
}

// ---------------------------------------------------------------------------
// PaneFrameView — wraps content with title bar + edge handles
// ---------------------------------------------------------------------------

struct PaneFrameView<Content: View>: View {
    let geo: PaneGeometry
    let workspace: WorkspaceState
    let showTitleBar: Bool
    @ViewBuilder let content: () -> Content

    // Drag state bindings (owned by parent)
    @Binding var paneDrag: (paneId: PaneId, offX: Double, offY: Double)?
    @Binding var edgeResize: (paneId: PaneId, edge: EdgeSide, startX: Double, startY: Double, startW: Double, startH: Double)?
    @Binding var edgeSnappedCoord: Double?
    @Binding var snapPreview: [SnapConstraint]

    var body: some View {
        VStack(spacing: 0) {
            if showTitleBar {
                titleBar
            }
            content()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(SwiftUI.Color(nsColor: workspace.theme.paneBgDark))
        .border(SwiftUI.Color(nsColor: workspace.theme.border), width: 1)
        .overlay { edgeHandles }
        .simultaneousGesture(
            TapGesture().onEnded {
                // OP_LOG 3d-2: route through the shared layout-op runtime,
                // saving the layout at once (row 396).
                WindowLayoutRoute.applyAndSave(workspace)(opBringPaneToFront(geo.id))
            }
        )
    }

    private var titleBar: some View {
        HStack(spacing: 0) {
            Spacer()

            if geo.config.collapsedWidth != nil {
                let dockCollapsed = workspace.workspaceLayout.anchoredDock(.right)?.collapsed ?? false
                Button(action: {
                    if let rightDock = workspace.workspaceLayout.anchoredDock(.right) {
                        // toggleDockCollapsed is not a dispatcher verb, so it
                        // stays direct; tile_panes (with the collapsed-dock
                        // width override resolved here) routes through the shared
                        // layout-op runtime (OP_LOG 3d-2). `setCanvasMaximized`
                        // is omitted — this site never cleared canvas maximization.
                        workspace.workspaceLayout.toggleDockCollapsed(rightDock.id)
                        let collapsed = workspace.workspaceLayout.anchoredDock(.right)?.collapsed ?? false
                        let dockPaneId = geo.id
                        let cw = geo.config.collapsedWidth ?? 36
                        WindowLayoutRoute.applyAndSave(workspace)(
                            opTilePanes(setCanvasMaximized: nil,
                                        overridePane: collapsed ? (dockPaneId, cw) : nil))
                    }
                }) {
                    // Same right-edge convention as the per-group
                    // chevron: » when expanded (will collapse toward
                    // the right), « when collapsed (will expand back
                    // out).
                    SwiftUI.Text(dockCollapsed ? "\u{00AB}" : "\u{00BB}")
                        .font(.system(size: 18))
                        .foregroundColor(SwiftUI.Color(nsColor: workspace.theme.textButton))
                }
                .buttonStyle(.plain)
                .padding(.trailing, 4)
            }

            Button(action: {
                // OP_LOG 3d-2: route through the shared layout-op runtime,
                // saving the layout at once (row 396).
                WindowLayoutRoute.applyAndSave(workspace)(opHidePane(geo.kind))
            }) {
                SwiftUI.Text("\u{00D7}")
                    .font(.system(size: 12))
                    .foregroundColor(SwiftUI.Color(nsColor: workspace.theme.textButton))
            }
            .buttonStyle(.plain)
            .padding(.trailing, 4)
        }
        .frame(height: paneTitleBarHeight)
        .frame(maxWidth: .infinity)
        .background(SwiftUI.Color(nsColor: workspace.theme.titleBarBg))
        .gesture(paneDragGesture)
        .if(geo.config.doubleClickAction == .maximize) { view in
            view.onTapGesture(count: 2) {
                // The action's YAML, as the Window menu runs it, saving the
                // layout at once (row 396).
                PaneTitleBarRoute.toggleMaximize(apply: WindowLayoutRoute.applyAndSave(workspace))
            }
        }
    }

    private var paneDragGesture: some Gesture {
        DragGesture(minimumDistance: 1, coordinateSpace: .named("paneContainer"))
            .onChanged { value in
                if paneDrag == nil {
                    // Start drag: capture offset from pane origin
                    let offX = value.startLocation.x - geo.x
                    let offY = value.startLocation.y - geo.y
                    paneDrag = (geo.id, offX, offY)
                }
                if let drag = paneDrag {
                    let newX = value.location.x - drag.offX
                    let newY = value.location.y - drag.offY
                    // Deferred (OP_LOG 3d-2, mirrors the Rust drag deferral):
                    // this live pane-DRAG `setPanePosition` stays direct. The
                    // mid-gesture mutation interleaves snap detection/alignment
                    // in the SAME `panesMut` borrow (`detectSnaps`/`alignToSnaps`
                    // read and re-write the live pane), so routing each frame
                    // through the dispatcher (a fresh borrow per op) would risk
                    // behavior change. No-persist-on-drag is preserved (persist
                    // happens in `.onEnded` via `saveIfNeeded`).
                    workspace.workspaceLayout.panesMut { pl in
                        pl.setPanePosition(geo.id, x: newX, y: newY)
                        let preview = pl.detectSnaps(dragged: geo.id,
                                                      viewportW: pl.viewportWidth,
                                                      viewportH: pl.viewportHeight)
                        if !preview.isEmpty {
                            pl.alignToSnaps(geo.id, snaps: preview,
                                           viewportW: pl.viewportWidth,
                                           viewportH: pl.viewportHeight)
                        }
                        snapPreview = preview
                    }
                }
            }
            .onEnded { _ in
                if paneDrag != nil {
                    let preview = snapPreview
                    if !preview.isEmpty {
                        workspace.workspaceLayout.panesMut { pl in
                            pl.applySnaps(geo.id, newSnaps: preview,
                                         viewportW: pl.viewportWidth,
                                         viewportH: pl.viewportHeight)
                        }
                    }
                    snapPreview = []
                    paneDrag = nil
                    workspace.workspaceLayout.saveIfNeeded()
                }
            }
    }

    private var edgeHandles: some View {
        let es = paneEdgeHandleSize
        return ZStack {
            // Left edge (full height)
            edgeHandle(edge: .left,
                       x: 0, y: 0,
                       w: es, h: geo.height)
            // Right edge (full height)
            edgeHandle(edge: .right,
                       x: geo.width - es, y: 0,
                       w: es, h: geo.height)
            // Top edge (inset to avoid overlapping left/right)
            edgeHandle(edge: .top,
                       x: es, y: 0,
                       w: geo.width - 2 * es, h: es)
            // Bottom edge (inset to avoid overlapping left/right)
            edgeHandle(edge: .bottom,
                       x: es, y: geo.height - es,
                       w: geo.width - 2 * es, h: es)
        }
    }

    private func edgeHandle(edge: EdgeSide, x: Double, y: Double,
                            w: Double, h: Double) -> some View {
        let isVerticalEdge = (edge == .top || edge == .bottom)
        return CursorArea(cursor: isVerticalEdge ? .resizeUpDown : .resizeLeftRight)
            .frame(width: w, height: h)
            .contentShape(Rectangle())
            .position(x: x + w / 2, y: y + h / 2)
            .gesture(
                DragGesture(minimumDistance: 1, coordinateSpace: .named("paneContainer"))
                    .onChanged { value in
                        // Capture initial geometry on first call
                        if edgeResize == nil {
                            workspace.workspaceLayout.panesMut { pl in
                                guard let p = pl.pane(geo.id) else { return }
                                edgeResize = (geo.id, edge, p.x, p.y, p.width, p.height)
                            }
                        }
                        guard let start = edgeResize else { return }
                        let dx = Double(value.translation.width)
                        let dy = Double(value.translation.height)
                        var snappedAt: Double? = nil
                        workspace.workspaceLayout.panesMut { pl in
                            let minW = pl.pane(geo.id)?.config.minWidth ?? 200
                            let minH = pl.pane(geo.id)?.config.minHeight ?? 200
                            // Compute raw (unsnapped) edge position
                            switch edge {
                            case .right:
                                let rawW = max(start.startW + dx, minW)
                                let rawRight = start.startX + rawW
                                let snapped = Self.findEdgeSnap(pl: pl, paneId: geo.id, edge: edge, coord: rawRight)
                                snappedAt = snapped
                                let finalW = (snapped ?? rawRight) - start.startX
                                pl.paneMut(geo.id) { pp in pp.width = max(finalW, minW) }
                            case .left:
                                let rawX = start.startX + dx
                                let snapped = Self.findEdgeSnap(pl: pl, paneId: geo.id, edge: edge, coord: rawX)
                                snappedAt = snapped
                                let finalX = snapped ?? rawX
                                let finalW = max(start.startX + start.startW - finalX, minW)
                                let clampedX = start.startX + start.startW - finalW
                                pl.paneMut(geo.id) { pp in pp.x = clampedX; pp.width = finalW }
                            case .bottom:
                                let rawH = max(start.startH + dy, minH)
                                let rawBottom = start.startY + rawH
                                let snapped = Self.findEdgeSnap(pl: pl, paneId: geo.id, edge: edge, coord: rawBottom)
                                snappedAt = snapped
                                let finalH = (snapped ?? rawBottom) - start.startY
                                pl.paneMut(geo.id) { pp in pp.height = max(finalH, minH) }
                            case .top:
                                let rawY = start.startY + dy
                                let snapped = Self.findEdgeSnap(pl: pl, paneId: geo.id, edge: edge, coord: rawY)
                                snappedAt = snapped
                                let finalY = snapped ?? rawY
                                let finalH = max(start.startY + start.startH - finalY, minH)
                                let clampedY = start.startY + start.startH - finalH
                                pl.paneMut(geo.id) { pp in pp.y = clampedY; pp.height = finalH }
                            }
                        }
                        edgeSnappedCoord = snappedAt
                    }
                    .onEnded { _ in
                        edgeResize = nil
                        edgeSnappedCoord = nil
                        workspace.workspaceLayout.saveIfNeeded()
                    }
            )
    }

    /// Find a snap target for a specific edge coordinate. Returns the snap
    /// coordinate if within snap distance, or nil if no snap found.
    static func findEdgeSnap(pl: PaneLayout, paneId: PaneId, edge: EdgeSide, coord: Double) -> Double? {
        let dist = snapDistance
        let vw = pl.viewportWidth
        let vh = pl.viewportHeight

        // Check window edges
        let windowCoord: Double
        switch edge {
        case .left: windowCoord = 0
        case .right: windowCoord = vw
        case .top: windowCoord = 0
        case .bottom: windowCoord = vh
        }
        if abs(coord - windowCoord) <= dist { return windowCoord }

        // Check other pane edges
        for other in pl.panes {
            if other.id == paneId { continue }
            let otherCoord: Double
            switch edge {
            case .right: otherCoord = other.x           // snap right edge to other's left
            case .left: otherCoord = other.x + other.width  // snap left edge to other's right
            case .bottom: otherCoord = other.y
            case .top: otherCoord = other.y + other.height
            }
            if abs(coord - otherCoord) <= dist { return otherCoord }
        }

        return nil
    }
}

// ---------------------------------------------------------------------------
// Conditional modifier helper
// ---------------------------------------------------------------------------

extension View {
    @ViewBuilder
    func `if`<Transform: View>(_ condition: Bool, transform: (Self) -> Transform) -> some View {
        if condition {
            transform(self)
        } else {
            self
        }
    }
}
