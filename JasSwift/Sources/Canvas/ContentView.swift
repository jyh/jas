import SwiftUI
import AppKit
import UniformTypeIdentifiers

// MARK: - Tool enum

public enum Tool: String, CaseIterable {
    case selection
    case partialSelection
    case interiorSelection
    case magicWand
    case pen
    case addAnchorPoint
    case deleteAnchorPoint
    case anchorPoint
    case pencil
    case paintbrush
    case blobBrush
    case pathEraser
    case smooth
    case typeTool
    case typeOnPath
    case line
    case rect
    case roundedRect
    case ellipse
    case polygon
    case star
    case lasso
    case scale
    case rotate
    case shear
    case hand
    case zoom
    case artboard
    case eyedropper
    case gradient
}

/// Map a Tool enum case to the matching workspace/tools/*.yaml
/// filename stem. Used to look up per-tool workspace metadata such
/// as the tool_options_dialog field (PAINTBRUSH_TOOL.md §Tool
/// options). Returns nil for native-only tools that have no YAML
/// spec (Type / TypeOnPath).
func toolYamlId(_ tool: Tool) -> String? {
    switch tool {
    case .selection: return "selection"
    case .partialSelection: return "partial_selection"
    case .interiorSelection: return "interior_selection"
    case .magicWand: return "magic_wand"
    case .pen: return "pen"
    case .addAnchorPoint: return "add_anchor_point"
    case .deleteAnchorPoint: return "delete_anchor_point"
    case .anchorPoint: return "anchor_point"
    case .pencil: return "pencil"
    case .paintbrush: return "paintbrush"
    case .blobBrush: return "blob_brush"
    case .pathEraser: return "path_eraser"
    case .smooth: return "smooth"
    case .line: return "line"
    case .rect: return "rect"
    case .roundedRect: return "rounded_rect"
    case .ellipse: return "ellipse"
    case .polygon: return "polygon"
    case .star: return "star"
    case .lasso: return "lasso"
    case .scale: return "scale"
    case .rotate: return "rotate"
    case .shear: return "shear"
    case .hand: return "hand"
    case .zoom: return "zoom"
    case .artboard: return "artboard"
    case .eyedropper: return "eyedropper"
    case .gradient: return "gradient"
    case .typeTool, .typeOnPath: return nil
    }
}

/// Map a bundle ``state.active_tool`` string to the native ``Tool``
/// enum. These are the tool identifiers used by the compiled
/// workspace.json toolbar — the ``select_tool`` action params, the
/// ``bind.checked`` ``mem(...)`` lists, and the tool-alternates
/// flyout's ``set: { active_tool }`` writes. They differ from
/// ``toolYamlId`` for a few cases (``add_anchor`` vs
/// ``add_anchor_point``, ``type`` vs ``type``-on-path, ``blob_brush``,
/// etc.) so the mapping is spelled out explicitly. Returns nil for an
/// unknown string. Inverse of ``yamlToolString``.
func toolFromYamlString(_ s: String) -> Tool? {
    switch s {
    case "selection": return .selection
    case "partial_selection": return .partialSelection
    case "interior_selection": return .interiorSelection
    case "magic_wand": return .magicWand
    case "pen": return .pen
    case "add_anchor": return .addAnchorPoint
    case "delete_anchor": return .deleteAnchorPoint
    case "anchor_point": return .anchorPoint
    case "pencil": return .pencil
    case "paintbrush": return .paintbrush
    case "blob_brush": return .blobBrush
    case "path_eraser": return .pathEraser
    case "smooth": return .smooth
    case "type": return .typeTool
    case "type_on_path": return .typeOnPath
    case "line": return .line
    case "rect": return .rect
    case "rounded_rect": return .roundedRect
    case "ellipse": return .ellipse
    case "polygon": return .polygon
    case "star": return .star
    case "lasso": return .lasso
    case "scale": return .scale
    case "rotate": return .rotate
    case "shear": return .shear
    case "hand": return .hand
    case "zoom": return .zoom
    case "artboard": return .artboard
    case "eyedropper": return .eyedropper
    case "gradient": return .gradient
    default: return nil
    }
}

/// Map a native ``Tool`` to the bundle ``state.active_tool`` string.
/// Used to seed the toolbar's eval context so ``bind.checked`` (which
/// reads ``state.active_tool``) highlights the slot matching the live
/// canvas tool. Inverse of ``toolFromYamlString``.
func yamlToolString(_ tool: Tool) -> String {
    switch tool {
    case .selection: return "selection"
    case .partialSelection: return "partial_selection"
    case .interiorSelection: return "interior_selection"
    case .magicWand: return "magic_wand"
    case .pen: return "pen"
    case .addAnchorPoint: return "add_anchor"
    case .deleteAnchorPoint: return "delete_anchor"
    case .anchorPoint: return "anchor_point"
    case .pencil: return "pencil"
    case .paintbrush: return "paintbrush"
    case .blobBrush: return "blob_brush"
    case .pathEraser: return "path_eraser"
    case .smooth: return "smooth"
    case .typeTool: return "type"
    case .typeOnPath: return "type_on_path"
    case .line: return "line"
    case .rect: return "rect"
    case .roundedRect: return "rounded_rect"
    case .ellipse: return "ellipse"
    case .polygon: return "polygon"
    case .star: return "star"
    case .lasso: return "lasso"
    case .scale: return "scale"
    case .rotate: return "rotate"
    case .shear: return "shear"
    case .hand: return "hand"
    case .zoom: return "zoom"
    case .artboard: return "artboard"
    case .eyedropper: return "eyedropper"
    case .gradient: return "gradient"
    }
}

// MARK: - Canvas entry for multi-canvas workspace

public struct CanvasEntry: Identifiable {
    public let id = UUID()
    public let model: Model
}

// MARK: - Workspace state (shared with app delegate for quit-save prompt)

public class WorkspaceState: ObservableObject {
    @Published public var canvases: [CanvasEntry] = [] {
        didSet { adoptAppDefaults() }
    }
    @Published public var selectedTab: UUID? {
        didSet { if selectedTab != oldValue { giveTheFrontThePaint() } }
    }
    /// Filenames of tabs the last ``restoreSession`` could not read — a
    /// missing or undecodable `tabN.jasbin`. Empty on a clean restore.
    ///
    /// The restore is deliberately best-effort (a corrupt tab costs that tab,
    /// not the session and not the launch), so without this the loss is silent
    /// outside the log. Published so the app has something to surface. Reset at
    /// the top of every ``restoreSession``, so it always describes the last
    /// call. NOT yet read by any view — the decision of how to present it is
    /// the app's, and no claim is made here that it is presented.
    @Published public var sessionRestoreSkipped: [String] = []
    /// The app-global default fill / stroke, owned HERE — above the canvases —
    /// because they are WORKSPACE state, not document state: set a red, hit
    /// File > New, and you expect red (JYH ruling 2026-07-26, COLORTIERS).
    /// This is the shape Rust has always had, one `AppState.app_default_fill`
    /// above all tabs; the tier used to sit on ``Model``, of which there is one
    /// per canvas, so File > New reseeded white here and carried the colour
    /// forward there.
    ///
    /// Installed into every canvas the workspace adopts — see
    /// ``adoptAppDefaults`` — so the models that read it
    /// (``liveFillStrokeValues`` and the colour writers, which only ever
    /// receive a `Model`) all see ONE tier.
    public let appDefaults = AppDefaults()
    /// One editable swatch-library tier for the whole app, adopted into every
    /// canvas below. Per-canvas would fork the libraries per tab, which
    /// jas_dioxus does not do.
    public let swatchLibraries = AppSwatchLibraries()
    /// One editable gradient-library tier for the whole app, adopted as the
    /// swatch tier is.
    public let gradientLibraries = AppGradientLibraries()
    /// One editable brush-library tier for the whole app (STATUS-jas row 59),
    /// adopted into every canvas's store below, as jas_dioxus holds
    /// `AppState.brush_libraries` across tabs.
    public let brushLibraries = AppBrushLibraries()
    @Published public var workspaceLayout: WorkspaceLayout
    @Published public var appConfig: AppConfig
    @Published public var theme: Theme

    public init() {
        let config = AppConfig.load()
        self.appConfig = config
        self.workspaceLayout = WorkspaceLayout.loadOrMigrateWorkspace(config: config)
        self.theme = resolveAppearance(config.activeAppearance)
    }


    public func switchAppearance(_ name: String) {
        objectWillChange.send()
        theme = resolveAppearance(name)
        appConfig.activeAppearance = name
        appConfig.save()
    }

    public func switchLayout(_ name: String) {
        workspaceLayout.save()
        workspaceLayout = WorkspaceLayout.load(name: name)
        workspaceLayout.name = workspaceLayoutName
        appConfig.activeLayout = name
        appConfig.save()
        workspaceLayout.save()
        switchAppearance(workspaceLayout.appearance)
    }

    public func revertToSaved() {
        guard appConfig.activeLayout != workspaceLayoutName else { return }
        workspaceLayout = WorkspaceLayout.load(name: appConfig.activeLayout)
        workspaceLayout.name = workspaceLayoutName
        workspaceLayout.save()
    }

    public func resetToDefault() {
        let vw = workspaceLayout.panes()?.viewportWidth ?? 1200
        let vh = workspaceLayout.panes()?.viewportHeight ?? 800
        workspaceLayout = WorkspaceLayout.named(workspaceLayoutName)
        workspaceLayout.ensurePaneLayout(viewportW: vw, viewportH: vh)
        appConfig.activeLayout = workspaceLayoutName
        appConfig.save()
        workspaceLayout.save()
    }

    public func saveLayoutAs(_ name: String) {
        let trimmed = name.whiteSpaceTrimmed()
        guard !trimmed.isEmpty,
              trimmed.caseInsensitiveCompare(workspaceLayoutName) != .orderedSame else {
            return
        }
        workspaceLayout.appearance = appConfig.activeAppearance
        workspaceLayout.saveAs(trimmed)
        appConfig.registerLayout(trimmed)
        appConfig.activeLayout = trimmed
        appConfig.save()
    }

    /// Point every open canvas at the workspace's ONE app-default tier.
    ///
    /// Hung off the ``canvases`` `didSet` rather than written into each add
    /// site, so it covers `addCanvas`, the session restore's whole-list
    /// assignment, and whatever opens a canvas next: a site that forgets the
    /// install would silently reintroduce the per-document tier this ruling
    /// removed. Idempotent and O(open tabs), on a structural change only.
    private func adoptAppDefaults() {
        for entry in canvases where entry.model.swatchLibraries !== swatchLibraries {
            entry.model.swatchLibraries = swatchLibraries
        }
        for entry in canvases where entry.model.gradientLibraries !== gradientLibraries {
            entry.model.gradientLibraries = gradientLibraries
        }
        for entry in canvases where entry.model.stateStore.sharedBrushLibraries !== brushLibraries {
            entry.model.stateStore.sharedBrushLibraries = brushLibraries
        }
        for entry in canvases where entry.model.appDefaults !== appDefaults {
            entry.model.appDefaults = appDefaults
        }
    }

    /// The document in front holds the paint in hand (COLOR.md, "Where the
    /// DEFAULT colours live"): the fill and the stroke of the next shape are the
    /// app's, and the tools read them off the model, so the model in front takes
    /// them when it is made or opened and each time it comes to the front; with
    /// no document open, the model the dock acts on does. `selectedTab` asks for
    /// it: whoever changes `canvases` writes `selectedTab` after. Twin: jas_dioxus
    /// `AppState::show_tab`.
    private func giveTheFrontThePaint() {
        let front = dockModel
        if front.defaultFill != appDefaults.fill { front.defaultFill = appDefaults.fill }
        if front.defaultStroke != appDefaults.stroke { front.defaultStroke = appDefaults.stroke }
    }

    /// Take a canvas away, saved or not (`remove_tab`): the closing, once the
    /// person has been asked.
    public func removeCanvas(_ id: UUID) {
        let next = tabAfterClose(ids: canvases.map(\.id), closing: id, selected: selectedTab)
        canvases.removeAll { $0.id == id }
        selectedTab = next
    }

    public var activeModel: Model? {
        if let id = selectedTab, let entry = canvases.first(where: { $0.id == id }) {
            return entry.model
        }
        return canvases.first?.model
    }

    /// The model the dock's panels act on when NO document is open (STATUS-jas
    /// row 286): adopted into the same app tiers every canvas shares (default
    /// paint, swatch, gradient and brush libraries), so an app-level panel
    /// effect (Color's None, Swap, the brush-library menu) lands where the next
    /// document reads it. Before this the dock got `activeModel`, nil with no
    /// canvas, and every panel button was inert; on Windows they act (flask
    /// STATUS-flask 1030). Its document is never shown.
    public private(set) lazy var appModel: Model = {
        // Named, so that it takes no `Untitled-N` from the next document.
        let m = Model(document: Document.newEmptyDocument(), filename: "")
        m.swatchLibraries = swatchLibraries
        m.gradientLibraries = gradientLibraries
        m.stateStore.sharedBrushLibraries = brushLibraries
        m.appDefaults = appDefaults
        m.defaultFill = appDefaults.fill
        m.defaultStroke = appDefaults.stroke
        return m
    }()

    /// What the dock acts on: the active document's model, else ``appModel``.
    public var dockModel: Model { activeModel ?? appModel }

    /// Add a canvas for `model` and make it active. Mirrors
    /// `ContentView.addCanvas` (which delegates the actual mutation to this
    /// state object): if a non-untitled canvas for the same file already
    /// exists, focus it instead of duplicating; otherwise append + select.
    /// Exposed on `WorkspaceState` so the test-only FIFO `new_document` path
    /// (which holds a `WorkspaceState` but not the SwiftUI `addCanvas`
    /// closure) can open a fresh canvas through the same logic.
    public func addCanvas(_ model: Model) {
        if model.hasFilename,
           let existing = canvases.first(where: { $0.model.filename == model.filename }) {
            selectedTab = existing.id
            return
        }
        // Center the view on the current artboard at document-install time
        // (with the construction-default 888x900 viewport). `Model.init` no
        // longer centers — it leaves the identity view for the cross-app
        // convention — so this is the app-layer centering, mirroring Rust's
        // TabState construction (app_state.rs). CanvasSubwindow's first draw
        // re-centers with the real viewport.
        model.centerViewOnCurrentArtboard(
            artboardsPanelSelection: artboardsPanelSelectionIds(model))
        let entry = CanvasEntry(model: model)
        canvases.append(entry)
        selectedTab = entry.id
    }

    public var modifiedModels: [Model] {
        canvases.compactMap { $0.model.isModified ? $0.model : nil }
    }
}

// MARK: - Content View

public struct ContentView: View {
    @ObservedObject var workspace: WorkspaceState
    @State private var currentTool: Tool = .selection
    @State private var paneState = PaneInteractionState()
    @State private var yamlDialogState: YamlDialogState?

    public init(workspace: WorkspaceState) {
        self.workspace = workspace
    }

    public var body: some View {
        GeometryReader { geometry in
            let dockCollapsed = workspace.workspaceLayout.anchoredDock(.right)?.collapsed ?? false
            let rs = RenderingState.from(workspace.workspaceLayout.panes(), dockCollapsed: dockCollapsed, activeBorderSnap: paneState.borderDrag?.snapIdx)
            let snapLines = RenderingState.snapLines(from: paneState.snapPreview,
                                                      paneLayout: workspace.workspaceLayout.panes())
            let edgeRects = workspace.workspaceLayout.edgeDockRects()

            ZStack {
                // Background
                SwiftUI.Color(nsColor: workspace.theme.windowBg)

                // Panes
                ForEach(rs.panes) { geo in
                    if geo.visible {
                        paneView(geo: geo, rs: rs)
                            .frame(width: geo.width, height: geo.height)
                            .position(x: geo.x + geo.width / 2, y: geo.y + geo.height / 2)
                            .zIndex(Double(geo.zIndex))
                    }
                }

                // Edge docks (WORKSPACE.md "Anchored Docks by Edge"): the
                // Left column and Bottom row, cut from the canvas pane by
                // `edgeDockRects`. Rule 7: above the canvas (every pane is a
                // small z) and below every floating dock (900 + z).
                if let er = edgeRects {
                    if let r = er.left, let d = workspace.workspaceLayout.anchoredDock(.left) {
                        edgeDockView(d, edge: .left, rect: r)
                    }
                    if let r = er.bottom, let d = workspace.workspaceLayout.anchoredDock(.bottom) {
                        edgeDockView(d, edge: .bottom, rect: r)
                    }
                }

                // A4 (iv)(a): the accept bar for an agent's pending proposal,
                // top centre over the panes. Draws nothing when none is pending.
                if let active = workspace.activeModel {
                    ProposalBarView(model: active)
                        .position(x: geometry.size.width / 2, y: 44)
                        .zIndex(10_000)
                }

                // Shared border handles
                ForEach(rs.borders) { border in
                    let isActive = paneState.borderDrag?.snapIdx == border.snapIdx
                        || paneState.hoveredBorder == border.snapIdx
                        || (paneState.edgeResize != nil && paneState.edgeSnappedCoord != nil && {
                            let center = border.isVertical ? border.x + 3 : border.y + 3
                            return abs(center - paneState.edgeSnappedCoord!) < 1
                        }())
                    BorderHandleView(border: border, isDragging: isActive, hoveredBorder: $paneState.hoveredBorder)
                        .frame(width: border.width, height: border.height)
                        .position(x: border.x + border.width / 2, y: border.y + border.height / 2)
                        .gesture(borderDragGesture(border: border))
                        .zIndex(100)
                }

                // Snap preview lines
                ForEach(snapLines) { line in
                    SwiftUI.Color(nsColor: workspace.theme.snapPreview)
                        .frame(width: line.width, height: line.height)
                        .position(x: line.x + line.width / 2, y: line.y + line.height / 2)
                        .allowsHitTesting(false)
                        .zIndex(200)
                }

                // Floating docks
                ForEach(Array(workspace.workspaceLayout.floating.enumerated()), id: \.offset) { _, fd in
                    FloatingDockView(
                        workspaceLayout: $workspace.workspaceLayout,
                        floatingDock: fd,
                        theme: workspace.theme,
                        model: workspace.dockModel
                    )
                }
            }
            .coordinateSpace(name: "paneContainer")
            // Catch dock-tab / dock-grip drags that release outside any
            // dock area (i.e. on the canvas) and convert the drop into
            // a detach-into-floating-dock at the cursor. Without this
            // the drag visually moves the tab but the drop is a no-op
            // — the user can't pop a panel out of the dock. Mirrors
            // OCaml's canvas-side drop-handler hook in dock_panel.ml.
            .onDrop(of: [dockDragUTType], delegate: DockDetachDropDelegate(
                workspaceLayout: $workspace.workspaceLayout))
            .frame(minWidth: 640, minHeight: 480)
            .overlay {
                SwiftUI.Color.clear
                    .focusedSceneValue(\.addCanvas, { newModel in addCanvas(newModel) })
                    .focusedSceneValue(\.workspace, workspace)
                    .focusedSceneValue(\.activeAppearance, workspace.appConfig.activeAppearance)
                    .focusedSceneValue(\.dialogIsOpen, yamlDialogState != nil)
                    .focusedSceneValue(\.openYamlDialog, { dialogId in
                        openYamlDialogFromMenu(dialogId)
                    })
                    .focusedSceneValue(\.openYamlDialogWithParams, { dialogId, params in
                        openYamlDialogFromMenu(dialogId, rawParams: params)
                    })
                    .allowsHitTesting(false)
            }
            .overlay {
                if let model = workspace.activeModel {
                    FocusedModelProvider(model: model)
                }
            }
            .onAppear {
                workspace.workspaceLayout.ensurePaneLayout(
                    viewportW: geometry.size.width,
                    viewportH: geometry.size.height)
                // Row 315: a layout saved at another window size is laid out in
                // this one. `.onChange(of: geometry.size)` below does not fire
                // for the size the window opens at.
                workspace.workspaceLayout.refitPaneLayout(
                    viewportW: geometry.size.width,
                    viewportH: geometry.size.height)
                if workspace.selectedTab == nil {
                    workspace.selectedTab = workspace.canvases.first?.id
                }
            }
            .onChange(of: geometry.size) { newSize in
                workspace.workspaceLayout.panesMut { pl in
                    pl.onViewportResize(newW: newSize.width, newH: newSize.height)
                }
            }
            // Publish what this view shows for the test FIFO's `state` and
            // `dialog` reads (FifoLive): the live tool and the open dialog
            // are @State here, out of the FIFO's reach.
            .onAppear {
                FifoLive.tool = yamlToolString(currentTool)
                FifoLive.dialog = yamlDialogState?.id
                // The FIFO's dialog verbs (FifoDialogDrive) drive the same
                // opener the menu uses and the same OK route the dialog's
                // button uses, so a harness reaches the real dialog path.
                FifoLive.openDialog = { id in openYamlDialogFromMenu(id) }
                FifoLive.dialogAction = { name, params in
                    guard let m = workspace.activeModel else { return }
                    if DialogWidgetActions.run(name, params: params, model: m) {
                        yamlDialogState = nil
                    }
                }
            }
            .onChange(of: currentTool) { newTool in
                FifoLive.tool = yamlToolString(newTool)
            }
            .onChange(of: yamlDialogState?.id) { newId in
                FifoLive.dialog = newId
            }
            .overlay {
                YamlDialogOverlay(
                    dialogState: $yamlDialogState,
                    theme: workspace.theme,
                    outerScope: { buildDialogOuterScope() },
                    model: workspace.activeModel
                )
            }
            // One explicit window-root coordinate space shared by the
            // toolbar long-press capture (PressDispatchModifier) and the
            // dialog overlay's at-cursor popover positioning. Using a
            // single named space avoids the macOS gesture-`.global` vs
            // overlay-layout-space mismatch that put the flyout offset
            // down-and-right of the press point.
            .coordinateSpace(name: "jasRoot")
        }
    }

    @ViewBuilder
    private func paneView(geo: PaneGeometry, rs: RenderingState) -> some View {
        switch geo.kind {
        case .toolbar:
            // The tool grid renders from the compiled bundle
            // (workspace.json layout → toolbar_pane → tool_grid) via the
            // generic YamlElementView, mirroring Rust's
            // YamlToolbarContent. The old native ToolbarPanel /
            // ToolbarView hand-drawn tool grid + long-press alternates
            // were deleted once this bundle path was verified.
            //
            // The fill/stroke widget under the grid stays native
            // (FillStrokeWidget): the bundle's toolbar_pane content does
            // carry a fill/stroke node, but it relies on color_swatch
            // actions (open_color_picker / swap_fill_stroke /
            // reset_fill_stroke / set_fill_type_* / set_fill_none) that
            // are not yet wired in Swift — a separate increment.
            PaneFrameView(geo: geo, workspace: workspace, showTitleBar: true,
                          content: {
                              BundleToolbarPane(
                                  currentTool: $currentTool,
                                  model: workspace.activeModel,
                                  theme: workspace.theme,
                                  yamlDialogState: $yamlDialogState,
                                  onOpenColorPicker: { forFill in openToolbarColorPicker(forFill: forFill) },
                                  // Double-clicking a TOOLBAR tool slot
                                  // opens the ACTIVE tool's options —
                                  // tool_options_panel / _action / _dialog,
                                  // in that priority. Restores the prior
                                  // native onOpenToolOptions path (which
                                  // handled panel + dialog) and adds the
                                  // action arm (Hand → fit, Zoom → zoom).
                                  onOpenToolOptions: { dispatchToolOptions() }
                              )
                          },
                          paneDrag: $paneState.paneDrag, edgeResize: $paneState.edgeResize, edgeSnappedCoord: $paneState.edgeSnappedCoord, snapPreview: $paneState.snapPreview)
        case .canvas:
            PaneFrameView(geo: geo, workspace: workspace, showTitleBar: !(geo.config.doubleClickAction == .maximize && rs.canvasMaximized),
                          content: { canvasContent.padding(canvasEdgeDockInsets(geo)) },
                          paneDrag: $paneState.paneDrag, edgeResize: $paneState.edgeResize, edgeSnappedCoord: $paneState.edgeSnappedCoord, snapPreview: $paneState.snapPreview)
        case .dock:
            PaneFrameView(geo: geo, workspace: workspace, showTitleBar: true,
                          content: { dockContent },
                          paneDrag: $paneState.paneDrag, edgeResize: $paneState.edgeResize, edgeSnappedCoord: $paneState.edgeSnappedCoord, snapPreview: $paneState.snapPreview)
        }
    }

    /// Open the color picker for the toolbar's fill/stroke widget,
    /// seeding the dialog with the live fill / stroke fact.
    /// Extracted from the prior ToolbarPanel.onOpenColorPicker closure so
    /// the bundle-driven toolbar's native FillStrokeWidget keeps the same
    /// behavior.
    private func openToolbarColorPicker(forFill: Bool) {
        let liveState = dialogStateScope(model: workspace.activeModel)
        yamlDialogState = openYamlDialog(
            dialogId: "color_picker",
            rawParams: ["target": forFill ? "fill" : "stroke"],
            liveState: liveState
        )
    }

    /// Double-clicking a TOOLBAR tool slot opens the ACTIVE tool's
    /// options. Reads the live tool (``currentTool``), looks its entry up
    /// in the compiled bundle ``tools`` map, and dispatches the declared
    /// options in priority order: ``tool_options_panel`` → show that
    /// panel; ``tool_options_action`` → dispatch the named view action;
    /// ``tool_options_dialog`` → open that dialog. A tool that declares
    /// none is a no-op. The tool list is NOT hardcoded — it comes from
    /// the bundle via ``resolveToolOptions``. Restores the prior native
    /// ``onOpenToolOptions`` lookup (panel + dialog) and adds the action
    /// arm the Hand / Zoom slots documented but the native path never
    /// dispatched (HAND_TOOL.md / ZOOM_TOOL.md).
    private func dispatchToolOptions() {
        guard let ws = WorkspaceData.load() else { return }
        let tools = ws.data["tools"] as? [String: Any] ?? [:]
        let activeTool = yamlToolString(currentTool)
        switch resolveToolOptions(tools: tools, activeTool: activeTool) {
        case .panel(let panelId):
            guard let kind = panelIdToKind(panelId) else { return }
            // Dispatch through the shared layout-op runtime (byte-identical
            // to the prior direct showPanel(kind)), matching the prior
            // native onOpenToolOptions panel arm.
            layoutApply(&workspace.workspaceLayout, opShowPanel(kind))
            workspace.workspaceLayout.saveIfNeeded()
        case .action(let actionName):
            // Tool-options view action (Hand → fit_active_artboard,
            // Zoom → zoom_to_actual_size, Artboard → fit_all_artboards).
            // These are the canvas view actions exposed on Model, the
            // same targets the menu's View commands dispatch.
            dispatchToolOptionsAction(actionName)
        case .dialog(let dialogId):
            yamlDialogState = DialogWidgetActions.openToolOptions(
                dialogId, model: workspace.activeModel)
        case .none:
            // Active tool declares no options field — no-op, matching the
            // prior native early-return.
            break
        }
    }

    /// Dispatch a ``tool_options_action`` view action against the active
    /// model. Routes through ``ViewActions`` — the same seam the View menu
    /// (``JasCommands``) and the canvas keyboard chords use, so the toolbar
    /// double-click cannot drift from either. It used to hold its own switch
    /// over the six verbs calling native `Model` methods.
    private func dispatchToolOptionsAction(_ name: String) {
        guard let model = workspace.activeModel else { return }
        guard ViewActions.owns(name) else { return }
        ViewActions.dispatch(name, model: model)
    }

    private var canvasContent: some View {
        VStack(spacing: 0) {
            if !workspace.canvases.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 0) {
                        // Row 302: each tab and its close button carry the ids
                        // the engine's plan gives them (`canvas_tab_<i>`,
                        // `canvas_tab_close_<i>`), from the spec's templates.
                        let tabIds = canvasTabIds(docs: workspace.canvases.map {
                            (name: $0.model.filename, isModified: $0.model.isModified)
                        })
                        ForEach(Array(workspace.canvases.enumerated()), id: \.element.id) { i, entry in
                            CanvasTabLabel(
                                model: entry.model,
                                isSelected: workspace.selectedTab == entry.id,
                                theme: workspace.theme,
                                onSelect: { workspace.selectedTab = entry.id },
                                onClose: { closeCanvas(entry.id) },
                                tabId: i < tabIds.count ? tabIds[i].tab : "",
                                closeId: i < tabIds.count ? tabIds[i].close : ""
                            )
                        }
                    }
                }
                .frame(height: 28)
                .background(SwiftUI.Color(nsColor: workspace.theme.paneBgDark))
            }

            ZStack(alignment: .topTrailing) {
                SwiftUI.Color(nsColor: workspace.theme.windowBg)
                ForEach(workspace.canvases) { entry in
                    if entry.id == workspace.selectedTab {
                        CanvasTab(
                            model: entry.model,
                            currentTool: $currentTool,
                            onFocus: { workspace.selectedTab = entry.id }
                        )
                    }
                }
                if workspace.canvases.isEmpty {
                    if let logoURL = URL(string: "file://" + #file)
                        .flatMap({ URL(string: "../../../assets/brand/icons/icon_256.png", relativeTo: $0.deletingLastPathComponent()) }),
                       let img = NSImage(contentsOf: logoURL) {
                        Image(nsImage: img)
                            .resizable()
                            .aspectRatio(contentMode: .fit)
                            .frame(width: 270, height: 120)
                            .opacity(0.25)
                            .padding([.top, .trailing], 10)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    /// Rule 4: the canvas is drawn in what the edge docks leave of the canvas
    /// pane. The insets are read off `edgeDockRects`, never re-derived, so
    /// the view and the law cannot disagree. A maximized canvas keeps the
    /// whole viewport (rule 8), so its insets are zero.
    private func canvasEdgeDockInsets(_ geo: PaneGeometry) -> EdgeInsets {
        guard let er = workspace.workspaceLayout.edgeDockRects(),
              !(workspace.workspaceLayout.panes()?.canvasMaximized ?? false) else {
            return EdgeInsets()
        }
        let leading = max(0, er.canvas.x - geo.x)
        let bottom = max(0, (geo.y + geo.height) - (er.canvas.y + er.canvas.h))
        return EdgeInsets(top: 0, leading: leading, bottom: bottom, trailing: 0)
    }

    private func edgeDockView(_ dock: Dock, edge: DockEdge, rect: EdgeRect) -> some View {
        DockPanelView(
            workspaceLayout: $workspace.workspaceLayout,
            dockId: dock.id,
            edge: edge,
            theme: workspace.theme,
            model: workspace.dockModel,
            yamlDialogState: $yamlDialogState
        )
        .frame(width: rect.w, height: rect.h)
        .border(SwiftUI.Color(nsColor: workspace.theme.border), width: 1)
        // One AX container per edge dock, so a harness finds the dock's tabs
        // as its descendants (the --dock check's drawing half).
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(edgeDockAccessibilityId(edge))
        .position(x: rect.x + rect.w / 2, y: rect.y + rect.h / 2)
        .zIndex(800)
    }

    @ViewBuilder
    private var dockContent: some View {
        if let rightDock = workspace.workspaceLayout.anchoredDock(.right),
           !rightDock.groups.isEmpty {
            DockPanelView(
                workspaceLayout: $workspace.workspaceLayout,
                dockId: rightDock.id,
                edge: .right,
                theme: workspace.theme,
                model: workspace.dockModel,
                yamlDialogState: $yamlDialogState
            )
        } else {
            SwiftUI.Color.clear
        }
    }

    /// Build the ``panel`` + ``active_document`` dictionary surfaced to
    /// the active dialog's render-time bind expressions. Recomputed on
    /// each overlay render so live model / panel-state changes are
    /// visible without tearing down the dialog.
    ///
    /// The Artboard Options Dialogue consumes this in two shapes:
    /// - ``panel.reference_point`` — the reference_point_widget's
    ///   selected anchor, cross-referenced by the x_rp / y_rp computed
    ///   props' getter / setter lambdas (handled by store.getDialog /
    ///   setDialog which read their own outer scope).
    /// - ``active_document.artboards_count`` — the "Artboards: N"
    ///   label at the dialog's bottom and the Delete button's
    ///   ``bind.disabled: active_document.artboards_count <= 1``.
    private func buildDialogOuterScope() -> [String: Any] {
        let savedNames = MenuState.workspaceEntries(
            saved: workspace.appConfig.savedLayouts,
            active: workspace.appConfig.activeLayout
        ).map(\.name)
        let hasSaved = workspace.appConfig.activeLayout != workspaceLayoutName
        let wsFacts: [String: Any] = [
            "has_saved_layout": hasSaved,
            "active_layout_name": hasSaved ? workspace.appConfig.activeLayout : "",
            "saved_layouts": savedNames,
        ]
        guard let model = workspace.activeModel else {
            return ["workspace": wsFacts]
        }
        let store = model.stateStore
        let abPanel = store.getPanelState("artboards")
        let abSel = (abPanel["artboards_panel_selection"] as? [Any])?
            .compactMap { $0 as? String } ?? []
        let activeDoc = buildActiveDocumentView(
            model: model,
            layersPanelSelection: [],
            artboardsPanelSelection: abSel
        )
        return [
            "active_document": activeDoc,
            "panel": abPanel,
            "workspace": wsFacts,
        ]
    }

    private func borderDragGesture(border: SharedBorder) -> some Gesture {
        DragGesture(minimumDistance: 1, coordinateSpace: .named("paneContainer"))
            .onChanged { value in
                let translation = border.isVertical ? value.translation.width : value.translation.height
                let newAccum = Double(translation)
                let prevAccum = paneState.borderDrag?.startCoord ?? 0
                let delta = newAccum - prevAccum
                paneState.borderDrag = (border.snapIdx, newAccum)
                if abs(delta) > 0.001 {
                    workspace.workspaceLayout.panesMut { pl in
                        pl.dragSharedBorder(snapIdx: border.snapIdx, delta: delta)
                    }
                }
            }
            .onEnded { _ in
                paneState.borderDrag = nil
                workspace.workspaceLayout.saveIfNeeded()
            }
    }

    /// Add a canvas for the given model. If a canvas for the same file
    /// already exists (non-untitled), focus it instead of creating a duplicate.
    /// Delegates to `WorkspaceState.addCanvas` so the same open logic backs
    /// both this SwiftUI entry point and the test-only FIFO `new_document`.
    private func addCanvas(_ model: Model) {
        workspace.addCanvas(model)
    }

    /// Open a YAML dialog by id from a menu command. Builds liveState
    /// from workspace defaults and threads `active_document` into the
    /// outer scope so init: expressions can read persisted document
    /// fields (PRINT.md §Phase 1B; matches the Rust dispatch path).
    private func openYamlDialogFromMenu(_ dialogId: String, rawParams: [String: Any] = [:]) {
        guard let model = workspace.activeModel else { return }
        let liveState = dialogStateScope(model: model)
        let outer: [String: Any] = [
            "active_document": buildActiveDocumentView(model: model)
        ]
        yamlDialogState = openYamlDialogWithOuter(
            dialogId: dialogId,
            rawParams: rawParams,
            liveState: liveState,
            outerScope: outer
        )
    }

    /// Close a canvas tab, prompting to save unsaved changes.
    ///
    /// Uses NSAlert with Save/Don't Save/Cancel buttons. If the user
    /// chooses Save, we call saveModel which handles both named files and
    /// the Save-As flow for untitled documents. After saving, we re-check
    /// isModified: if still true the user cancelled the Save-As panel and
    /// the tab should remain open.
    private func closeCanvas(_ id: UUID) {
        guard let entry = workspace.canvases.first(where: { $0.id == id }) else { return }
        let model = entry.model
        if model.isModified {
            let alert = NSAlert()
            alert.messageText = "Do you want to save changes to \"\(model.filename)\"?"
            alert.addButton(withTitle: "Save")
            alert.addButton(withTitle: "Don't Save")
            alert.addButton(withTitle: "Cancel")
            let response = alert.runModal()
            if response == .alertThirdButtonReturn { return }
            if response == .alertFirstButtonReturn {
                ContentView.saveModel(model)
                if model.isModified { return }
            }
        }
        workspace.removeCanvas(id)
    }

    public static func saveModel(_ model: Model) {
        JasCommands.saveModel(model)
    }
}

/// The tab shown after `closing` is removed from `ids`, per `remove_tab`
/// (actions.yaml): a tab that is not shown closes and the shown one stays;
/// the shown tab closes and the tab to its LEFT is shown, else the new first
/// tab, else none. Rust's `AppState::close_tab`, the same rule.
func tabAfterClose(ids: [UUID], closing: UUID, selected: UUID?) -> UUID? {
    if selected != closing { return selected }
    guard let i = ids.firstIndex(of: closing) else { return selected }
    if i > 0 { return ids[i - 1] }
    return ids.count > 1 ? ids[1] : nil
}

// MARK: - Tab label with close button

struct CanvasTabLabel: View {
    @ObservedObject var model: Model
    var isSelected: Bool
    var theme: Theme
    var onSelect: () -> Void
    var onClose: () -> Void
    /// Row 302: the plan's ids for this tab and its close button; "" is a
    /// withheld id and sets no identifier.
    var tabId: String = ""
    var closeId: String = ""

    var body: some View {
        HStack(spacing: 4) {
            // Row 115: the label is the spec's (layout.yaml `canvas_tab_bar`).
            SwiftUI.Text(canvasTabLabel(name: model.filename, isModified: model.isModified))
                .font(.system(size: 11))
                .lineLimit(1)
            Button(action: onClose) {
                Image(systemName: "xmark")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundColor(SwiftUI.Color(nsColor: theme.textButton))
            }
            .buttonStyle(.plain)
            .frame(width: 14, height: 14)
            .modifier(AxIdentifierIfAny(id: closeId))
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(isSelected
            ? SwiftUI.Color(nsColor: theme.tabActive)
            : SwiftUI.Color(nsColor: theme.tabInactive))
        .foregroundColor(SwiftUI.Color(nsColor: theme.text))
        .onTapGesture { onSelect() }
        .modifier(RepeatIterationAx(id: tabId.isEmpty ? nil : tabId))
    }
}

/// An accessibility identifier only when there is one: a withheld id ("")
/// sets none, as the web's native strip sets no `id` attribute (row 302).
struct AxIdentifierIfAny: ViewModifier {
    let id: String
    func body(content: Content) -> some View {
        if id.isEmpty {
            content
        } else {
            content.accessibilityIdentifier(id)
        }
    }
}

// MARK: - Focused model provider (observes the active model for menu state)

struct FocusedModelProvider: View {
    @ObservedObject var model: Model

    var body: some View {
        SwiftUI.Color.clear
            .focusedSceneValue(\.jasModel, model)
            .focusedSceneValue(\.hasSelection, !model.document.selection.isEmpty)
            .focusedSceneValue(\.canUndo, model.editHistory.canUndo)
            .focusedSceneValue(\.canRedo, model.editHistory.canRedo)
            .allowsHitTesting(false)
    }
}

// MARK: - Canvas Tab (observes model for document updates)

struct CanvasTab: View {
    @ObservedObject var model: Model
    @Binding var currentTool: Tool
    var onFocus: (() -> Void)?

    var body: some View {
        CanvasRepresentable(
            document: model.document,
            controller: Controller(model: model),
            currentTool: $currentTool,
            onFocus: onFocus
        )
    }
}

// MARK: - Bundle-driven Toolbar Pane (Step A)

/// Toolbar pane that renders the tool grid from the compiled bundle
/// (workspace.json layout → toolbar_pane → tool_grid) via the generic
/// ``YamlElementView``, then the native fill/stroke widget below it.
/// Mirrors Rust's ``YamlToolbarContent``.
///
/// Active-tool unification: the canvas tool (``currentTool`` @State in
/// ContentView) is the single source of truth. The grid's eval context
/// seeds ``state.active_tool`` from it so ``bind.checked`` highlights
/// the live slot. A ``select_tool`` click routes through
/// ``onWidgetAction`` and sets ``currentTool`` (and mirrors it into the
/// store). The tool-alternates flyout's ``set: { active_tool }`` write
/// fires the ``apply_active_tool`` platform effect, which calls
/// ``model.onActiveToolChange`` — installed here — to set
/// ``currentTool`` from the bundle tool string.
struct BundleToolbarPane: View {
    @Binding var currentTool: Tool
    var model: Model?
    var theme: Theme
    @Binding var yamlDialogState: YamlDialogState?
    var onOpenColorPicker: ((Bool) -> Void)?
    /// Double-click on a TOOLBAR tool slot → open the ACTIVE tool's
    /// options. Owned by ContentView (which holds the workspace layout
    /// for the panel-show path); the toolbar grid only triggers it.
    var onOpenToolOptions: (() -> Void)?

    var body: some View {
        if let model = model {
            BundleToolbarPaneBody(
                currentTool: $currentTool,
                model: model,
                theme: theme,
                yamlDialogState: $yamlDialogState,
                onOpenColorPicker: onOpenColorPicker,
                onOpenToolOptions: onOpenToolOptions
            )
        } else {
            // No open document: render the grid against fresh defaults
            // with a throwaway model so the toolbar is still visible.
            BundleToolbarPaneBody(
                currentTool: $currentTool,
                model: Model(),
                theme: theme,
                yamlDialogState: $yamlDialogState,
                onOpenColorPicker: onOpenColorPicker,
                onOpenToolOptions: onOpenToolOptions
            )
        }
    }
}

/// Inner observer: holds the non-optional ``model`` as @ObservedObject so
/// store-driven writes (panelStateVersion) re-render the grid.
struct BundleToolbarPaneBody: View {
    @Binding var currentTool: Tool
    @ObservedObject var model: Model
    var theme: Theme
    @Binding var yamlDialogState: YamlDialogState?
    var onOpenColorPicker: ((Bool) -> Void)?
    /// Threaded into the tool grid's ``onToolOptionsRequest`` so a
    /// double-click on a tool slot opens the active tool's options.
    var onOpenToolOptions: (() -> Void)?

    private let toolbarWidth: CGFloat = 80

    var body: some View {
        // Re-render when a widget commits a store write (e.g. the
        // alternates flyout). currentTool is @State upstream, so a
        // select_tool click already re-renders; this also catches the
        // flyout path that mutates the store.
        _ = model.panelStateVersion
        let capturedModel = model
        // The store's active_tool is written by EVERY tool-selection path
        // (toolbar click, alternates flyout, keyboard shortcut). Mirror it
        // into `currentTool` via the reliable `.onChange` below so the grid
        // highlight + active-alternate icon follow ALL paths — not just a
        // direct primary-slot click. (The former model.onActiveToolChange
        // mirror was installed once in .onAppear and captured a stale
        // currentTool binding, so flyout / keyboard selections updated the
        // store but never re-rendered the live toolbar.)
        let storeActiveTool = (capturedModel.stateStore.get("active_tool") as? String) ?? ""
        return VStack(spacing: 0) {
            toolGridView
                .padding(4)
                .frame(width: toolbarWidth)
                .background(SwiftUI.Color(nsColor: theme.paneBg))

            // Native fill/stroke widget (kept until the bundle's
            // color_swatch fill/stroke actions are wired — separate
            // increment). Matches the prior ToolbarPanel layout.
            FillStrokeWidget(model: capturedModel, onDoubleClick: { forFill in
                onOpenColorPicker?(forFill)
            })
            .padding(.top, 8)
            .frame(width: toolbarWidth)

            HStack(spacing: 2) {
                toolbarModeButton(label: "C", summarySuffix: "solid_btn", iconName: "fill_solid") {
                    toolbarModeClick("solid_btn", model: capturedModel)
                }
                toolbarModeButton(label: "G", summarySuffix: "gradient_btn", iconName: "fill_gradient") {
                    toolbarModeClick("gradient_btn", model: capturedModel)
                }
                toolbarModeButton(label: "/", summarySuffix: "none_btn", iconName: "color_none") {
                    toolbarModeClick("none_btn", model: capturedModel)
                }
            }
            .padding(.top, 4)

            Spacer()
        }
        .frame(width: toolbarWidth)
        .background(SwiftUI.Color(nsColor: theme.paneBgDark))
        .onAppear {
            // Install the active-tool mirror so the alternates flyout's
            // set:{active_tool} write switches the live canvas tool.
            installActiveToolMirror(on: capturedModel)
            // Seed the store so bind.checked resolves consistently.
            capturedModel.stateStore.set("active_tool", yamlToolString(currentTool))
        }
        .onChange(of: currentTool) { newTool in
            capturedModel.stateStore.set("active_tool", yamlToolString(newTool))
        }
        .onChange(of: storeActiveTool) { newVal in
            // Sync the canvas tool from a store write (alternates flyout /
            // keyboard shortcut). Guarded by inequality so the
            // currentTool → store mirror above does not loop. Setting
            // currentTool here — in the toolbar's live reactive scope —
            // re-highlights the grid (buildToolbarContext reads currentTool)
            // and activates the tool on the canvas (via updateNSView).
            if let t = toolFromYamlString(newVal), t != currentTool {
                currentTool = t
            }
        }
        .onChange(of: model.toolRequest) { req in
            // Reliable keyboard tool-selection channel (shortcut / Space→
            // Hand pass-through + its release restore). A @Published request
            // always re-renders this @ObservedObject view and re-checks this
            // .onChange, so it sets currentTool in the toolbar's reactive
            // scope where an AppKit @Binding write from the canvas responder
            // is unreliable. currentTool drives both the canvas tool
            // (updateNSView) and the grid glyph/highlight (buildToolbarContext).
            if let req = req, let t = toolFromYamlString(req.id) {
                currentTool = t
            }
        }
    }

    /// Render the bundle's tool_grid element via the generic renderer.
    @ViewBuilder
    private var toolGridView: some View {
        if let grid = WorkspaceData.load()?.toolGrid() {
            let ctx = buildToolbarContext()
            let capturedModel = model
            let dialogBinding = $yamlDialogState
            // select_tool arrives as a widget-level `action:` on each
            // icon_button → handleWidgetClick → onWidgetAction. Map the
            // bundle tool string onto the native Tool and set
            // currentTool (the canvas source of truth), mirroring it
            // into the store so bind.checked re-evaluates.
            YamlElementView(
                element: grid,
                context: ctx,
                model: capturedModel,
                onWidgetAction: { actionName, params in
                    guard actionName == "select_tool" else { return }
                    guard let toolStr = params["tool"] as? String,
                          let tool = toolFromYamlString(toolStr) else { return }
                    currentTool = tool
                    capturedModel.stateStore.set("active_tool", toolStr)
                },
                theme: theme,
                onStoreDialogOpened: { anchor in
                    if var newState = yamlDialogStateFromStore(capturedModel.stateStore) {
                        // Stamp the long-press location (window .global
                        // coords) so a non-modal tool-alternates flyout
                        // opens beside the slot button instead of
                        // centered. Mirrors Rust's open_dialog_at, which
                        // patches ds.anchor after the plain open_dialog.
                        newState.anchor = anchor
                        dialogBinding.wrappedValue = newState
                    }
                },
                onToolOptionsRequest: { onOpenToolOptions?() }
            )
        } else {
            SwiftUI.Text("Toolbar not found")
                .foregroundColor(SwiftUI.Color(nsColor: theme.textDim))
        }
    }

    /// Build the eval context for the tool grid: live state with
    /// active_tool overridden to the current canvas tool, plus icons +
    /// theme colors so SVG glyphs and checked-bg resolve.
    func buildToolbarContext() -> [String: Any] {
        let ws = WorkspaceData.load()
        var stateMap = ws?.stateDefaults() ?? [:]
        stateMap["active_tool"] = yamlToolString(currentTool)
        let icons = ws?.icons() ?? [:]
        let themeColors = ws?.themeColors(appearance: theme.name) ?? [:]
        let themeSizes: [String: Any] = {
            guard let t = ws?.theme(),
                  let base = t["base"] as? [String: Any],
                  let sizes = base["sizes"] as? [String: Any] else { return [:] }
            return sizes
        }()
        return [
            "state": stateMap,
            "icons": icons,
            "theme": ["colors": themeColors, "sizes": themeSizes] as [String: Any],
        ]
    }

    private func installActiveToolMirror(on model: Model) {
        model.onActiveToolChange = { toolStr in
            if let tool = toolFromYamlString(toolStr) {
                currentTool = tool
            }
        }
    }

    /// Fill/stroke mode button (Color / Gradient / None), preserving the
    /// prior ToolbarPanel.fillModeButton appearance.
    /// Row 357: a mode button's name is the `fill_stroke_widget` template's
    /// summary for the node ending `summarySuffix` (as the widget's swap and
    /// reset buttons take theirs, row 337): the button's label, which VoiceOver
    /// reads at its Tab stop, and its tooltip. `label` is the glyph drawn only
    /// when the icon is missing.
    private func toolbarModeButton(
        label: String, summarySuffix: String, iconName: String, action: @escaping () -> Void
    ) -> some View {
        let name = fillStrokeTemplateSummary(summarySuffix)
        return Button(action: action) {
            ZStack {
                SwiftUI.Color(nsColor: theme.buttonChecked)
                if WorkspaceIconCache.shared.lookup(iconName) != nil {
                    WorkspaceIcon(name: iconName, size: 14, tint: theme.text)
                } else {
                    SwiftUI.Text(label)
                        .font(.system(size: 10, weight: .medium))
                        .foregroundColor(SwiftUI.Color(nsColor: theme.text))
                }
            }
            .frame(width: 20, height: 16)
            .cornerRadius(2)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(SwiftUI.Text(name ?? ""))
        .help(name ?? "")
    }
}

/// Row 337: the summary the `fill_stroke_widget` TEMPLATE gives its node whose id
/// ends with `suffix` (`"swap_btn"` → "Swap", `"reset_btn"` → "Default").
/// `FillStrokeWidget` replaces that template on the Mac, so its buttons take
/// their accessible names from here rather than from literals; before this
/// they had none (the 16-panel AX census read 6 unnamed buttons, row 333).
/// Nil when the template is absent, names no such node, or two nodes end with
/// the suffix.
func fillStrokeTemplateSummary(_ suffix: String, data: [String: Any]? = WorkspaceData.load()?.data) -> String? {
    guard let template = (data?["templates"] as? [String: Any])?["fill_stroke_widget"] else { return nil }
    var hits: [String] = []
    func walk(_ node: Any) {
        if let d = node as? [String: Any] {
            if let id = d["id"] as? String, id.hasSuffix(suffix), let s = d["summary"] as? String, !s.isEmpty {
                hits.append(s)
            }
            d.values.forEach(walk)
        } else if let a = node as? [Any] {
            a.forEach(walk)
        }
    }
    walk(template)
    return hits.count == 1 ? hits[0] : nil
}

/// Row 337 / 363: the `fill_stroke_widget` template's one node whose id ends
/// with `suffix`; nil when the template is absent or no node, or two, end so.
func fillStrokeTemplateNode(_ suffix: String, data: [String: Any]? = WorkspaceData.load()?.data) -> [String: Any]? {
    guard let template = (data?["templates"] as? [String: Any])?["fill_stroke_widget"] else { return nil }
    var hits: [[String: Any]] = []
    func walk(_ node: Any) {
        if let d = node as? [String: Any] {
            if let id = d["id"] as? String, id.hasSuffix(suffix) { hits.append(d) }
            d.values.forEach(walk)
        } else if let a = node as? [Any] {
            a.forEach(walk)
        }
    }
    walk(template)
    return hits.count == 1 ? hits[0] : nil
}

/// Row 363: a toolbar button does what the template's node does: each
/// of its `click` behaviours whose `condition` holds in the LIVE `state` scope
/// (``buildLiveStateMap``: the selection's paint, and `fill_on_top` as the
/// widget shows it) runs its action through the action dispatcher, whose scope
/// is that same selection-aware map (COLORTIERS). So Color runs
/// `set_fill_type_solid`, Gradient `set_fill_type_gradient`, and None
/// `set_fill_none` or `set_stroke_none` by `fill_on_top`, on the SELECTION, as
/// the web toolbar (which renders the template) does. Main's native buttons
/// wrote only the app defaults, and Gradient was disabled.
func toolbarModeClick(_ summarySuffix: String, model: Model) {
    guard let ws = WorkspaceData.load(), let node = fillStrokeTemplateNode(summarySuffix, data: ws.data),
          let behaviors = node["behavior"] as? [[String: Any]] else { return }
    let scope: [String: Any] = ["state": buildLiveStateMap(ws: ws, model: model)]
    for b in behaviors where (b["event"] as? String) == "click" {
        if let condition = b["condition"] as? String, !evaluate(condition, context: scope).toBool() { continue }
        guard let action = b["action"] as? String else { continue }
        LayersPanel.dispatchYamlAction(action, model: model, params: b["params"] as? [String: Any] ?? [:])
    }
}

/// Row 364: a click on a `FillStrokeWidget` square is the template's
/// `fill_swatch` / `stroke_swatch` click, `set: { fill_on_top: ... }`: a STORE
/// write (which the `apply_fill_on_top` hook mirrors into the model). A widget
/// click reads `state.*` from the store, as the reference does, so a square
/// that moved only `model.fillOnTop` left every later click on the old side
/// (the Color panel's None cleared the fill with the stroke on top).
func fillStrokeSquareClick(isFill: Bool, model: Model) {
    model.stateStore.set("fill_on_top", isFill)
    model.fillOnTop = isFill
}

/// Fill/Stroke overlapping squares widget for the toolbar.
struct FillStrokeWidget: View {
    @ObservedObject var model: Model
    var onDoubleClick: (Bool) -> Void

    private let squareSize: CGFloat = 28
    private let offset: CGFloat = 10
    private let totalSize: CGFloat = 46

    var body: some View {
        ZStack {
            // Swap arrow — double-headed L bending around the
            // upper-right of the icon. The horizontal leg points
            // left (toward the fill square) with an arrow head;
            // the vertical leg points down (toward the stroke
            // square) with another arrow head. The standard
            // swap-fill-stroke affordance.
            Button(action: swapColors) {
                SwiftUI.Canvas { context, _ in
                    var path = SwiftUI.Path()
                    // Left arrow tip (4, 4) with head wings.
                    path.move(to: CGPoint(x: 7, y: 1))
                    path.addLine(to: CGPoint(x: 4, y: 4))    // tip
                    path.addLine(to: CGPoint(x: 7, y: 7))
                    path.move(to: CGPoint(x: 4, y: 4))       // back to tip
                    path.addLine(to: CGPoint(x: 12, y: 4))   // along top
                    path.addLine(to: CGPoint(x: 12, y: 12))  // down the right
                    // Bottom arrow tip (12, 12) with head wings.
                    path.move(to: CGPoint(x: 9, y: 9))
                    path.addLine(to: CGPoint(x: 12, y: 12))
                    path.addLine(to: CGPoint(x: 15, y: 9))
                    context.stroke(
                        path,
                        with: .color(.white),
                        style: StrokeStyle(lineWidth: 1.4, lineCap: .round, lineJoin: .round)
                    )
                }
                .frame(width: 16, height: 16)
            }
            .buttonStyle(.plain)
            // Row 337: named as the template names it ("Swap").
            .accessibilityLabel(SwiftUI.Text(fillStrokeTemplateSummary("swap_btn") ?? ""))
            .position(x: totalSize - 4, y: 4)

            // Default reset (bottom-left corner)
            Button(action: resetDefaults) {
                SwiftUI.Canvas { context, size in
                    // Small squares icon for reset
                    let fillRect = CGRect(x: 0, y: 4, width: 8, height: 8)
                    context.fill(SwiftUI.Path(fillRect), with: .color(.white))
                    let strokeRect = CGRect(x: 4, y: 0, width: 8, height: 8)
                    context.stroke(SwiftUI.Path(strokeRect), with: .color(.white), lineWidth: 1.5)
                }
                .frame(width: 14, height: 14)
            }
            .buttonStyle(.plain)
            // Row 337: named as the template names it ("Default").
            .accessibilityLabel(SwiftUI.Text(fillStrokeTemplateSummary("reset_btn") ?? ""))
            .position(x: 4, y: totalSize - 4)

            // Fill always at upper-left, stroke always at lower-right.
            // ZStack render order determines z-order: render the
            // INACTIVE one first (behind) and the active one second
            // (on top). Without this, switching active swapped the
            // squares' positions instead of just changing what's on
            // top — surprising, and against the convention every
            // vector illustration application follows.
            if model.fillOnTop {
                fillStrokeSquare(isFill: false)
                    .position(x: offset + squareSize / 2, y: offset + squareSize / 2)
                fillStrokeSquare(isFill: true)
                    .position(x: squareSize / 2, y: squareSize / 2)
            } else {
                fillStrokeSquare(isFill: true)
                    .position(x: squareSize / 2, y: squareSize / 2)
                fillStrokeSquare(isFill: false)
                    .position(x: offset + squareSize / 2, y: offset + squareSize / 2)
            }
        }
        .frame(width: totalSize, height: totalSize)
    }

    @ViewBuilder
    private func fillStrokeSquare(isFill: Bool) -> some View {
        // Resolved through the ONE reader — selection first (so the widget
        // tracks the canvas), then the per-document default, then the app tier,
        // and the declared workspace default for a Mixed selection. Reading
        // `model.defaultFill` here on its own skipped the app tier, so a cold
        // launch drew this square as NO PAINT while the Color panel showed
        // white (COLORTIERS).
        let color: SwiftUI.Color? = liveSwatchPaint(model: model, isFill: isFill)
            .map(swiftColor)

        ZStack {
            if let c = color {
                if isFill {
                    // Solid fill square
                    Rectangle()
                        .fill(c)
                        .frame(width: squareSize, height: squareSize)
                        .border(SwiftUI.Color.gray.opacity(0.5), width: 0.5)
                } else {
                    // Stroke square: thick colored border, transparent
                    // center (hollow ring). The standard
                    // stroke-swatch convention; the user can see the
                    // fill behind through the center when stroke is
                    // on top.
                    Rectangle()
                        .fill(SwiftUI.Color.clear)
                        .frame(width: squareSize, height: squareSize)
                        .overlay(
                            Rectangle()
                                .stroke(c, lineWidth: 5)
                        )
                }
            } else {
                // None state: a white face with the red diagonal across it —
                // drawn by the SHARED ``swatchNoneDiagonalPath`` /
                // ``swatchNoneDiagonalLineWidth``, not hand-rolled here. This
                // is the third place the same indicator is drawn (the YAML
                // `color_swatch` renderer and Rust's `NONE_DIAG_SVG` are the
                // others) and it used to be the odd one out: a flat
                // `lineWidth: 2` on a 28pt square is 7.1% where both of the
                // others draw 8%.
                ZStack {
                    Rectangle()
                        .fill(SwiftUI.Color.white)
                        .frame(width: squareSize, height: squareSize)
                    swatchNoneDiagonalPath(size: squareSize)
                        .stroke(SwiftUI.Color.red,
                                lineWidth: swatchNoneDiagonalLineWidth(size: squareSize))
                        .frame(width: squareSize, height: squareSize)
                }
            }
        }
        // Force the entire square's bounds to hit-test, even where
        // the fill is transparent (hollow stroke swatch). Without
        // contentShape, clicks on the stroke ring's center fell
        // through and the active-target switch never fired.
        .contentShape(Rectangle().size(width: squareSize, height: squareSize))
        .onTapGesture(count: 2) {
            onDoubleClick(isFill)
        }
        .onTapGesture(count: 1) {
            // Single click brings this square to front
            fillStrokeSquareClick(isFill: isFill, model: model)
        }
    }

    /// The arrow does what the template's node does, the action
    /// `swap_fill_stroke` (row 786).
    func swapColors() {
        toolbarModeClick("swap_btn", model: model)
    }

    /// The Default button does what the template's node does, the action
    /// `reset_fill_stroke` (row 783).
    func resetDefaults() {
        toolbarModeClick("reset_btn", model: model)
    }

    private func swiftColor(_ c: Color) -> SwiftUI.Color {
        let (r, g, b, a) = c.toRgba()
        return SwiftUI.Color(nsColor: NSColor(red: r, green: g, blue: b, alpha: a))
    }
}

