import AppKit
import Foundation

// MARK: - Tool context

/// Facade passed to tools giving access to model, controller, and canvas services.
class ToolContext {
    let model: Model
    let controller: Controller
    let hitTestSelection: (NSPoint) -> Bool
    let hitTestHandle: (NSPoint) -> (path: ElementPath, anchorIdx: Int, handleType: String)?
    let hitTestText: (NSPoint) -> (ElementPath, Text)?
    let hitTestPathCurve: (Double, Double) -> (ElementPath, Element)?
    let requestUpdate: () -> Void
    let drawElementOverlayFn: (CGContext, Element, SelectionKind) -> Void

    init(model: Model,
         controller: Controller,
         hitTestSelection: @escaping (NSPoint) -> Bool,
         hitTestHandle: @escaping (NSPoint) -> (path: ElementPath, anchorIdx: Int, handleType: String)?,
         hitTestText: @escaping (NSPoint) -> (ElementPath, Text)?,
         hitTestPathCurve: @escaping (Double, Double) -> (ElementPath, Element)?,
         requestUpdate: @escaping () -> Void,
         drawElementOverlay: @escaping (CGContext, Element, SelectionKind) -> Void) {
        self.model = model
        self.controller = controller
        self.hitTestSelection = hitTestSelection
        self.hitTestHandle = hitTestHandle
        self.hitTestText = hitTestText
        self.hitTestPathCurve = hitTestPathCurve
        self.requestUpdate = requestUpdate
        self.drawElementOverlayFn = drawElementOverlay
    }

    var document: Document { model.document }

    func snapshot() { model.snapshot() }
}

// MARK: - Keyboard modifiers

/// Modifier keys passed to `onKeyEvent`. `cmd` is true if the platform's
/// command key (NSEvent.modifierFlags.command on macOS) is held.
public struct KeyMods {
    public var shift: Bool
    public var ctrl: Bool
    public var alt: Bool
    public var cmd: Bool
    public init(shift: Bool = false, ctrl: Bool = false, alt: Bool = false, cmd: Bool = false) {
        self.shift = shift; self.ctrl = ctrl; self.alt = alt; self.cmd = cmd
    }
}

/// The modifier key that a `flagsChanged` event is about, by the name a tool
/// knows it under, and whether it went down. Nil for Caps Lock, Fn and the rest.
func modifierKeyChange(keyCode: UInt16, flags: NSEvent.ModifierFlags) -> (key: String, down: Bool)? {
    switch keyCode {
    case 56, 60: return ("Shift", flags.contains(.shift))
    case 58, 61: return ("Alt", flags.contains(.option))
    case 59, 62: return ("Control", flags.contains(.control))
    case 54, 55: return ("Meta", flags.contains(.command))
    default: return nil
    }
}

// MARK: - CanvasTool protocol

/// Interface for canvas interaction tools.
protocol CanvasTool: AnyObject {
    func onPress(_ ctx: ToolContext, x: Double, y: Double, shift: Bool, alt: Bool)
    func onMove(_ ctx: ToolContext, x: Double, y: Double, shift: Bool, alt: Bool, dragging: Bool)
    func onRelease(_ ctx: ToolContext, x: Double, y: Double, shift: Bool, alt: Bool)
    func onDoubleClick(_ ctx: ToolContext, x: Double, y: Double)
    func onKey(_ ctx: ToolContext, keyCode: UInt16) -> Bool
    func onKeyUp(_ ctx: ToolContext, keyCode: UInt16) -> Bool
    /// A bare Shift, Alt, Control or Meta, under that name, went down or up.
    func onModifierKey(_ ctx: ToolContext, _ key: String, down: Bool, _ mods: KeyMods)
    func drawOverlay(_ ctx: ToolContext, _ cgCtx: CGContext)
    func activate(_ ctx: ToolContext)
    func deactivate(_ ctx: ToolContext)

    // Optional in-place text editing surface (default no-op for most tools).
    func capturesKeyboard() -> Bool
    func isEditing() -> Bool
    func cursorOverride() -> String?
    func pasteText(_ ctx: ToolContext, _ text: String) -> Bool
    func onKeyEvent(_ ctx: ToolContext, _ key: String, _ mods: KeyMods) -> Bool
    /// True when the tool takes the named `key` BEFORE the app's shortcuts
    /// (a YAML tool's `claims_keys`); its handler owns the fall-through.
    func claimsKey(_ key: String) -> Bool
    /// Hand the tool document facts its host knows and its own store does not
    /// (the Artboards panel's `artboards_panel_selection_ids`).
    func setDocumentFacts(_ facts: [String: Any])
    /// ⛔ REQUIREMENTS, not only extension defaults: the host holds the tool
    /// as `CanvasTool`, and a method declared only in the extension dispatches
    /// statically to the default there, so a YamlTool's override never ran and
    /// a canvas Alt+click's dialog was dropped (found 2026-10-24).
    func takeOpenedDialog() -> (id: String, params: [String: Any])?
}

/// Default implementations for optional protocol methods.
extension CanvasTool {
    func onDoubleClick(_ ctx: ToolContext, x: Double, y: Double) {}
    func onKey(_ ctx: ToolContext, keyCode: UInt16) -> Bool { false }
    func onKeyUp(_ ctx: ToolContext, keyCode: UInt16) -> Bool { false }
    func onModifierKey(_ ctx: ToolContext, _ key: String, down: Bool, _ mods: KeyMods) {}
    func activate(_ ctx: ToolContext) {}
    func deactivate(_ ctx: ToolContext) {}
    func capturesKeyboard() -> Bool { false }
    /// A dialog this tool's last event opened, handed to the host and closed
    /// in the tool: its id and its params, resolved in the tool's own scope.
    /// The host opens it in the model's store. Nil when the event opened none
    /// (Rust `CanvasTool::take_opened_dialog`).
    func takeOpenedDialog() -> (id: String, params: [String: Any])? { nil }
    func isEditing() -> Bool { false }
    func cursorOverride() -> String? { nil }
    func pasteText(_ ctx: ToolContext, _ text: String) -> Bool { false }
    func onKeyEvent(_ ctx: ToolContext, _ key: String, _ mods: KeyMods) -> Bool { false }
    func claimsKey(_ key: String) -> Bool { false }
    func setDocumentFacts(_ facts: [String: Any]) {}
}

// MARK: - Helpers

// MARK: - Shared tool constants

let hitRadius: CGFloat = 8.0        // pixels to detect a click on a control point
let handleDrawSize: CGFloat = 10.0  // diameter of control-point handles in pixels
let dragThreshold: Double = 4.0     // pixels of movement before a click becomes a drag
let pasteOffset: Double = 24.0      // translation in pt applied when pasting
let polygonSides = 5                // default number of sides for the polygon tool
let flattenSteps = elementFlattenSteps  // shared constant from Element.swift

let toolSelectionColor = CGColor(srgbRed: 0, green: 0.47, blue: 1.0, alpha: 1.0)

func constrainAngle(_ sx: Double, _ sy: Double, _ ex: Double, _ ey: Double) -> (Double, Double) {
    let dx = ex - sx, dy = ey - sy
    let dist = hypot(dx, dy)
    guard dist > 0 else { return (ex, ey) }
    let angle = atan2(dy, dx)
    let snapped = (angle / (.pi / 4)).rounded() * (.pi / 4)
    return (sx + dist * cos(snapped), sy + dist * sin(snapped))
}

// regularPolygonPoints lives in Geometry/RegularShapes.swift.

// MARK: - Tool registry

/// Look up a tool spec inside an already-loaded workspace and build
/// a YamlTool from it. Returns nil only when the spec is missing or
/// malformed — workspace failure is reported by [loadWorkspaceTools]
/// up-front, not per call. The dispatcher in CanvasSubwindow keys
/// the tool dict with optional chaining (tools[currentTool]?), so a
/// missing tool downgrades to a no-op rather than a crash.
func loadYamlTool(_ id: String, in ws: WorkspaceData) -> YamlTool? {
    guard let tools = ws.data["tools"] as? [String: Any],
          let spec = tools[id] as? [String: Any] else {
        return nil
    }
    return YamlTool.fromWorkspaceTool(spec)
}

/// Load workspace tools and assemble the registry. Tiered failure
/// modes:
///   * Workspace nil → fatalError. The whole app cannot run without
///     workspace.json; failing fast is correct.
///   * Per-tool nil → log + omit. Other tools still load, the omitted
///     tool just won't activate when chosen. This is the right
///     trade-off because adding a new tool spec shouldn't be able to
///     brick the app.
/// Native-only tools (Type / TypeOnPath per NATIVE_BOUNDARY.md §6)
/// are added unconditionally.
func createTools() -> [Tool: CanvasTool] {
    guard let ws = WorkspaceData.load() else {
        fatalError("workspace/workspace.json missing or malformed — cannot run without it")
    }
    let yamlTools: [(Tool, String)] = [
        (.selection,           "selection"),
        (.partialSelection,    "partial_selection"),
        (.interiorSelection,   "interior_selection"),
        (.pen,                 "pen"),
        (.addAnchorPoint,      "add_anchor_point"),
        (.deleteAnchorPoint,   "delete_anchor_point"),
        (.anchorPoint,         "anchor_point"),
        (.pencil,              "pencil"),
        (.pathEraser,          "path_eraser"),
        (.smooth,              "smooth"),
        (.line,                "line"),
        (.rect,                "rect"),
        (.roundedRect,         "rounded_rect"),
        (.ellipse,             "ellipse"),
        (.polygon,             "polygon"),
        (.star,                "star"),
        (.lasso,               "lasso"),
        // Navigation + transform + utility tools. These are ordinary bundle
        // YamlTools (workspace/tools/*.yaml) and were simply never added to
        // this list, so `activeTool` fell back to the selection tool — they
        // were SELECTED (highlight + cursor from the Tool enum) but a drag
        // did selection instead of acting. Their handler effects are
        // implemented in YamlToolEffects (doc.pan.apply / doc.zoom.* /
        // doc.scale|rotate|shear.apply / doc.magic_wand.apply / doc.paintbrush
        // / doc.blob_brush / doc.artboard.* / doc.eyedropper.*). The few
        // verbs not yet in the Swift runtime (doc.snapshot.restore for the
        // transform tools' Escape-cancel; doc.blob_brush.sweep_sample for the
        // blob hover preview) no-op via runEffects' unknown-verb skip, so the
        // core drag still works; those are filled in separately.
        (.hand,                "hand"),
        (.zoom,                "zoom"),
        (.scale,               "scale"),
        (.rotate,              "rotate"),
        (.shear,               "shear"),
        (.magicWand,           "magic_wand"),
        (.paintbrush,          "paintbrush"),
        (.blobBrush,           "blob_brush"),
        (.artboard,            "artboard"),
        (.eyedropper,          "eyedropper"),
        (.gradient,            "gradient"),
    ]
    var registry: [Tool: CanvasTool] = [
        .typeTool:   TypeTool(),
        .typeOnPath: TypeOnPathTool(),
    ]
    for (kind, id) in yamlTools {
        if let tool = loadYamlTool(id, in: ws) {
            registry[kind] = tool
        } else {
            NSLog("[Jas] tool \"%@\" not loaded — workspace.json missing the spec", id)
        }
    }
    return registry
}


/// The notice that the active layer takes no new drawing
/// (`workspace/dialogs/drawing_refused_notice.yaml`, where the words are). The
/// drawing tools open it from their YAML; the type tools give it here.
let drawingRefusedNotice: (id: String, params: [String: Any]) = ("drawing_refused_notice", [:])

/// After a tool event, open in the model's store the dialog that the tool
/// opened on its private one. Rust `ffi_pointer::jas_pointer_event`'s tail.
func handOffToolEvent(_ tool: CanvasTool, model: Model) {
    if let opened = tool.takeOpenedDialog() {
        openToolDialog(opened, model: model)
    }
}

/// Open in the MODEL's store a dialog a tool opened: the same `open_dialog`
/// effect an action runs, so the dialog's `init` evaluates in the app's scope.
/// The params arrive RESOLVED in the tool's scope and the effect evaluates each
/// as an expression, so each travels as a literal (``toolParamLiteral(_:)``);
/// a param with no literal opens nothing. Rust `ffi::open_tool_dialog`.
@discardableResult
func openToolDialog(_ opened: (id: String, params: [String: Any]), model: Model) -> Bool {
    var literal: [String: Any] = [:]
    for (k, v) in opened.params {
        guard let expr = toolParamLiteral(v) else { return false }
        literal[k] = expr
    }
    let ws = WorkspaceData.load()
    runEffects([["open_dialog": ["id": opened.id, "params": literal] as [String: Any]]],
               ctx: [:], store: model.stateStore,
               actions: ws?.actions(), dialogs: ws?.data["dialogs"] as? [String: Any],
               model: model)
    return model.stateStore.getDialogId() == opened.id
}

/// A resolved value as an expression that evaluates back to it: a string in
/// single quotes (nil when it holds one), a number or bool as its text, null.
/// Rust `ffi::tool_param_literal`.
func toolParamLiteral(_ v: Any) -> String? {
    if v is NSNull { return "null" }
    if let n = v as? NSNumber {
        if String(cString: n.objCType) == "c" || String(cString: n.objCType) == "B" { return n.boolValue ? "true" : "false" }
        return n.stringValue
    }
    if let s = v as? String { return s.contains("'") ? nil : "'\(s)'" }
    return nil
}
