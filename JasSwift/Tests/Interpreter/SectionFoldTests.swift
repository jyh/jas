import Foundation
import Testing
@testable import JasLib

// Row 662: a library's section folds by a press on its header. The fold is
// `collapsed` in `panel.open_libraries`; until 2026-12-22 the Mac kept a flag of
// its own beside it and wrote nothing. The folded layout is pinned by
// `panel_layout.json`'s `swatches@folded` and `brushes@folded`.

private func json(_ v: Any?) throws -> String {
    let v = try #require(v)
    return String(decoding: try JSONSerialization.data(withJSONObject: v, options: [.sortedKeys]), as: UTF8.self)
}

/// `list_toggle: { target, value, key, flip }`, the shared corpus.
@Test func listToggleFlipsAFieldOfTheKeyedEntry() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/list_flip.json"))
    let cases = try #require(try JSONSerialization.jsonObject(with: data) as? [[String: Any]])
    #expect(cases.count >= 8)
    for c in cases {
        let args = try #require(c["args"] as? [String: Any])
        let store = StateStore()
        store.initPanel("brushes", defaults: ["open_libraries": try #require(args["list"] as? [Any])])
        runEffects([["list_toggle": ["target": "panel.open_libraries", "panel": "brushes", "value": "param.id",
                                     "key": try #require(args["key"]), "flip": try #require(args["flip"])]]],
                   ctx: ["param": ["id": try #require(args["value"])]], store: store)
        #expect(try json(store.getPanel("brushes", "open_libraries")) == json(c["expected"]), "\(c["name"] ?? "")")
    }
}

private func section(_ v: Any?) -> [String: Any]? {
    if let d = v as? [String: Any] {
        return d["type"] as? String == "disclosure" ? d : d.values.lazy.compactMap(section).first
    }
    return (v as? [Any])?.lazy.compactMap(section).first
}

@Test func aPressOnAShippedSectionsHeaderTurnsItsOwnEntryOver() throws {
    for id in ["swatches_panel_content", "brushes_panel_content"] {
        let node = try #require(section(WorkspaceData.load()?.panel(id)?["content"]), "\(id) has a section")
        let behaviors = try #require(node["behavior"] as? [[String: Any]])
        #expect(behaviors.map { $0["event"] as? String } == ["click"])
        let effects = try #require(behaviors.first?["effects"] as? [Any])
        let store = StateStore()
        store.initPanel(id, defaults: ["open_libraries": [["id": "a", "collapsed": false], ["id": "b", "collapsed": true]]])
        func folds() -> [Bool] {
            (store.getPanel(id, "open_libraries") as? [[String: Any]] ?? []).compactMap { $0["collapsed"] as? Bool }
        }
        for (lib, want) in [("b", [false, false]), ("a", [true, false]), ("a", [false, false])] {
            runEffects(effects, ctx: ["lib": ["id": lib]], store: store)
            #expect(folds() == want, "\(id) \(lib)")
        }
    }
}

@Test func aSectionIsFoldedByWhatItSays() {
    let said = { (v: Any) in PanelLayout.folded(["type": "disclosure", "bind": ["collapsed": v]], ["lib": ["collapsed": true]]) }
    #expect(said("lib.collapsed") && said(true))
    #expect(!said("lib.no_such") && !said(false) && !said(1))
    #expect(!PanelLayout.folded(["type": "disclosure"], [:]))
    #expect(!PanelLayout.folded(["type": "container", "bind": ["collapsed": true]], [:]), "only a section folds")
}
