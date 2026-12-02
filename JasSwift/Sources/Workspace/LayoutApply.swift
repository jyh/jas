/// The single LAYOUT-op dispatcher — `layoutApply` (OP_LOG.md §12, Fork 5,
/// Increment 3d-2). The layout analogue of `Document` op-apply.
///
/// PROMOTED from the cross-language test harness (`applyWorkspaceOp` in
/// `Tests/CrossLanguageTests.swift`) into a RUNTIME module so production layout
/// mutations and the test harness share ONE dispatcher and ONE per-verb
/// mutation body. The harness shim now delegates here, and the production
/// layout-mutation sites (menu / dock-panel / the per-panel hamburger menus /
/// toolbar) build a resolved op dictionary and call `layoutApply` instead of
/// calling `WorkspaceLayout.<method>` directly. The mutation is byte-identical
/// to the pre-3d-2 direct call (same args, now serialized -> dispatched ->
/// parsed).
///
/// LAYOUT STAYS NON-UNDOABLE (OP_LOG.md §12, Option B): there is NO layout
/// journal, NO layout undo, and NO checkpoint-equivalence gate (that is Option
/// C, deliberately NOT done). `layoutApply` is purely the shared parse -> apply
/// envelope; the per-verb `WorkspaceLayout` mutators already call `bump()`
/// internally (the dirty signal), which the caller's save/`saveIfNeeded` path
/// reads via `needsSave()` to persist — unchanged.
///
/// Production input must never crash, so every param read is HARDENED: numbers
/// resolve via `intOf`/`doubleOf` (missing/garbage -> 0); a missing REQUIRED
/// string (the verb name, a panel/pane `kind`) returns/skips rather than
/// force-unwrapping; a malformed op skips. The harness fixtures (which always
/// carry well-formed params) replay byte-identically.

import Foundation

// MARK: - Kind parse / serialize (complete over all 14 PanelKinds)

/// Parse a panel-kind string to its `PanelKind`. Complete over all 16 kinds; an
/// unknown/garbage string falls back to `.layers` so a malformed op never
/// crashes. (The pre-3d-2 harness shim had a 4-kind subset; the runtime
/// dispatcher needs the full set because the production `show_panel` handler
/// covers every `PanelKind`.)
func layoutParsePanelKind(_ s: String) -> PanelKind {
    switch s {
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
    default: return .layers
    }
}

/// The dock groups of layout `name` in the bundle's `default_layouts`, as
/// `(short panel ids, active index)` in the layout's order: THE ONE STRICT
/// READER of a layout's groups (row 160), the twin of Rust's
/// `layout_apply::spec_dock_groups`, and what `WorkspaceLayout.named` reads.
/// `nil`, never a repair: no such layout, a group with no panels, a panel id
/// the bundle does not declare (`<id>_panel_content`) or no `PanelKind` names,
/// an `active` that is not an index into its group, or no groups at all.
func specDockGroups(_ data: [String: Any], _ name: String) -> [(panels: [String], active: Int)]? {
    guard let layouts = data["default_layouts"] as? [String: Any],
          let layout = layouts[name] as? [String: Any],
          let dock = layout["dock"] as? [String: Any],
          let main = dock["dock_main"] as? [String: Any],
          let groups = main["groups"] as? [Any],
          let panels = data["panels"] as? [String: Any] else { return nil }
    var out: [(panels: [String], active: Int)] = []
    for g in groups {
        guard let g = g as? [String: Any], let shorts = g["panels"] as? [Any] else { return nil }
        var ids: [String] = []
        for s in shorts {
            guard let short = s as? String, panels["\(short)_panel_content"] != nil else { return nil }
            // layoutParsePanelKind falls back to .layers, so the round trip is
            // what refuses an id no PanelKind names.
            guard layoutPanelKindStr(layoutParsePanelKind(short)) == short else { return nil }
            ids.append(short)
        }
        if ids.isEmpty { return nil }
        var active = 0
        if let a = g["active"] {
            // JSONSerialization hands a JSON integer back as an NSNumber; a
            // Bool is an NSNumber too, so it is refused by its own type.
            guard let n = a as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID(),
                  n.doubleValue == Double(n.intValue), (0..<ids.count).contains(n.intValue) else { return nil }
            active = n.intValue
        }
        out.append((ids, active))
    }
    return out.isEmpty ? nil : out
}

/// Serialize a `PanelKind` to its canonical lowercase op string (the inverse of
/// `layoutParsePanelKind`). Production `show_panel` sites use this to build the
/// op dictionary, so the round-trip is lossless across all 16 kinds.
public func layoutPanelKindStr(_ k: PanelKind) -> String {
    switch k {
    case .layers: return "layers"
    case .color: return "color"
    case .swatches: return "swatches"
    case .stroke: return "stroke"
    case .properties: return "properties"
    case .character: return "character"
    case .paragraph: return "paragraph"
    case .artboards: return "artboards"
    case .align: return "align"
    case .boolean: return "boolean"
    case .opacity: return "opacity"
    case .magicWand: return "magic_wand"
    case .symbols: return "symbols"
    case .brushes: return "brushes"
    case .gradient: return "gradient"
    case .concepts: return "concepts"
    }
}

/// Parse a pane-kind string to its `PaneKind`. Unknown falls back to `.canvas`.
func layoutParsePaneKind(_ s: String) -> PaneKind {
    switch s {
    case "toolbar": return .toolbar
    case "dock": return .dock
    default: return .canvas
    }
}

/// Serialize a `PaneKind` to its canonical op string (inverse of
/// `layoutParsePaneKind`).
public func layoutPaneKindStr(_ k: PaneKind) -> String {
    switch k {
    case .toolbar: return "toolbar"
    case .canvas: return "canvas"
    case .dock: return "dock"
    }
}

// MARK: - Op builders (production -> dispatcher)
//
// Production layout-mutation sites build their op via these typed constructors
// and pass the result to `layoutApply`, so the op SHAPE for each verb lives in
// exactly one place (alongside the parser above) and a shape drift between the
// producer and the consumer is impossible. Each builder mirrors the field names
// the matching `layoutApply` arm reads.

/// `{op:"close_panel", dock_id, group_idx, panel_idx}`.
public func opClosePanel(_ addr: PanelAddr) -> [String: Any] {
    ["op": "close_panel",
     "dock_id": addr.group.dockId.value,
     "group_idx": addr.group.groupIdx,
     "panel_idx": addr.panelIdx]
}

/// `{op:"set_active_panel", dock_id, group_idx, panel_idx}`.
public func opSetActivePanel(_ addr: PanelAddr) -> [String: Any] {
    ["op": "set_active_panel",
     "dock_id": addr.group.dockId.value,
     "group_idx": addr.group.groupIdx,
     "panel_idx": addr.panelIdx]
}

/// `{op:"show_panel", kind}`.
public func opShowPanel(_ kind: PanelKind) -> [String: Any] {
    ["op": "show_panel", "kind": layoutPanelKindStr(kind)]
}

/// `{op:"toggle_panel", kind}`: close the panel if on screen, else reveal it.
/// The Window menu takes this op from its action's YAML (row 386); the tests
/// build it here.
public func opTogglePanel(_ kind: PanelKind) -> [String: Any] {
    ["op": "toggle_panel", "kind": layoutPanelKindStr(kind)]
}

/// `{op:"toggle_group_collapsed", dock_id, group_idx}`.
public func opToggleGroupCollapsed(_ addr: GroupAddr) -> [String: Any] {
    ["op": "toggle_group_collapsed",
     "dock_id": addr.dockId.value,
     "group_idx": addr.groupIdx]
}

/// `{op:"reorder_panel", dock_id, group_idx, from, to}`.
public func opReorderPanel(_ group: GroupAddr, from: Int, to: Int) -> [String: Any] {
    ["op": "reorder_panel",
     "dock_id": group.dockId.value,
     "group_idx": group.groupIdx,
     "from": from,
     "to": to]
}

/// `{op:"move_panel_to_group", from_*, to_*}`.
public func opMovePanelToGroup(_ from: PanelAddr, to: GroupAddr, at index: Int? = nil) -> [String: Any] {
    var op: [String: Any] = ["op": "move_panel_to_group",
     "from_dock_id": from.group.dockId.value,
     "from_group_idx": from.group.groupIdx,
     "from_panel_idx": from.panelIdx,
     "to_dock_id": to.dockId.value,
     "to_group_idx": to.groupIdx]
    if let index { op["to_index"] = index }
    return op
}

/// `{op:"redock", dock_id}`.
public func opRedock(_ id: DockId) -> [String: Any] {
    ["op": "redock", "dock_id": id.value]
}

/// `{op:"hide_pane", kind}`.
public func opHidePane(_ kind: PaneKind) -> [String: Any] {
    ["op": "hide_pane", "kind": layoutPaneKindStr(kind)]
}

/// `{op:"show_pane", kind}`.
public func opShowPane(_ kind: PaneKind) -> [String: Any] {
    ["op": "show_pane", "kind": layoutPaneKindStr(kind)]
}

/// `{op:"toggle_pane", kind}`: hide the pane if visible, else show it.
/// The Window menu takes this op from its action's YAML (row 386); the tests
/// build it here.
public func opTogglePane(_ kind: PaneKind) -> [String: Any] {
    ["op": "toggle_pane", "kind": layoutPaneKindStr(kind)]
}

/// `{op:"bring_pane_to_front", pane_id}`.
public func opBringPaneToFront(_ id: PaneId) -> [String: Any] {
    ["op": "bring_pane_to_front", "pane_id": id.value]
}

/// `{op:"toggle_canvas_maximized"}` — no params (the verb is a pure toggle of
/// `PaneLayout.canvasMaximized`).
public func opToggleCanvasMaximized() -> [String: Any] {
    ["op": "toggle_canvas_maximized"]
}

/// `{op:"tile_panes", [set_canvas_maximized], [override_pane_id, override_width]}`.
/// `setCanvasMaximized` is opt-in: when `nil` the field is omitted and the
/// dispatcher leaves `canvasMaximized` untouched (the plain Swift menu/corpus
/// path — Swift's pre-3d-2 menu Tile did NOT clear canvas maximization, so
/// omitting the field preserves that exact behavior). `overridePane` is the
/// collapsed-dock fixed-width override the dock title-bar collapse handler
/// supplies (`nil` for the plain path).
public func opTilePanes(setCanvasMaximized: Bool?,
                        overridePane: (PaneId, Double)?) -> [String: Any] {
    var v: [String: Any] = ["op": "tile_panes"]
    if let b = setCanvasMaximized {
        v["set_canvas_maximized"] = b
    }
    if let (pid, w) = overridePane {
        v["override_pane_id"] = pid.value
        v["override_width"] = w
    }
    return v
}

// MARK: - Hardened readers
//
// A malformed production payload never crashes. A missing/wrong-typed numeric
// field reads as 0, mirroring the document op-apply discipline (the harness
// fixtures always carry well-formed params, so they replay byte-identically).
// JSONSerialization yields `NSNumber`, while op-builders write native
// `Int`/`Double`; both coerce here.

@inline(__always)
private func intOf(_ op: [String: Any], _ key: String) -> Int {
    if let n = op[key] as? Int { return n }
    if let n = op[key] as? NSNumber { return n.intValue }
    // saturatingInt (risk R9). Rust's twin is `as_u64().unwrap_or(0) as usize`,
    // which yields 0 for a FRACTIONAL JSON number where this truncates; on
    // Darwin the NSNumber branch above wins for every Double, so the difference
    // is latent. Banked in transcripts/CORPUS_CENSUS.md §7.1.
    if let d = op[key] as? Double { return saturatingInt(d) }
    return 0
}

@inline(__always)
private func doubleOf(_ op: [String: Any], _ key: String) -> Double {
    if let d = op[key] as? Double { return d }
    if let n = op[key] as? NSNumber { return n.doubleValue }
    if let i = op[key] as? Int { return Double(i) }
    return 0.0
}

@inline(__always)
private func boolOf(_ op: [String: Any], _ key: String) -> Bool? {
    if let b = op[key] as? Bool { return b }
    if let n = op[key] as? NSNumber { return n.boolValue }
    return nil
}

@inline(__always)
private func stringOf(_ op: [String: Any], _ key: String) -> String? {
    op[key] as? String
}

/// Parse a dock-edge string (`left` / `right` / `bottom`). Unknown or absent
/// is `nil`, so `snap_to_edge` skips rather than guess an edge (Rust's
/// `layout_apply::parse_dock_edge`).
func layoutParseDockEdge(_ s: String?) -> DockEdge? {
    switch s {
    case "left": return .left
    case "right": return .right
    case "bottom": return .bottom
    default: return nil
    }
}

/// A detach that carries the drop's viewport (`viewport_w`, `viewport_h`)
/// snaps the new dock to the edge it was dropped near, in the same op
/// (`isNearEdge`, then `snapToEdge`); Rust's
/// `layout_apply::snap_if_dropped_near_an_edge`. With no viewport, or away
/// from every edge, the dock floats.
private func snapIfDroppedNearAnEdge(_ layout: inout WorkspaceLayout, _ op: [String: Any], _ fid: DockId?) {
    guard let fid, op["viewport_w"] != nil, op["viewport_h"] != nil else { return }
    if let edge = WorkspaceLayout.isNearEdge(x: doubleOf(op, "x"), y: doubleOf(op, "y"),
                                             viewportW: doubleOf(op, "viewport_w"),
                                             viewportH: doubleOf(op, "viewport_h")) {
        layout.snapToEdge(fid, edge: edge)
    }
}

// MARK: - The dispatcher

/// Apply one primitive LAYOUT op to `layout`. The SINGLE per-verb mutation body
/// shared by production and the cross-language harness. Hardened: an unknown
/// verb or a missing required `kind`/`op` string SKIPS (no crash, no mutation).
public func layoutApply(_ layout: inout WorkspaceLayout, _ op: [String: Any]) {
    guard let name = stringOf(op, "op") else { return } // malformed op envelope: skip
    switch name {
    // ---- Panel / dock operations (mutate WorkspaceLayout directly) ----
    case "toggle_group_collapsed":
        layout.toggleGroupCollapsed(GroupAddr(
            dockId: DockId(intOf(op, "dock_id")),
            groupIdx: intOf(op, "group_idx")))

    case "set_active_panel":
        layout.setActivePanel(PanelAddr(
            group: GroupAddr(
                dockId: DockId(intOf(op, "dock_id")),
                groupIdx: intOf(op, "group_idx")),
            panelIdx: intOf(op, "panel_idx")))

    case "close_panel":
        layout.closePanel(PanelAddr(
            group: GroupAddr(
                dockId: DockId(intOf(op, "dock_id")),
                groupIdx: intOf(op, "group_idx")),
            panelIdx: intOf(op, "panel_idx")))

    case "show_panel":
        guard let s = stringOf(op, "kind") else { return } // required field missing: skip
        layout.showPanel(layoutParsePanelKind(s))

    // Window > <panel>: hide the panel if it is ON SCREEN (close_panel), else
    // reveal it (raise a background tab, or append it to the last group of the
    // main dock). Routed on `panelOnScreen`, NOT on group membership: a
    // background tab is a member drawn nowhere, and closing it deleted the
    // panel the artist asked to see.
    case "toggle_panel":
        guard let s = stringOf(op, "kind") else { return } // required field missing: skip
        let kind = layoutParsePanelKind(s)
        if layout.panelOnScreen(kind) {
            if let addr = layoutFindPanel(layout, kind) { layout.closePanel(addr) }
        } else {
            layout.revealPanel(kind)
        }

    case "reorder_panel":
        layout.reorderPanel(
            GroupAddr(
                dockId: DockId(intOf(op, "dock_id")),
                groupIdx: intOf(op, "group_idx")),
            from: intOf(op, "from"),
            to: intOf(op, "to"))

    case "move_panel_to_group":
        layout.movePanelToGroup(
            PanelAddr(
                group: GroupAddr(
                    dockId: DockId(intOf(op, "from_dock_id")),
                    groupIdx: intOf(op, "from_group_idx")),
                panelIdx: intOf(op, "from_panel_idx")),
            to: GroupAddr(
                dockId: DockId(intOf(op, "to_dock_id")),
                groupIdx: intOf(op, "to_group_idx")),
            // Optional; absent or negative appends (Rust: `as_u64` is None).
            at: op["to_index"] == nil ? nil : { let i = intOf(op, "to_index"); return i >= 0 ? i : nil }())

    case "detach_group":
        let fid = layout.detachGroup(
            GroupAddr(
                dockId: DockId(intOf(op, "dock_id")),
                groupIdx: intOf(op, "group_idx")),
            x: doubleOf(op, "x"),
            y: doubleOf(op, "y"))
        snapIfDroppedNearAnEdge(&layout, op, fid)

    case "redock":
        layout.redock(DockId(intOf(op, "dock_id")))

    // ---- Floating docks (the floating-panels node: one verb per
    // `WorkspaceLayout` method a shell drives, so no shell forks the law) ----
    case "detach_panel":
        let fid = layout.detachPanel(
            PanelAddr(
                group: GroupAddr(
                    dockId: DockId(intOf(op, "dock_id")),
                    groupIdx: intOf(op, "group_idx")),
                panelIdx: intOf(op, "panel_idx")),
            x: doubleOf(op, "x"),
            y: doubleOf(op, "y"))
        snapIfDroppedNearAnEdge(&layout, op, fid)

    case "set_floating_position":
        layout.setFloatingPosition(DockId(intOf(op, "dock_id")),
                                   x: doubleOf(op, "x"), y: doubleOf(op, "y"))

    case "bring_to_front":
        layout.bringToFront(DockId(intOf(op, "dock_id")))

    case "snap_to_edge":
        // Unknown or missing edge SKIPS, as the Rust twin does.
        guard let edge = layoutParseDockEdge(stringOf(op, "edge")) else { return }
        layout.snapToEdge(DockId(intOf(op, "dock_id")), edge: edge)

    case "clamp_floating_docks":
        layout.clampFloatingDocks(viewportW: doubleOf(op, "viewport_w"),
                                  viewportH: doubleOf(op, "viewport_h"))

    // ---- Pane operations (mutate the inner PaneLayout) ----
    // `panesMut` is itself the `if let Some(pl) = pane_layout` guard: it
    // mutates (and bumps) only when a pane layout exists, matching the
    // production handlers and the Rust `pane_layout.as_mut()` early-return.
    case "set_pane_position":
        layout.panesMut { pl in
            pl.setPanePosition(PaneId(intOf(op, "pane_id")),
                               x: doubleOf(op, "x"),
                               y: doubleOf(op, "y"))
        }

    case "tile_panes":
        layout.panesMut { pl in
            // The menu "Tile" handler clears canvas maximization before tiling;
            // it is opt-in via the explicit `set_canvas_maximized` bool param so
            // the bare-`{"op":"tile_panes"}` fixture path is unchanged.
            if let b = boolOf(op, "set_canvas_maximized") {
                pl.canvasMaximized = b
            }
            // Optional override: a collapsed dock is tiled at a fixed width.
            // Absent in the fixture (which tiles with `collapsedOverride: nil`);
            // present only from the menu handler when the right dock is collapsed.
            let override_: (PaneId, Double)?
            if op["override_pane_id"] != nil, op["override_width"] != nil {
                override_ = (PaneId(intOf(op, "override_pane_id")),
                             doubleOf(op, "override_width"))
            } else {
                override_ = nil
            }
            pl.tilePanes(collapsedOverride: override_)
        }

    case "toggle_canvas_maximized":
        layout.panesMut { pl in
            pl.toggleCanvasMaximized()
        }

    // The dock at an edge, collapsed to its icon strip or expanded
    // (collapse_dock / expand_dock / toggle_dock_collapse). `set` is
    // idempotent; `toggle` flips. No anchored dock there: nothing to act on.
    case "set_dock_collapsed", "toggle_dock_collapsed":
        guard let edge = layoutParseDockEdge(stringOf(op, "edge")) else { return } // required field missing or unknown: skip
        let value = boolOf(op, "value")
        if name == "set_dock_collapsed" && value == nil { return } // required field missing: skip
        guard let dock = layout.anchoredDock(edge) else { return }
        if value.map({ $0 != dock.collapsed }) ?? true {
            layout.toggleDockCollapsed(dock.id)
        }

    // The YAML's `set_canvas_maximized` (maximize_canvas / restore_canvas):
    // idempotent, unlike the toggle, so a second Maximize stays maximized.
    case "set_canvas_maximized":
        guard let b = boolOf(op, "value") else { return } // required field missing: skip
        layout.panesMut { pl in
            pl.canvasMaximized = b
        }

    // The Window menu's Toolbar / Panels item: hide the pane if it is
    // visible, else show it (the rule both native menu routes applied).
    case "toggle_pane":
        guard let s = stringOf(op, "kind") else { return } // required field missing: skip
        let kind = layoutParsePaneKind(s)
        layout.panesMut { pl in
            if pl.isPaneVisible(kind) { pl.hidePane(kind) } else { pl.showPane(kind) }
        }

    case "resize_pane":
        // Row 312: a pane by `kind` (what a shell holds) or by `pane_id`; an op
        // naming neither SKIPS, never resizing pane 0 (the toolbar) by a missing
        // number. An absent `height` keeps the pane's own. Twin of Rust.
        guard let pl0 = layout.paneLayout else { return }
        let id: PaneId
        if let s = stringOf(op, "kind") {
            guard let p = pl0.paneByKind(layoutParsePaneKind(s)) else { return }
            id = p.id
        } else if op["pane_id"] is Int || op["pane_id"] is NSNumber {
            id = PaneId(intOf(op, "pane_id"))
        } else {
            return // required field missing: skip
        }
        let hasHeight = op["height"] is Double || op["height"] is NSNumber || op["height"] is Int
        guard let height = hasHeight ? doubleOf(op, "height") : pl0.pane(id)?.height else { return }
        layout.panesMut { pl in
            pl.resizePane(id, width: doubleOf(op, "width"), height: height)
        }

    case "hide_pane":
        guard let s = stringOf(op, "kind") else { return } // required field missing: skip
        layout.panesMut { pl in
            pl.hidePane(layoutParsePaneKind(s))
        }

    case "show_pane":
        guard let s = stringOf(op, "kind") else { return } // required field missing: skip
        layout.panesMut { pl in
            pl.showPane(layoutParsePaneKind(s))
        }

    case "bring_pane_to_front":
        layout.panesMut { pl in
            pl.bringPaneToFront(PaneId(intOf(op, "pane_id")))
        }

    // Unknown verb: skip rather than crash (a malformed / forward-compat op
    // must not crash production; the corpus only ever sends known verbs).
    default:
        break
    }
}

/// The first group (anchored docks, then floating) holding `kind`, as Rust's
/// `clipboard::find_panel` searches.
func layoutFindPanel(_ layout: WorkspaceLayout, _ kind: PanelKind) -> PanelAddr? {
    for (_, dock) in layout.anchored {
        for (gi, group) in dock.groups.enumerated() {
            if let pi = group.panels.firstIndex(of: kind) {
                return PanelAddr(group: GroupAddr(dockId: dock.id, groupIdx: gi), panelIdx: pi)
            }
        }
    }
    for fd in layout.floating {
        for (gi, group) in fd.dock.groups.enumerated() {
            if let pi = group.panels.firstIndex(of: kind) {
                return PanelAddr(group: GroupAddr(dockId: fd.dock.id, groupIdx: gi), panelIdx: pi)
            }
        }
    }
    return nil
}
