import Testing
import Foundation
@testable import JasLib

// The Mac half of Rust's `a_dialogs_body_finds_every_scope_it_reads`: a
// dialog's body was drawn with the state's DEFAULTS and no theme, so the
// stroke's brush was never there to ask about.

/// Every `root.path` that the expressions of a dialog's content read from the
/// scopes around it.
private func bodyReads(_ v: Any?, _ key: String = "") -> [String] {
    if let d = v as? [String: Any] {
        return d.flatMap { k, v in ["description", "summary"].contains(k) ? [] : bodyReads(v, key == "bind" ? key : k) }
    }
    if let a = v as? [Any] { return a.flatMap { bodyReads($0, key) } }
    guard let s = v as? String else { return [] }
    let said = key == "bind" || key == "source" ? [s]
        : s.components(separatedBy: "{{").dropFirst().compactMap { $0.components(separatedBy: "}}").first }
    return said.flatMap { e -> [String] in
        let words = e.split { !($0.isLetter || $0.isNumber || $0 == "_" || $0 == ".") }.map(String.init)
        return words.filter { w in ["active_document.", "data.", "panel.", "state.", "theme."].contains { w.hasPrefix($0) } }
            + (e.contains("brush_type_of(") ? ["brush_libraries"] : [])
    }
}

private func finds(_ path: String, in ctx: [String: Any]) -> Bool {
    var at: Any? = ctx
    for k in path.split(separator: ".") {
        guard let d = at as? [String: Any], let v = d[String(k)] else { return false }
        at = v
    }
    return true
}

@Test func aDialogsBodyFindsEveryScopeItReads() throws {
    let ws = try #require(WorkspaceData.load())
    let model = Model()
    model.stateStore.set("stroke_brush", "default_brushes/basic")
    let outer: [String: Any] = [
        "active_document": buildActiveDocumentView(model: model, layersPanelSelection: [], artboardsPanelSelection: []),
        "panel": ["reference_point": "center"],
    ]
    let body = { (id: String) in
        dialogBodyContext(YamlDialogState(id: id, state: [:], params: [:]), model: model, outer: outer)
    }
    var asked = 0
    var missing: [String] = []
    for (id, def) in try #require(ws.data["dialogs"] as? [String: Any]) {
        let reads = bodyReads((def as? [String: Any])?["content"])
        asked += reads.count
        missing += reads.filter { !finds($0, in: body(id)) }.map { "\(id): \($0)" }
    }
    #expect(missing.isEmpty, "\(missing.sorted())")
    #expect(asked >= 15, "the bodies read \(asked)")
    let hint = "state.stroke_brush != null && brush_type_of(state.stroke_brush) == 'calligraphic'"
    #expect(evaluate(hint, context: body("blob_brush_tool_options")).toBool(), "the hint shows for a calligraphic brush")
    model.stateStore.set("stroke_brush", nil)
    #expect(!evaluate(hint, context: body("blob_brush_tool_options")).toBool(), "and not without a brush")
}
