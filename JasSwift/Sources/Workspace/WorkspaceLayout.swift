/// Dock and panel infrastructure.
///
/// A `WorkspaceLayout` manages multiple docks: anchored docks snapped to screen
/// edges and floating docks at arbitrary positions. Each `Dock` contains a
/// vertical list of `PanelGroup`s. Each group has tabbed `PanelKind`
/// entries, one of which is active at a time.
///
/// This file contains only pure data types and state operations — no
/// rendering code.

import Foundation

// MARK: - Constants

public let minDockWidth: Double = 150.0
public let maxDockWidth: Double = 500.0
public let minGroupHeight: Double = 40.0
public let minCanvasWidth: Double = 200.0
public let defaultDockWidth: Double = 240.0
public let defaultFloatingWidth: Double = 220.0
public let snapDistance: Double = 20.0
public let defaultLayoutName = "Default"
/// System workspace name — the always-active working copy.
public let workspaceLayoutName = "Workspace"

/// Current layout format version. Saved layouts with a different version
/// are rejected and replaced with the default layout.
public let layoutVersion: Int = 3

// MARK: - Core Types

public struct DockId: Hashable, Codable {
    public let value: Int
    public init(_ value: Int) { self.value = value }
}

public enum DockEdge: Hashable, Codable {
    case left, right, bottom
}

public enum PanelKind: Hashable, Codable {
    case layers, color, swatches, stroke, properties, character, paragraph, artboards, align, boolean, opacity, magicWand, symbols, brushes, gradient, concepts

    /// All panel kinds that seed the legacy native Window-menu list
    /// (`panelMenuItems`). Brushes, Gradient, and Concepts are deliberately
    /// omitted: each is a toggle-only panel that is NOT part of the default
    /// layout and is surfaced solely through the YAML menubar's Window entry,
    /// so none of them needs to seed the default all-panels iteration.
    /// (Mirrors the Rust `PanelKind::ALL` and OCaml `all_panel_kinds`, which
    /// likewise exclude the toggle-only panels.)
    public static let all: [PanelKind] = [
        .layers, .color, .swatches, .stroke, .properties,
        .character, .paragraph, .artboards, .align, .boolean, .opacity,
        .magicWand, .symbols,
    ]
}

/// Color panel mode (not persisted).
public enum ColorPanelMode: String {
    case grayscale, hsb, rgb, cmyk, webSafeRgb

    public var label: String {
        switch self {
        case .grayscale: return "Grayscale"
        case .hsb: return "HSB"
        case .rgb: return "RGB"
        case .cmyk: return "CMYK"
        case .webSafeRgb: return "Web Safe RGB"
        }
    }

    /// The menu command for this mode, in the YAML param-folded form
    /// the generic menu builder produces: the shared `set_color_panel_mode`
    /// action with the mode value appended (`set_color_panel_mode:rgb`).
    /// The five mode rows share one YAML action, so the value suffix is
    /// what distinguishes them. Value spelling is snake_case to match the
    /// YAML `params.mode` enum (`web_safe_rgb`).
    public var command: String {
        let value: String
        switch self {
        case .grayscale: value = "grayscale"
        case .hsb: value = "hsb"
        case .rgb: value = "rgb"
        case .cmyk: value = "cmyk"
        case .webSafeRgb: value = "web_safe_rgb"
        }
        return "set_color_panel_mode:" + value
    }

    /// Recover the mode a menu command targets. Mode rows arrive
    /// param-folded from the generic builder as
    /// `set_color_panel_mode:<value>`; split the value back off.
    public static func fromCommand(_ cmd: String) -> ColorPanelMode? {
        let prefix = "set_color_panel_mode:"
        guard cmd.hasPrefix(prefix) else { return nil }
        switch String(cmd.dropFirst(prefix.count)) {
        case "grayscale": return .grayscale
        case "hsb": return .hsb
        case "rgb": return .rgb
        case "cmyk": return .cmyk
        case "web_safe_rgb": return .webSafeRgb
        default: return nil
        }
    }

    public static let all: [ColorPanelMode] = [.grayscale, .hsb, .rgb, .cmyk, .webSafeRgb]
}

public struct PanelGroup: Codable {
    public var panels: [PanelKind]
    public var active: Int
    public var collapsed: Bool
    public var height: Double?

    public init(panels: [PanelKind]) {
        self.panels = panels
        self.active = 0
        self.collapsed = false
        self.height = nil
    }

    public init(panels: [PanelKind], active: Int, collapsed: Bool, height: Double?) {
        self.panels = panels
        self.active = active
        self.collapsed = collapsed
        self.height = height
    }

    public func activePanel() -> PanelKind? {
        guard active < panels.count else { return nil }
        return panels[active]
    }
}

public struct Dock: Codable {
    public var id: DockId
    public var groups: [PanelGroup]
    public var collapsed: Bool
    public var autoHide: Bool
    public var width: Double
    public var minWidth: Double

    init(id: DockId, groups: [PanelGroup], width: Double) {
        self.id = id
        self.groups = groups
        self.collapsed = false
        self.autoHide = false
        self.width = width
        self.minWidth = minDockWidth
    }

    /// Reconstruct a Dock from all fields (for test JSON deserialization).
    public static func fromParts(
        id: DockId, groups: [PanelGroup], collapsed: Bool,
        autoHide: Bool, width: Double, minWidth: Double
    ) -> Dock {
        var d = Dock(id: id, groups: groups, width: width)
        d.collapsed = collapsed
        d.autoHide = autoHide
        d.minWidth = minWidth
        return d
    }
}

public struct FloatingDock: Codable {
    public var dock: Dock
    public var x: Double
    public var y: Double
}

// MARK: - Addressing

public struct GroupAddr: Equatable, Codable {
    public var dockId: DockId
    public var groupIdx: Int

    public init(dockId: DockId, groupIdx: Int) {
        self.dockId = dockId
        self.groupIdx = groupIdx
    }
}

public struct PanelAddr: Equatable, Codable {
    public var group: GroupAddr
    public var panelIdx: Int

    public init(group: GroupAddr, panelIdx: Int) {
        self.group = group
        self.panelIdx = panelIdx
    }
}

// MARK: - Drag State Types

public enum DragPayload: Equatable {
    case group(GroupAddr)
    case panel(PanelAddr)
}

public enum DropTarget: Equatable {
    case groupSlot(dockId: DockId, groupIdx: Int)
    case tabBar(group: GroupAddr, index: Int)
    case edge(DockEdge)
}

// MARK: - AppConfig

public struct AppConfig: Codable {
    public var activeLayout: String
    public var savedLayouts: [String]
    public var activeAppearance: String

    public static let storageKey = "jas_app_config"

    public init() {
        self.activeLayout = defaultLayoutName
        self.savedLayouts = [defaultLayoutName]
        self.activeAppearance = defaultAppearanceName
    }

    public init(activeLayout: String, savedLayouts: [String], activeAppearance: String = defaultAppearanceName) {
        self.activeLayout = activeLayout
        self.savedLayouts = savedLayouts
        self.activeAppearance = activeAppearance
    }

    public func toJson() -> String? {
        guard let data = try? JSONEncoder().encode(self) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    public static func fromJson(_ json: String) -> AppConfig {
        guard let data = json.data(using: .utf8),
              let config = try? JSONDecoder().decode(AppConfig.self, from: data) else {
            return AppConfig()
        }
        return config
    }

    public mutating func registerLayout(_ name: String) {
        if !savedLayouts.contains(name) {
            savedLayouts.append(name)
        }
    }

    public func save() {
        if let json = toJson() {
            UserDefaults.standard.set(json, forKey: AppConfig.storageKey)
        }
    }

    public static func load() -> AppConfig {
        guard let json = UserDefaults.standard.string(forKey: AppConfig.storageKey) else {
            return AppConfig()
        }
        return fromJson(json)
    }
}

// MARK: - WorkspaceLayout

public struct WorkspaceLayout: Codable {
    public var version: Int
    public var name: String
    public var anchored: [(DockEdge, Dock)]
    public var floating: [FloatingDock]
    public var hiddenPanels: [PanelKind]
    public var zOrder: [DockId]
    public var focusedPanel: PanelAddr?
    /// Active appearance name (e.g. "dark_gray", "light_gray").
    public var appearance: String
    public var paneLayout: PaneLayout?
    var nextId: Int
    /// Color panel mode (transient, not serialized).
    public var colorPanelMode: ColorPanelMode = .hsb
    /// Opacity panel state (transient, not serialized). See OPACITY.md.
    public var opacityPanel: OpacityPanelState = OpacityPanelState()
    // Generation tracking (not serialized)
    private var generation: UInt64 = 0
    private var savedGeneration: UInt64 = 0

    private enum CodingKeys: String, CodingKey {
        case version, name, anchored, floating, hiddenPanels, zOrder, focusedPanel, appearance, paneLayout, nextId
    }

    // Custom Codable for tuple array
    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        version = try container.decodeIfPresent(Int.self, forKey: .version) ?? 0
        name = try container.decode(String.self, forKey: .name)
        let anchoredPairs = try container.decode([AnchoredEntry].self, forKey: .anchored)
        anchored = anchoredPairs.map { ($0.edge, $0.dock) }
        floating = try container.decode([FloatingDock].self, forKey: .floating)
        hiddenPanels = try container.decode([PanelKind].self, forKey: .hiddenPanels)
        zOrder = try container.decode([DockId].self, forKey: .zOrder)
        focusedPanel = try container.decodeIfPresent(PanelAddr.self, forKey: .focusedPanel)
        appearance = try container.decodeIfPresent(String.self, forKey: .appearance) ?? "dark_gray"
        paneLayout = try container.decodeIfPresent(PaneLayout.self, forKey: .paneLayout)
        nextId = try container.decode(Int.self, forKey: .nextId)
        generation = 0
        savedGeneration = 0
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(version, forKey: .version)
        try container.encode(name, forKey: .name)
        let anchoredPairs = anchored.map { AnchoredEntry(edge: $0.0, dock: $0.1) }
        try container.encode(anchoredPairs, forKey: .anchored)
        try container.encode(floating, forKey: .floating)
        try container.encode(hiddenPanels, forKey: .hiddenPanels)
        try container.encode(zOrder, forKey: .zOrder)
        try container.encodeIfPresent(focusedPanel, forKey: .focusedPanel)
        try container.encode(appearance, forKey: .appearance)
        try container.encodeIfPresent(paneLayout, forKey: .paneLayout)
        try container.encode(nextId, forKey: .nextId)
    }

    private struct AnchoredEntry: Codable {
        let edge: DockEdge
        let dock: Dock
    }

    // MARK: - Construction

    public static func defaultLayout() -> WorkspaceLayout {
        named(defaultLayoutName)
    }

    /// The `Default` layout's dock groups, READ FROM THE SPEC
    /// (`default_layouts.yaml`, compiled into the bundle), never a hand copy
    /// (row 160: this used to list `[color, swatches] … [artboards, layers,
    /// symbols]` while the spec, and the Windows shell reading it, said
    /// `[color, swatches, brushes] … [artboards, layers]`). The twin of Rust's
    /// `WorkspaceLayout::spec_default_groups`; a defective bundle is a loud
    /// stop here, never a silently different dock.
    static func specDefaultGroups() -> [PanelGroup] {
        guard let ws = WorkspaceData.load() else {
            fatalError("workspace/workspace.json missing or malformed: the default dock is read from it")
        }
        guard let groups = specDockGroups(ws.data, defaultLayoutName) else {
            fatalError("default_layouts.yaml declares no readable \(defaultLayoutName) dock")
        }
        return groups.map { g in
            var group = PanelGroup(panels: g.panels.map(layoutParsePanelKind))
            group.active = g.active
            return group
        }
    }

    public static func named(_ name: String) -> WorkspaceLayout {
        WorkspaceLayout(
            version: layoutVersion,
            name: name,
            anchored: [(.right, Dock(id: DockId(0), groups: specDefaultGroups(), width: defaultDockWidth))],
            floating: [],
            hiddenPanels: [],
            zOrder: [],
            focusedPanel: nil,
            appearance: "dark_gray",
            paneLayout: nil,
            nextId: 1,
            generation: 0,
            savedGeneration: 0
        )
    }

    private init(version: Int, name: String, anchored: [(DockEdge, Dock)], floating: [FloatingDock],
                 hiddenPanels: [PanelKind], zOrder: [DockId], focusedPanel: PanelAddr?,
                 appearance: String, paneLayout: PaneLayout?, nextId: Int,
                 generation: UInt64, savedGeneration: UInt64) {
        self.version = version
        self.name = name
        self.anchored = anchored
        self.floating = floating
        self.hiddenPanels = hiddenPanels
        self.zOrder = zOrder
        self.focusedPanel = focusedPanel
        self.appearance = appearance
        self.paneLayout = paneLayout
        self.nextId = nextId
        self.generation = generation
        self.savedGeneration = savedGeneration
    }

    /// Return the next dock id counter (for test JSON serialization).
    public func getNextId() -> Int { nextId }

    /// Reconstruct a WorkspaceLayout from all fields (for test JSON deserialization).
    public static func fromParts(
        version: Int,
        name: String,
        anchored: [(DockEdge, Dock)],
        floating: [FloatingDock],
        hiddenPanels: [PanelKind],
        zOrder: [DockId],
        focusedPanel: PanelAddr?,
        appearance: String,
        paneLayout: PaneLayout?,
        nextId: Int
    ) -> WorkspaceLayout {
        WorkspaceLayout(
            version: version,
            name: name,
            anchored: anchored,
            floating: floating,
            hiddenPanels: hiddenPanels,
            zOrder: zOrder,
            focusedPanel: focusedPanel,
            appearance: appearance,
            paneLayout: paneLayout,
            nextId: nextId,
            generation: 0,
            savedGeneration: 0
        )
    }

    // MARK: - Generation

    public mutating func bump() { generation += 1 }
    public func needsSave() -> Bool { generation != savedGeneration }
    public mutating func markSaved() { savedGeneration = generation }

    // MARK: - Dock Lookup

    public func dock(_ id: DockId) -> Dock? {
        for (_, d) in anchored { if d.id == id { return d } }
        for fd in floating { if fd.dock.id == id { return fd.dock } }
        return nil
    }

    public mutating func dockMut(_ id: DockId, _ body: (inout Dock) -> Void) {
        for i in anchored.indices {
            if anchored[i].1.id == id { body(&anchored[i].1); return }
        }
        for i in floating.indices {
            if floating[i].dock.id == id { body(&floating[i].dock); return }
        }
    }

    public func anchoredDock(_ edge: DockEdge) -> Dock? {
        anchored.first(where: { $0.0 == edge })?.1
    }

    public func floatingDock(_ id: DockId) -> FloatingDock? {
        floating.first(where: { $0.dock.id == id })
    }

    private mutating func nextDockId() -> DockId {
        let id = DockId(nextId)
        nextId += 1
        return id
    }

    // MARK: - Collapse

    public mutating func toggleDockCollapsed(_ id: DockId) {
        dockMut(id) { $0.collapsed.toggle() }
        bump()
    }

    public mutating func toggleGroupCollapsed(_ addr: GroupAddr) {
        dockMut(addr.dockId) { dock in
            guard addr.groupIdx < dock.groups.count else { return }
            dock.groups[addr.groupIdx].collapsed.toggle()
        }
        bump()
    }

    // MARK: - Active Panel

    public mutating func setActivePanel(_ addr: PanelAddr) {
        dockMut(addr.group.dockId) { dock in
            guard addr.group.groupIdx < dock.groups.count else { return }
            let g = dock.groups[addr.group.groupIdx]
            guard addr.panelIdx < g.panels.count else { return }
            dock.groups[addr.group.groupIdx].active = addr.panelIdx
        }
        bump()
    }

    // MARK: - Move Group Within Dock

    public mutating func moveGroupWithinDock(_ dockId: DockId, from: Int, to: Int) {
        dockMut(dockId) { dock in
            guard from < dock.groups.count else { return }
            let group = dock.groups.remove(at: from)
            let clampedTo = min(to, dock.groups.count)
            dock.groups.insert(group, at: clampedTo)
        }
        bump()
    }

    // MARK: - Move Group Between Docks

    public mutating func moveGroupToDock(_ from: GroupAddr, toDock: DockId, toIdx: Int) {
        guard var srcDock = dock(from.dockId), from.groupIdx < srcDock.groups.count else { return }
        let group = srcDock.groups.remove(at: from.groupIdx)
        setDockGroups(from.dockId, srcDock.groups)

        guard var dstDock = dock(toDock) else {
            // Put it back
            srcDock.groups.insert(group, at: min(from.groupIdx, srcDock.groups.count))
            setDockGroups(from.dockId, srcDock.groups)
            return
        }
        let idx = min(toIdx, dstDock.groups.count)
        dstDock.groups.insert(group, at: idx)
        setDockGroups(toDock, dstDock.groups)
        cleanup(from.dockId)
        bump()
    }

    private mutating func setDockGroups(_ id: DockId, _ groups: [PanelGroup]) {
        for i in anchored.indices {
            if anchored[i].1.id == id { anchored[i].1.groups = groups; return }
        }
        for i in floating.indices {
            if floating[i].dock.id == id { floating[i].dock.groups = groups; return }
        }
    }

    // MARK: - Detach Group

    @discardableResult
    public mutating func detachGroup(_ from: GroupAddr, x: Double, y: Double) -> DockId? {
        guard var srcDock = dock(from.dockId), from.groupIdx < srcDock.groups.count else { return nil }
        let group = srcDock.groups.remove(at: from.groupIdx)
        setDockGroups(from.dockId, srcDock.groups)
        let id = nextDockId()
        floating.append(FloatingDock(dock: Dock(id: id, groups: [group], width: defaultFloatingWidth), x: x, y: WorkspaceLayout.floatingTop(y)))
        zOrder.append(id)
        cleanup(from.dockId)
        bump()
        return id
    }

    // MARK: - Reorder Panel

    public mutating func reorderPanel(_ group: GroupAddr, from: Int, to: Int) {
        dockMut(group.dockId) { dock in
            guard group.groupIdx < dock.groups.count else { return }
            guard from < dock.groups[group.groupIdx].panels.count else { return }
            let panel = dock.groups[group.groupIdx].panels.remove(at: from)
            let clampedTo = min(to, dock.groups[group.groupIdx].panels.count)
            dock.groups[group.groupIdx].panels.insert(panel, at: clampedTo)
            dock.groups[group.groupIdx].active = clampedTo
        }
        bump()
    }

    // MARK: - Move Panel Between Groups

    /// Move a panel into another group (WORKSPACE.md "Moving a Panel to
    /// Another Group"): inserted at `index` among the target's panels, an index
    /// past the end appends, and `nil` appends. Rust's twin is
    /// `move_panel_to_group_at`.
    public mutating func movePanelToGroup(_ from: PanelAddr, to: GroupAddr, at index: Int? = nil) {
        guard from.group != to else { return }
        guard var srcDock = dock(from.group.dockId),
              from.group.groupIdx < srcDock.groups.count,
              from.panelIdx < srcDock.groups[from.group.groupIdx].panels.count else { return }
        let panel = srcDock.groups[from.group.groupIdx].panels.remove(at: from.panelIdx)
        setDockGroups(from.group.dockId, srcDock.groups)

        guard var dstDock = dock(to.dockId), to.groupIdx < dstDock.groups.count else {
            // Put it back
            srcDock.groups[from.group.groupIdx].panels.insert(panel, at: min(from.panelIdx, srcDock.groups[from.group.groupIdx].panels.count))
            setDockGroups(from.group.dockId, srcDock.groups)
            return
        }
        let at = min(index ?? Int.max, dstDock.groups[to.groupIdx].panels.count)
        dstDock.groups[to.groupIdx].panels.insert(panel, at: at)
        dstDock.groups[to.groupIdx].active = at
        setDockGroups(to.dockId, dstDock.groups)
        cleanup(from.group.dockId)
        bump()
    }

    // MARK: - Insert Panel as New Group

    public mutating func insertPanelAsNewGroup(_ from: PanelAddr, toDock: DockId, atIdx: Int) {
        guard var srcDock = dock(from.group.dockId),
              from.group.groupIdx < srcDock.groups.count,
              from.panelIdx < srcDock.groups[from.group.groupIdx].panels.count else { return }
        let panel = srcDock.groups[from.group.groupIdx].panels.remove(at: from.panelIdx)
        setDockGroups(from.group.dockId, srcDock.groups)

        guard var dstDock = dock(toDock) else {
            srcDock.groups[from.group.groupIdx].panels.insert(panel, at: min(from.panelIdx, srcDock.groups[from.group.groupIdx].panels.count))
            setDockGroups(from.group.dockId, srcDock.groups)
            return
        }
        let idx = min(atIdx, dstDock.groups.count)
        dstDock.groups.insert(PanelGroup(panels: [panel]), at: idx)
        setDockGroups(toDock, dstDock.groups)
        cleanup(from.group.dockId)
        bump()
    }

    // MARK: - Detach Panel

    @discardableResult
    public mutating func detachPanel(_ from: PanelAddr, x: Double, y: Double) -> DockId? {
        guard var srcDock = dock(from.group.dockId),
              from.group.groupIdx < srcDock.groups.count,
              from.panelIdx < srcDock.groups[from.group.groupIdx].panels.count else { return nil }
        let panel = srcDock.groups[from.group.groupIdx].panels.remove(at: from.panelIdx)
        setDockGroups(from.group.dockId, srcDock.groups)
        let id = nextDockId()
        floating.append(FloatingDock(dock: Dock(id: id, groups: [PanelGroup(panels: [panel])], width: defaultFloatingWidth), x: x, y: WorkspaceLayout.floatingTop(y)))
        zOrder.append(id)
        cleanup(from.group.dockId)
        bump()
        return id
    }

    // MARK: - Floating Position

    /// A floating dock's top in the pane area's frame is never above the area
    /// (WORKSPACE.md "Floating dock positions"): `y` is floored at 0, the same
    /// floor as `clampFloatingDocks`, so the title bar that moves the dock
    /// stays inside the area. `x` is not floored; the clamp's own bound on it
    /// lets a dock hang off the left. Rust's twin is `floating_top`.
    static func floatingTop(_ y: Double) -> Double { max(0, y) }

    public mutating func setFloatingPosition(_ id: DockId, x: Double, y: Double) {
        if let i = floating.firstIndex(where: { $0.dock.id == id }) {
            floating[i].x = x
            floating[i].y = WorkspaceLayout.floatingTop(y)
        }
        bump()
    }

    // MARK: - Resize

    public mutating func resizeGroup(_ addr: GroupAddr, height: Double) {
        dockMut(addr.dockId) { dock in
            guard addr.groupIdx < dock.groups.count else { return }
            dock.groups[addr.groupIdx].height = max(height, minGroupHeight)
        }
        bump()
    }

    public mutating func setDockWidth(_ id: DockId, width: Double) {
        dockMut(id) { dock in
            dock.width = max(dock.minWidth, min(width, maxDockWidth))
        }
        bump()
    }

    // MARK: - Close / Show Panels

    public mutating func closePanel(_ addr: PanelAddr) {
        guard var srcDock = dock(addr.group.dockId),
              addr.group.groupIdx < srcDock.groups.count,
              addr.panelIdx < srcDock.groups[addr.group.groupIdx].panels.count else { return }
        let panel = srcDock.groups[addr.group.groupIdx].panels.remove(at: addr.panelIdx)
        setDockGroups(addr.group.dockId, srcDock.groups)
        if !hiddenPanels.contains(panel) { hiddenPanels.append(panel) }
        cleanup(addr.group.dockId)
        bump()
    }

    public mutating func showPanel(_ kind: PanelKind) {
        // Already a MEMBER of some group? Never add a duplicate — raise the
        // tab it already occupies instead. A member is NOT necessarily on
        // screen: the dock draws one panel per group, so returning early here
        // left "show" silently doing nothing for a background tab. (Raising
        // the tab is all this low-level op does — unlike `revealPanel`, it
        // does not touch dock or pane visibility.) Mirrors Rust `show_panel`.
        if isPanelVisible(kind) {
            var raised = false
            for di in anchored.indices {
                for gi in anchored[di].1.groups.indices {
                    if let idx = anchored[di].1.groups[gi].panels.firstIndex(of: kind),
                       anchored[di].1.groups[gi].active != idx
                        || anchored[di].1.groups[gi].collapsed {
                        anchored[di].1.groups[gi].active = idx
                        anchored[di].1.groups[gi].collapsed = false
                        raised = true
                    }
                }
            }
            for fi in floating.indices {
                for gi in floating[fi].dock.groups.indices {
                    if let idx = floating[fi].dock.groups[gi].panels.firstIndex(of: kind),
                       floating[fi].dock.groups[gi].active != idx
                        || floating[fi].dock.groups[gi].collapsed {
                        floating[fi].dock.groups[gi].active = idx
                        floating[fi].dock.groups[gi].collapsed = false
                        raised = true
                    }
                }
            }
            if raised { bump() }
            return
        }
        // Un-hide if it was a user-closed panel. This is a no-op for a
        // panel that was never shown (in no group AND not in hiddenPanels,
        // e.g. Brushes, which is toggle-only and not in the default
        // layout); the append below still adds it on demand so the
        // Window>Brushes toggle-ON works. Mirrors the OCaml `show_panel`,
        // whose guard scans dock groups rather than only the hidden list.
        hiddenPanels.removeAll { $0 == kind }
        if !anchored.isEmpty {
            if anchored[0].1.groups.isEmpty {
                anchored[0].1.groups.append(PanelGroup(panels: [kind]))
            } else {
                anchored[0].1.groups[0].panels.append(kind)
                anchored[0].1.groups[0].active = anchored[0].1.groups[0].panels.count - 1
            }
        }
        bump()
    }

    /// Show a panel per the Window-menu `toggle_panel` contract
    /// (actions.yaml): make the primary anchored dock (`dock_main`) visible
    /// and expanded, append the panel to that dock's LAST group, and make it
    /// the group's active (front) tab. This is the UX-level "summon" the
    /// generic panel-toggle path uses — distinct from the gated low-level
    /// `showPanel` op (which appends to the FIRST group and does not touch
    /// pane visibility). Both active ports (Swift + Rust) implement this
    /// identically; see jas_dioxus `WorkspaceLayout::show_panel_in_last_group`.
    ///
    /// No-op when the panel is already a MEMBER anywhere (never a duplicate).
    /// Note that is membership, not on-screen: a background tab lands here,
    /// which is why the Window-menu toggle goes through `revealPanel`.
    public mutating func showPanelInLastGroup(_ kind: PanelKind) {
        guard !isPanelVisible(kind) else { return }
        // Drop any stale closed-panel record: the summon places the panel at
        // dock_main's tail, not at its old home.
        hiddenPanels.removeAll { $0 == kind }
        // "Dock made visible": un-hide the dock pane if a pane layout exists.
        paneLayout?.showPane(.dock)
        // Append to the LAST group of dock_main (the primary anchored dock),
        // expanding the dock and that group, and activate the new tab.
        if !anchored.isEmpty {
            anchored[0].1.collapsed = false // expanded (not the icon strip)
            if anchored[0].1.groups.isEmpty {
                anchored[0].1.groups.append(PanelGroup(panels: [kind]))
            } else {
                let last = anchored[0].1.groups.count - 1
                anchored[0].1.groups[last].collapsed = false
                anchored[0].1.groups[last].panels.append(kind)
                anchored[0].1.groups[last].active = anchored[0].1.groups[last].panels.count - 1
            }
        }
        bump()
    }

    /// True iff the panel is actually DRAWN right now: it is its group's
    /// active tab, that group is expanded, its dock is expanded, and — for an
    /// anchored dock — the dock pane is not hidden. This is exactly the
    /// postcondition `showPanelInLastGroup` establishes.
    ///
    /// Strictly stronger than `isPanelVisible`, which answers only "is it a
    /// MEMBER of some group". A background tab is a member and is drawn
    /// nowhere — the dock renders one panel per group. Anything user-facing
    /// that means "on screen" (the Window-menu checkmark, the toggle's
    /// hide/show routing) must ask THIS one. Mirrors Rust `panel_on_screen`.
    public func panelOnScreen(_ kind: PanelKind) -> Bool {
        func frontTab(of dock: Dock) -> Bool {
            guard !dock.collapsed else { return false }
            return dock.groups.contains { g in
                !g.collapsed && g.active >= 0 && g.active < g.panels.count
                    && g.panels[g.active] == kind
            }
        }
        // A floating dock is its own window; the dock PANE gates only the
        // anchored docks that live inside it.
        let dockPaneShown = paneLayout.map { $0.isPaneVisible(.dock) } ?? true
        return (dockPaneShown && anchored.contains { frontTab(of: $0.1) })
            || floating.contains { frontTab(of: $0.dock) }
    }

    /// Bring a panel to the front, wherever it already lives: activate it in
    /// place when it is a member that simply is not drawn (a background tab, a
    /// collapsed group or dock, a hidden dock pane), and only summon it into
    /// dock_main's last group when it is a member of nothing. Never duplicates.
    /// Mirrors Rust `reveal_panel`.
    public mutating func revealPanel(_ kind: PanelKind) {
        if panelOnScreen(kind) { return }
        guard isPanelVisible(kind) else {
            showPanelInLastGroup(kind)
            return
        }
        var inAnchored = false
        for di in anchored.indices {
            for gi in anchored[di].1.groups.indices {
                if let idx = anchored[di].1.groups[gi].panels.firstIndex(of: kind) {
                    anchored[di].1.groups[gi].active = idx
                    anchored[di].1.groups[gi].collapsed = false
                    anchored[di].1.collapsed = false
                    inAnchored = true
                }
            }
        }
        if inAnchored { paneLayout?.showPane(.dock) }
        for fi in floating.indices {
            for gi in floating[fi].dock.groups.indices {
                if let idx = floating[fi].dock.groups[gi].panels.firstIndex(of: kind) {
                    floating[fi].dock.groups[gi].active = idx
                    floating[fi].dock.groups[gi].collapsed = false
                    floating[fi].dock.collapsed = false
                }
            }
        }
        bump()
    }

    public func isPanelVisible(_ kind: PanelKind) -> Bool {
        // True iff the panel currently appears in some loaded dock group
        // (anchored or floating). `hiddenPanels` only remembers
        // user-closed panels across show/hide cycles; it is NOT the source
        // of truth for "on screen right now". A panel can be absent from
        // `hiddenPanels` yet absent from every dock (e.g. Brushes, which is
        // toggle-only and not in the default layout), so the Window-menu
        // checkmark must follow on-screen state, not the closed-list state.
        // Mirrors the OCaml `is_panel_visible` group-scan.
        func inGroups(_ groups: [PanelGroup]) -> Bool {
            groups.contains { $0.panels.contains(kind) }
        }
        return anchored.contains { inGroups($0.1.groups) }
            || floating.contains { inGroups($0.dock.groups) }
    }

    public func panelMenuItems() -> [(PanelKind, Bool)] {
        PanelKind.all.map { ($0, panelOnScreen($0)) }
    }

    // MARK: - Z-Index

    public mutating func bringToFront(_ id: DockId) {
        if let pos = zOrder.firstIndex(of: id) {
            zOrder.remove(at: pos)
            zOrder.append(id)
        }
        bump()
    }

    public func zIndexFor(_ id: DockId) -> Int {
        zOrder.firstIndex(of: id) ?? 0
    }

    // MARK: - Snap & Re-dock

    public mutating func snapToEdge(_ id: DockId, edge: DockEdge) {
        guard let pos = floating.firstIndex(where: { $0.dock.id == id }) else { return }
        let fdock = floating.remove(at: pos)
        zOrder.removeAll(where: { $0 == id })
        if let ai = anchored.firstIndex(where: { $0.0 == edge }) {
            anchored[ai].1.groups.append(contentsOf: fdock.dock.groups)
        } else {
            anchored.append((edge, fdock.dock))
        }
        bump()
    }

    public mutating func redock(_ id: DockId) {
        snapToEdge(id, edge: .right)
    }

    public static func isNearEdge(x: Double, y: Double, viewportW: Double, viewportH: Double) -> DockEdge? {
        if x <= snapDistance { return .left }
        if x >= viewportW - snapDistance { return .right }
        if y >= viewportH - snapDistance { return .bottom }
        return nil
    }

    // MARK: - Multi-Edge

    @discardableResult
    public mutating func addAnchoredDock(_ edge: DockEdge) -> DockId {
        if let existing = anchored.first(where: { $0.0 == edge }) { return existing.1.id }
        let id = nextDockId()
        anchored.append((edge, Dock(id: id, groups: [], width: defaultDockWidth)))
        bump()
        return id
    }

    public mutating func removeAnchoredDock(_ edge: DockEdge) -> DockId? {
        guard let pos = anchored.firstIndex(where: { $0.0 == edge }) else { return nil }
        let dock = anchored.remove(at: pos).1
        guard !dock.groups.isEmpty else { return nil }
        let fid = nextDockId()
        floating.append(FloatingDock(dock: Dock(id: fid, groups: dock.groups, width: dock.width), x: 100, y: 100))
        zOrder.append(fid)
        bump()
        return fid
    }

    // MARK: - Context-Sensitive

    public static func panelsForSelection(hasSelection: Bool, hasText: Bool) -> [PanelKind] {
        var panels: [PanelKind] = [.layers]
        if hasSelection {
            panels.append(contentsOf: [.properties, .color, .swatches, .stroke])
        }
        return panels
    }

    // MARK: - Persistence

    public mutating func resetToDefault() {
        let n = name
        self = WorkspaceLayout.named(n)
        bump()
    }

    public func toJson() -> String? {
        guard let data = try? JSONEncoder().encode(self) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    public static func fromJson(_ json: String) -> WorkspaceLayout {
        guard let data = json.data(using: .utf8),
              let layout = try? JSONDecoder().decode(WorkspaceLayout.self, from: data),
              layout.version == layoutVersion else {
            return defaultLayout()
        }
        return layout
    }

    public static func tryFromJson(_ json: String) -> WorkspaceLayout? {
        guard let data = json.data(using: .utf8),
              let layout = try? JSONDecoder().decode(WorkspaceLayout.self, from: data),
              layout.version == layoutVersion else {
            return nil
        }
        return layout
    }

    static let storagePrefix = "jas_layout:"

    public func storageKey() -> String {
        "\(WorkspaceLayout.storagePrefix)\(name)"
    }

    public static func storageKeyFor(_ name: String) -> String {
        "\(storagePrefix)\(name)"
    }

    /// Save the workspace layout under the "Workspace" key.
    public func save() {
        if let json = toJson() {
            UserDefaults.standard.set(json, forKey: WorkspaceLayout.storageKeyFor(workspaceLayoutName))
        }
    }

    /// Save the current layout as a named snapshot.
    public mutating func saveAs(_ name: String) {
        let savedName = self.name
        self.name = name
        if let json = toJson() {
            UserDefaults.standard.set(json, forKey: WorkspaceLayout.storageKeyFor(name))
        }
        self.name = savedName
    }

    public static func load(name: String) -> WorkspaceLayout {
        guard let json = UserDefaults.standard.string(forKey: storageKeyFor(name)) else {
            return named(name)
        }
        return fromJson(json)
    }

    public static func tryLoad(name: String) -> WorkspaceLayout? {
        guard let json = UserDefaults.standard.string(forKey: storageKeyFor(name)) else {
            return nil
        }
        return tryFromJson(json)
    }

    /// Load the "Workspace" working copy, migrating from activeLayout if needed.
    public static func loadOrMigrateWorkspace(config: AppConfig) -> WorkspaceLayout {
        // Try loading "Workspace" directly
        if var layout = tryLoad(name: workspaceLayoutName) {
            layout.name = workspaceLayoutName
            return layout
        }
        // Migration: copy activeLayout into "Workspace"
        var layout: WorkspaceLayout
        if let migrated = tryLoad(name: config.activeLayout) {
            layout = migrated
        } else {
            layout = named(workspaceLayoutName)
        }
        layout.name = workspaceLayoutName
        // Persist so it exists on next startup
        if let json = layout.toJson() {
            UserDefaults.standard.set(json, forKey: storageKeyFor(workspaceLayoutName))
        }
        return layout
    }

    /// Always save — pane mutations bypass bump().
    public mutating func saveAlways() {
        bump()
        save()
        markSaved()
    }

    /// Save if generation changed, then reset saved_generation.
    public mutating func saveIfNeeded() {
        if needsSave() {
            save()
            markSaved()
        }
    }

    // MARK: - Focus

    public mutating func setFocusedPanel(_ addr: PanelAddr?) {
        focusedPanel = addr
    }

    private func allPanelAddrs() -> [PanelAddr] {
        var addrs: [PanelAddr] = []
        for (_, dock) in anchored {
            for (gi, group) in dock.groups.enumerated() {
                for pi in 0..<group.panels.count {
                    addrs.append(PanelAddr(group: GroupAddr(dockId: dock.id, groupIdx: gi), panelIdx: pi))
                }
            }
        }
        for fd in floating {
            for (gi, group) in fd.dock.groups.enumerated() {
                for pi in 0..<group.panels.count {
                    addrs.append(PanelAddr(group: GroupAddr(dockId: fd.dock.id, groupIdx: gi), panelIdx: pi))
                }
            }
        }
        return addrs
    }

    public mutating func focusNextPanel() {
        let addrs = allPanelAddrs()
        guard !addrs.isEmpty else { focusedPanel = nil; return }
        let curIdx = focusedPanel.flatMap { fp in addrs.firstIndex(of: fp) }
        let next = curIdx.map { ($0 + 1) % addrs.count } ?? 0
        focusedPanel = addrs[next]
    }

    public mutating func focusPrevPanel() {
        let addrs = allPanelAddrs()
        guard !addrs.isEmpty else { focusedPanel = nil; return }
        let curIdx = focusedPanel.flatMap { fp in addrs.firstIndex(of: fp) }
        let prev = curIdx.map { $0 == 0 ? addrs.count - 1 : $0 - 1 } ?? (addrs.count - 1)
        focusedPanel = addrs[prev]
    }

    // MARK: - Pane Layout Integration

    /// Create the default pane layout if absent, and repair configs
    /// for layouts deserialized from old JSON without config fields.
    public mutating func ensurePaneLayout(viewportW: Double, viewportH: Double) {
        if paneLayout == nil {
            paneLayout = PaneLayout.defaultThreePane(viewportW: viewportW, viewportH: viewportH)
            bump()
        }
        // Always sync PaneConfig to canonical values for each kind
        if paneLayout != nil {
            for i in paneLayout!.panes.indices {
                paneLayout!.panes[i].config = PaneConfig.forKind(paneLayout!.panes[i].kind)
            }
        }
    }

    /// Lay a present pane layout out in the viewport it is shown in, when that
    /// differs from the one it was saved at by more than half a point: rescale
    /// the panes, clamp the floating docks, bump. Returns whether anything
    /// changed; the same size is a no-op. Twin of Rust `refit_pane_layout` (the
    /// web's row 116 rule at mount). Row 315: launch ran only `ensurePaneLayout`,
    /// so a layout saved in a 480-high window kept its 452-high dock at 900.
    @discardableResult
    public mutating func refitPaneLayout(viewportW: Double, viewportH: Double) -> Bool {
        guard let pl = paneLayout else { return false }
        if abs(pl.viewportWidth - viewportW) <= 0.5 && abs(pl.viewportHeight - viewportH) <= 0.5 {
            return false
        }
        paneLayout!.onViewportResize(newW: viewportW, newH: viewportH)
        clampFloatingDocks(viewportW: viewportW, viewportH: viewportH)
        bump()
        return true
    }

    /// Read-only access to the pane layout.
    public func panes() -> PaneLayout? { paneLayout }

    /// Mutating access to the pane layout.
    public mutating func panesMut(_ body: (inout PaneLayout) -> Void) {
        if paneLayout != nil {
            body(&paneLayout!)
            bump()
        }
    }

    // MARK: - Safety

    public mutating func clampFloatingDocks(viewportW: Double, viewportH: Double) {
        let minVisible = 50.0
        for i in floating.indices {
            floating[i].x = max(-floating[i].dock.width + minVisible, min(floating[i].x, viewportW - minVisible))
            floating[i].y = max(0, min(floating[i].y, viewportH - minVisible))
        }
        paneLayout?.clampPanes(viewportW: viewportW, viewportH: viewportH)
        bump()
    }

    public mutating func setAutoHide(_ id: DockId, autoHide: Bool) {
        dockMut(id) { $0.autoHide = autoHide }
        bump()
    }

    // MARK: - Cleanup

    private mutating func cleanup(_ dockId: DockId) {
        dockMut(dockId) { dock in
            dock.groups.removeAll(where: { $0.panels.isEmpty })
            for i in dock.groups.indices {
                if dock.groups[i].active >= dock.groups[i].panels.count && !dock.groups[i].panels.isEmpty {
                    dock.groups[i].active = dock.groups[i].panels.count - 1
                }
            }
        }
        let removed = floating.filter { $0.dock.groups.isEmpty }.map { $0.dock.id }
        floating.removeAll(where: { $0.dock.groups.isEmpty })
        zOrder.removeAll(where: { removed.contains($0) })
    }
}
