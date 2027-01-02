import Foundation
import Testing
@testable import JasLib

// THE ACTION CORPUS, INSIDE AN OPEN DIALOG (`test_fixtures/dialog_actions/`),
// on the Mac's store route: the dialog opens in the model's StateStore (the
// `open_dialog` effect, with the tool table's `doc.preview.capture`), a field
// commit is ``PanelWidgetEvents`` with the overlay's write
// (``DialogWidgetActions/write(_:_:store:)``), and a button is the overlay's
// act (``DialogWidgetActions/run(_:params:model:)``) with its params resolved
// as the view resolves them. Rust drives the same cases through the engine's
// `jas_dialog_event` (`ffi.rs`, `dialog_action_corpus_runs_on_the_engine_route`);
// the `expected_json` goldens are shared.

private func dialogFixtures() -> String {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = (testsDir as NSString).deletingLastPathComponent
    return ((jasSwiftDir as NSString)
        .appendingPathComponent("../test_fixtures") as NSString).standardizingPath
}

private func readText(_ path: String) -> String? {
    FileManager.default.contents(atPath: path).flatMap { String(data: $0, encoding: .utf8) }
}

/// One event to a widget of the OPEN dialog, by the dialog view's own route
/// (``PanelWidgetEvents`` with the dialog's writes, `DialogWidgetActions` for a
/// button's node action). `ev` is `{"address": {...}, "event", "value"}`. Returns
/// the refusal's text, or nil when it ran. Shared by this corpus's `dialog_event`
/// and the input scripts' dialog step (row 275), so the two cannot drift.
func dialogEventRoute(_ ev: [String: Any], model m: Model) -> String? {
    let store = m.stateStore
    guard let ws = WorkspaceData.load() else { return "no workspace" }
    guard let id = store.getDialogId(), let spec = ws.dialog(id) else {
        return "a dialog_event with no dialog open"
    }
    let ctx = buildDialogEvalContextWithGetters(
        store: store, state: store.getDialogState(),
        params: store.getDialogParams() ?? [:], outer: [:])
    let node: [String: Any]
    switch addressed(spec["content"], ev["address"] as? [String: Any] ?? [:], context: ctx) {
    case .success(let n): node = n
    case .failure(let e): return "\(e.text)"
    }
    let route = PanelWidgetEvents(model: m, panelId: nil, scope: ctx,
                                  onDialogWrite: { k, v in DialogWidgetActions.write(k, v, store: store) })
    switch ev["event"] as? String {
    case "commit":
        let r = route.commit(node, text: ev["value"] as? String)
        if r.outcome == "refused" { return "the commit was refused (\(r.reason ?? "-"))" }
    case "click":
        // By the widget's KIND, as the view routes it: a boolean kind is
        // pressed, a click kind with a node action runs the overlay's
        // act, any other click kind is the contract's click. A refusal
        // is a failure, never swallowed (the engine reports its own).
        let kind = node["type"] as? String ?? ""
        if WidgetEvent.booleanKinds.contains(kind) {
            let r = route.press(node)
            if r.outcome == "refused" { return "the press was refused (\(r.reason ?? "-"))" }
        } else if WidgetEvent.clickKinds.contains(kind) {
            if WidgetEvent.clickRunsNodeAction(node), let action = node["action"] as? String {
                DialogWidgetActions.run(
                    action,
                    params: DialogWidgetActions.resolveParams(node["params"] as? [String: Any] ?? [:], context: ctx),
                    model: m)
            } else {
                let r = route.click(node)
                if r.outcome == "refused" { return "the click was refused (\(r.reason ?? "-"))" }
            }
        } else {
            return "a click on a \(kind), which this runner does not route"
        }
    case "change" where node["type"] as? String == "tabs":
        // A tab pick, as `renderTabs` writes it: the tab id through a
        // `dialog.` bind. Any other bind, or an id no tab has, refuses.
        let tabIds = (node["tabs"] as? [[String: Any]] ?? []).compactMap { $0["id"] as? String }
        let expr = (node["bind"] as? [String: Any])?["value"] as? String ?? ""
        guard expr.hasPrefix("dialog."), let tab = ev["value"] as? String, tabIds.contains(tab) else {
            return "the tab pick was refused (bind \(expr), value \(ev["value"] ?? "nil"))"
        }
        DialogWidgetActions.write(String(expr.dropFirst("dialog.".count)), tab, store: store)
    case "change" where WidgetEvent.inputKinds.contains(node["type"] as? String ?? ""):
        // A select's pick (Layer Options' colour preset, row 53(b)) is
        // a COMMIT event in the contract (`WidgetEvent.commitEvents`),
        // so it goes through the commit route the view takes; the
        // engine runner sends the same `change` through its own route.
        let r = route.commit(node, text: ev["value"] as? String)
        if r.outcome == "refused" { return "the change was refused (\(r.reason ?? "-"))" }
    default:
        return "unknown dialog event \(ev["event"] ?? "nil")"
    }
    return nil
}

/// The path of the ONE static node whose every `address` key equals its own;
/// zero or two matches is a failure that names the count (Rust's
/// `dialog_address_path`).
private func addressed(_ content: Any?, _ address: [String: Any],
                       context: [String: Any]) -> Result<[String: Any], DialogCorpusError> {
    var found: [[String: Any]] = []
    func walk(_ node: Any?) {
        guard let n = node as? [String: Any] else { return }
        if address.allSatisfy({ k, v in "\(n[k] ?? NSNull())" == "\(v)" && n[k] != nil }) {
            found.append(n)
        }
        for child in n["children"] as? [Any] ?? [] { walk(child) }
        // A `tabs` node renders only its ACTIVE page (`renderTabs`), so only
        // that page's widgets are addressable, as on the engine's route.
        if n["type"] as? String == "tabs" { walk(activeTabContent(n, context: context)) }
    }
    walk(content)
    guard found.count == 1 else {
        return .failure(DialogCorpusError(text: "the address \(address) matches \(found.count) widget(s), want exactly 1"))
    }
    return .success(found[0])
}

private struct DialogCorpusError: Error { let text: String }

/// The active page's content of a `tabs` node: `bind.value` evaluated when it
/// is a non-empty string, else the first tab (`renderTabs`' law).
private func activeTabContent(_ node: [String: Any], context: [String: Any]) -> [String: Any]? {
    let tabs = node["tabs"] as? [[String: Any]] ?? []
    var active = tabs.first?["id"] as? String ?? ""
    if let e = (node["bind"] as? [String: Any])?["value"] as? String,
       case .string(let s) = evaluate(e, context: context), !s.isEmpty {
        active = s
    }
    return tabs.first(where: { ($0["id"] as? String) == active })?["content"] as? [String: Any]
}

/// JSON equality with one number type (Rust's `json_value_eq`).
private func sameJSON(_ a: Any?, _ b: Any?) -> Bool {
    switch (a, b) {
    case (let x as Bool, let y as Bool): return x == y
    case (let x as NSNumber, let y as NSNumber):
        if CFGetTypeID(x) == CFBooleanGetTypeID() || CFGetTypeID(y) == CFBooleanGetTypeID() { return false }
        return x.doubleValue == y.doubleValue
    case (let x as String, let y as String): return x == y
    // Compound values compare structurally, as the engine's `json_value_eq`
    // does (`expected_data` pins a whole brush). Until then two equal objects
    // compared false.
    case (let x as [String: Any], let y as [String: Any]):
        return x.count == y.count && x.allSatisfy { k, v in y.keys.contains(k) && sameJSON(v, y[k]) }
    case (let x as [Any], let y as [Any]):
        return x.count == y.count && zip(x, y).allSatisfy { sameJSON($0, $1) }
    case (nil, nil), (is NSNull, is NSNull), (nil, is NSNull), (is NSNull, nil): return true
    default: return false
    }
}

/// The panel kind and menu command of a `panel_menu` step: the ONE row of the
/// panel's YAML `menu:` whose every `address` key equals its own (zero or two
/// refuse by name, as the engine runner does), taken at that row's index from
/// the menu the view draws (``panelMenu(_:)``), which must have one item per row.
private func panelMenuCommand(_ step: [String: Any], ws: WorkspaceData)
    -> Result<(PanelKind, String), DialogCorpusError> {
    let pid = step["panel"] as? String ?? ""
    let kinds = PanelKind.all + [.brushes, .gradient, .concepts]
    guard let kind = kinds.first(where: { panelKindToContentId($0) == pid }) else {
        return .failure(DialogCorpusError(text: "no panel kind for \(pid)"))
    }
    let address = step["address"] as? [String: Any] ?? [:]
    let rows = ws.panelMenuRaw(pid)
    let hits = rows.indices.filter { i in
        guard let n = rows[i] as? [String: Any] else { return false }
        return address.allSatisfy { k, v in n[k] != nil && "\(n[k]!)" == "\(v)" }
    }
    guard hits.count == 1 else {
        return .failure(DialogCorpusError(text: "the address \(address) matches \(hits.count) row(s) of \(pid)'s menu, want exactly 1"))
    }
    let items = panelMenu(kind)
    guard items.count == rows.count else {
        return .failure(DialogCorpusError(text: "\(pid)'s menu draws \(items.count) item(s) for \(rows.count) row(s)"))
    }
    switch items[hits[0]] {
    case .action(_, let cmd, _), .toggle(_, let cmd), .radio(_, let cmd, _): return .success((kind, cmd))
    case .separator: return .failure(DialogCorpusError(text: "row \(hits[0]) of \(pid)'s menu is a separator"))
    case .submenu: return .failure(DialogCorpusError(text: "row \(hits[0]) of \(pid)'s menu is an items_from submenu, which has no command"))
    }
}

/// A seeded isolation stack as the Mac's model holds it: a list of paths.
private func macIsolationStack(_ v: Any) -> [[Int]] {
    (v as? [Any] ?? []).compactMap { e in
        (e as? [Any])?.compactMap { ($0 as? NSNumber)?.intValue }
    }
}

private func runCase(_ tc: [String: Any], root: String) -> [String] {
    let name = tc["name"] as? String ?? "?"
    guard let ws = WorkspaceData.load(),
          let svg = readText("\(root)/svg/\(tc["setup_svg"] as? String ?? "")") else {
        return ["\(name): cannot load the workspace or the setup svg"]
    }
    let m = Model(document: svgToDocument(svg))
    let store = m.stateStore
    // `panel_state`: a panel's own state as the artist left it (a selection
    // made by clicking tiles, which no verb sets), seeded over the panel's
    // declared defaults. The engine runner seeds it the same way.
    for (pid, keys) in tc["panel_state"] as? [String: Any] ?? [:] {
        if !store.hasPanel(pid) { store.initPanel(pid, defaults: ws.panelStateDefaults(pid)) }
        for (k, v) in keys as? [String: Any] ?? [:] {
            store.setPanel(pid, k, v)
            if pid == "layers_panel_content", k == "isolation_stack" {
                m.layersIsolationStack = macIsolationStack(v)
            }
        }
    }
    // `state`: globals as an earlier session left them (the operation Repeat
    // remembers), written before the first step. The engine runner the same.
    for (k, v) in tc["state"] as? [String: Any] ?? [:] { store.set(k, v) }
    var atOpen: String? = nil
    for step in tc["actions"] as? [[String: Any]] ?? [] {
        if let pm = step["panel_menu"] as? [String: Any] {
            // A panel-menu click, through the menu's own route (``panelDispatch``)
            // with the command the menu view holds for that row.
            switch panelMenuCommand(pm, ws: ws) {
            case .success(let (kind, cmd)):
                var layout = WorkspaceLayout.defaultLayout()
                // `grey`: the row cannot be chosen now, and is not pressed.
                let grey = pm["grey"] as? Bool ?? false
                guard panelIsEnabled(kind, cmd: cmd, layout: layout, model: m) != grey else {
                    return ["\(name): the row \(cmd) is not as grey as the corpus says"]
                }
                if grey { continue }
                panelDispatch(kind, cmd: cmd,
                              addr: PanelAddr(group: GroupAddr(dockId: DockId(0), groupIdx: 0), panelIdx: 0),
                              layout: &layout, model: m)
            case .failure(let e): return ["\(name): \(e.text)"]
            }
        } else if let pe = step["panel_event"] as? [String: Any] {
            // A panel widget's event, through the panel body's own route
            // (``PanelWidgetEvents``), in the scope the body renders against
            // (``panelMenuContext``). The engine runner sends the same event
            // through `jas_panel_behavior`.
            let pid = pe["panel"] as? String ?? ""
            guard let panel = ws.panel(pid) else { return ["\(name): no panel \(pid) in the bundle"] }
            // A widget is pressed only once its panel has rendered, and the
            // render seeds the panel's state (`DockPanelView`'s `initPanel`);
            // without it `list_toggle` has no scope to write and does nothing.
            if !store.hasPanel(pid) { store.initPanel(pid, defaults: ws.panelStateDefaults(pid)) }
            let scope = panelMenuContext(pid, layout: WorkspaceLayout.defaultLayout(), model: m)
            let node: [String: Any]
            switch addressed(panel["content"], pe["address"] as? [String: Any] ?? [:], context: scope) {
            case .success(let n): node = n
            case .failure(let e): return ["\(name): \(e.text)"]
            }
            let route = PanelWidgetEvents(model: m, panelId: pid, scope: scope)
            let kind = node["type"] as? String ?? ""
            switch pe["event"] as? String ?? "click" {
            case "commit":
                let r = route.commit(node, text: pe["value"] as? String)
                if r.outcome == "refused" { return ["\(name): the commit was refused (\(r.reason ?? "-"))"] }
            case "click" where WidgetEvent.booleanKinds.contains(kind):
                let r = route.press(node)
                if r.outcome == "refused" { return ["\(name): the press was refused (\(r.reason ?? "-"))"] }
            case "click":
                let r = route.click(node)
                if r.outcome == "refused" { return ["\(name): the click was refused (\(r.reason ?? "-"))"] }
            case let ev where ev == "toggle" || ev == "alt_toggle":
                // A dropdown item's pick: `value` names the item, as the
                // engine's `pick` reads `event.value`.
                guard let v = pe["value"] as? String else { return ["\(name): a pick names no value"] }
                let r = route.pick(node, value: v, alt: ev == "alt_toggle")
                if r.outcome == "refused" { return ["\(name): the pick was refused (\(r.reason ?? "-"))"] }
            default:
                return ["\(name): unknown panel event \(pe["event"] ?? "nil")"]
            }
        } else if let od = step["open_dialog"] {
            if atOpen == nil { atOpen = documentToTestJson(m.document) }
            runEffects([["open_dialog": od]], ctx: [:], store: store,
                       actions: ws.actions(), dialogs: ws.dialogs(),
                       platformEffects: buildYamlToolEffects(model: m), model: m)
        } else if let ev = step["dialog_event"] as? [String: Any] {
            if let why = dialogEventRoute(ev, model: m) { return ["\(name): \(why)"] }
        } else if let action = step["action"] as? String {
            // A dialog an action opens (`open_boolean_options`) is compared
            // from the document as it opened, as the engine runner does.
            let before = documentToTestJson(m.document)
            // `panel`, when the step names one: the action runs in that panel's
            // scope, as its own widget runs it and as the engine runner sends
            // it (`{"panel", "action"}`). Without it no panel was active here,
            // so a bare `set_panel_state` (which writes the ACTIVE panel) was
            // dropped: row 327's Layers delete left its selection uncleared on
            // this route only.
            if let pid = step["panel"] as? String { store.setActivePanel(pid) }
            LayersPanel.dispatchYamlAction(action, model: m, params: step["params"] as? [String: Any] ?? [:])
            if atOpen == nil, store.getDialogId() != nil { atOpen = before }
        } else {
            return ["\(name): a step this runner does not know: \(step)"]
        }
    }
    var failures: [String] = []
    if tc.keys.contains("expected_dialog") {
        if let want = tc["expected_dialog"] as? [String: Any] {
            if store.getDialogId() != want["id"] as? String {
                failures.append("\(name): the open dialog is \(store.getDialogId() ?? "none"), want \(want["id"] ?? "?")")
            } else {
                let ctx = buildDialogEvalContextWithGetters(
                    store: store, state: store.getDialogState(),
                    params: store.getDialogParams() ?? [:], outer: [:])
                let dialog = ctx["dialog"] as? [String: Any] ?? [:]
                for (key, value) in want["state"] as? [String: Any] ?? [:] {
                    if !dialog.keys.contains(key) || !sameJSON(dialog[key], value) {
                        failures.append("\(name): dialog.\(key) is \(String(describing: dialog[key])), the corpus pins \(value)")
                    }
                }
            }
        } else if let id = store.getDialogId() {
            failures.append("\(name): dialog \(id) is still open, want none")
        }
    }
    for (key, value) in tc["expected_state"] as? [String: Any] ?? [:] {
        if !sameJSON(store.get(key), value) {
            failures.append("\(name): state.\(key) is \(String(describing: store.get(key))), the corpus pins \(value)")
        }
    }
    // `expected_data`: a dotted path into the store's `data` namespace, where
    // an integer segment indexes an array and -1 is its last item; a path that
    // does not resolve is a failure. The engine runner reads it the same way.
    // The swatch libraries are not in the store on the Mac: they are app-global
    // (``AppSwatchLibraries``, `model.swatchLibraries`), so `data.swatch_libraries`
    // is read from there.
    var dataRoot = store.getDataPath("") as? [String: Any] ?? [:]
    dataRoot["swatch_libraries"] = m.swatchLibraries.libs
    // The gradient libraries are app-global too (``AppGradientLibraries``).
    dataRoot["gradient_libraries"] = m.gradientLibraries.libs
    for (path, value) in tc["expected_data"] as? [String: Any] ?? [:] {
        var cur: Any? = dataRoot
        for seg in path.split(separator: ".").map(String.init) {
            if let a = cur as? [Any], let i = Int(seg) {
                let j = i < 0 ? a.count + i : i
                cur = (0..<a.count).contains(j) ? a[j] : nil
            } else {
                cur = (cur as? [String: Any])?[seg]
            }
            if cur == nil { break }
        }
        if cur == nil {
            failures.append("\(name): data.\(path) does not resolve")
        } else if !sameJSON(cur, value) {
            failures.append("\(name): data.\(path) is \(String(describing: cur)), the corpus pins \(value)")
        }
    }
    // `expected_panel`: a subset of a panel's own state after the last step.
    for (pid, keys) in tc["expected_panel"] as? [String: Any] ?? [:] {
        for (key, value) in keys as? [String: Any] ?? [:] {
            // The Mac keeps the Layers isolation stack on the model
            // (`Model.layersIsolationStack`, read by the panel and the tools),
            // so that key is read from there.
            let have: Any? = pid == "layers_panel_content" && key == "isolation_stack"
                ? m.layersIsolationStack : store.getPanel(pid, key)
            if have == nil || !sameJSON(have, value) {
                failures.append("\(name): panel \(pid).\(key) is \(String(describing: have)), the corpus pins \(value)")
            }
        }
    }
    let after = documentToTestJson(m.document)
    if let want = tc["expected_document"] as? String {
        switch (want, atOpen) {
        case (_, nil): failures.append("\(name): expected_document needs an open_dialog step to compare from")
        case ("unchanged", let before?) where after != before:
            failures.append("\(name): the document changed, want unchanged:\n\(after)")
        case ("changed", let before?) where after == before:
            failures.append("\(name): the document is unchanged, want changed")
        case ("unchanged", _), ("changed", _): break
        default: failures.append("\(name): expected_document \(want) is neither unchanged nor changed")
        }
    }
    // `expected_can_undo`: whether the model holds an undo step after the last
    // step. A confirm that changed nothing, and a live PREVIEW (the dialog still
    // open: a PreviewReapply write, OP_LOG.md section 4), must leave none; a
    // confirmed change one (row 239). Rust's engine-route runner the same.
    if let raw = tc["expected_can_undo"] {
        if let want = corpusBool(raw) {
            if m.canUndo != want {
                failures.append("\(name): canUndo is \(m.canUndo) but the corpus pins \(want)")
            }
        } else {
            failures.append("\(name): expected_can_undo is not a bool: \(raw)")
        }
    }
    // `expected_is_modified`: the document's modified flag after the last step
    // (row 374: a revert reads clean, its undo modified). The engine runner
    // reads its model's the same.
    if let raw = tc["expected_is_modified"] {
        if let want = corpusBool(raw) {
            if m.isModified != want {
                failures.append("\(name): isModified is \(m.isModified) but the corpus pins \(want)")
            }
        } else {
            failures.append("\(name): expected_is_modified is not a bool: \(raw)")
        }
    }
    if let file = tc["expected_json"] as? String {
        let want = readText("\(root)/dialog_actions/\(file)")?.trimmingCharacters(in: .whitespacesAndNewlines)
        if want != after {
            failures.append("\(name): canonical JSON mismatch against \(file); ACTUAL:\n\(after)")
        }
    }
    return failures
}

/// The dialog-action corpus's files, by name (the corpus-completeness gate reads
/// this list as the claim; Rust's `DIALOG_ACTION_FIXTURES` is its twin).
private let dialogActionFixtures = [
    "dialog_actions/transform_options.json",
    "dialog_actions/tool_options.json",
    "dialog_actions/boolean_options.json",
    "dialog_actions/paragraph_dialogs.json",
    "dialog_actions/brush_options.json",
    "dialog_actions/artboard_options.json",
    "dialog_actions/artboard_rearrange.json",
    "dialog_actions/document_setup.json",
    "dialog_actions/print.json",
    "dialog_actions/panel_menu_actions.json",
    "dialog_actions/model_verbs.json",
    "dialog_actions/symbol_actions.json",
    "dialog_actions/layer_options.json",
    "dialog_actions/save_changes.json",
    "dialog_actions/revert.json",
]

@Test func dialogActionCorpusRunsOnTheStoreRoute() throws {
    // The host seams it stubs are process globals: hold the lock while they
    // are installed (`HostSeamLock.swift`, row 378).
    try withHostSeamsLocked { try dialogActionCorpusOnTheStoreRoute() }
}

private func dialogActionCorpusOnTheStoreRoute() throws {
    let root = dialogFixtures()
    var cases: [[String: Any]] = []
    for f in dialogActionFixtures {
        let data = try #require(FileManager.default.contents(atPath: "\(root)/\(f)"))
        cases += (try JSONSerialization.jsonObject(with: data) as? [[String: Any]]) ?? []
    }
    // The floor: the count on the day the file was cut. A floor is a minimum.
    #expect(cases.count >= 6, "the dialog-action corpus holds \(cases.count) case(s)")
    var failures: [String] = []
    var gapsHeld: Set<String> = []
    // Print > Print's save is the shell's (`PdfExport.save`, a save panel in
    // the app): record it instead, and restore the app's save after.
    final class Exported { var hint: String?; var bytes = Data() }
    let saved = PdfExport.save
    defer { PdfExport.save = saved }
    // The window requests are the host's too (`HostWindow`, row 374): a close
    // would terminate the test process. Record them, and restore the app's.
    final class Asked { var close = false; var saveAll = false }
    let (savedClose, savedSaveAll) = (HostWindow.closeWindow, HostWindow.saveAllThenClose)
    defer { HostWindow.closeWindow = savedClose; HostWindow.saveAllThenClose = savedSaveAll }
    // What File > Revert returns to is the host's too (`HostDocument`, row
    // 374): the case's `host_saved_svg`, else none (never saved). The engine
    // runner sets its `saved_svg` from the same field.
    let savedRead = HostDocument.savedText
    defer { HostDocument.savedText = savedRead }
    for tc in cases {
        let name = tc["name"] as? String ?? "?"
        let exported = Exported()
        PdfExport.save = { bytes, hint in exported.hint = hint; exported.bytes = bytes }
        let asked = Asked()
        HostWindow.closeWindow = { asked.close = true }
        HostWindow.saveAllThenClose = { asked.saveAll = true }
        let hostSaved = (tc["host_saved_svg"] as? String).map { readText("\(root)/svg/\($0)") ?? "" }
        HostDocument.savedText = { _ in hostSaved }
        var found = runCase(tc, root: root)
        // `expected_pdf_export`: a PDF save was asked for, with PDF bytes, and
        // no case asks for one unasked. Rust reads its reply's `export_pdf`.
        let wantPdf = tc["expected_pdf_export"] as? Bool ?? false
        if wantPdf != (exported.hint != nil) {
            found.append("\(name): a PDF export was asked for \(exported.hint ?? "nil"), the corpus wants \(wantPdf)")
        } else if wantPdf && !exported.bytes.starts(with: Array("%PDF".utf8)) {
            found.append("\(name): the exported bytes are not a PDF")
        }
        // `expected_close_window` / `expected_save_all_then_close`: which window
        // request was asked for, and no case asks for one unasked. Rust reads
        // its reply's `close_window` / `save_all_then_close`.
        for (key, got) in [("close_window", asked.close), ("save_all_then_close", asked.saveAll)] {
            let want = tc["expected_\(key)"] as? Bool ?? false
            if want != got {
                found.append("\(name): the host was asked \(key) = \(got), the corpus wants \(want)")
            }
        }
        if swiftDialogGaps[name] != nil {
            if !found.isEmpty { gapsHeld.insert(name) }
        } else {
            failures += found
        }
    }
    #expect(failures.isEmpty, "\(failures.count) failure(s) over \(cases.count) case(s):\n\(failures.joined(separator: "\n"))")
    // TWO-SIDED: a declared gap that now passes reds until it is removed.
    let closed = Set(swiftDialogGaps.keys).subtracting(gapsHeld).sorted()
    #expect(closed.isEmpty, "these declared gaps now pass: remove them from swiftDialogGaps: \(closed)")
}

/// The cases this port fails for a reason measured and named, not yet repaired.
/// The list can only shrink (the test above reds on a gap that passes).
private let swiftDialogGaps: [String: String] = [:]
