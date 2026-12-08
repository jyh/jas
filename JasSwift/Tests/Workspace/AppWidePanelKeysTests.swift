import Foundation
import Testing
@testable import JasLib

// STATUS-jas row 490: the Mac kept EVERY panel `state:` key in the document's
// Model store, so a key the spec leaves app-wide changed at a document switch.
// SCHEMA.md §Per-Document State: only a key its panel declares
// `per_document: true` is keyed by the document; every other key survives a
// document switch (§Lifecycle Summary, "Document switch: non-init state
// preserved"). jas_dioxus holds the undeclared keys in ONE app-wide table
// (`AppState::panel_state`). The 168th light measured the Mac: of 145 declared
// keys, 137 per document and 8 not taken, 0 carried.
//
// Every arm here opens its documents through the production workspace
// (`WorkspaceState.addCanvas`, which adopts each canvas into the app tiers),
// shows the panel as the dock does (`initPanel` from the declared defaults
// when the store has no scope for it), writes through Swift's own
// `set_panel_state` effect, and reads through the menu's context and the
// body's.

private let wsData = WorkspaceData.load()!

/// Whether `cid`'s `state:` declares `key` `per_document: true`, read from the
/// bundle (never typed here).
private func declaredPerDocument(_ cid: String, _ key: String) -> Bool {
    ((wsData.panel(cid)?["state"] as? [String: Any])?[key] as? [String: Any])?["per_document"] as? Bool == true
}

/// A workspace with `n` documents open, each adopted as File > New adopts it.
private func workspace(documents n: Int) -> (WorkspaceState, [Model]) {
    let ws = WorkspaceState()
    var models: [Model] = []
    for _ in 0..<n {
        let m = Model(document: Document.newEmptyDocument())
        ws.addCanvas(m)
        models.append(m)
    }
    return (ws, models)
}

/// The dock shows `cid` for `m`: the store gets the panel's declared defaults
/// when it has no scope for it, as `buildPanelBodyContext` does.
private func showPanel(_ cid: String, in m: Model) {
    if !m.stateStore.hasPanel(cid) {
        m.stateStore.initPanel(cid, defaults: wsData.panelStateDefaults(cid))
    }
}

/// What an action's `set_panel_state` does in `m`.
private func write(_ cid: String, _ key: String, _ valueExpr: String, in m: Model) {
    runEffects([["set_panel_state": ["panel": cid, "key": key, "value": valueExpr]]],
               ctx: [:], store: m.stateStore, model: m)
}

private func menuRead(_ cid: String, _ key: String, _ m: Model) -> Any? {
    (panelMenuContext(cid, layout: WorkspaceLayout.defaultLayout(), model: m)["panel"] as? [String: Any])?[key]
}

private func bodyRead(_ cid: String, _ key: String, _ m: Model) -> Any? {
    (buildPanelBodyContext(ws: wsData, model: m, contentId: cid,
                           opacityPanel: OpacityPanelState())["panel"] as? [String: Any])?[key]
}

private func text(_ v: Any?) -> String {
    guard let v = v, !(v is NSNull) else { return "null" }
    if let d = try? JSONSerialization.data(withJSONObject: [v], options: [.sortedKeys]),
       let s = String(data: d, encoding: .utf8) { return String(s.dropFirst().dropLast()) }
    return "\(v)"
}

@Test func anUndeclaredPanelKeyIsAppWide() {
    let cid = "align_panel_content", key = "use_preview_bounds"
    #expect(!declaredPerDocument(cid, key), "the precondition: align.yaml leaves it app-wide")
    #expect(text(wsData.panelStateDefaults(cid)[key]) == "false", "the precondition: it defaults off")
    let (_, docs) = workspace(documents: 2)
    let a = docs[0], b = docs[1]
    showPanel(cid, in: a); showPanel(cid, in: b)
    write(cid, key, "true", in: a)
    #expect(text(menuRead(cid, key, a)) == "true", "the write took in A")
    #expect(text(menuRead(cid, key, b)) == "true", "B's menu reads the app-wide value")
    #expect(text(bodyRead(cid, key, b)) == "true", "B's body reads the app-wide value")
}

@Test func aDeclaredPanelKeyStaysWithItsDocument() {
    let cid = "layers_panel_content", key = "next_layer_color_index"
    #expect(declaredPerDocument(cid, key), "the precondition: layers.yaml declares it per document")
    let base = text(wsData.panelStateDefaults(cid)[key])
    let (_, docs) = workspace(documents: 2)
    let a = docs[0], b = docs[1]
    showPanel(cid, in: a); showPanel(cid, in: b)
    write(cid, key, "7", in: a)
    #expect(text(menuRead(cid, key, a)) == "7", "the write took in A")
    #expect(base != "7", "the probe differs from the default")
    #expect(text(menuRead(cid, key, b)) == base, "B's menu reads its own")
    #expect(text(bodyRead(cid, key, b)) == base, "B's body reads its own")
}

@Test func aDocumentOpenedLaterReadsTheAppWideValueAndItsOwnDeclaredOne() {
    let cid = "layers_panel_content"
    let undeclared = "search_query", declared = "next_layer_color_index"
    #expect(!declaredPerDocument(cid, undeclared) && declaredPerDocument(cid, declared), "the preconditions")
    let (ws, docs) = workspace(documents: 1)
    let a = docs[0]
    showPanel(cid, in: a)
    write(cid, undeclared, "\"probe490\"", in: a)
    write(cid, declared, "7", in: a)
    let c = Model(document: Document.newEmptyDocument())
    ws.addCanvas(c)
    showPanel(cid, in: c)   // a new document's store has no scope: the dock initialises it
    #expect(text(menuRead(cid, undeclared, c)) == "\"probe490\"",
            "opening a document does not reset an app-wide key")
    #expect(text(menuRead(cid, declared, c)) == text(wsData.panelStateDefaults(cid)[declared]),
            "the new document's declared key starts at its default")
}

@Test func theLayersAndArtboardsSelectionsAreTheDocuments() {
    // The document-object keys the council's (a') declares per document
    // (row 473): this arm reds if the app-wide route lands before them.
    for (cid, key) in [("layers_panel_content", "layers_panel_selection"),
                       ("artboards_panel_content", "artboards_panel_selection")] {
        #expect(declaredPerDocument(cid, key), "\(cid).\(key) is declared per document")
        let (_, docs) = workspace(documents: 2)
        let a = docs[0], b = docs[1]
        showPanel(cid, in: a); showPanel(cid, in: b)
        write(cid, key, "[\"probe490\"]", in: a)
        #expect(text(menuRead(cid, key, a)) == "[\"probe490\"]", "the write took in A")
        #expect(text(menuRead(cid, key, b)) == "[]", "\(key): B keeps its own")
    }
}

// MARK: - The census: every declared panel key, by its declaration

/// The web census's probe rules (row 473 (B)), as the 168th's Mac column used them.
private func probe(_ defn: [String: Any]) -> String? {
    let ty = defn["type"] as? String ?? "?"
    let def = defn["default"]
    let item = defn["item_type"] as? String ?? ""
    let vals = (defn["values"] as? [Any] ?? defn["enum"] as? [Any] ?? []).compactMap { $0 as? String }
    switch ty {
    case "bool", "boolean": return (def as? Bool) == true ? "false" : "true"
    case "number", "int", "integer", "float": return "7"
    case "string", "enum":
        if let v = vals.first(where: { $0 != (def as? String) }) { return "\"\(v)\"" }
        return "\"probe490\""
    case "list", "array":
        switch item { case "path": return "[[1, 0]]"; case "number", "int": return "[7]"; default: return "[\"probe490\"]" }
    case "path": return "[1, 0]"
    default: return nil
    }
}

private enum Verdict: String { case carries = "CARRIES", perDoc = "PER-DOC", notTaken = "NOT-TAKEN", other = "OTHER" }

/// Write `probe` in A, read A before and after and B before and after, by the menu's context.
private func measure(_ cid: String, _ key: String, _ probe: String, a: Model, b: Model) -> (Verdict, String) {
    for m in [a, b] { showPanel(cid, in: m) }
    let bBase = text(menuRead(cid, key, b)), aBefore = text(menuRead(cid, key, a))
    write(cid, key, probe, in: a)
    let aAfter = text(menuRead(cid, key, a)), bAfter = text(menuRead(cid, key, b))
    let v: Verdict = aAfter == aBefore ? .notTaken
        : (bAfter == aAfter && bBase != aAfter) ? .carries
        : bAfter == bBase ? .perDoc : .other
    return (v, "A:\(aBefore)->\(aAfter) B:\(bBase)->\(bAfter)")
}

@Test func everyPanelKeyFollowsItsDeclarationAcrossDocuments() {
    var n = 0, takeable = 0
    var wrong: [String] = []
    for cid in (wsData.panels() ?? [:]).keys.sorted() {
        guard let state = wsData.panel(cid)?["state"] as? [String: Any] else { continue }
        for key in state.keys.sorted() {
            n += 1
            guard let p = probe(state[key] as? [String: Any] ?? [:]) else {
                wrong.append("\(cid).\(key): no probe for its type"); continue
            }
            // The CONTROL: two bare Models, no workspace. Whether the write
            // takes at all is a fact about the key's readers (a layout- or
            // model-held overlay masks it), not about where the store keeps it.
            let (control, _) = measure(cid, key, p, a: Model(), b: Model())
            let (_, docs) = workspace(documents: 2)
            let (subject, detail) = measure(cid, key, p, a: docs[0], b: docs[1])
            if control == .notTaken {
                if subject != .notTaken { wrong.append("\(cid).\(key): masked in the control, \(subject.rawValue) here (\(detail))") }
                continue
            }
            takeable += 1
            let want: Verdict = declaredPerDocument(cid, key) ? .perDoc : .carries
            if subject != want { wrong.append("\(cid).\(key): \(subject.rawValue), want \(want.rawValue) (\(detail))") }
        }
    }
    print("R490 census: \(n) keys, \(takeable) takeable, \(wrong.count) wrong")
    for w in wrong { print("R490 WRONG \(w)") }
    #expect(n > 100, "the census read \(n) keys")
    #expect(takeable > 100, "only \(takeable) keys took the probe")
    #expect(wrong.isEmpty, "\(wrong.count) keys do not follow their declaration; first: \(wrong.first ?? "")")
}
