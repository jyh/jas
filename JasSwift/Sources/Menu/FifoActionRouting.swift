import Foundation

// Native-first routing for the test-only `--test-fifo` `action <name>`
// command channel. JasSwift port of the Python reference
// (jas_app.py MainWindow._dispatch_action_by_name, commit eae9c2f9).
//
// WHY native-first: document-mutating menubar / edit / file actions
// (`new_document`, `select_all`, `delete_selection`, ...) are
// NATIVE-INTERCEPTED. Their actions.yaml `effects` are deliberate
// `log` / `if` STUBS — the real behavior lives natively (JasCommands'
// private menu router + keyboard-only natives). The FIFO `action` verb
// used to route every name through the GENERIC panel dispatcher
// (`LayersPanel.dispatchYamlAction`), which runs only those `effects`,
// so `action select_all` / `delete_selection` logged-and-no-op'd while a
// real menu click / keystroke mutated the document. `tool <id>` is fine
// because select_tool's real behavior IS its generic `set: active_tool`
// effect, so it does NOT go through here.
//
// JasCommands.dispatchMenuAction is a PRIVATE method on a SwiftUI
// `struct JasCommands: Commands` (@FocusedValue model + injected
// closures) and is NOT reachable from the app delegate's FIFO handler.
// No action is mutated natively here any more: every name falls through to
// the generic panel dispatcher. `select_all` has done so since 2026-10-25 (its
// YAML is `doc.op: {op: select_all}`), and `delete_selection` since 10-26 (its
// YAML asks through `active_document.selection_orphan_count`; headless, a
// delete that would strand a live reference leaves `delete_orphan_confirm`
// open in the store, and `action delete_orphan_confirm_ok` answers it).
public enum FifoActionRouting {
    /// Native-first dispatch of a named action for the FIFO `action`
    /// channel. Routes document-mutating natives directly on `model`,
    /// else calls `fallthrough` (the generic panel dispatcher).
    ///
    /// `fallthrough` is injectable so the routing decision is unit-
    /// testable without standing up the YAML effects pipeline (the Swift
    /// analog of Python monkeypatching dock_panel._dispatch_yaml_action).
    /// It defaults to `LayersPanel.dispatchYamlAction`, exactly what the
    /// FIFO handler used before this native-first layer.
    ///
    /// A name the workspace does not define is REFUSED by name and nothing is
    /// dispatched; the refusal is returned for the FIFO to log (row 226). The
    /// generic dispatcher returns silently on an unknown name, so a harness
    /// typo used to do nothing and log nothing. `knows` is injectable so a
    /// spy test may dispatch a made-up name. Returns nil when dispatched.
    @discardableResult
    public static func dispatch(
        _ name: String,
        model: Model,
        params: [String: Any] = [:],
        knows: (String) -> Bool = workspaceDefines,
        fallthrough fallthroughDispatch:
            (_ name: String, _ model: Model, _ params: [String: Any]) -> Void
            = { name, model, params in
                LayersPanel.dispatchYamlAction(name, model: model, params: params)
            }
    ) -> String? {
        guard knows(name) else {
            return "action REFUSED \(name) (the workspace defines no such action)"
        }
        fallthroughDispatch(name, model, params)
        // The dock's panel bodies redraw on `panelStateVersion`, and the
        // store publishes nothing; every person's route that runs a panel
        // action bumps it after the write (the panel menu, the Layers keys).
        // Without this a FIFO `action` wrote the store and the Mac kept
        // drawing the old panel, so a shot read a stale view (row 217).
        model.panelStateVersion &+= 1
        return nil
    }

    /// Whether the workspace's `actions` table defines `name`.
    public static func workspaceDefines(_ name: String) -> Bool {
        (WorkspaceData.load()?.data["actions"] as? [String: Any])?[name] != nil
    }
}

// ── `view` and `open`: the level-2 harness's two needs (TESTING.md §6) ──
// A level-2 harness on the Mac posts real pointer events at screen points, so
// it must know where a document point is on screen. The canvas has pan and
// zoom; the Windows shell has neither. `view 1 0 0` removes both, so a
// document unit is one canvas point, and the canvas reports the view it has
// (`report`) in its accessibility value, so the harness reads the mapping
// back rather than trusting that the command took. `open <path>` opens a
// script's setup file without File > Open's dialog. Both exist only behind
// `--test-fifo`. The frozen Python app has neither; they are a level-2 need,
// not a port of the reference.

/// The view a `view <zoom> <offx> <offy>` command sets.
public struct FifoView: Equatable {
    public let zoom: Double
    public let offsetX: Double
    public let offsetY: Double

    public init(zoom: Double, offsetX: Double, offsetY: Double) {
        self.zoom = zoom
        self.offsetX = offsetX
        self.offsetY = offsetY
    }

    /// Exactly three numbers; the zoom positive and finite, the offsets
    /// finite. Anything else is nil, so a typo never leaves the old view
    /// standing while the harness believes it moved.
    public static func parse(_ rest: String) -> FifoView? {
        let f = rest.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
        guard f.count == 3,
              let z = Double(f[0]), let x = Double(f[1]), let y = Double(f[2]),
              z.isFinite, z > 0, x.isFinite, y.isFinite
        else { return nil }
        return FifoView(zoom: z, offsetX: x, offsetY: y)
    }

    /// The same bare field writes `doc.zoom.apply` makes (view state is
    /// per-tab and not undoable).
    public func apply(to model: Model) {
        model.zoomLevel = zoom
        model.viewOffsetX = offsetX
        model.viewOffsetY = offsetY
    }

    /// The model's view as the command that would set it: `view z x y`.
    public static func report(_ model: Model) -> String {
        "view \(model.zoomLevel) \(model.viewOffsetX) \(model.viewOffsetY)"
    }

    /// Set by the app when `--test-fifo` is present, so the canvas reports
    /// its view only to a harness and never to a screen reader.
    nonisolated(unsafe) public static var reportsToAccessibility = false
}

/// `open <path>`: File > Open's document, without its dialog.
public enum FifoOpen {
    /// The model File > Open builds for this file: `documentForOpen` over
    /// its text, with the path as the filename. Throws if it cannot be read,
    /// or is refused (`openSvgOrRefuse`).
    public static func model(path: String) throws -> Model {
        let svg = try String(contentsOfFile: path, encoding: .utf8)
        guard case .document(let document) = openSvgOrRefuse(svg, filename: path) else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [NSFilePathErrorKey: path])
        }
        return Model(document: document, filename: path)
    }
}

/// `read <path>`: the active document's canonical test JSON, written to `path`
/// byte for byte (atomically, replacing). The `jas://document` resource
/// re-encodes the same JSON through JSONSerialization, which keeps the values
/// and not the bytes; a level-2 comparison is of bytes, so it reads this.
public enum FifoRead {
    public static func write(_ model: Model, to path: String) throws {
        try Data(documentToTestJson(model.document).utf8)
            .write(to: URL(fileURLWithPath: path), options: .atomic)
    }
}

/// `layout <path>`: the workspace layout's canonical test JSON (the shared
/// `test_fixtures/workspace_operations/` form), written to `path` byte for
/// byte (atomically, replacing). The harness's --dock check reads where a
/// dragged dock tab was anchored; `read` sees only the document.
public enum FifoLayout {
    public static func write(_ layout: WorkspaceLayout, to path: String) throws {
        try Data(workspaceToTestJson(layout).utf8)
            .write(to: URL(fileURLWithPath: path), options: .atomic)
    }
}

/// What a `--test-fifo` launch changes beyond the FIFO itself.
public enum TestHarness {
    /// A harness launch neither restores nor saves the session
    /// (`~/Library/Application Support/Jas/session`). A level-2 run launches
    /// and quits the app once per script, so saving would overwrite the
    /// developer's open tabs, and restoring would hand one script's edited
    /// documents to the next. Read from the arguments, so launch order
    /// cannot matter.
    public static func isolatesSession(_ args: [String] = CommandLine.arguments) -> Bool {
        args.contains("--test-fifo")
    }
}

// ── `state` and `dialog`: the toolbar's level-2 reads (TESTING.md, row 50) ──
// On the Mac the live tool and the open dialog are ContentView @State
// (`currentTool`, `yamlDialogState`), and the FIFO reaches only the workspace
// and its active model. The store's `active_tool` is a MIRROR of the tool,
// written on the click and flyout paths, so a read of it measures the mirror.
// ContentView publishes both values here as they change, and the reads below
// answer from what it published.

/// What ContentView shows, as it last published it. Written on the main
/// thread by ContentView's `.onChange`, read on the main thread by the FIFO.
public enum FifoLive {
    /// The live tool's `state.active_tool` string, or nil before ContentView
    /// has published one.
    nonisolated(unsafe) public static var tool: String? = nil
    /// The id of the open dialog, or nil when none is open.
    nonisolated(unsafe) public static var dialog: String? = nil
    /// How many times a canvas's repaint gate fired
    /// (`CanvasNSView.repaintIfRenderStateChanged` returned true). The FIFO's
    /// `repaints` reads it; `shot` cannot, because it draws on demand.
    nonisolated(unsafe) public static var canvasRepaints: Int = 0
    /// The Layers row the tree's `onHover` last marked as under the pointer,
    /// or nil (row 208). Row 142's right-click selects that row first.
    nonisolated(unsafe) public static var layersHoveredRow: [Int]? = nil
    /// ContentView's own dialog opener (the menu's `openYamlDialogFromMenu`),
    /// published so the FIFO's `dialog_open` opens a real SwiftUI dialog.
    nonisolated(unsafe) public static var openDialog: ((String) -> Void)? = nil
    /// ContentView's dialog OK route: the dialog's own action through
    /// `DialogWidgetActions.run`, then the dialog state cleared when the act
    /// closed it, as the dialog's button does. The FIFO's `dialog_action`.
    nonisolated(unsafe) public static var dialogAction: ((String, [String: Any]) -> Void)? = nil
}

/// The FIFO's `dialog_open` / `dialog_action`: call what ContentView published
/// (FifoLive), or refuse (false) when nothing was, so a harness never reads a
/// dialog that was not driven as one that was.
public enum FifoDialogDrive {
    public static func open(_ id: String) -> Bool {
        guard let f = FifoLive.openDialog else { return false }
        f(id)
        return true
    }

    public static func act(_ name: String, params: [String: Any]) -> Bool {
        guard let f = FifoLive.dialogAction else { return false }
        f(name, params)
        return true
    }
}

/// `repaints <path>`: `{"repaints": N}`, the canvas repaint gate's count
/// (FifoLive.canvasRepaints), written to `path` (atomically, replacing). A
/// harness reads it before and after a change: a step means the live app ran
/// its update pass and the gate saw the change.
public enum FifoRepaints {
    public static func json(count: Int) -> String {
        let data = try! JSONSerialization.data(
            withJSONObject: ["repaints": count], options: [.sortedKeys])
        return String(decoding: data, as: UTF8.self)
    }

    public static func write(count: Int, to path: String) throws {
        try Data(json(count: count).utf8)
            .write(to: URL(fileURLWithPath: path), options: .atomic)
    }
}

/// `hover <path>`: `{"layers_hovered_row": [..] | null}` (FifoLive).
public enum FifoHover {
    public static func json(row: [Int]?) -> String {
        let v: Any = row ?? NSNull()
        let data = try! JSONSerialization.data(
            withJSONObject: ["layers_hovered_row": v], options: [.sortedKeys])
        return String(decoding: data, as: UTF8.self)
    }

    public static func write(row: [Int]?, to path: String) throws {
        try Data(json(row: row).utf8).write(to: URL(fileURLWithPath: path), options: .atomic)
    }
}

/// A read the app cannot answer truthfully. It is refused, by name, so a
/// harness never mistakes a missing value for a measured one.
public struct FifoReadError: Error, CustomStringConvertible {
    public let description: String
}

/// `state <path> <key> [<key>…]`: the named state keys as the app holds them,
/// as one JSON object with sorted keys, written to `path` (atomically,
/// replacing). `active_tool` is the live tool ContentView published, never the
/// store's mirror, and is refused if nothing was published. A key
/// `panel.<id>.<key>` is the named panel scope's value (``panelValue``, row
/// 219). Every other key is the store's global value, and a key the store does
/// not hold is refused by name.
public enum FifoState {
    public static func parse(_ rest: String) -> (path: String, keys: [String])? {
        let f = rest.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
        guard f.count >= 2 else { return nil }
        let keys = Array(f.dropFirst())
        guard Set(keys).count == keys.count else { return nil }
        return (f[0], keys)
    }

    public static func json(keys: [String], store: StateStore,
                            liveTool: String?) throws -> String {
        var out: [String: Any] = [:]
        for key in keys {
            if key == "active_tool" {
                guard let tool = liveTool else {
                    throw FifoReadError(description:
                        "state REFUSED active_tool (ContentView has published no live tool)")
                }
                out[key] = tool
            } else if key.hasPrefix("panel.") {
                out[key] = try panelValue(key, store: store)
            } else {
                guard let v = store.get(key) else {
                    throw FifoReadError(description: "state REFUSED \(key) (the store holds no such key)")
                }
                out[key] = v
            }
        }
        let data = try JSONSerialization.data(
            withJSONObject: out, options: [.sortedKeys, .withoutEscapingSlashes])
        return String(decoding: data, as: UTF8.self)
    }

    /// `panel.<id>.<key>`: the named panel scope's value (row 219). `<id>` is
    /// the short kind or the content id; the store makes them one scope. A
    /// scope never initialised, a key the scope does not hold and a malformed
    /// name are each refused by name: a missing value must never read as a
    /// measured one (the store keeps a nil as `NSNull`, a present key).
    static func panelValue(_ key: String, store: StateStore) throws -> Any {
        let rest = key.dropFirst("panel.".count)
        guard let dot = rest.firstIndex(of: "."),
              !rest[..<dot].isEmpty, !rest[rest.index(after: dot)...].isEmpty else {
            throw FifoReadError(description: "state REFUSED \(key) (want panel.<id>.<key>)")
        }
        let pid = StateStore.panelContentId(String(rest[..<dot]))
        let field = String(rest[rest.index(after: dot)...])
        guard store.hasPanel(pid) else {
            throw FifoReadError(description: "state REFUSED \(key) (no panel scope \(pid))")
        }
        guard let v = store.getPanel(pid, field) else {
            throw FifoReadError(description: "state REFUSED \(key) (panel scope \(pid) holds no \(field))")
        }
        return v
    }

    public static func write(keys: [String], store: StateStore,
                             liveTool: String?, to path: String) throws {
        try Data(json(keys: keys, store: store, liveTool: liveTool).utf8)
            .write(to: URL(fileURLWithPath: path), options: .atomic)
    }
}

/// `dialog <path>`: `{"dialog": <id>}` for the open dialog, or
/// `{"dialog": null}` when none is open, written to `path` (atomically,
/// replacing). A slot's alternates flyout is the dialog its hold timer opens.
public enum FifoDialog {
    public static func json(dialog: String?) -> String {
        let value: Any = dialog ?? NSNull()
        let data = try! JSONSerialization.data(
            withJSONObject: ["dialog": value], options: [.sortedKeys, .withoutEscapingSlashes])
        return String(decoding: data, as: UTF8.self)
    }

    public static func write(dialog: String?, to path: String) throws {
        try Data(json(dialog: dialog).utf8)
            .write(to: URL(fileURLWithPath: path), options: .atomic)
    }
}
