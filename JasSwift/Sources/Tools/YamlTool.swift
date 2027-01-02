// YAML-driven canvas tool — the Swift analogue of
// jas_dioxus/src/tools/yaml_tool.rs.
//
// Parses a tool spec (typically from workspace.json under `tools.<id>`)
// into a ToolSpec, seeds a private StateStore with its state defaults,
// and routes CanvasTool events through the declared handlers via
// runEffects + buildYamlToolEffects.
//
// Swift YAML tool-runtime migration (see SWIFT_TOOL_RUNTIME.md): CanvasTool
// conformance, event dispatch, AND overlay rendering are implemented — the
// spec's overlay declarations dispatch all 16 render types when drawn.

import AppKit
import Foundation

// MARK: - ToolSpec

/// Pure cursor rule for YAML-driven tools (Row 528). Maps `(toolId, specCursor,
/// toolState)` to the canonical cursor token. Twin of Rust
/// `cursor_for_yaml_tool_state` in `jas_dioxus/src/tools/yaml_tool.rs` and
/// pinned against `test_fixtures/cursor_states/cursor_states.json`.
public func cursorForYamlToolState(
    toolId: String,
    specCursor: String?,
    toolState: [String: Any]?
) -> String? {
    func readStr(_ key: String) -> String {
        toolState?[key] as? String ?? ""
    }
    func readBool(_ key: String) -> Bool {
        jsonBool(toolState?[key]) ?? false
    }
    switch toolId {
    case "hand":
        return readStr("mode") == "panning" ? "grabbing" : specCursor
    case "zoom":
        return readBool("alt_held") ? "zoom-out" : specCursor
    case "artboard":
        func resizeCursor(for pos: String) -> String {
            switch pos {
            case "nw", "se": return "nwse-resize"
            case "ne", "sw": return "nesw-resize"
            case "n", "s":   return "ns-resize"
            case "e", "w":   return "ew-resize"
            default:         return "default"
            }
        }
        switch readStr("mode") {
        case "moving", "moving_pending":
            return "move"
        case "duplicating", "duplicating_pending":
            return "copy"
        case "resizing":
            return resizeCursor(for: readStr("hit_handle_pos"))
        case "creating":
            return "crosshair"
        default:
            break
        }
        let hover = readStr("hover_kind")
        if hover.hasPrefix("handle:") {
            return resizeCursor(for: String(hover.dropFirst("handle:".count)))
        }
        switch hover {
        case "interior":
            return readBool("alt_held") ? "copy" : "move"
        case "empty":
            return "crosshair"
        default:
            return specCursor
        }
    case "gradient":
        if readStr("handle").isEmpty { return specCursor }
        return readStr("mode") == "handle" ? "grabbing" : "grab"
    case "selection":
        // The box with handles: the pointer that its probe has told.
        let over = readStr("box_cursor")
        return over.isEmpty ? specCursor : over
    default:
        return specCursor
    }
}

/// Parsed shape of a tool YAML spec. Pure data — no evaluator or
/// model references.
struct ToolSpec {
    let id: String
    let cursor: String?
    let menuLabel: String?
    let shortcut: String?
    /// Keys this tool's `on_keydown` takes BEFORE the app's shortcuts
    /// (`claims_keys:`), because the handler owns their fall-through (the
    /// Artboard tool's Delete). Rust `ToolSpec::claims_keys`.
    let claimsKeys: [String]
    /// An expression over the tool's state (`claims_keys_if:`): while it is
    /// false the keys are the app's. Nil: always. Rust `claims_keys_if`.
    let claimsKeysIf: String?
    /// Shift or Alt pressed or let go while the pointer rests runs the last
    /// move again with the keys as they are now (`follows_modifiers:`, see
    /// `CanvasTool.moveToRepeat`). Rust `ToolSpec::follows_modifiers`.
    let followsModifiers: Bool
    /// What the tool lets catch, entry by entry (`snap:`, see
    /// specification/SNAPPING.md, *For the tools*).
    let snap: [[String: Any]]
    /// Initial values for `$tool.<id>.<var>` state.
    let stateDefaults: [String: Any]
    /// Event handlers keyed by event name (on_mousedown, on_mousemove,
    /// on_mouseup, on_enter, on_leave, on_dblclick, on_keydown). Each
    /// value is the raw effect list.
    let handlers: [String: [Any]]
    /// Overlay declarations. Most tools have zero or one entry; the
    /// transform-tool family (Scale / Rotate / Shear) uses multiple
    /// to layer the reference-point cross over the drag-time bbox
    /// ghost. Each entry's `guardExpr` is evaluated independently.
    let overlay: [OverlaySpec]

    /// Parse a workspace tool dict, typically from `workspace.json`
    /// under `tools.<id>`. Returns nil if required `id` is missing.
    static func fromWorkspaceTool(_ spec: [String: Any]) -> ToolSpec? {
        guard let id = spec["id"] as? String else { return nil }
        return ToolSpec(
            id: id,
            cursor: spec["cursor"] as? String,
            menuLabel: spec["menu_label"] as? String,
            shortcut: spec["shortcut"] as? String,
            claimsKeys: (spec["claims_keys"] as? [Any])?.compactMap { $0 as? String } ?? [],
            claimsKeysIf: spec["claims_keys_if"] as? String,
            followsModifiers: spec["follows_modifiers"] as? Bool ?? false,
            snap: spec["snap"] as? [[String: Any]] ?? [],
            stateDefaults: parseStateDefaults(spec["state"]),
            handlers: parseHandlers(spec["handlers"]),
            overlay: parseOverlay(spec["overlay"])
        )
    }

    /// Fetch a handler by event name. Returns an empty list when the
    /// event has no declared handler — callers treat that as a no-op.
    func handler(_ eventName: String) -> [Any] {
        handlers[eventName] ?? []
    }
}

/// Tool-overlay declaration — a guard expression plus a render dict.
struct OverlaySpec {
    /// Expression that must evaluate truthy for the overlay to draw.
    /// nil → always draw.
    let guardExpr: String?
    /// The `render:` subtree; shape depends on the overlay type.
    let render: [String: Any]
}

private func parseStateDefaults(_ val: Any?) -> [String: Any] {
    guard let map = val as? [String: Any] else { return [:] }
    var out: [String: Any] = [:]
    for (key, defn) in map {
        if let d = defn as? [String: Any] {
            // Long form `{ default: <value>, enum?: [...] }`.
            out[key] = d["default"] ?? NSNull()
        } else {
            // Shorthand: the value is the default directly.
            out[key] = defn
        }
    }
    return out
}

private func parseHandlers(_ val: Any?) -> [String: [Any]] {
    guard let map = val as? [String: Any] else { return [:] }
    var out: [String: [Any]] = [:]
    for (name, effects) in map {
        if let arr = effects as? [Any] { out[name] = arr }
    }
    return out
}

private func parseOverlayEntry(_ obj: [String: Any]) -> OverlaySpec? {
    guard let render = obj["render"] as? [String: Any] else { return nil }
    return OverlaySpec(guardExpr: obj["if"] as? String, render: render)
}

private func parseOverlay(_ val: Any?) -> [OverlaySpec] {
    // Accept either a single {if, render} object (most tools) or a
    // list of such objects (transform-tool family). Both produce
    // the same [OverlaySpec] downstream.
    if let obj = val as? [String: Any] {
        return parseOverlayEntry(obj).map { [$0] } ?? []
    }
    if let arr = val as? [Any] {
        return arr.compactMap { ($0 as? [String: Any]).flatMap(parseOverlayEntry) }
    }
    return []
}

// MARK: - YamlTool

/// App-level `state.*` keys bridged into a tool's self-contained store
/// before each event dispatch (via `syncAppState`) so commit-effects read
/// live document values instead of the tool store's empty defaults. This
/// is an ALLOWLIST: keys a tool's own handlers WRITE to the global
/// namespace (e.g. `transform_reference_point`, written by the
/// scale/rotate/shear tools mid-gesture) are deliberately absent so the
/// bridge can never clobber a mid-gesture handler write. The set must stay
/// identical across all four apps for cross-language equivalence. Mirrors
/// the Rust `BRIDGED_STATE_KEYS` in jas_dioxus/src/tools/yaml_tool.rs. See
/// BLOB_BRUSH_TOOL.md and TESTING_STRATEGY.md.
let bridgedStateKeys: [String] = [
    // Which paint the Gradient tool edits (GRADIENT_TOOL.md).
    "fill_on_top",
    "fill_color",
    "stroke_color",
    "stroke_brush",
    "stroke_brush_overrides",
    "blob_brush_size",
    "blob_brush_angle",
    "blob_brush_roundness",
    "blob_brush_fidelity",
    "blob_brush_keep_selected",
    "blob_brush_merge_only_with_selection",
    // Paintbrush tool options (state.paintbrush_*). All declared in
    // state.yaml; none are handler-written (the runtime edit state is
    // tool-scoped tool.paintbrush.*), so they are safe to bridge. Without
    // these the live paintbrush commits with fit_error=0 (no smoothing),
    // ignores fill_new_strokes, and the Alt-edit threshold collapses to 0.
    "paintbrush_fidelity",
    "paintbrush_fill_new_strokes",
    "paintbrush_keep_selected",
    "paintbrush_edit_selected_paths",
    "paintbrush_edit_within",
    // Magic Wand tool options (state.magic_wand_*). All declared in
    // state.yaml; none are handler-written (the wand is a single-click
    // tool with no tool-scoped state), so they are safe to bridge.
    // Without these the live wand commits against the default
    // MagicWandConfig and IGNORES every Magic Wand Panel adjustment — a
    // user who tightens the fill tolerance or unchecks Fill Color sees no
    // effect on the next click. Same self-contained-store disconnect the
    // blob/paintbrush fill bug had. See MAGIC_WAND_TOOL.md.
    "magic_wand_fill_color",
    "magic_wand_fill_tolerance",
    "magic_wand_stroke_color",
    "magic_wand_stroke_tolerance",
    "magic_wand_stroke_weight",
    "magic_wand_stroke_weight_tolerance",
    "magic_wand_opacity",
    "magic_wand_opacity_tolerance",
    "magic_wand_blending_mode",
    // The options of the Scale tool (state.scale_*): a drag on the canvas
    // scales strokes and round corners, or not, as its dialog says.
    "scale_strokes",
    "scale_corners",
    // The stroke Weight, which the Paintbrush paints with when its brush has
    // no size of its own. The host lays the live Weight over the default.
    "stroke_width",
    // The Eyedropper's options (state.eyedropper_*). `eyedropper_cache` is
    // NOT here: the tool writes it itself.
    "eyedropper_fill",
    "eyedropper_stroke",
    "eyedropper_stroke_color",
    "eyedropper_stroke_weight",
    "eyedropper_stroke_cap_join",
    "eyedropper_stroke_align",
    "eyedropper_stroke_dash",
    "eyedropper_stroke_arrowheads",
    "eyedropper_stroke_profile",
    "eyedropper_stroke_brush",
    "eyedropper_opacity",
    "eyedropper_opacity_alpha",
    "eyedropper_opacity_blend",
    "eyedropper_character",
    "eyedropper_character_font",
    "eyedropper_character_size",
    "eyedropper_character_leading",
    "eyedropper_character_kerning",
    "eyedropper_character_tracking",
    "eyedropper_character_color",
    "eyedropper_paragraph",
    "eyedropper_paragraph_align",
    "eyedropper_paragraph_indent",
    "eyedropper_paragraph_space",
    "eyedropper_paragraph_hyphenate",
]

/// YAML-driven tool. Holds a parsed ToolSpec and a private StateStore
/// seeded with the tool's defaults. CanvasTool methods build the
/// `$event` scope, register the current document for doc-aware
/// primitives, and dispatch through runEffects.
///
/// The store is self-contained — mutations persist between calls on
/// this tool's own store only. Integrating with the app-wide store
/// happens when the YAML tool runtime takes over tool dispatch.
final class YamlTool: CanvasTool {
    let spec: ToolSpec
    private let store: StateStore
    /// Document facts the host knows and this tool's store does not, merged
    /// into every dispatch's `active_document` (Rust `document_facts`).
    private var documentFacts: [String: Any] = [:]

    /// The last pointer event since the tool was taken, and whether the button
    /// is down. What `moveToRepeat` repeats.
    private var lastPointer: (x: Double, y: Double, shift: Bool, alt: Bool, dragging: Bool)?

    /// Whether snapping was on at that event: its key is followed too.
    private var lastSnapping: Snapping?
    /// What the drag catches on, and what shows it.
    private(set) var snap = SnapHost()

    func moveToRepeat(shift: Bool, alt: Bool, snapping: Snapping?) -> (x: Double, y: Double, dragging: Bool)? {
        guard let last = lastPointer else { return nil }
        let otherKeys = spec.followsModifiers && (shift, alt) != (last.shift, last.alt)
        let catchesOtherwise = !spec.snap.isEmpty && (snapping == nil) != (lastSnapping == nil)
        return otherKeys || catchesOtherwise ? (last.x, last.y, last.dragging) : nil
    }

    func claimsKey(_ key: String) -> Bool {
        spec.claimsKeys.contains(key)
            && (spec.claimsKeysIf.map { evaluate($0, context: store.evalContext()).toBool() } ?? true)
    }

    func setDocumentFacts(_ facts: [String: Any]) { documentFacts = facts }

    init(spec: ToolSpec) {
        self.spec = spec
        self.store = StateStore()
        self.store.initTool(spec.id, defaults: spec.stateDefaults)
    }

    /// Convenience: parse the workspace dict, returning nil on invalid
    /// spec (missing id).
    static func fromWorkspaceTool(_ spec: [String: Any]) -> YamlTool? {
        ToolSpec.fromWorkspaceTool(spec).map(YamlTool.init)
    }

    /// Read a tool-local state value. Primary use: tests observing
    /// what a handler wrote to `$tool.<id>.<key>`.
    func toolState(_ key: String) -> Any? {
        store.getTool(spec.id, key)
    }

    /// The workspace `state.fill_color` / `state.stroke_color` defaults, which
    /// ``syncAppState`` re-bases on when the selection is MIXED — the value
    /// Rust's `build_tool_state_map` lands there, since it rebuilds the bridged
    /// keys from `state_defaults()` on every call before overlaying the live
    /// fill / stroke.
    ///
    /// A `static let` is initialized lazily exactly once per process, which is
    /// the point: `WorkspaceData.load()` re-reads and re-parses the whole
    /// bundle, and `syncAppState` runs on the per-dispatch (mousemove) path.
    /// White / black are the bundle's own values, restated only as the fallback
    /// for a bundle that failed to load.
    private static let bridgedColorDefaults: (fill: Any, stroke: Any) = {
        let defaults = WorkspaceData.load()?.stateDefaults() ?? [:]
        return (defaults["fill_color"] ?? "#ffffff",
                defaults["stroke_color"] ?? "#000000")
    }()

    /// Read a GLOBAL `state.<key>` value out of this tool's own store.
    /// Primary use: tests observing handler-owned globals the
    /// transform-tool family writes mid-gesture (e.g.
    /// `transform_reference_point`, set by the rotate / shear / scale
    /// tools via an unscoped `set:` effect → StateStore.set → `state`).
    /// Mirrors Rust's `store.eval_context()["state"][key]` read in the
    /// rotate / shear seam tests.
    func globalState(_ key: String) -> Any? {
        store.get(key)
    }

    /// Bridge an ALLOWLIST of app-level keys into this tool's global
    /// `state.*` namespace (StateStore.set writes `state`, never the
    /// per-tool `tools` slots), so commit-effects read LIVE document
    /// values instead of the tool store's empty defaults. Without this
    /// the blob brush commits `fill=nil` (hollow) because its
    /// self-contained store never carries the document fill, and the tip
    /// only "worked" via the hardcoded 10.0 fallback in
    /// `blobBrushEffectiveTip`. Mirrors Rust's
    /// `CanvasTool::sync_global_state` override in
    /// jas_dioxus/src/tools/yaml_tool.rs.
    ///
    /// The allowlist — not a denylist — is what keeps handler-owned
    /// globals (e.g. `transform_reference_point`, written by the
    /// scale/rotate/shear tools mid-gesture) from being clobbered: they
    /// simply aren't in `bridgedStateKeys`.
    ///
    /// `fill_color` / `stroke_color` come from ``liveFillStrokeValues`` — the
    /// SINGLE source for that fact, shared with the panel-render scope
    /// (``liveAppStateOverrides``) exactly as Rust shares
    /// `live_fill_stroke_values` between `build_tool_state_map` and
    /// `build_live_state_map`. This bridge used to resolve the fact itself,
    /// mapping the model's default fill to white when it was `nil`, so the two
    /// readers answered one fact two ways: a paint the user had explicitly
    /// cleared was None to the Color panel and `#ffffff` to the next tool
    /// commit, and the selection — which the panel honours and this did not —
    /// was invisible to a commit made with something selected (CPTRIAGE).
    /// A MIXED selection has no single value, and the bridge then re-bases the
    /// key on its workspace default, mirroring Rust's rebuild-from-defaults.
    ///
    /// The blob-brush tip params + stroke brush slug/overrides ride
    /// `model.stateStore`, where the Color / Brushes panels write them, so they
    /// are copied from there when present.
    ///
    /// Called per-dispatch (at the top of `dispatch`, before `runEffects`)
    /// so a Color-panel fill change WHILE the blob brush is active is seen
    /// by the very next paint commit. Reuses the existing `store.set`
    /// path the seed helper used.
    func syncAppState(_ model: Model) {
        let (fill, stroke) = liveFillStrokeValues(model: model)
        store.set("fill_color", fill ?? YamlTool.bridgedColorDefaults.fill)
        store.set("stroke_color", stroke ?? YamlTool.bridgedColorDefaults.stroke)
        // The remaining bridged keys (blob brush tip params + stroke
        // brush slug/overrides) live on the shared model state store; copy
        // each through only when present so an absent key falls back to
        // the tool/workspace default rather than nil.
        for k in bridgedStateKeys where k != "fill_color" && k != "stroke_color" {
            if let v = model.stateStore.get(k) {
                store.set(k, v)
            }
        }
        // The Weight that a new shape takes (Rust `build_tool_state_map`).
        if let w = (model.defaultStroke ?? model.appDefaultStroke)?.width {
            store.set("stroke_width", w)
        }
    }

    // MARK: Event payload builders

    private func pointerPayload(
        _ type: String, x: Double, y: Double,
        shift: Bool, alt: Bool, model: Model,
        dragging: Bool? = nil
    ) -> [String: Any] {
        // Document-space coords. View-transform conversion mirrors
        // Rust's pointer_event_payload: doc-x = (x - viewOffsetX) /
        // zoom. With zoom == 0 (uninitialized model) doc-x == x —
        // the test scaffolding relies on this fallback so YAML tools
        // commit elements at their drag coords without a canvas
        // pan / zoom transform applied. Drawing tools (rect / line /
        // ellipse / pencil / pen) read $event.doc_x / doc_y when
        // committing geometry so a panned canvas doesn't displace
        // the new shape.
        let z = model.zoomLevel
        let docX = z == 0 ? x : (x - model.viewOffsetX) / z
        let docY = z == 0 ? y : (y - model.viewOffsetY) / z
        var p: [String: Any] = [
            "type": type,
            "x": x, "y": y,
            "doc_x": docX, "doc_y": docY,
            "modifiers": [
                "shift": shift, "alt": alt,
                "ctrl": false, "meta": false,
            ],
        ]
        if let d = dragging { p["dragging"] = d }
        return p
    }

    /// Dispatch the handler for `eventName`. Registers the Model's
    /// document for doc-aware primitives, runs the handler's effects,
    /// then drops the registration. No-op when the event isn't declared.
    private func dispatch(
        _ eventName: String,
        payload: [String: Any],
        model: Model
    ) {
        let handlerEffects = spec.handler(eventName)
        if handlerEffects.isEmpty { return }
        // Bridge live app-level state (fill/stroke + blob brush tip params)
        // into this tool's global state.* namespace BEFORE running the
        // handler effects, so commit-effects (e.g. blob_brush's
        // doc.blob_brush.commit_painting reading state.fill_color) see real
        // document values rather than the tool store's empty defaults.
        // Runs per-dispatch — the same seam the live canvas exercises on
        // every press / move / release — so a mid-gesture Color-panel fill
        // change reaches the next commit. Mirrors Rust's
        // tool.sync_global_state(&app_state) call in workspace/app.rs.
        syncAppState(model)
        // Tools can `dispatch:` workspace actions from their handlers (e.g.
        // zoom.yaml's on_mouseup fires `dispatch: { action: zoom_in }` for
        // click-to-zoom). Without the actions catalog AND preferences in the
        // eval ctx, those dispatches silently no-op — and the Zoom/Hand tools
        // read view-state baselines via `active_document.zoom_level` /
        // `view_offset_x` / `view_offset_y`, so without an `active_document`
        // namespace those references resolve to null/0 and the very first
        // pan/zoom drag jumps from offset 0 instead of the current view
        // position. Mirrors Rust YamlTool::dispatch (loads actions +
        // preferences + active_document_payload into ctx). Workspace load is
        // cached, so this is cheap per-dispatch.
        let ws = WorkspaceData.load()
        let actions = ws?.actions()
        let preferences: Any = Preferences.current() ?? NSNull()
        let opts = model.document.artboardOptions
        var activeDocument: [String: Any] = [
            "view_offset_x": model.viewOffsetX,
            "view_offset_y": model.viewOffsetY,
            "zoom_level": model.zoomLevel,
            // G11: the innermost isolation entry, which the selection tool's
            // `hit_test(x, y, root)` scans inside (null when not isolated).
            "isolation_root": model.layersIsolationStack.last.map { $0 as Any } ?? NSNull(),
            // A drawing tool's press asks it.
            "drawing_refused": model.drawingRefused,
            "artboard_options": [
                "fade_region_outside_artboard": opts.fadeRegionOutsideArtboard,
                "update_while_dragging": opts.updateWhileDragging,
            ],
        ]
        activeDocument.merge(documentFacts) { _, fact in fact }
        let ctx: [String: Any] = [
            "event": payload,
            "active_document": activeDocument,
            "preferences": preferences,
        ]
        // Registration tears down on DocRegistration deinit — handler
        // panics still leave the doc-primitive slot clean.
        let _reg = registerDocument(model.document, zoom: model.zoomLevel)
        let effects = buildYamlToolEffects(model: model)
        // OP_LOG.md §9 (Increment 3b-B): this tool gesture OWNS the journal
        // transaction — pass the live Model so journaled verbs record into it,
        // and `actionName: "<tool-id> <event>"` (e.g. "selection on_mousemove")
        // so the committed transaction is named with the tool-qualified gesture
        // verb. runEffects names + commits at the owning batch. Mirrors Rust's
        // `format!("{} {}", self.spec.id, event_name)` (yaml_tool.rs) — the raw
        // event name alone would drop the tool-id prefix and diverge from the
        // shared goldens for every real gesture.
        let actionName = "\(spec.id) \(eventName)"
        model.gestureEvent {
            runEffects(handlerEffects, ctx: ctx, store: store,
                       actions: actions,
                       // A tool's `open_dialog` (Scale/Rotate/Shear Options, Artboard
                       // Options) resolves against the real dialog table and opens in
                       // this store; the host takes it with `takeOpenedDialog`.
                       dialogs: ws?.data["dialogs"] as? [String: Any],
                       platformEffects: effects,
                       model: model, actionName: actionName)
        }
        _ = _reg
    }

    // MARK: - CanvasTool

    func onPress(_ ctx: ToolContext, x: Double, y: Double, shift: Bool, alt: Bool) {
        lastPointer = (x, y, shift, alt, true)
        ctx.model.beginGesture()
        var payload = pointerPayload("mousedown", x: x, y: y, shift: shift, alt: alt, model: ctx.model)
        let (press, kept) = caught(&payload, press: true, ctx.model)
        dispatch("on_mousedown", payload: payload, model: ctx.model)
        if !spec.snap.isEmpty { snap.begin(press: press, kept: kept, model: ctx.model) }
        ctx.requestUpdate()
    }

    func onMove(_ ctx: ToolContext, x: Double, y: Double, shift: Bool, alt: Bool, dragging: Bool) {
        lastPointer = (x, y, shift, alt, dragging)
        var payload = pointerPayload("mousemove", x: x, y: y, shift: shift, alt: alt,
                                     model: ctx.model, dragging: dragging)
        caught(&payload, press: false, ctx.model)
        dispatch("on_mousemove", payload: payload, model: ctx.model)
        snap.handled(ctx.model)
        ctx.requestUpdate()
    }

    func takeOpenedDialog() -> (id: String, params: [String: Any])? {
        guard let id = store.getDialogId() else { return nil }
        let params = store.getDialogParams() ?? [:]
        while store.getDialogId() != nil { store.closeDialog() }
        return (id, params)
    }

    func onRelease(_ ctx: ToolContext, x: Double, y: Double, shift: Bool, alt: Bool) {
        lastPointer = (x, y, shift, alt, false)
        var payload = pointerPayload("mouseup", x: x, y: y, shift: shift, alt: alt, model: ctx.model)
        caught(&payload, press: false, ctx.model)
        dispatch("on_mouseup", payload: payload, model: ctx.model)
        snap.end()
        ctx.model.endGesture()
        ctx.requestUpdate()
    }

    func onDoubleClick(_ ctx: ToolContext, x: Double, y: Double) {
        // `doc_x` / `doc_y` as a press carries them (`pointerPayload`): the
        // selection tool's double-click hit-tests in document space (G11).
        let m = ctx.model, z = m.zoomLevel
        dispatch("on_dblclick",
                 payload: ["type": "dblclick", "x": x, "y": y,
                           "doc_x": z == 0 ? x : (x - m.viewOffsetX) / z,
                           "doc_y": z == 0 ? y : (y - m.viewOffsetY) / z],
                 model: ctx.model)
        ctx.requestUpdate()
    }

    func activate(_ ctx: ToolContext) {
        lastPointer = nil
        snap.forget()
        // Reset tool-local state to declared defaults, then fire on_enter.
        store.initTool(spec.id, defaults: spec.stateDefaults)
        dispatch("on_enter", payload: ["type": "enter"], model: ctx.model)
        ctx.requestUpdate()
    }

    func deactivate(_ ctx: ToolContext) {
        dispatch("on_leave", payload: ["type": "leave"], model: ctx.model)
        snap.forget()
        ctx.model.endGesture()
        ctx.requestUpdate()
    }

    func cursorOverride() -> String? {
        let toolCtx = store.evalContext()["tool"] as? [String: Any]
        let toolState = toolCtx?[spec.id] as? [String: Any]
        return cursorForYamlToolState(
            toolId: spec.id,
            specCursor: spec.cursor,
            toolState: toolState)
    }

    func onKeyEvent(_ ctx: ToolContext, _ key: String, _ mods: KeyMods) -> Bool {
        if spec.handler("on_keydown").isEmpty { return false }
        let payload: [String: Any] = [
            "type": "keydown",
            "key": key,
            "modifiers": [
                "shift": mods.shift, "alt": mods.alt,
                "ctrl": mods.ctrl, "meta": mods.cmd,
            ],
        ]
        dispatch("on_keydown", payload: payload, model: ctx.model)
        if key == "Escape" { snap.end() }
        ctx.requestUpdate()
        return true
    }

    /// Put the caught place into the event, in both coordinates. Returns the
    /// pointer on the page and the place that the tool gets.
    @discardableResult
    private func caught(_ event: inout [String: Any], press: Bool, _ model: Model) -> (at: BoxPoint, to: BoxPoint) {
        let at: BoxPoint = (event["doc_x"] as? Double ?? 0, event["doc_y"] as? Double ?? 0)
        lastSnapping = model.snapping
        if spec.snap.isEmpty { return (at, at) }
        var ctx = sees(model)
        ctx["event"] = event
        let _reg = registerDocument(model.document, zoom: model.zoomLevel)
        defer { _ = _reg }
        let keys = event["modifiers"] as? [String: Any]
        let pointer = SnapHost.Pointer(at: at, press: press, shift: keys?["shift"] as? Bool ?? false, alt: keys?["alt"] as? Bool ?? false)
        let to = snap.place(spec.snap, ctx, pointer, model)
        if to != at {
            let z = model.zoomLevel == 0 ? 1 : model.zoomLevel
            (event["doc_x"], event["doc_y"]) = (to.x, to.y)
            (event["x"], event["y"]) = (to.x * z + model.viewOffsetX, to.y * z + model.viewOffsetY)
        }
        return (at, to)
    }

    /// What the tool's expressions see now, outside a handler.
    private func sees(_ model: Model) -> [String: Any] {
        // What the app holds NOW: the paint on top may have changed since the last event.
        syncAppState(model)
        var evalCtx = store.evalContext()
        let opts = model.document.artboardOptions
        var activeDocument: [String: Any] = [
            "view_offset_x": model.viewOffsetX,
            "view_offset_y": model.viewOffsetY,
            "zoom_level": model.zoomLevel,
            "drawing_refused": model.drawingRefused,
            "isolation_root": model.layersIsolationStack.last.map { $0 as Any } ?? NSNull(),
            "artboard_options": [
                "fade_region_outside_artboard": opts.fadeRegionOutsideArtboard,
                "update_while_dragging": opts.updateWhileDragging,
            ],
        ]
        activeDocument.merge(documentFacts) { _, fact in fact }
        evalCtx["active_document"] = activeDocument
        // A guard may read a preference, as a handler does (the Zoom tool's marquee).
        evalCtx["preferences"] = Preferences.current() ?? NSNull()
        return evalCtx
    }

    func drawOverlay(_ ctx: ToolContext, _ cgCtx: CGContext) {
        drawOwnOverlay(ctx, cgCtx)
        snap.draw(ctx.model, cgCtx)
    }

    private func drawOwnOverlay(_ ctx: ToolContext, _ cgCtx: CGContext) {
        if spec.overlay.isEmpty { return }
        let _reg = registerDocument(ctx.model.document, zoom: ctx.model.zoomLevel)
        let evalCtx = sees(ctx.model)
        for overlay in spec.overlay {
            // Guard evaluates in the same scope the handler used.
            if let guardExpr = overlay.guardExpr,
               !evaluate(guardExpr, context: evalCtx).toBool() {
                continue
            }
            let render = overlay.render
            let type = render["type"] as? String ?? ""
            switch type {
            case "rect": drawRectOverlay(cgCtx, render, evalCtx)
            case "ellipse": drawEllipseOverlay(cgCtx, render, evalCtx)
            case "line": drawLineOverlay(cgCtx, render, evalCtx)
            case "polygon": drawPolygonOverlay(cgCtx, render, evalCtx)
            case "star": drawStarOverlay(cgCtx, render, evalCtx)
            case "buffer_polygon":
                drawBufferPolygonOverlay(cgCtx, render, model: ctx.model)
            case "buffer_polyline":
                drawBufferPolylineOverlay(cgCtx, render, evalCtx, model: ctx.model)
            case "pen_overlay": drawPenOverlay(cgCtx, render, evalCtx, model: ctx.model)
            case "partial_selection_overlay":
                drawPartialSelectionOverlay(cgCtx, render, evalCtx,
                                             model: ctx.model)
            case "oval_cursor":
                drawOvalCursorOverlay(cgCtx, render, evalCtx, model: ctx.model)
            case "cursor_color_chip":
                drawCursorColorChipOverlay(cgCtx, render, evalCtx)
            case "reference_point_cross":
                drawReferencePointCross(cgCtx, render, evalCtx,
                                         model: ctx.model)
            case "bbox_ghost":
                drawBBoxGhost(cgCtx, render, evalCtx, model: ctx.model)
            case "marquee_rect":
                drawMarqueeRectOverlay(cgCtx, render, evalCtx)
            case "artboard_resize_handles":
                drawArtboardResizeHandles(cgCtx, render, evalCtx,
                                          model: ctx.model)
            case "gradient_handles":
                drawGradientHandles(cgCtx, evalCtx, model: ctx.model)
            case "anchor_point_handles":
                drawAnchorPointHandles(cgCtx, evalCtx, model: ctx.model)
            case "selection_box":
                let drawn = (render["drawn"] as? String).flatMap { evaluate($0, context: evalCtx).toAny() }
                drawSelectionBox(cgCtx, drawn, model: ctx.model)
            case "gradient_line":
                let at = { (k: String) in evalOverlayNumber(render[k], evalCtx) }
                strokeCased(cgCtx, [CGPoint(x: at("x1"), y: at("y1")), CGPoint(x: at("x2"), y: at("y2"))])
            case "artboard_outline_preview":
                drawArtboardOutlinePreview(cgCtx, render, evalCtx,
                                           model: ctx.model)
            default: break
            }
        }
        _ = _reg
    }
}

// MARK: - Overlay rendering

/// Subset of SVG style properties the overlay renderer understands.
/// Internal (not private) so tests can observe parsed output.
struct OverlayStyle: Equatable {
    var fill: CGColor? = nil
    var stroke: CGColor? = nil
    var strokeWidth: CGFloat = 1
    var dash: [CGFloat] = []

    static func == (lhs: OverlayStyle, rhs: OverlayStyle) -> Bool {
        lhs.strokeWidth == rhs.strokeWidth
            && lhs.dash == rhs.dash
            && cgColorEquals(lhs.fill, rhs.fill)
            && cgColorEquals(lhs.stroke, rhs.stroke)
    }
}

private func cgColorEquals(_ a: CGColor?, _ b: CGColor?) -> Bool {
    switch (a, b) {
    case (nil, nil): return true
    case (.some(let x), .some(let y)): return x == y
    default: return false
    }
}

/// Parse a CSS-like "key: value; key: value" string into OverlayStyle.
/// Internal so tests can inspect the result.
func parseOverlayStyle(_ s: String) -> OverlayStyle {
    var style = OverlayStyle()
    for rule in s.split(separator: ";") {
        let trimmed = rule.trimmingCharacters(in: .whitespaces)
        guard let colon = trimmed.firstIndex(of: ":") else { continue }
        let key = String(trimmed[..<colon]).trimmingCharacters(in: .whitespaces)
        let value = String(trimmed[trimmed.index(after: colon)...])
            .trimmingCharacters(in: .whitespaces)
        switch key {
        case "fill": style.fill = parseOverlayColor(value)
        case "stroke": style.stroke = parseOverlayColor(value)
        case "stroke-width":
            if let n = Double(value) { style.strokeWidth = CGFloat(n) }
        case "stroke-dasharray":
            let parts = value.split(whereSeparator: { $0 == " " || $0 == "," })
            style.dash = parts.compactMap { Double($0).map { CGFloat($0) } }
        default: break
        }
    }
    return style
}

/// Parse `#rgb`, `#rrggbb`, `rgba(r,g,b,a)`, `rgb(r,g,b)`, `none`.
/// Internal so overlay tests can inspect parsing.
func parseOverlayColor(_ s: String) -> CGColor? {
    let t = s.trimmingCharacters(in: .whitespaces)
    if t == "none" { return nil }
    if t.hasPrefix("#") {
        // Expand 3-char hex (#rgb) to 6-char so Color.fromHex accepts it.
        var expanded = t
        let body = String(t.dropFirst())
        if body.count == 3, body.allSatisfy({ $0.isHexDigit }) {
            expanded = "#" + body.map { "\($0)\($0)" }.joined()
        }
        if let c = Color.fromHex(expanded) {
            let (r, g, b, a) = c.toRgba()
            return CGColor(srgbRed: r, green: g, blue: b, alpha: a)
        }
        return nil
    }
    if t.hasPrefix("rgba(") || t.hasPrefix("rgb(") {
        let open = t.firstIndex(of: "(")!
        let close = t.firstIndex(of: ")") ?? t.endIndex
        let inner = String(t[t.index(after: open)..<close])
        let parts = inner.split(separator: ",").map {
            $0.trimmingCharacters(in: .whitespaces)
        }
        guard parts.count >= 3,
              let r = Double(parts[0]), let g = Double(parts[1]),
              let b = Double(parts[2]) else { return nil }
        let a: Double = parts.count >= 4 ? (Double(parts[3]) ?? 1) : 1
        return CGColor(srgbRed: r / 255, green: g / 255, blue: b / 255, alpha: a)
    }
    // CSS named colors (e.g. the pencil / paintbrush preview specs' `stroke:
    // black`). Rust renders these for free — it hands the raw string to the
    // browser canvas, which understands named colors — so Swift must resolve
    // them too or those overlays paint nothing. Reuses the shared SVG
    // named-color map so overlay and element colors agree.
    if let c = svgNamedColor(t) {
        let (r, g, b, a) = c.toRgba()
        return CGColor(srgbRed: r, green: g, blue: b, alpha: a)
    }
    return nil
}

/// Evaluate a render field that may be a number literal or a string
/// expression. Missing → 0.
private func evalOverlayNumber(_ field: Any?, _ ctx: [String: Any]) -> Double {
    if let n = jsonNumber(field) { return n }
    if let s = field as? String {
        if case .number(let n) = evaluate(s, context: ctx) { return n }
    }
    return 0
}

/// Apply stroke + fill + dash from `style` to `cgCtx` and stroke/fill
/// the current path.
private func applyOverlayStyle(_ cgCtx: CGContext, _ style: OverlayStyle) {
    if let fill = style.fill {
        cgCtx.setFillColor(fill)
        cgCtx.fillPath()
    }
    if let stroke = style.stroke {
        cgCtx.setStrokeColor(stroke)
        cgCtx.setLineWidth(style.strokeWidth)
        if !style.dash.isEmpty {
            cgCtx.setLineDash(phase: 0, lengths: style.dash)
        }
        cgCtx.strokePath()
        cgCtx.setLineDash(phase: 0, lengths: [])
    }
}

/// Marquee zoom rectangle: thin dashed stroke between (x1, y1) and
/// (x2, y2). Used by the Zoom tool's drag overlay when scrubby_zoom
/// is off. Per ZOOM_TOOL.md §Drag — marquee zoom.
/// Draw the 8 resize handles on the single panel-selected artboard
/// per ARTBOARD_TOOL.md §Drag-to-resize. Mirrors the Rust
/// draw_artboard_resize_handles. Handles are 8 px screen-space
/// squares; coordinates transform from document to viewport via
/// model.zoomLevel + view_offset.
private func drawArtboardResizeHandles(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any],
    model: Model
) {
    let idValue = evalExprString(spec["artboard_id"], ctx)
    guard !idValue.isEmpty,
          let ab = model.document.artboards.first(where: { $0.id == idValue })
    else { return }
    let zoom = model.zoomLevel
    let offx = model.viewOffsetX
    let offy = model.viewOffsetY
    let cx = ab.x + ab.width / 2.0
    let cy = ab.y + ab.height / 2.0
    let positions: [(Double, Double)] = [
        (ab.x, ab.y),
        (cx, ab.y),
        (ab.x + ab.width, ab.y),
        (ab.x + ab.width, cy),
        (ab.x + ab.width, ab.y + ab.height),
        (cx, ab.y + ab.height),
        (ab.x, ab.y + ab.height),
        (ab.x, cy),
    ]
    let handleSize: CGFloat = 8.0
    let half = handleSize / 2.0
    cgCtx.saveGState()
    cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    cgCtx.setStrokeColor(CGColor(srgbRed: 0, green: 120/255.0, blue: 1, alpha: 1))
    cgCtx.setLineWidth(1.5)
    for (dx, dy) in positions {
        let vx = CGFloat(dx * zoom + offx)
        let vy = CGFloat(dy * zoom + offy)
        let rect = CGRect(x: vx - half, y: vy - half,
                          width: handleSize, height: handleSize)
        cgCtx.fill(rect)
        cgCtx.stroke(rect)
    }
    cgCtx.restoreGState()
}

/// A run of screen points in the selection's blue on a white casing, so that it
/// reads on any fill. Twin of Rust `draw_cased`.
private func strokeCased(_ cgCtx: CGContext, _ points: [CGPoint], closed: Bool = false, dash: [CGFloat] = []) {
    cgCtx.saveGState()
    for (color, width, dash) in [(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1), CGFloat(3), []),
                                 (CGColor(srgbRed: 0, green: 120/255.0, blue: 1, alpha: 1), CGFloat(1), dash)] {
        cgCtx.setStrokeColor(color)
        cgCtx.setLineWidth(width)
        cgCtx.setLineDash(phase: 0, lengths: dash)
        cgCtx.beginPath()
        cgCtx.addLines(between: points)
        if closed { cgCtx.closePath() }
        cgCtx.strokePath()
    }
    cgCtx.restoreGState()
}

/// `gradient_handles` (GRADIENT_TOOL.md, *Overlay*): the line of a linear, or a
/// radial's oval and first half-axis, and a mark for each handle, at one size
/// whatever the zoom. Twin of Rust `draw_gradient_handles`.
private func drawGradientHandles(_ cgCtx: CGContext, _ evalCtx: [String: Any], model: Model) {
    let fillOnTop = jsonBool((evalCtx["state"] as? [String: Any])?["fill_on_top"]) ?? true
    guard let shown = gradientShown(model.document, fillOnTop: fillOnTop) else { return }
    let screen = { (p: GradientPoint) in
        CGPoint(x: p.x * model.zoomLevel + model.viewOffsetX, y: p.y * model.zoomLevel + model.viewOffsetY)
    }
    let at = shown.places.mapValues(screen)
    if shown.linear {
        if let a = at[.start], let b = at[.end] { strokeCased(cgCtx, [a, b]) }
    } else {
        strokeCased(cgCtx, shown.oval.map(screen), closed: true, dash: [4, 3])
        for h in [GradientHandle.first, .focus] {
            if let c = at[.center], let p = at[h] { strokeCased(cgCtx, [c, p]) }
        }
    }
    cgCtx.saveGState()
    cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    cgCtx.setStrokeColor(CGColor(srgbRed: 0, green: 120/255.0, blue: 1, alpha: 1))
    cgCtx.setLineWidth(1.5)
    // The centre before the marks on it, and always in one order.
    for h in [GradientHandle.start, .end, .center, .first, .second, .focus] {
        guard let p = at[h] else { continue }
        func round(_ r: CGFloat) -> CGRect { CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r) }
        cgCtx.beginPath()
        switch h {
        case .start, .center: cgCtx.addEllipse(in: round(4.5))
        case .second: cgCtx.addEllipse(in: round(3.5))
        case .end, .first: cgCtx.addRect(round(4))
        case .focus:
            cgCtx.addLines(between: [CGPoint(x: p.x, y: p.y - 5.5), CGPoint(x: p.x + 5.5, y: p.y),
                                     CGPoint(x: p.x, y: p.y + 5.5), CGPoint(x: p.x - 5.5, y: p.y)])
            cgCtx.closePath()
        }
        cgCtx.drawPath(using: .fillStroke)
    }
    cgCtx.restoreGState()
}

/// `selection_box` (specification/BOX.md): the box round the selection and its
/// squares, at one size whatever the zoom. `drawn` is how a drag has it lie, ten
/// numbers; without it the box is where the selection is. Twin of Rust
/// `draw_selection_box`.
private func drawSelectionBox(_ cgCtx: CGContext, _ drawn: Any?, model: Model) {
    var shape: HandleBox
    let n = (drawn as? [Any])?.compactMap { jsonNumber($0) } ?? []
    if n.count == 10 {
        shape = HandleBox(toPage: Transform(a: n[0], b: n[1], c: n[2], d: n[3], e: n[4], f: n[5]), rect: (n[6], n[7], n[8], n[9]))
    } else if let b = boxed(model.document) {
        shape = b.shape
    } else {
        return
    }
    let screen = { (p: BoxPoint) in
        CGPoint(x: p.x * model.zoomLevel + model.viewOffsetX, y: p.y * model.zoomLevel + model.viewOffsetY)
    }
    func ring(_ points: [CGPoint]) {
        cgCtx.beginPath()
        cgCtx.addLines(between: points)
        cgCtx.closePath()
    }
    cgCtx.saveGState()
    cgCtx.setStrokeColor(CGColor(srgbRed: 0, green: 120/255.0, blue: 215/255.0, alpha: 0.9))
    cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    cgCtx.setLineWidth(1)
    ring(shape.corners.map(screen))
    cgCtx.strokePath()
    // The squares lie as the box does.
    let (u, v) = shape.directions
    for (_, p) in shape.squares(model.zoomLevel) {
        let c = screen(p)
        ring([(-4.0, -4.0), (4, -4), (4, 4), (-4, 4)].map { i, j in
            CGPoint(x: c.x + u.x * i + v.x * j, y: c.y + u.y * i + v.y * j)
        })
        cgCtx.drawPath(using: .fillStroke)
    }
    cgCtx.restoreGState()
}

/// Pure geometry for `artboard_outline_preview` (Row 529): compute the
/// in-flight document-space outline rectangles for move, resize, or duplicate
/// when `updateWhileDragging` is OFF (the document itself is untouched during
/// live frames). Twin of Rust `artboard_outline_preview_rects`.
public func artboardOutlinePreviewRects(
    doc: Document,
    mode: String,
    hitId: String,
    dupSourceId: String,
    panelSelection: [String],
    handlePos: String,
    docPress: (Double, Double),
    docCursor: (Double, Double),
    shiftHeld: Bool,
    altHeld: Bool
) -> [(Double, Double, Double, Double)] {
    var dx = docCursor.0 - docPress.0
    var dy = docCursor.1 - docPress.1
    if shiftHeld {
        if abs(dx) > abs(dy) { dy = 0 } else { dx = 0 }
    }
    switch mode {
    case "moving":
        let ids: [String] = panelSelection.isEmpty ? (hitId.isEmpty ? [] : [hitId]) : panelSelection
        return doc.artboards
            .filter { ids.contains($0.id) }
            .map { ($0.x + dx, $0.y + dy, $0.width, $0.height) }
    case "duplicating":
        let src = dupSourceId.isEmpty ? hitId : dupSourceId
        guard let ab = doc.artboards.first(where: { $0.id == src }) else { return [] }
        return [(ab.x + dx, ab.y + dy, ab.width, ab.height)]
    case "resizing":
        guard let ab = doc.artboards.first(where: { $0.id == hitId }) else { return [] }
        return [artboardResizeCompute(
            handlePos: handlePos,
            origX: ab.x, origY: ab.y, origW: ab.width, origH: ab.height,
            cursorX: docCursor.0, cursorY: docCursor.1,
            shiftHeld: shiftHeld, altHeld: altHeld
        )]
    default:
        return []
    }
}

/// Draw the outline-preview rectangle(s) for in-flight move / resize /
/// duplicate gestures when document.artboardOptions.updateWhileDragging is
/// false (Row 529, ARTBOARD_TOOL.md §Update while dragging).
private func drawArtboardOutlinePreview(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any],
    model: Model
) {
    func evalBoolField(_ key: String) -> Bool {
        guard let s = spec[key] as? String, !s.isEmpty else { return false }
        return evaluate(s, context: ctx).toBool()
    }
    let mode = evalExprString(spec["mode"], ctx)
    let hitId = evalExprString(spec["artboard_id"], ctx)
    let handlePos = evalExprString(spec["handle_pos"], ctx)
    let shiftHeld = evalBoolField("shift_held")
    let altHeld = evalBoolField("alt_held")
    let pressX = evalOverlayNumber(spec["press_x"], ctx)
    let pressY = evalOverlayNumber(spec["press_y"], ctx)
    let cursorX = evalOverlayNumber(spec["cursor_x"], ctx)
    let cursorY = evalOverlayNumber(spec["cursor_y"], ctx)

    let toolCtx = (ctx["tool"] as? [String: Any])?["artboard"] as? [String: Any]
    let dupSourceId = toolCtx?["duplicate_source_id"] as? String ?? ""
    let ad = ctx["active_document"] as? [String: Any]
    let panelSel = (ad?["artboards_panel_selection_ids"] as? [Any])?.compactMap { $0 as? String } ?? []

    let zoom = model.zoomLevel
    let offx = model.viewOffsetX
    let offy = model.viewOffsetY
    func toDoc(_ sx: Double, _ sy: Double) -> (Double, Double) {
        zoom == 0 ? (sx, sy) : ((sx - offx) / zoom, (sy - offy) / zoom)
    }

    let rects = artboardOutlinePreviewRects(
        doc: model.document,
        mode: mode,
        hitId: hitId,
        dupSourceId: dupSourceId,
        panelSelection: panelSel,
        handlePos: handlePos,
        docPress: toDoc(pressX, pressY),
        docCursor: toDoc(cursorX, cursorY),
        shiftHeld: shiftHeld,
        altHeld: altHeld
    )
    if rects.isEmpty { return }

    cgCtx.saveGState()
    cgCtx.setStrokeColor(CGColor(srgbRed: 0, green: 120/255.0, blue: 1, alpha: 1))
    cgCtx.setLineWidth(1.0)
    for (x, y, w, h) in rects {
        let vx = CGFloat(x * zoom + offx)
        let vy = CGFloat(y * zoom + offy)
        let vw = CGFloat(w * zoom)
        let vh = CGFloat(h * zoom)
        cgCtx.stroke(CGRect(x: vx, y: vy, width: vw, height: vh))
        if mode == "resizing" {
            let handleSize: CGFloat = 8.0
            let half = handleSize / 2.0
            let handles: [(CGFloat, CGFloat)] = [
                (vx, vy), (vx + vw / 2, vy), (vx + vw, vy), (vx + vw, vy + vh / 2),
                (vx + vw, vy + vh), (vx + vw / 2, vy + vh), (vx, vy + vh), (vx, vy + vh / 2),
            ]
            cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
            for (hx, hy) in handles {
                let r = CGRect(x: hx - half, y: hy - half, width: handleSize, height: handleSize)
                cgCtx.fill(r)
                cgCtx.stroke(r)
            }
        }
    }
    cgCtx.restoreGState()
}

/// Evaluate a render-spec field as a string (handles bare strings,
/// expression strings, and Value results).
private func evalExprString(_ arg: Any?, _ ctx: [String: Any]) -> String {
    guard let s = arg as? String else { return "" }
    let v = evaluate(s, context: ctx)
    if case .string(let result) = v { return result }
    // Fallback: treat as literal.
    return s
}

private func drawMarqueeRectOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any]
) {
    let x1 = evalOverlayNumber(spec["x1"], ctx)
    let y1 = evalOverlayNumber(spec["y1"], ctx)
    let x2 = evalOverlayNumber(spec["x2"], ctx)
    let y2 = evalOverlayNumber(spec["y2"], ctx)
    let x = min(x1, x2)
    let y = min(y1, y2)
    let w = abs(x1 - x2)
    let h = abs(y1 - y2)
    if w <= 0 || h <= 0 { return }
    cgCtx.saveGState()
    cgCtx.setStrokeColor(CGColor(gray: 0.4, alpha: 1.0))
    cgCtx.setLineWidth(1.0)
    cgCtx.setLineDash(phase: 0, lengths: [4, 2])
    cgCtx.stroke(CGRect(x: x, y: y, width: w, height: h))
    cgCtx.restoreGState()
}

private func drawRectOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any]
) {
    let x = evalOverlayNumber(spec["x"], ctx)
    let y = evalOverlayNumber(spec["y"], ctx)
    let w = evalOverlayNumber(spec["width"], ctx)
    let h = evalOverlayNumber(spec["height"], ctx)
    let rx = evalOverlayNumber(spec["rx"], ctx)
    let ry = evalOverlayNumber(spec["ry"], ctx)
    let style = parseOverlayStyle((spec["style"] as? String) ?? "")
    let rect = CGRect(x: x, y: y, width: w, height: h)
    if rx > 0 || ry > 0 {
        // Fill + stroke both need a fresh path — draw fill first, then
        // re-add for stroke.
        if let fill = style.fill {
            let p = CGPath(roundedRect: rect,
                           cornerWidth: rx, cornerHeight: ry,
                           transform: nil)
            cgCtx.addPath(p)
            cgCtx.setFillColor(fill)
            cgCtx.fillPath()
        }
        if let stroke = style.stroke {
            let p = CGPath(roundedRect: rect,
                           cornerWidth: rx, cornerHeight: ry,
                           transform: nil)
            cgCtx.addPath(p)
            cgCtx.setStrokeColor(stroke)
            cgCtx.setLineWidth(style.strokeWidth)
            if !style.dash.isEmpty {
                cgCtx.setLineDash(phase: 0, lengths: style.dash)
            }
            cgCtx.strokePath()
            cgCtx.setLineDash(phase: 0, lengths: [])
        }
    } else {
        cgCtx.addRect(rect)
        if style.fill != nil && style.stroke != nil {
            // One path per draw op; duplicate.
            let fill = style.fill!
            cgCtx.setFillColor(fill)
            cgCtx.fillPath()
            cgCtx.addRect(rect)
        }
        applyOverlayStyle(cgCtx, style)
    }
}

/// Ellipse overlay (cx, cy, rx, ry, style). Used by the ellipse drawing
/// tool's drag preview; mirrors drawRectOverlay's fill+stroke handling.
private func drawEllipseOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any]
) {
    let cx = evalOverlayNumber(spec["cx"], ctx)
    let cy = evalOverlayNumber(spec["cy"], ctx)
    let rx = evalOverlayNumber(spec["rx"], ctx)
    let ry = evalOverlayNumber(spec["ry"], ctx)
    if rx <= 0 || ry <= 0 { return }
    let style = parseOverlayStyle((spec["style"] as? String) ?? "")
    let rect = CGRect(x: cx - rx, y: cy - ry, width: rx * 2, height: ry * 2)
    if let fill = style.fill {
        cgCtx.addEllipse(in: rect)
        cgCtx.setFillColor(fill)
        cgCtx.fillPath()
    }
    if let stroke = style.stroke {
        cgCtx.addEllipse(in: rect)
        cgCtx.setStrokeColor(stroke)
        cgCtx.setLineWidth(style.strokeWidth)
        if !style.dash.isEmpty {
            cgCtx.setLineDash(phase: 0, lengths: style.dash)
        }
        cgCtx.strokePath()
        cgCtx.setLineDash(phase: 0, lengths: [])
    }
}

private func drawLineOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any]
) {
    let x1 = evalOverlayNumber(spec["x1"], ctx)
    let y1 = evalOverlayNumber(spec["y1"], ctx)
    let x2 = evalOverlayNumber(spec["x2"], ctx)
    let y2 = evalOverlayNumber(spec["y2"], ctx)
    let style = parseOverlayStyle((spec["style"] as? String) ?? "")
    cgCtx.move(to: CGPoint(x: x1, y: y1))
    cgCtx.addLine(to: CGPoint(x: x2, y: y2))
    applyOverlayStyle(cgCtx, style)
}

/// Shared polygon-path helper for polygon and star overlays.
private func strokePolygonOverlay(
    _ cgCtx: CGContext, _ pts: [(Double, Double)], _ style: OverlayStyle
) {
    guard let first = pts.first else { return }
    cgCtx.move(to: CGPoint(x: first.0, y: first.1))
    for p in pts.dropFirst() {
        cgCtx.addLine(to: CGPoint(x: p.0, y: p.1))
    }
    cgCtx.closePath()
    if let fill = style.fill {
        cgCtx.setFillColor(fill)
        cgCtx.fillPath()
        // Re-add for stroke.
        cgCtx.move(to: CGPoint(x: first.0, y: first.1))
        for p in pts.dropFirst() {
            cgCtx.addLine(to: CGPoint(x: p.0, y: p.1))
        }
        cgCtx.closePath()
    }
    if let stroke = style.stroke {
        cgCtx.setStrokeColor(stroke)
        cgCtx.setLineWidth(style.strokeWidth)
        if !style.dash.isEmpty {
            cgCtx.setLineDash(phase: 0, lengths: style.dash)
        }
        cgCtx.strokePath()
        cgCtx.setLineDash(phase: 0, lengths: [])
    }
}

private func drawPolygonOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any]
) {
    let x1 = evalOverlayNumber(spec["x1"], ctx)
    let y1 = evalOverlayNumber(spec["y1"], ctx)
    let x2 = evalOverlayNumber(spec["x2"], ctx)
    let y2 = evalOverlayNumber(spec["y2"], ctx)
    // saturatingInt mirrors Rust's `as usize` (risk R9).
    let sidesRaw = saturatingInt(evalOverlayNumber(spec["sides"], ctx))
    let sides = sidesRaw <= 0 ? 5 : sidesRaw
    let pts = regularPolygonPoints(x1, y1, x2, y2, sides)
    let style = parseOverlayStyle((spec["style"] as? String) ?? "")
    strokePolygonOverlay(cgCtx, pts, style)
}

private func drawStarOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any]
) {
    let x1 = evalOverlayNumber(spec["x1"], ctx)
    let y1 = evalOverlayNumber(spec["y1"], ctx)
    let x2 = evalOverlayNumber(spec["x2"], ctx)
    let y2 = evalOverlayNumber(spec["y2"], ctx)
    // saturatingInt mirrors Rust's `as usize` (risk R9).
    let raw = saturatingInt(evalOverlayNumber(spec["points"], ctx))
    let n = raw <= 0 ? 5 : raw
    let pts = starPoints(x1, y1, x2, y2, n)
    let style = parseOverlayStyle((spec["style"] as? String) ?? "")
    strokePolygonOverlay(cgCtx, pts, style)
}

/// Stroke/fill a closed polygon made of the named point buffer's
/// points. Used by the Lasso tool's overlay.
private func drawBufferPolygonOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], model: Model
) {
    guard let name = spec["buffer"] as? String else { return }
    let raw = pointBuffersPoints(name)
    guard raw.count >= 2 else { return }
    // Buffer points are in document-space; map to viewport pixels here
    // because the overlay draws post-restore (identity transform).
    // Mirrors jas_dioxus draw_buffer_polygon_overlay.
    let z = model.zoomLevel
    let ox = model.viewOffsetX
    let oy = model.viewOffsetY
    let pts = raw.map { ($0.0 * z + ox, $0.1 * z + oy) }
    let style = parseOverlayStyle((spec["style"] as? String) ?? "")
    strokePolygonOverlay(cgCtx, pts, style)
}

/// Render the Pen tool's in-progress path: the committed curve
/// through placed anchors, the handles of every smooth anchor, and
/// a dashed preview curve from the last anchor to the current
/// cursor (only when not actively dragging). Twin of Rust
/// `draw_pen_overlay`.
private func drawPenOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any],
    model: Model
) {
    guard let name = spec["buffer"] as? String else { return }
    // Anchors live in document-space (they feed add_path_from_anchor_buffer
    // directly); this overlay draws post-restore in viewport-pixel/screen
    // space, so each coordinate must go through the active view transform
    // here. Mirrors jas_dioxus draw_pen_overlay. Without this the preview
    // sits at the doc coords interpreted as screen — offset by the view
    // pan/zoom — while the committed path (doc coords) is correct, so the
    // path "pops into place" once a non-pen tool re-renders it.
    let z = model.zoomLevel
    let ox = model.viewOffsetX
    let oy = model.viewOffsetY
    let anchors = anchorBuffersAnchors(name).map { a -> PenAnchor in
        var c = a
        c.x = a.x * z + ox; c.y = a.y * z + oy
        c.hxIn = a.hxIn * z + ox; c.hyIn = a.hyIn * z + oy
        c.hxOut = a.hxOut * z + ox; c.hyOut = a.hyOut * z + oy
        return c
    }
    guard !anchors.isEmpty else { return }
    // mouse_x / mouse_y are doc-space too (Pen writes event.doc_x/doc_y).
    let mouseX = evalOverlayNumber(spec["mouse_x"], ctx) * z + ox
    let mouseY = evalOverlayNumber(spec["mouse_y"], ctx) * z + oy
    // close_radius stays in viewport pixels (constant on-screen feel).
    let closeR = max(1.0, evalOverlayNumber(spec["close_radius"], ctx))
    let placing = evaluateOverlayBool(spec["placing"], ctx)

    // Overlay colors + anchor-marker shape come from the render dict so the
    // native renderer matches the workspace spec instead of hardcoding. Read
    // each with the established overlay-param pattern (spec["key"] as? String
    // then parseOverlayColor, with the prior hardcoded value as a defensive
    // fallback when a key is missing). Hardcoded fallbacks: path/anchor/handle
    // = blue (0,0.47,1), preview = gray (0.4), close-hit = orange (1,0.47,0).
    let blueFallback = CGColor(srgbRed: 0, green: 0.47, blue: 1.0, alpha: 1)
    let pathColor = parseOverlayColor((spec["path_color"] as? String) ?? "")
        ?? blueFallback
    let previewColor = parseOverlayColor((spec["preview_color"] as? String) ?? "")
        ?? CGColor(gray: 0.4, alpha: 1.0)
    let anchorColor = parseOverlayColor((spec["anchor_color"] as? String) ?? "")
        ?? blueFallback
    let handleColor = parseOverlayColor((spec["handle_color"] as? String) ?? "")
        ?? blueFallback
    let closeHitColor = parseOverlayColor((spec["close_hit_color"] as? String) ?? "")
        ?? CGColor(srgbRed: 1, green: 0.47, blue: 0, alpha: 1)
    let anchorMarker = (spec["anchor_marker"] as? String) ?? "dot"

    let nearStart = placing && anchors.count >= 2
        && hypot(mouseX - anchors[0].x, mouseY - anchors[0].y) <= closeR
    // What a press here would take hold of.
    let wouldTake = placing && !nearStart && z > 0
        ? anchorBuffersHit(name, (mouseX - ox) / z, (mouseY - oy) / z,
                           evalOverlayNumber(spec["take_radius"], ctx) / z)
        : nil
    func at(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: x, y: y) }
    func disc(_ x: Double, _ y: Double, _ r: Double) -> CGRect {
        CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r)
    }

    // Committed curve: MoveTo(first) + CurveTo(...) through pairs.
    cgCtx.setStrokeColor(pathColor)
    cgCtx.setLineWidth(1)
    if anchors.count >= 2 {
        cgCtx.move(to: at(anchors[0].x, anchors[0].y))
        for (prev, curr) in zip(anchors, anchors.dropFirst()) {
            cgCtx.addCurve(to: at(curr.x, curr.y),
                           control1: at(prev.hxOut, prev.hyOut),
                           control2: at(curr.hxIn, curr.hyIn))
        }
        cgCtx.strokePath()
    }

    // The curve that the next press would make, dashed: to the pointer, or to
    // the first anchor when the press would close the path.
    if placing && wouldTake == nil, let last = anchors.last {
        cgCtx.setStrokeColor(previewColor)
        cgCtx.setLineDash(phase: 0, lengths: [4, 4])
        cgCtx.move(to: at(last.x, last.y))
        if nearStart {
            let first = anchors[0]
            cgCtx.addCurve(to: at(first.x, first.y), control1: at(last.hxOut, last.hyOut),
                           control2: at(first.hxIn, first.hyIn))
        } else {
            cgCtx.addCurve(to: at(mouseX, mouseY), control1: at(last.hxOut, last.hyOut),
                           control2: at(mouseX, mouseY))
        }
        cgCtx.strokePath()
        cgCtx.setLineDash(phase: 0, lengths: [])
    }

    // The handles of every smooth anchor, and the anchors: "dot" → a filled
    // circle, "square" → a filled square.
    for a in anchors {
        if a.smooth {
            cgCtx.setStrokeColor(handleColor)
            cgCtx.move(to: at(a.hxIn, a.hyIn))
            cgCtx.addLine(to: at(a.hxOut, a.hyOut))
            cgCtx.strokePath()
            cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
            for h in [disc(a.hxIn, a.hyIn, 3), disc(a.hxOut, a.hyOut, 3)] {
                cgCtx.fillEllipse(in: h)
                cgCtx.strokeEllipse(in: h)
            }
        }
        cgCtx.setFillColor(anchorColor)
        if anchorMarker == "square" {
            cgCtx.fill(disc(a.x, a.y, 5))
        } else {
            cgCtx.fillEllipse(in: disc(a.x, a.y, 4))
        }
    }

    // A ring round the first anchor when a press closes the path, and a
    // thinner one round what a press would take hold of.
    if nearStart {
        cgCtx.setStrokeColor(closeHitColor)
        cgCtx.setLineWidth(2)
        cgCtx.strokeEllipse(in: disc(anchors[0].x, anchors[0].y, 7))
        cgCtx.setLineWidth(1)
    }
    if let (i, part) = wouldTake {
        let a = anchors[i]
        cgCtx.setStrokeColor(anchorColor)
        switch part {
        case .anchor: cgCtx.strokeEllipse(in: disc(a.x, a.y, 7))
        case .handleIn: cgCtx.strokeEllipse(in: disc(a.hxIn, a.hyIn, 7))
        case .handleOut: cgCtx.strokeEllipse(in: disc(a.hxOut, a.hyOut, 7))
        }
    }
}

/// The handles of the anchor that the Anchor Point tool holds
/// (`tool.anchor_point.hit_path`, `hit_anchor_idx`), where they are drawn: a
/// line from the anchor to each and a white circle. Twin of Rust
/// `draw_anchor_point_handles`.
private func drawAnchorPointHandles(_ cgCtx: CGContext, _ ctx: [String: Any], model: Model) {
    guard let state = (ctx["tool"] as? [String: Any])?["anchor_point"] as? [String: Any],
          let path = decodePath(state["hit_path"]),
          case .path(let pe) = model.document.getElement(path) else { return }
    let index = jsonInt(state["hit_anchor_idx"]) ?? 0
    let anchors = Element.path(pe).controlPointPositions
    guard anchors.indices.contains(index) else { return }
    let frame = accumulatedTransform(model.document, path, includeOwn: true)
    func onScreen(_ p: (Double, Double)) -> CGPoint {
        let q = frame.map { $0.applyPoint(p.0, p.1) } ?? p
        return CGPoint(x: q.0 * model.zoomLevel + model.viewOffsetX,
                       y: q.1 * model.zoomLevel + model.viewOffsetY)
    }
    let anchor = onScreen(anchors[index])
    let (hIn, hOut) = pathHandlePositions(pe.d, anchorIdx: index)
    cgCtx.setStrokeColor(CGColor(srgbRed: 0, green: 0.47, blue: 1, alpha: 1))
    cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    cgCtx.setLineWidth(1)
    for h in [hIn, hOut].compactMap({ $0 }).map(onScreen) {
        cgCtx.move(to: anchor)
        cgCtx.addLine(to: h)
        cgCtx.strokePath()
        let circle = CGRect(x: h.x - 3, y: h.y - 3, width: 6, height: 6)
        cgCtx.fillEllipse(in: circle)
        cgCtx.strokeEllipse(in: circle)
    }
}

/// Render the Partial Selection tool's combined overlay:
/// - per-selected-path: every anchor as a small square plus the in/out
///   bezier handle bars
/// - when mode == "marquee": a dashed rubber-band rectangle
private func drawPartialSelectionOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any],
    model: Model
) {
    let stroke = CGColor(srgbRed: 0, green: 0.47, blue: 1, alpha: 1)
    cgCtx.setStrokeColor(stroke)
    cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    cgCtx.setLineWidth(1)

    // Anchor + handle positions come back from controlPointPositions /
    // pathHandlePositions in document coordinates. The overlay draws
    // post-restore (identity transform), so map each point through the
    // active view transform: viewport_x = doc_x * zoom + view_offset_x.
    // Mirrors jas_dioxus draw_partial_selection_overlay. Marker radii
    // and line widths stay in viewport pixels. Without this the handles
    // land far off-screen whenever view_offset != 0.
    let z = model.zoomLevel
    let ox = model.viewOffsetX
    let oy = model.viewOffsetY

    // Anchor + handle markers on every selected Path.
    for es in model.document.selection {
        // A selected transformed element stands for the path it holds.
        let path = drawnPath(model.document, es.path)
        guard case .path(let pe) = model.document.getElement(path) else { continue }
        // Each where it is drawn, through the path's full frame.
        let frame = accumulatedTransform(model.document, path, includeOwn: true) ?? Transform()
        let anchors = Element.path(pe).controlPointPositions.map { frame.applyPoint($0.0, $0.1) }
        for (ai, pt) in anchors.enumerated() {
            let vax = pt.0 * z + ox
            let vay = pt.1 * z + oy
            let (ownIn, ownOut) = pathHandlePositions(pe.d, anchorIdx: ai)
            let hIn = ownIn.map { frame.applyPoint($0.0, $0.1) }, hOut = ownOut.map { frame.applyPoint($0.0, $0.1) }
            if let h = hIn {
                let vhx = h.0 * z + ox
                let vhy = h.1 * z + oy
                cgCtx.move(to: CGPoint(x: vax, y: vay))
                cgCtx.addLine(to: CGPoint(x: vhx, y: vhy))
                cgCtx.strokePath()
                cgCtx.fillEllipse(in: CGRect(x: vhx - 2, y: vhy - 2,
                                              width: 4, height: 4))
                cgCtx.strokeEllipse(in: CGRect(x: vhx - 2, y: vhy - 2,
                                                width: 4, height: 4))
            }
            if let h = hOut {
                let vhx = h.0 * z + ox
                let vhy = h.1 * z + oy
                cgCtx.move(to: CGPoint(x: vax, y: vay))
                cgCtx.addLine(to: CGPoint(x: vhx, y: vhy))
                cgCtx.strokePath()
                cgCtx.fillEllipse(in: CGRect(x: vhx - 2, y: vhy - 2,
                                              width: 4, height: 4))
                cgCtx.strokeEllipse(in: CGRect(x: vhx - 2, y: vhy - 2,
                                                width: 4, height: 4))
            }
            // Anchor square.
            cgCtx.fill(CGRect(x: vax - 2.5, y: vay - 2.5,
                              width: 5, height: 5))
            cgCtx.stroke(CGRect(x: vax - 2.5, y: vay - 2.5,
                                width: 5, height: 5))
        }
    }

    // Marquee rubber-band.
    if let mode = spec["mode"] as? String,
       evaluate(mode, context: ctx).toStringCoerce() == "marquee" {
        let x1 = evalOverlayNumber(spec["marquee_start_x"], ctx)
        let y1 = evalOverlayNumber(spec["marquee_start_y"], ctx)
        let x2 = evalOverlayNumber(spec["marquee_cur_x"], ctx)
        let y2 = evalOverlayNumber(spec["marquee_cur_y"], ctx)
        let rect = CGRect(x: min(x1, x2), y: min(y1, y2),
                          width: abs(x2 - x1), height: abs(y2 - y1))
        cgCtx.setStrokeColor(stroke)
        cgCtx.setLineDash(phase: 0, lengths: [4, 4])
        cgCtx.stroke(rect)
        cgCtx.setLineDash(phase: 0, lengths: [])
    }
}

/// Evaluate an overlay guard-style boolean (string expression or
/// JSON bool). Missing / unparseable → false.
private func evaluateOverlayBool(_ field: Any?, _ ctx: [String: Any]) -> Bool {
    if let b = jsonBool(field) { return b }
    if let s = field as? String {
        return evaluate(s, context: ctx).toBool()
    }
    return false
}

/// Stroke an open polyline made of the named point buffer's points.
/// Used by the Pencil tool's overlay. When the render spec carries a
/// truthy `close_hint` expression, additionally draws a 1 px dashed
/// line from the last buffer point back to the first — Paintbrush
/// close-at-release preview per PAINTBRUSH_TOOL.md §Overlay.
private func drawBufferPolylineOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any],
    _ evalCtx: [String: Any], model: Model
) {
    guard let name = spec["buffer"] as? String else { return }
    // Buffer points are in document-space (Paintbrush writes
    // event.doc_x/doc_y and add_path_from_buffer commits them directly);
    // this overlay draws post-restore in screen space, so map each point
    // through the active view transform. Mirrors jas_dioxus
    // draw_buffer_polyline. Without this the stroke preview sits at the
    // doc coords interpreted as screen — offset by the view pan/zoom.
    let z = model.zoomLevel
    let ox = model.viewOffsetX
    let oy = model.viewOffsetY
    let pts = pointBuffersPoints(name).map { p -> (Double, Double) in
        (p.0 * z + ox, p.1 * z + oy)
    }
    guard let first = pts.first, pts.count >= 2 else { return }
    let style = parseOverlayStyle((spec["style"] as? String) ?? "")
    cgCtx.move(to: CGPoint(x: first.0, y: first.1))
    for p in pts.dropFirst() {
        cgCtx.addLine(to: CGPoint(x: p.0, y: p.1))
    }
    if let stroke = style.stroke {
        cgCtx.setStrokeColor(stroke)
        cgCtx.setLineWidth(style.strokeWidth)
        if !style.dash.isEmpty {
            cgCtx.setLineDash(phase: 0, lengths: style.dash)
        }
        cgCtx.strokePath()
        cgCtx.setLineDash(phase: 0, lengths: [])
    }

    // Close-at-release hint.
    let hintOn: Bool = {
        if let b = jsonBool(spec["close_hint"]) { return b }
        if let s = spec["close_hint"] as? String {
            return evaluate(s, context: evalCtx).toBool()
        }
        return false
    }()
    if hintOn, let last = pts.last, let stroke = style.stroke {
        cgCtx.setStrokeColor(stroke)
        cgCtx.setLineWidth(1.0)
        cgCtx.setLineDash(phase: 0, lengths: [4, 4])
        cgCtx.move(to: CGPoint(x: last.0, y: last.1))
        cgCtx.addLine(to: CGPoint(x: first.0, y: first.1))
        cgCtx.strokePath()
        cgCtx.setLineDash(phase: 0, lengths: [])
    }
}

/// Blob Brush oval cursor + drag preview. BLOB_BRUSH_TOOL.md §Overlay.
///
/// Two responsibilities:
///   1. Hover cursor — oval outline at (x, y) using the effective tip
///      shape (size/angle/roundness). When `dashed` is truthy, the
///      stroke is dashed to signal erase mode.
///   2. Drag preview — when `mode != "idle"`, renders accumulated dabs
///      from `buffer` as semi-transparent filled ovals (painting) or
///      dashed outlines (erasing).
///
/// Fields (all optional unless noted):
///   x, y              current pointer position (required)
///   default_size      tip diameter in pt
///   default_angle     tip rotation in degrees
///   default_roundness tip aspect percent
///   stroke_color      outline color (defaults #000000)
///   dashed            boolean; erase-mode visual
///   buffer            point-buffer name (for drag preview)
///   mode              string tool mode (idle / painting / erasing)
private func drawOvalCursorOverlay(
    _ cgCtx: CGContext, _ spec: [String: Any], _ ctx: [String: Any],
    model: Model
) {
    // Hover position + buffered dab points are document-space (Blob Brush
    // writes event.doc_x/doc_y); this overlay draws post-restore in screen
    // space, so map positions through the view transform and scale the tip
    // radius by zoom so the cursor oval matches the doc-space painted dab.
    let z = model.zoomLevel
    let ox = model.viewOffsetX
    let oy = model.viewOffsetY
    let cx = evalOverlayNumber(spec["x"], ctx) * z + ox
    let cy = evalOverlayNumber(spec["y"], ctx) * z + oy
    let size = max(1.0, evalOverlayNumber(spec["default_size"], ctx))
    let angleDeg = evalOverlayNumber(spec["default_angle"], ctx)
    let roundness = max(1.0, evalOverlayNumber(spec["default_roundness"], ctx))
    let strokeColorStr: String = {
        if let s = spec["stroke_color"] as? String, !s.isEmpty {
            return s
        }
        return "#000000"
    }()
    let strokeColor = parseOverlayColor(strokeColorStr)
        ?? CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1)

    let dashed: Bool = {
        if let b = jsonBool(spec["dashed"]) { return b }
        if let s = spec["dashed"] as? String { return evaluate(s, context: ctx).toBool() }
        return false
    }()
    let mode: String = {
        switch spec["mode"] {
        case let s as String:
            if s.hasPrefix("'") || s.hasPrefix("\"") {
                return s.trimmingCharacters(in: CharacterSet(charactersIn: "'\""))
            }
            if case .string(let rs) = evaluate(s, context: ctx) {
                return rs
            }
            return s
        default:
            return "idle"
        }
    }()

    let rx = size * 0.5 * z
    let ry = size * (roundness / 100.0) * 0.5 * z
    let rad = angleDeg * (Double.pi / 180)

    // Drag preview: if a buffer is named and mode != idle, draw each
    // buffered point as an oval. Painting = semi-transparent fill;
    // erasing = dashed outline.
    if mode != "idle",
       let bufferName = spec["buffer"] as? String {
        let pts = pointBuffersPoints(bufferName).map { p -> (Double, Double) in
            (p.0 * z + ox, p.1 * z + oy)
        }
        if pts.count >= 2 {
            if mode == "painting" {
                cgCtx.saveGState()
                cgCtx.setAlpha(0.3)
                cgCtx.setFillColor(strokeColor)
                for p in pts {
                    addOvalPath(cgCtx,
                                cx: p.0, cy: p.1,
                                rx: rx, ry: ry, rad: rad)
                    cgCtx.fillPath()
                }
                cgCtx.restoreGState()
            } else if mode == "erasing" {
                cgCtx.setStrokeColor(strokeColor)
                cgCtx.setLineWidth(1.0)
                cgCtx.setLineDash(phase: 0, lengths: [3, 3])
                for p in pts {
                    addOvalPath(cgCtx,
                                cx: p.0, cy: p.1,
                                rx: rx, ry: ry, rad: rad)
                    cgCtx.strokePath()
                }
                cgCtx.setLineDash(phase: 0, lengths: [])
            }
        }
    }

    // Hover cursor outline at (cx, cy). Stroke dashed when Alt held.
    cgCtx.setStrokeColor(strokeColor)
    cgCtx.setLineWidth(1.0)
    if dashed {
        cgCtx.setLineDash(phase: 0, lengths: [4, 4])
    }
    addOvalPath(cgCtx, cx: cx, cy: cy, rx: rx, ry: ry, rad: rad)
    cgCtx.strokePath()
    if dashed {
        cgCtx.setLineDash(phase: 0, lengths: [])
    }
    // 1 px screen-space crosshair for precision aiming.
    cgCtx.move(to: CGPoint(x: cx - 3, y: cy))
    cgCtx.addLine(to: CGPoint(x: cx + 3, y: cy))
    cgCtx.move(to: CGPoint(x: cx, y: cy - 3))
    cgCtx.addLine(to: CGPoint(x: cx, y: cy + 3))
    cgCtx.strokePath()
}

/// `cursor_color_chip` render type — a 12×12 px filled rectangle at
/// offset (+12, +12) from the cursor showing the cached
/// state.eyedropper_cache appearance. Visible only when the cache
/// is non-null and the eyedropper has seen the cursor at least once
/// (per the tool yaml's `if:` guard). See EYEDROPPER_TOOL.md
/// §Overlay.
///
/// Render fields:
///   x, y    cursor position (required, expression-evaluated).
///   cache   the cached Appearance dict (expression yielding
///           state.eyedropper_cache).
private func drawCursorColorChipOverlay(
    _ cgCtx: CGContext,
    _ render: [String: Any],
    _ evalCtx: [String: Any]
) {
    let cx = evalOverlayNumber(render["x"], evalCtx)
    let cy = evalOverlayNumber(render["y"], evalCtx)

    // Resolve cache. Accept either an inline dictionary or an
    // expression string referring to state.eyedropper_cache. Read
    // straight from evalCtx since the expr evaluator's Value type
    // doesn't carry full JSON objects.
    let cacheValue: [String: Any]?
    if let expr = render["cache"] as? String {
        let trimmed = expr.trimmingCharacters(in: .whitespaces)
        let key = trimmed.hasPrefix("state.")
            ? String(trimmed.dropFirst("state.".count))
            : trimmed
        let state = (evalCtx["state"] as? [String: Any]) ?? [:]
        cacheValue = state[key] as? [String: Any]
    } else {
        cacheValue = render["cache"] as? [String: Any]
    }
    guard let cache = cacheValue else { return }

    let chipX = cx + 12
    let chipY = cy + 12
    let chipW: CGFloat = 12
    let chipH: CGFloat = 12

    // Fill: cache.fill.color when present (solid). Otherwise render
    // the standard none-glyph (white background with a red diagonal).
    let fillEntry = cache["fill"] as? [String: Any]
    let fillColor = fillEntry?["color"]
    if let f = fillColor, let cgColor = cgColorFromAny(f) {
        cgCtx.setFillColor(cgColor)
        cgCtx.fill(CGRect(x: chipX, y: chipY, width: chipW, height: chipH))
    } else {
        cgCtx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        cgCtx.fill(CGRect(x: chipX, y: chipY, width: chipW, height: chipH))
        cgCtx.setStrokeColor(CGColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
        cgCtx.setLineWidth(1.5)
        cgCtx.beginPath()
        cgCtx.move(to: CGPoint(x: chipX, y: chipY + chipH))
        cgCtx.addLine(to: CGPoint(x: chipX + chipW, y: chipY))
        cgCtx.strokePath()
    }

    // Border: 1 px outline from cache.stroke.color when solid;
    // otherwise neutral gray fallback.
    let strokeEntry = cache["stroke"] as? [String: Any]
    let strokeColor = strokeEntry?["color"]
    let borderCG: CGColor = {
        if let s = strokeColor, let cg = cgColorFromAny(s) { return cg }
        return CGColor(srgbRed: 0.53, green: 0.53, blue: 0.53, alpha: 1)
    }()
    cgCtx.setStrokeColor(borderCG)
    cgCtx.setLineWidth(1)
    cgCtx.stroke(CGRect(x: chipX + 0.5, y: chipY + 0.5,
                         width: chipW - 1, height: chipH - 1))
}

/// Convert a serialized color JSON value (hex string, [r,g,b] array,
/// or {r,g,b} dict) to a CGColor. Returns nil on parse failure.
private func cgColorFromAny(_ v: Any) -> CGColor? {
    if let s = v as? String, let c = Color.fromHex(s) {
        if case let .rgb(r, g, b, a) = c {
            return CGColor(srgbRed: CGFloat(r), green: CGFloat(g),
                           blue: CGFloat(b), alpha: CGFloat(a))
        }
    }
    if let rawArr = v as? [Any], rawArr.count >= 3,
       let r = jsonNumber(rawArr[0]), let g = jsonNumber(rawArr[1]), let b = jsonNumber(rawArr[2]) {
        let a = rawArr.count >= 4 ? (jsonNumber(rawArr[3]) ?? 1) : 1
        return CGColor(srgbRed: CGFloat(r), green: CGFloat(g),
                       blue: CGFloat(b), alpha: CGFloat(a))
    }
    if let d = v as? [String: Any],
       let r = jsonNumber(d["r"]),
       let g = jsonNumber(d["g"]),
       let b = jsonNumber(d["b"]) {
        return CGColor(srgbRed: CGFloat(r), green: CGFloat(g),
                       blue: CGFloat(b),
                       alpha: CGFloat(jsonNumber(d["a"]) ?? 1))
    }
    return nil
}

/// Add a 24-segment rotated-ellipse path to `cgCtx`. Caller fills or
/// strokes the current path.
private func addOvalPath(
    _ cgCtx: CGContext,
    cx: Double, cy: Double, rx: Double, ry: Double, rad: Double
) {
    let segments = 24
    let cs = cos(rad), sn = sin(rad)
    for i in 0...segments {
        let t = 2.0 * .pi * Double(i) / Double(segments)
        let lx = rx * cos(t)
        let ly = ry * sin(t)
        let x = cx + lx * cs - ly * sn
        let y = cy + lx * sn + ly * cs
        if i == 0 {
            cgCtx.move(to: CGPoint(x: x, y: y))
        } else {
            cgCtx.addLine(to: CGPoint(x: x, y: y))
        }
    }
    cgCtx.closePath()
}

// MARK: - Transform-tool overlays

/// The box the page shows for the selection, or nil when nothing selected
/// resolves. The transform tools' pivot is its middle, so what is drawn and
/// what is applied read one box. Mirrors Rust `selected_box_on_page`.
private func selectedBoxOnPage(_ model: Model) -> BBox? {
    let doc = model.document
    guard doc.selection.contains(where: { pathIsValid(doc, $0.path) }) else { return nil }
    return selectionEvaluatedBounds(doc)
}

/// Resolve the reference-point coordinate for a transform-tool
/// overlay. Reads the `ref_point` field (typically the expression
/// `state.transform_reference_point`) — a Value.list of two
/// numbers when set, else falls back to the selection union bbox
/// center. Returns nil when there is no selection (overlay hides).
private func resolveOverlayRefPoint(
    _ render: [String: Any],
    _ evalCtx: [String: Any],
    model: Model
) -> (Double, Double)? {
    if let expr = render["ref_point"] as? String {
        let v = evaluate(expr, context: evalCtx)
        if case .list(let items) = v, items.count >= 2 {
            let rx = jsonNumber(items[0].value) ?? Double.nan
            let ry = jsonNumber(items[1].value) ?? Double.nan
            if !rx.isNaN && !ry.isNaN { return (rx, ry) }
        }
    }
    guard let bb = selectedBoxOnPage(model) else { return nil }
    return (bb.x + bb.width / 2, bb.y + bb.height / 2)
}

/// Draw the cyan-blue reference-point cross overlay used by Scale,
/// Rotate, Shear. 12 px crosshair + 2 px dot, color #4A9EFF. See
/// SCALE_TOOL.md §Reference-point cross overlay.
private func drawReferencePointCross(
    _ cgCtx: CGContext, _ render: [String: Any],
    _ evalCtx: [String: Any], model: Model
) {
    guard let (docRx, docRy) = resolveOverlayRefPoint(render, evalCtx,
                                                       model: model)
    else { return }
    // The ref point is document-space; map it to screen. The crosshair is a
    // fixed-size screen widget — arms and dot stay in PIXELS, never scaled by
    // zoom. Mirrors jas_dioxus draw_reference_point_cross.
    let z = model.zoomLevel
    let rx = docRx * z + model.viewOffsetX
    let ry = docRy * z + model.viewOffsetY
    let color = CGColor(srgbRed: 0x4A / 255.0, green: 0x9E / 255.0,
                        blue: 0xFF / 255.0, alpha: 1)
    cgCtx.setStrokeColor(color)
    cgCtx.setLineWidth(1.0)
    let arm: CGFloat = 6.0
    cgCtx.beginPath()
    cgCtx.move(to: CGPoint(x: rx - arm, y: ry))
    cgCtx.addLine(to: CGPoint(x: rx + arm, y: ry))
    cgCtx.strokePath()
    cgCtx.beginPath()
    cgCtx.move(to: CGPoint(x: rx, y: ry - arm))
    cgCtx.addLine(to: CGPoint(x: rx, y: ry + arm))
    cgCtx.strokePath()
    cgCtx.setFillColor(color)
    cgCtx.beginPath()
    cgCtx.addArc(center: CGPoint(x: rx, y: ry), radius: 2,
                 startAngle: 0, endAngle: 2 * .pi, clockwise: false)
    cgCtx.fillPath()
}

/// Draw the dashed post-transform bounding-box ghost during a drag.
/// Reads transform_kind ("scale" / "rotate" / "shear"), press +
/// cursor + shift_held, composes the matrix via TransformApply and
/// renders the union bbox of the selection under that matrix.
private func drawBBoxGhost(
    _ cgCtx: CGContext, _ render: [String: Any],
    _ evalCtx: [String: Any], model: Model
) {
    guard let (rx, ry) = resolveOverlayRefPoint(render, evalCtx, model: model)
    else { return }
    let kindExpr = (render["transform_kind"] as? String) ?? "''"
    let kind: String = {
        if case .string(let s) = evaluate(kindExpr, context: evalCtx) { return s }
        return ""
    }()
    let px = evalOverlayNumber(render["press_x"], evalCtx)
    let py = evalOverlayNumber(render["press_y"], evalCtx)
    let cx = evalOverlayNumber(render["cursor_x"], evalCtx)
    let cy = evalOverlayNumber(render["cursor_y"], evalCtx)
    let shift: Bool = {
        if let s = render["shift_held"] as? String,
           case .bool(let b) = evaluate(s, context: evalCtx) { return b }
        return false
    }()

    let matrix: Transform = {
        switch kind {
        case "scale":
            let denomX = px - rx
            let denomY = py - ry
            var sx = abs(denomX) < 1e-9 ? 1.0 : (cx - rx) / denomX
            var sy = abs(denomY) < 1e-9 ? 1.0 : (cy - ry) / denomY
            if shift {
                let prod = sx * sy
                let sign: Double = prod >= 0 ? 1.0 : -1.0
                let s = sign * sqrt(abs(prod))
                sx = s; sy = s
            }
            return TransformApply.scaleMatrix(sx: sx, sy: sy, rx: rx, ry: ry)
        case "rotate":
            // Counter-clockwise on screen, as `dragToRotateAngle` has it.
            let tp = atan2(py - ry, px - rx)
            let tc = atan2(cy - ry, cx - rx)
            var theta = (tp - tc) * (180 / Double.pi)
            if shift { theta = (theta / 45.0).rounded() * 45.0 }
            return TransformApply.rotateMatrix(thetaDeg: theta, rx: rx, ry: ry)
        case "shear":
            let (angle, axis, axisAngle) = dragToShearParams(
                px: px, py: py, cx: cx, cy: cy, rx: rx, ry: ry, shift: shift)
            return TransformApply.shearMatrix(
                angleDeg: angle, axis: axis, axisAngleDeg: axisAngle, rx: rx, ry: ry)
        default:
            return Transform.identity
        }
    }()

    guard let bb = selectedBoxOnPage(model) else { return }
    // Transform the four corners in DOCUMENT space — the matrix, its pivot
    // (rx, ry), and the bbox are all doc-space — then map each corner to
    // screen for drawing. The dashed stroke pattern stays in screen pixels
    // (a fixed 4/2 dash, not scaled by zoom). Mirrors jas_dioxus
    // draw_bbox_ghost.
    let corners = [
        matrix.applyPoint(bb.x,             bb.y),
        matrix.applyPoint(bb.x + bb.width,  bb.y),
        matrix.applyPoint(bb.x + bb.width,  bb.y + bb.height),
        matrix.applyPoint(bb.x,             bb.y + bb.height),
    ]
    let z = model.zoomLevel
    let offx = model.viewOffsetX
    let offy = model.viewOffsetY
    let toScreen = { (p: (Double, Double)) -> (Double, Double) in
        (p.0 * z + offx, p.1 * z + offy)
    }
    cgCtx.setStrokeColor(CGColor(srgbRed: 0x4A / 255.0, green: 0x9E / 255.0,
                                  blue: 0xFF / 255.0, alpha: 1))
    cgCtx.setLineWidth(1.0)
    cgCtx.setLineDash(phase: 0, lengths: [4, 2])
    cgCtx.beginPath()
    let c0 = toScreen(corners[0])
    cgCtx.move(to: CGPoint(x: c0.0, y: c0.1))
    for c in corners.dropFirst() {
        let s = toScreen(c)
        cgCtx.addLine(to: CGPoint(x: s.0, y: s.1))
    }
    cgCtx.closePath()
    cgCtx.strokePath()
    cgCtx.setLineDash(phase: 0, lengths: []) // reset
}
