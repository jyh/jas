import Foundation
import Testing
@testable import JasLib

// Row 403: the Color panel's widget route for `set_active_color` and
// `set_active_color_none` (`dispatchPanelAction`) must do exactly what the
// actions' YAML does through `LayersPanel.dispatchYamlAction`: the same
// document, the same two default tiers, the same recent strip and the same undo
// depth. The widget route held native copies of both under a comment saying the
// generic pipeline could not do it; since `applyActiveColorWrite` and the YAML's
// `list_push`, it can. Each case runs on twin models, with and without a
// selection, with the fill and then the stroke on top.

private let svg = #"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48"><g><rect x="0" y="0" width="96" height="48" fill="rgb(200,100,50)" stroke="rgb(0,0,0)" stroke-width="2"/></g></svg>"#

private func twin(selected: Bool, fillOnTop: Bool) -> Model {
    let m = Model(document: svgToDocument(svg))
    m.fillOnTop = fillOnTop
    if selected { LayersPanel.dispatchYamlAction("select_all", model: m) }
    return m
}

private struct Reading: Equatable {
    let doc: String
    let fill: String?, stroke: String?, appFill: String?, appStroke: String?
    let recent: [String]
    let canUndo: Bool
}

private func read(_ m: Model) -> Reading {
    Reading(doc: documentToTestJson(m.document),
            fill: m.defaultFill.map { $0.color.toHex() },
            stroke: m.defaultStroke.map { $0.color.toHex() },
            appFill: m.appDefaultFill.map { $0.color.toHex() },
            appStroke: m.appDefaultStroke.map { $0.color.toHex() },
            recent: m.recentColors,
            canUndo: m.canUndo)
}

@Test func theColorWidgetPathDoesWhatTheYamlDoes() throws {
    let actions = WorkspaceData.load()?.data["actions"] as? [String: Any]
    try #require(actions?["set_active_color"] != nil && actions?["set_active_color_none"] != nil,
                 "CONTROL: the bundle declares both actions")
    let cases: [(String, [String: Any])] = [
        ("set_active_color", ["color": "#336699"]),
        ("set_active_color_none", [:]),
    ]
    var arms = 0
    for (name, params) in cases {
        for selected in [true, false] {
            for fillOnTop in [true, false] {
                let viaWidget = twin(selected: selected, fillOnTop: fillOnTop)
                let viaYaml = twin(selected: selected, fillOnTop: fillOnTop)
                let before = read(viaWidget)
                dispatchPanelAction(name, params: params, actions: actions, ctx: [:],
                                    store: viaWidget.stateStore, model: viaWidget,
                                    onDialogOpened: nil)
                LayersPanel.dispatchYamlAction(name, model: viaYaml, params: params)
                let w = read(viaWidget), y = read(viaYaml)
                let label = "\(name) selected=\(selected) fillOnTop=\(fillOnTop)"
                try #require(y != before, "CONTROL \(label): the YAML changed nothing")
                #expect(w == y, "\(label): widget \(w) vs YAML \(y)")
                arms += 1
            }
        }
    }
    #expect(arms == 8)
}
