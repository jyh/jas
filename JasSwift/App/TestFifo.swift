import Foundation
import Darwin
import AppKit
import JasLib

// ── Test-only FIFO command channel ──────────────────────────────────────
// A GUI-test harness can't always reach a tool via synthetic keyboard
// (AppKit first-responder quirks), and the flyout-alternate tools
// (paintbrush / blob brush) need a deterministic activation path. When
// launched with `--test-fifo PATH`, the app reads newline commands from
// the FIFO and dispatches them through the SAME production paths the
// toolbar / menu use, so a test drives real tool selection / actions with
// zero reliance on synthetic input. Commands:
//     tool <id>                 -> select_tool {tool: <id>} (full activation
//                                  lifecycle, via Model.requestTool — the
//                                  same sink the keyboard / flyout toolbar
//                                  selection uses)
//     open <path>               -> File > Open's document, no dialog
//     view <zoom> <offx> <offy> -> set the active canvas's view (level 2)
//     read <path>               -> write the document's test JSON to path
//     dialog_open <id>          -> open a dialog as the menu does (ContentView)
//     dialog_action <name> [json] -> a dialog's OK route, as its button runs it
//     repaints <path>           -> {"repaints": N}, how many times the canvas's
//                                  repaint gate fired (shot cannot see that)
//     shot <path>               -> the main window's content as a PNG, drawn
//                                  in-process (works with the console locked)
//     events <json>             -> an input SEQUENCE posted into the app's own
//                                  event queue (FifoEvents), routed by AppKit
//                                  as a person's input is
//     gesture <json>            -> an input script's POINTER steps, in document
//                                  units, delivered to the active canvas
//                                  view's own mouse handlers (FifoGesture);
//                                  reaches the tool with the console locked
//     activate                  -> the app active and its window key, for keys
//     hover <path>              -> the Layers row onHover last marked
//     menu <path>               -> the titles of the last menu that began
//                                  tracking (FifoMenuWatch)
//     action <name> [json]      -> <name> with optional JSON params, run
//                                  through the shared YAML effects pipeline
//                                  (LayersPanel.dispatchYamlAction — the same
//                                  generic action runner the panels / menu
//                                  route through)
// Gated entirely behind the flag (no effect on normal launch): no flag,
// no FIFO, no DispatchSource, no log lines. Mirrors the Python reference
// (jas_app.py MainWindow._setup_test_fifo); Python uses a Qt
// QSocketNotifier on the FIFO fd, here it is a main-queue DispatchSource.
extension JasAppDelegate {
    /// Parse `--test-fifo <path>` from the command line, identical in
    /// shape to the `--title` parse in JasApp.swift. Returns nil when the
    /// flag is absent (the normal-launch fast path).
    static var testFifoPath: String? {
        let args = CommandLine.arguments
        if let i = args.firstIndex(of: "--test-fifo"), i + 1 < args.count {
            return args[i + 1]
        }
        return nil
    }

    /// Create + open the FIFO and arm a main-queue read source. Called once
    /// from applicationDidFinishLaunching, only when --test-fifo is present.
    func setupTestFifo(path: String) {
        // Create the FIFO if it does not exist (mkfifo). EEXIST is fine.
        if !FileManager.default.fileExists(atPath: path) {
            let rc = path.withCString { mkfifo($0, 0o600) }
            if rc != 0 && errno != EEXIST {
                NSLog("test-fifo: mkfifo failed for %@ (errno %d)", path, errno)
                return
            }
        }
        // O_RDWR keeps a writer end open so the fd never EOFs between
        // harness writes — the read source then fires only on real data.
        // O_NONBLOCK so the open() and reads never block the main loop.
        let fd = path.withCString { open($0, O_RDWR | O_NONBLOCK) }
        if fd < 0 {
            NSLog("test-fifo: open failed for %@ (errno %d)", path, errno)
            return
        }
        testFifoFd = fd
        // A harness reads the canvas's view back through accessibility.
        FifoView.reportsToAccessibility = true
        // `menu <path>` reads what the last menu offered (row 208).
        MainActor.assumeIsolated {
            FifoMenuWatch.start()
            FifoTargets.enabled = true  // SwiftUI targets record their frames
        }
        testFifoBuffer = Data()
        // Read on the app's MAIN run loop: every command mutates the
        // tool / document, which must happen on the main thread.
        let source = DispatchSource.makeReadSource(
            fileDescriptor: fd, queue: .main)
        source.setEventHandler { [weak self] in
            self?.onTestFifoReadable()
        }
        source.resume()
        testFifoSource = source  // retain (else cancelled on return)
        NSLog("test-fifo: listening on %@", path)
    }

    /// Read whatever bytes are available, buffer partial reads, split on
    /// '\n', trim, ignore blank lines, dispatch each command. Mirrors the
    /// Python _on_test_fifo_readable buffering.
    private func onTestFifoReadable() {
        guard testFifoFd >= 0 else { return }
        var chunk = [UInt8](repeating: 0, count: 4096)
        let n = read(testFifoFd, &chunk, chunk.count)
        if n <= 0 { return }  // EAGAIN / no data / writer gap
        testFifoBuffer.append(contentsOf: chunk[0..<n])
        while let nlIdx = testFifoBuffer.firstIndex(of: 0x0A) {  // '\n'
            let lineData = testFifoBuffer.subdata(
                in: testFifoBuffer.startIndex..<nlIdx)
            // Drop through the newline.
            testFifoBuffer.removeSubrange(testFifoBuffer.startIndex...nlIdx)
            let raw = String(decoding: lineData, as: UTF8.self)
            let cmd = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            if !cmd.isEmpty {
                dispatchTestCommand(cmd)
            }
        }
    }

    /// Dispatch one command line through the production runner. Logs one
    /// line per dispatched command so the verifier can confirm dispatch
    /// without a GUI draw. Mirrors Python _dispatch_test_command.
    private func dispatchTestCommand(_ cmd: String) {
        NSLog("test-fifo: %@", cmd)
        // Split into verb + remainder (the remainder may itself contain
        // spaces — an action name followed by a JSON blob).
        let parts = cmd.split(separator: " ", maxSplits: 1,
                              omittingEmptySubsequences: true).map(String.init)
        guard let verb = parts.first else { return }
        let rest = parts.count > 1
            ? parts[1].trimmingCharacters(in: .whitespaces) : ""
        switch verb {
        case "tool":
            // The select_tool action: drive tool selection through the
            // SAME sink the keyboard / flyout toolbar selection uses
            // (Model.requestTool sets toolRequest, observed by ContentView
            // which runs the full activation lifecycle).
            workspace?.activeModel?.requestTool(rest)
        case "action":
            // action <name> [json]: dispatch a workspace action with optional
            // trailing JSON params. Routed NATIVE-FIRST (FifoActionRouting):
            // document-mutating menubar/edit actions (select_all,
            // delete_selection, ...) are native-intercepted — their
            // actions.yaml `effects` are log/if stubs, so the generic panel
            // dispatcher alone would no-op them. FifoActionRouting runs the
            // SAME native ops the menu/keyboard handlers use and falls through
            // to the generic dispatcher (LayersPanel.dispatchYamlAction) for
            // genuine panel / generic-effect actions.
            let ap = rest.split(separator: " ", maxSplits: 1,
                                omittingEmptySubsequences: true).map(String.init)
            guard let name = ap.first, !name.isEmpty else { return }
            var params: [String: Any] = [:]
            if ap.count > 1 {
                let json = ap[1].trimmingCharacters(in: .whitespaces)
                if let data = json.data(using: .utf8),
                   let obj = try? JSONSerialization.jsonObject(with: data),
                   let dict = obj as? [String: Any] {
                    params = dict
                }
            }
            // new_document needs a fresh canvas appended + activated. The
            // active model is gone if there are no canvases yet, so handle it
            // before the activeModel guard (it does not need an active model).
            if name == "new_document" {
                // Document() defaults artboards: []; newEmptyDocument() seeds
                // the at-least-one-artboard invariant, matching
                // JasCommands' File>New (addCanvas(Model(...newEmptyDocument))).
                workspace?.addCanvas(Model(document: Document.newEmptyDocument()))
                return
            }
            // The Window menu's paths, as the menu takes them: Toolbar, Panels
            // and every panel item run their action's YAML (WindowLayoutRoute,
            // row 386), Tile its shared op (WindowLayoutVerb); the generic
            // dispatcher hands a layout op to no one. A harness launch never
            // saves the layout (TestHarness.isolatesSession), so the op is
            // applied without the menu's save.
            if let ws = workspace {
                let apply: ([String: Any]) -> Void = { op in layoutApply(&ws.workspaceLayout, op) }
                if WindowLayoutRoute.dispatch(name, params: params, model: ws.activeModel, apply: apply) {
                    return
                }
                if let op = WindowLayoutVerb.op(name, params: params) {
                    apply(op)
                    return
                }
            }
            // Window > Workspace > Reset to Default, the menu's own call.
            if name == "reset_workspace" {
                workspace?.resetToDefault()
                return
            }
            // Row 394: with no document open there is no model to run the
            // action on. Say so, in the level-2 reader's own vocabulary
            // (`mac_l2_plan.fifo_log_verdict` reads `<verb> REFUSED` as a
            // refusal): a silent drop reads as a pass to a probe that expects
            // no effect, and the request never reached a host.
            guard let model = workspace?.activeModel else {
                NSLog("test-fifo: action REFUSED %@: no active document", name)
                return
            }
            if let refusal = FifoActionRouting.dispatch(name, model: model, params: params) {
                NSLog("test-fifo: %@", refusal)
            }
        case "open":
            // open <path>: File > Open's document without its dialog, so a
            // level-2 harness can open a script's setup file (TESTING.md §6).
            do {
                workspace?.addCanvas(try FifoOpen.model(path: rest))
            } catch {
                NSLog("test-fifo: open REFUSED %@ (%@)", rest, "\(error)")
            }
        case "view":
            // view <zoom> <offx> <offy>: set the active canvas's view, so a
            // harness knows where a document point is on screen. `view 1 0 0`
            // makes a document unit one canvas point. The canvas reports the
            // view it then has in its accessibility value.
            guard let v = FifoView.parse(rest) else {
                NSLog("test-fifo: view REFUSED %@ (want three numbers, zoom > 0)", rest)
                return
            }
            guard let model = workspace?.activeModel else {
                NSLog("test-fifo: view REFUSED (no active canvas)")
                return
            }
            v.apply(to: model)
            NSLog("test-fifo: %@", FifoView.report(model))
        case "read":
            // read <path>: the active document's canonical test JSON, byte for
            // byte, for a level-2 comparison (TESTING.md §6).
            guard let model = workspace?.activeModel else {
                NSLog("test-fifo: read REFUSED (no active canvas)")
                return
            }
            do {
                try FifoRead.write(model, to: rest)
                NSLog("test-fifo: read wrote %@", rest)
            } catch {
                NSLog("test-fifo: read REFUSED %@ (%@)", rest, "\(error)")
            }
        case "state":
            // state <path> <key>...: the named state keys as the app holds
            // them; active_tool is the live tool ContentView published
            // (FifoLive), never the store's mirror (TESTING.md, row 50);
            // `panel.<id>.<key>` reads a panel scope (row 219).
            guard let req = FifoState.parse(rest) else {
                NSLog("test-fifo: state REFUSED %@ (want a path and distinct keys)", rest)
                return
            }
            guard let model = workspace?.activeModel else {
                NSLog("test-fifo: state REFUSED (no active canvas)")
                return
            }
            do {
                try FifoState.write(keys: req.keys, store: model.stateStore,
                                    liveTool: FifoLive.tool, to: req.path)
                NSLog("test-fifo: state wrote %@", req.path)
            } catch {
                NSLog("test-fifo: %@", "\(error)")
            }
        case "dialog":
            // dialog <path>: the open dialog's id, or null (FifoLive).
            do {
                try FifoDialog.write(dialog: FifoLive.dialog, to: rest)
                NSLog("test-fifo: dialog wrote %@", rest)
            } catch {
                NSLog("test-fifo: dialog REFUSED %@ (%@)", rest, "\(error)")
            }
        case "layout":
            // layout <path>: the workspace layout's canonical test JSON, for
            // the harness's --dock check (where a dragged tab was anchored).
            guard let layout = workspace?.workspaceLayout else {
                NSLog("test-fifo: layout REFUSED (no workspace)")
                return
            }
            do {
                try FifoLayout.write(layout, to: rest)
                NSLog("test-fifo: layout wrote %@", rest)
            } catch {
                NSLog("test-fifo: layout REFUSED %@ (%@)", rest, "\(error)")
            }
        case "dialog_open":
            // dialog_open <id>: ContentView's own dialog opener (the menu's).
            if !FifoDialogDrive.open(rest) {
                NSLog("test-fifo: dialog_open REFUSED %@ (ContentView published no opener)", rest)
            }
        case "dialog_action":
            // dialog_action <name> [json]: the dialog's own OK route.
            let dp = rest.split(separator: " ", maxSplits: 1,
                                omittingEmptySubsequences: true).map(String.init)
            guard let name = dp.first else { return }
            var params: [String: Any] = [:]
            if dp.count > 1, let data = dp[1].data(using: .utf8),
               let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
                params = obj
            }
            if !FifoDialogDrive.act(name, params: params) {
                NSLog("test-fifo: dialog_action REFUSED %@ (ContentView published no dialog route)", name)
            }
        case "repaints":
            // repaints <path>: the canvas repaint gate's count (FifoRepaints).
            do {
                try FifoRepaints.write(count: FifoLive.canvasRepaints, to: rest)
                NSLog("test-fifo: repaints wrote %@ %ld", rest, FifoLive.canvasRepaints)
            } catch {
                NSLog("test-fifo: repaints REFUSED %@ (%@)", rest, "\(error)")
            }
        case "shot":
            // shot <path>: the main window's content drawn in-process to a
            // PNG (FifoShot), so a harness reads the window while the console
            // is locked, where screencapture cannot.
            guard let window = NSApp.mainWindow ?? NSApp.windows.first(where: { $0.isVisible }),
                  let view = window.contentView else {
                NSLog("test-fifo: shot REFUSED (no visible window)")
                return
            }
            // The FIFO's read source runs on the main queue.
            MainActor.assumeIsolated {
                do {
                    let size = try FifoShot.write(view: view, to: rest)
                    NSLog("test-fifo: shot wrote %@ %.0fx%.0f", rest, size.width, size.height)
                } catch {
                    NSLog("test-fifo: %@", "\(error)")
                }
            }
        case "events":
            // events <json>: a whole input sequence, posted at once into the
            // app's own queue (FifoEvents; row 208). Every identifier is
            // resolved before anything is posted, so a refusal posts nothing.
            guard let window = NSApp.mainWindow ?? NSApp.windows.first(where: { $0.isVisible }) else {
                NSLog("test-fifo: events REFUSED (no visible window)")
                return
            }
            MainActor.assumeIsolated {
                do {
                    let specs = try FifoEvents.parse(rest)
                    let evs = try FifoEvents.build(specs, window: window)
                    let warps = try FifoEvents.warps(specs, window: window)
                    FifoEvents.post(evs, warps: warps)
                    NSLog("test-fifo: events posted %ld (warps %ld, %@): %@", evs.count, warps.count,
                          FifoEvents.keyState(active: NSApp.isActive, targetIsKey: window.isKeyWindow),
                          FifoEvents.receipt(evs))
                } catch {
                    NSLog("test-fifo: %@", "\(error)")
                }
            }
        case "seed":
            // seed <json>: an input script's `app_state`, seeded into the
            // active canvas's model by the parse and apply the level-1 forms
            // runner uses (ScriptPanelSeeds; row 275 (b)). The harness waits
            // for this receipt line and refuses the script on anything else.
            guard let model = workspace?.activeModel else {
                NSLog("test-fifo: seed REFUSED (no active canvas)")
                return
            }
            do {
                NSLog("test-fifo: seed delivered %@", try FifoSeed.run(rest, model: model))
            } catch {
                NSLog("test-fifo: seed REFUSED %@", "\(error)")
            }
        case "gesture":
            // gesture <json>: an input script's pointer steps, delivered to the
            // active canvas view's own handlers (FifoGesture; row 249), because
            // a posted click cannot reach the canvas of an inactive app.
            guard let model = workspace?.activeModel,
                  let window = NSApp.mainWindow ?? NSApp.windows.first(where: { $0.isVisible }) else {
                NSLog("test-fifo: gesture REFUSED (no active canvas or no visible window)")
                return
            }
            MainActor.assumeIsolated {
                do {
                    NSLog("test-fifo: gesture delivered %@",
                          try FifoGesture.run(rest, model: model, window: window))
                } catch {
                    NSLog("test-fifo: %@", "\(error)")
                }
            }
        case "activate":
            // activate: make the app active and its main window key, so a
            // posted key has a key window to go to (row 208).
            NSApp.activate(ignoringOtherApps: true)
            (NSApp.mainWindow ?? NSApp.windows.first(where: { $0.isVisible }))?.makeKeyAndOrderFront(nil)
            NSLog("test-fifo: activate %@", FifoEvents.keyState(
                active: NSApp.isActive, targetIsKey: NSApp.keyWindow != nil))
        case "hover":
            // hover <path>: the Layers row onHover last marked (FifoHover).
            do {
                try FifoHover.write(row: FifoLive.layersHoveredRow, to: rest)
                NSLog("test-fifo: hover wrote %@", rest)
            } catch {
                NSLog("test-fifo: hover REFUSED %@ (%@)", rest, "\(error)")
            }
        case "menu":
            // menu <path>: the last menu that began tracking (FifoMenuWatch).
            MainActor.assumeIsolated {
                do {
                    try FifoMenuWatch.write(to: rest)
                    NSLog("test-fifo: menu wrote %@", rest)
                } catch {
                    NSLog("test-fifo: menu REFUSED %@ (%@)", rest, "\(error)")
                }
            }
        default:
            NSLog("test-fifo: unknown command %@", cmd)
        }
    }
}
