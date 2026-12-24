import Foundation
import Testing
@testable import JasLib

// Row 787: the paint in hand is the app's, and the document in front holds it
// (transcripts/COLOR.md, "Where the DEFAULT colours live"):
// test_fixtures/stroke_apply/paint_in_hand.json. The web asks the same file in
// `app_state.rs`, the engine in `ffi.rs`.

private let strokePanel = "stroke_panel_content"

private func map(_ v: Any?) throws -> [String: Any] { try #require(v as? [String: Any]) }

private func paintCorpus() throws -> [String: Any] {
    let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("stroke_apply/paint_in_hand.json")
    return try map(try JSONSerialization.jsonObject(with: Data(contentsOf: url)))
}

private func hex(_ c: Color?) -> String { c.map { "#\($0.toHex())" } ?? "none" }

private func drawRect(_ model: Model) throws {
    let spec = try #require(WorkspaceData.load()?.data["tools"] as? [String: Any])["rect"]
    let tool = try #require(YamlTool.fromWorkspaceTool(try map(spec)))
    let ctx = ToolContext(
        model: model, controller: Controller(model: model),
        hitTestSelection: { _ in false }, hitTestHandle: { _ in nil }, hitTestText: { _ in nil },
        hitTestPathCurve: { _, _ in nil }, requestUpdate: {}, drawElementOverlay: { _, _, _ in })
    tool.onPress(ctx, x: 300, y: 300, shift: false, alt: false)
    tool.onMove(ctx, x: 350, y: 340, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 350, y: 340, shift: false, alt: false)
}

@Test func theDocumentInFrontHoldsThePaintInHand() throws {
    let corpus = try paintCorpus(), ws = try #require(WorkspaceData.load())
    let svg = try #require(corpus["svg"] as? String)
    var bad: [String] = [], asked = 0, shown = 0
    for c in try #require(corpus["cases"] as? [[String: Any]]) {
        let name = try #require(c["name"] as? String), app = WorkspaceState()
        func canvas(_ v: Any?) throws -> UUID {
            try #require(app.canvases.first { $0.model.filename == v as? String }, "\(name): no document").id
        }
        func scope() -> [String: Any] {
            buildPanelBodyContext(ws: ws, model: app.dockModel, contentId: strokePanel, opacityPanel: OpacityPanelState())
        }
        /// What the panels show, a document open or none.
        func looks(_ want: [String: Any]) throws {
            let scope = scope(), state = try map(scope["state"]), panel = try map(scope["panel"])
            for (key, field) in [("fill_color", "fill"), ("stroke_color", "stroke")] {
                let says = state[key] as? String ?? "none", value = want[field] as? String ?? "none"
                if says != value { bad.append("\(name): \(key) shows \(says), not \(value)") }
            }
            let weight = (panel["weight"] as? NSNumber)?.doubleValue
            if let width = (want["width"] as? NSNumber)?.doubleValue, weight != width {
                bad.append("\(name): the panel shows a weight of \(String(describing: weight)), not \(width)")
            }
            shown += 1
        }
        for step in try #require(c["steps"] as? [[String: Any]]) {
            if let n = step["new"] as? String {
                app.addCanvas(Model(document: Document.newEmptyDocument(), filename: n))
            } else if let n = step["open"] as? String {
                app.addCanvas(Model(document: documentForOpen(svg), filename: n))
            } else if step["front"] != nil {
                app.selectedTab = try canvas(step["front"])
            } else if step["close"] != nil {
                app.removeCanvas(try canvas(step["close"]))
            } else if step["show"] != nil {
                try looks(map(step["show"]))
            } else if let action = step["do"] as? String {
                LayersPanel.dispatchYamlAction(action, model: app.dockModel, params: step["params"] as? [String: Any] ?? [:])
            } else if let pair = step["commit"] as? [Any] {
                let field = try #require(pair[0] as? String)
                app.dockModel.stateStore.initPanel(strokePanel, defaults: ws.panelStateDefaults(strokePanel))
                let widget = try #require(WidgetEvent.findWidget(in: ws.panel(strokePanel)?["content"], id: "stk_\(field)"))
                let r = PanelWidgetEvents(model: app.dockModel, panelId: strokePanel, scope: scope()).commit(widget, text: "\(pair[1])")
                #expect(r.outcome == "committed", "\(name): \(field) \(r.reason ?? "")")
            } else {
                let want = try map(step["draw"]), model = try #require(app.activeModel, "\(name): no document")
                let fill = want["fill"] as? String ?? "none", stroke = want["stroke"] as? String ?? "none"
                let width = (want["width"] as? NSNumber)?.doubleValue
                if model.document.selection.isEmpty { try looks(want) }
                let before = model.document.layers[0].children.count
                try drawRect(model)
                let made = try #require(model.document.layers[0].children.last)
                #expect(model.document.layers[0].children.count == before + 1, "\(name): one shape is drawn")
                var got = "\(hex(made.fill?.color)) \(hex(made.stroke?.color))", say = "\(fill) \(stroke)"
                if let width { got += " \(made.stroke?.width ?? -1)"; say += " \(width)" }
                if let limit = (want["miter_limit"] as? NSNumber)?.doubleValue { got += " \(made.stroke?.miterLimit ?? -1)"; say += " \(limit)" }
                if let arrow = want["end_arrow"] as? String { got += " \(made.stroke?.endArrow.rawValue ?? "-")"; say += " \(arrow)" }
                #expect(Set(want.keys).isSubset(of: ["fill", "stroke", "width", "miter_limit", "end_arrow"]), "\(name)")
                if got != say { bad.append("\(name): it draws \(got), not \(say)") }
                asked += 1
            }
        }
    }
    #expect(asked >= 22 && shown >= 28, "\(asked) shapes drawn, \(shown) times beside the panels")
    #expect(bad.isEmpty, "\(bad.count) apart:\n\(bad.joined(separator: "\n"))")
}
