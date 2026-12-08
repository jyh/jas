import Foundation
import Testing
@testable import JasLib

// STATUS-jas row 490, the tier's own laws, with the declarations injected so
// every arm is independent of which keys the bundle declares today. The
// arms through the production workspace and the bundle's declarations are
// `AppWidePanelKeysTests`.

private let pid = "probe_panel_content"

/// A tier declaring `mine` and `picks` per document; `shared` and `marks` are not.
private func tier() -> AppPanelState {
    AppPanelState(perDocument: ["probe": ["mine", "picks"]])
}

private let defaults: [String: Any] = ["mine": 0, "shared": 0, "picks": [Any](), "marks": [Any]()]

/// A store on `t` with the probe panel shown, as the dock shows it.
private func store(on t: AppPanelState?) -> StateStore {
    let s = StateStore()
    s.sharedPanelState = t
    if !s.hasPanel(pid) { s.initPanel(pid, defaults: defaults) }
    return s
}

private func int(_ v: Any?) -> Int? { (v as? NSNumber)?.intValue ?? (v as? Int) }

private func strings(_ v: Any?) -> [String] { (v as? [Any] ?? []).compactMap { $0 as? String } }

@Test func aShortPanelIdNamesTheSameDeclaration() {
    let t = tier()
    #expect(t.isPerDocument("probe", "mine"))
    #expect(t.isPerDocument(pid, "mine"))
    #expect(!t.isPerDocument(pid, "shared"))
    #expect(!t.isPerDocument("other_panel_content", "mine"), "a declaration is its panel's")
}

@Test func aStoreWithNoTierKeepsEveryKeyItsOwn() {
    let a = store(on: nil), b = store(on: nil)
    a.setPanel(pid, "shared", 2)
    #expect(int(a.getPanel(pid, "shared")) == 2)
    #expect(int(b.getPanel(pid, "shared")) == 0)
}

@Test func theTierHoldsTheUndeclaredKeysAndEachStoreItsDeclaredOnes() {
    let t = tier()
    let a = store(on: t), b = store(on: t)
    a.setPanel(pid, "mine", 1)
    a.setPanel(pid, "shared", 2)
    #expect(int(a.getPanel(pid, "mine")) == 1)
    #expect(int(b.getPanel(pid, "mine")) == 0, "a declared key is the store's own")
    #expect(int(b.getPanel(pid, "shared")) == 2, "an undeclared key is the tier's")
    #expect(int(b.getPanelState(pid)["shared"]) == 2 && int(b.getPanelState(pid)["mine"]) == 0,
            "the panel's table is the tier's keys with the store's own laid over them")
    #expect(int(t.panels[pid]?["shared"]) == 2 && t.panels[pid]?["mine"] == nil, "the tier holds no declared key")
}

@Test func aStoreShownThePanelLaterDoesNotResetTheTier() {
    let t = tier()
    let a = store(on: t)
    a.setPanel(pid, "shared", 2)
    a.setPanel(pid, "mine", 1)
    let c = store(on: t)
    #expect(int(c.getPanel(pid, "shared")) == 2, "the app-wide value survives a new document's init")
    #expect(int(c.getPanel(pid, "mine")) == 0, "the new document's declared key starts at its default")
}

@Test func theListVerbsWriteWhereTheKeyLives() {
    let t = tier()
    let a = store(on: t), b = store(on: t)
    a.listToggle(pid, "marks", "m")
    a.listToggle(pid, "picks", "p")
    a.listPush(pid, "marks", "n")
    a.listPush(pid, "picks", "q")
    #expect(strings(b.getPanel(pid, "marks")) == ["n", "m"], "an undeclared list is the tier's")
    #expect(strings(b.getPanel(pid, "picks")) == [], "a declared list is the store's own")
    #expect(strings(a.getPanel(pid, "picks")) == ["q", "p"])
}

@Test func theActivePanelScopeIsTheMergedTable() {
    let t = tier()
    let a = store(on: t), b = store(on: t)
    a.setPanel(pid, "shared", 2)
    b.setPanel(pid, "mine", 3)
    b.setActivePanel(pid)
    let scope = b.evalContext()["panel"] as? [String: Any] ?? [:]
    #expect(int(scope["shared"]) == 2 && int(scope["mine"]) == 3, "\(scope)")
    #expect(int(b.getActivePanelState()["shared"]) == 2 && int(b.getActivePanelState()["mine"]) == 3)
}

@Test func installingTheTierMovesTheStoresUndeclaredKeysIntoIt() {
    let a = store(on: nil)
    a.setPanel(pid, "mine", 5)
    a.setPanel(pid, "shared", 6)
    let t = tier()
    a.sharedPanelState = t
    #expect(int(t.panels[pid]?["shared"]) == 6, "a panel the tier did not hold takes the store's values")
    #expect(int(a.getPanel(pid, "mine")) == 5 && int(a.getPanel(pid, "shared")) == 6)
    let b = store(on: nil)
    b.setPanel(pid, "shared", 9)
    b.setPanel(pid, "mine", 8)
    b.sharedPanelState = t
    #expect(int(b.getPanel(pid, "shared")) == 6, "a panel the tier holds keeps the app's value")
    #expect(int(b.getPanel(pid, "mine")) == 8, "the store keeps its declared key")
    #expect(int(t.panels[pid]?["shared"]) == 6)
}

@Test func aPanelDestroyedInOneStoreIsShownFreshInAnother() {
    let t = tier()
    let a = store(on: t), b = store(on: t)
    a.setPanel(pid, "shared", 2)
    b.setPanel(pid, "mine", 3)
    a.destroyPanel(pid)
    #expect(t.panels[pid] == nil, "closing the panel destroys its app-wide state (SCHEMA.md §State Destruction)")
    #expect(!b.hasPanel(pid), "a store whose panel lost its app-wide half is not shown")
    if !b.hasPanel(pid) { b.initPanel(pid, defaults: defaults) }
    #expect(int(b.getPanel(pid, "shared")) == 0 && int(b.getPanel(pid, "mine")) == 0, "re-opened: fresh, with defaults")
}

@Test func theWorkspaceInstallsOnePanelTierInEveryStore() {
    let ws = WorkspaceState()
    #expect(ws.appModel.stateStore.sharedPanelState === ws.panelState, "the no-document dock shares it")
    let a = Model(document: Document.newEmptyDocument()), b = Model(document: Document.newEmptyDocument())
    ws.addCanvas(a)
    ws.addCanvas(b)
    #expect(a.stateStore.sharedPanelState === ws.panelState)
    #expect(b.stateStore.sharedPanelState === ws.panelState)
    let c = Model(document: Document.newEmptyDocument())
    ws.canvases = [CanvasEntry(model: c)]   // a session restore assigns the whole list
    #expect(c.stateStore.sharedPanelState === ws.panelState)
}

@Test func theBundlesTierReadsTheBundlesDeclarations() {
    let ws = WorkspaceData.load()!
    let t = AppPanelState()
    var declared = 0, undeclared = 0
    for cid in (ws.panels() ?? [:]).keys.sorted() {
        guard let state = ws.panel(cid)?["state"] as? [String: Any] else { continue }
        for (key, d) in state {
            let flag = (d as? [String: Any])?["per_document"]
            let want = (flag as? NSNumber).map { $0.isBool && $0.boolValue } ?? false
            #expect(t.isPerDocument(cid, key) == want, "\(cid).\(key)")
            if want { declared += 1 } else { undeclared += 1 }
        }
    }
    #expect(declared >= 3 && undeclared > 100, "declared \(declared), undeclared \(undeclared)")
}

@Test func onlyAJSONTrueDeclaresAKeyPerDocument() throws {
    let json = #"{"panels": {"probe_panel_content": {"state": {"t": {"per_document": true}, "one": {"per_document": 1}, "word": {"per_document": "true"}, "f": {"per_document": false}, "none": {"default": 0}}}}}"#
    let data = try #require(try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])
    #expect(WorkspaceData(data).perDocumentPanelKeys() == ["probe_panel_content": ["t"]],
            "a 1, a string or a false declares nothing, as the web's as_bool() == Some(true) reads it")
}

@Test func aWriteToAPanelWithNoScopeIsDroppedInBothTables() {
    let t = tier()
    let a = StateStore()
    a.sharedPanelState = t
    for key in ["mine", "shared"] { a.setPanel(pid, key, 1) }
    for key in ["picks", "marks"] { a.listToggle(pid, key, "x"); a.listPush(pid, key, "y") }
    #expect(t.panels[pid] == nil && !a.hasPanel(pid), "no write made the panel a scope")
    #expect(a.getPanelState(pid).isEmpty)
    let bare = StateStore()
    bare.setPanel(pid, "mine", 1)
    bare.listToggle(pid, "marks", "x")
    #expect(!bare.hasPanel(pid) && bare.getPanelState(pid).isEmpty, "the same with no tier")
}
