import Foundation
import Testing
@testable import JasLib

// The Brushes panel's clicks, its hint, the title and the first name of Brush
// Options, and which selections their brushes draw: the shared cases of
// test_fixtures/brush_panel/cases.json, read by the reference and Rust too.

private typealias Json = [String: Any]

/// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
/// `readFixture("<family>/<file>")` call as this runner's claim on the file.
private func readFixture(_ rel: String) throws -> Json {
    let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures/\(rel)")
    return try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? Json)
}

private func corpus(_ key: String) throws -> [Json] {
    try #require(try readFixture("brush_panel/cases.json")[key] as? [Json])
}

private func libs(_ brushes: [Json]) -> Json { ["lib": ["name": "Lib", "brushes": brushes] as Json] }

private func node(_ want: String, in v: Any?) -> Json? {
    if let d = v as? Json {
        if d["id"] as? String == want { return d }
        for k in d.keys.sorted() { if let hit = node(want, in: d[k]) { return hit } }
    }
    if let a = v as? [Any] { for x in a { if let hit = node(want, in: x) { return hit } } }
    return nil
}

private func line(_ brush: String?, dash: [Double] = []) -> Element {
    .path(Path(d: [.moveTo(0, 0), .lineTo(50, 40)],
               stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 2, dashPattern: dash),
               strokeBrush: brush, fillRule: .nonzero))
}

private func model(_ kids: [Element], _ selected: [Int]) -> Model {
    Model(document: Document(layers: [Layer(children: kids)], selection: selected.map { ElementSelection.all([0, $0]) }))
}

@Test func aClickOnABrushPicksAndOnlyAPlainOnePaints() throws {
    let ws = try #require(WorkspaceData.load()), brushes = try corpus("library")
    let panel = (ws.data["panels"] as? Json)?["brushes_panel_content"]
    for tile in ["bp_tile_{{lib.id}}_{{brush.slug}}", "bp_row_{{lib.id}}_{{brush.slug}}"] {
        let widget = try #require(node(tile, in: panel))
        for c in try corpus("clicks") {
            let name = c["name"] as? String ?? "", on = try #require(c["on"] as? String)
            let m = model([line(nil)], [0]), store = m.stateStore
            store.setDataPath("brush_libraries", libs(brushes))
            store.initPanel("brushes_panel_content", defaults: [
                "selected_library": "lib", "selected_brushes": c["picked"] as? [Any] ?? [],
                "category_filter": c["shown"] ?? ["calligraphic", "scatter", "art", "pattern", "bristle"]])
            store.setActivePanel("brushes_panel_content")
            var held: Json = [:]
            if let k = c["held"] as? String { held[k] = true }
            let brush = try #require(brushes.first { $0["slug"] as? String == on })
            WidgetEvent.behaviorEvent(
                widget: widget, event: "click", store: store, modifiers: held,
                actions: ws.data["actions"] as? Json, dialogs: ws.data["dialogs"] as? Json,
                platformEffects: buildYamlToolEffects(model: m), model: m,
                host: WidgetEvent.Host(scope: ["lib": ["id": "lib"], "brush": brush]))
            #expect(store.getPanel("brushes_panel_content", "selected_brushes") as? [String] == c["picks"] as? [String], "\(name)")
            let painted = try #require(c["paints"] as? Bool) ? "lib/\(on)" : nil
            guard case .path(let p) = m.document.getElement([0, 0]) else { Issue.record("the line"); return }
            #expect(p.strokeBrush == painted, "\(name): the selected line")
            #expect(store.get("stroke_brush") as? String == painted, "\(name): new lines")
            #expect(m.canUndo == (painted != nil), "\(name)")
        }
    }
}

@Test func theTitleTheFirstNameAndTheHintOfTheBrushes() throws {
    let ws = try #require(WorkspaceData.load()), dialog = try #require(ws.dialog("brush_options"))
    let brushes = try corpus("library")
    let first = try #require((dialog["init"] as? Json)?["brush_name"] as? String)
    for c in try corpus("names") {
        let beside = try #require(c["beside"] as? [String]).map { ["slug": $0, "name": $0] as Json }
        let ctx: Json = ["data": ["brush_libraries": libs(beside)], "param": ["library": "lib", "brush_slug": NSNull()] as Json]
        #expect(evaluate(first, context: ctx).toAny() as? String == c["name"] as? String, "\(beside)")
    }
    for c in try corpus("titles") {
        let ctx: Json = ["data": ["brush_libraries": libs(brushes)],
                         "param": ["library": "lib", "mode": c["mode"]!, "brush_slug": c["brush_slug"]!] as Json]
        #expect(dialogTitle(dialog, id: "brush_options", context: ctx) == c["title"] as? String)
    }
    let hint = try #require(node("bp_none_shown", in: ws.data["panels"])?["bind"] as? Json)
    for c in try corpus("empty") {
        let open = try #require(c["open"] as? [String]).map { ["id": $0] }
        let ctx: Json = ["data": ["brush_libraries": libs(brushes)], "panel": ["category_filter": c["shown"]!, "open_libraries": open] as Json]
        #expect(evaluate(hint["visible"] as? String ?? "", context: ctx).toBool() == c["says"] as? Bool, "\(c)")
    }
}

@Test func whichSelectionsTheirBrushesDraw() throws {
    func element(_ said: Any) -> Element {
        if let kids = said as? [Any] { return .group(Group(children: kids.map(element))) }
        switch said as? String {
        case "rect": return .rect(Rect(x: 0, y: 0, width: 10, height: 10, stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 1)))
        case "bare": return .rect(Rect(x: 0, y: 0, width: 10, height: 10))
        case let brush: return line(brush)
        }
    }
    let brushes = try corpus("library")
    for c in try corpus("drawn") {
        let kids = try #require(c["selected"] as? [Any]).map(element)
        // A plain line that is not selected says nothing.
        let m = model(kids + [line(nil)], Array(kids.indices))
        m.stateStore.setDataPath("brush_libraries", libs(brushes))
        #expect(buildActiveDocumentView(model: m)["selection_drawn_by_brushes"] as? Bool == c["drawn"] as? Bool, "\(c)")
    }
    #expect(buildActiveDocumentView(model: nil)["selection_drawn_by_brushes"] as? Bool == false)
}
