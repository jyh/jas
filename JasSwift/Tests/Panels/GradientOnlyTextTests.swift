import Foundation
import Testing
@testable import JasLib

/// Every node of `v` that is a gradient tile or has one of `ids`.
private func nodes(_ v: Any?, _ ids: Set<String>) -> [[String: Any]] {
    if let a = v as? [Any] { return a.flatMap { nodes($0, ids) } }
    guard let m = v as? [String: Any] else { return [] }
    let own = m["type"] as? String == "gradient_tile" || ids.contains(m["id"] as? String ?? "")
    return (own ? [m] : []) + m.values.flatMap { nodes($0, ids) }
}

/// PANELS.md, Gradient: while nothing but texts is selected, alone or in
/// groups, the type buttons, the fields and the tiles are disabled. The cases
/// are Rust's `the_gradient_controls_are_disabled_while_only_texts_are_selected`.
@Test func theGradientControlsAreDisabledWhileOnlyTextsAreSelected() throws {
    let t = "<text x=\"0\" y=\"20\">T</text>"
    let p = "<text><textPath path=\"M0,0 L50,0\">P</textPath></text>"
    let r = "<rect width=\"9\" height=\"9\"/>"
    let ids: Set<String> = ["grad_linear_button", "grad_radial_button", "grad_angle_combo", "grad_aspect_combo",
                            "grad_method_dropdown", "grad_dither_checkbox", "grad_stop_opacity_combo",
                            "grad_stop_location_combo"]
    let widgets = nodes(try #require(WorkspaceData.load()?.panel("gradient_panel_content")), ids)
    #expect(widgets.count == 9, "the eight controls and the tile")
    let cases: [(String, String, [Int], Bool)] = [
        ("a text", t, [0], true),
        ("a text on a path", p, [0], true),
        ("both", t + p, [0, 1], true),
        ("a group of texts", "<g>\(t)<g>\(p)</g></g>", [0], true),
        ("a text and a rectangle", t + r, [0, 1], false),
        ("a group of a text and a rectangle", "<g>\(t)\(r)</g>", [0], false),
        ("a rectangle beside a text", t + r, [1], false),
        ("nothing", t, [], false),
    ]
    for (name, body, selected, only) in cases {
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" "
            + "xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\">"
            + "<g inkscape:groupmode=\"layer\">\(body)</g></svg>")
        let model = Model(document: Document(layers: doc.layers,
                                             selection: selected.map { ElementSelection.all([0, $0]) }))
        let scope: [String: Any] = ["active_document": buildActiveDocumentView(model: model),
                                    "panel": ["selected_stop_index": 0]]
        for w in widgets {
            let expr = try #require((w["bind"] as? [String: Any])?["disabled"] as? String)
            #expect(evaluate(expr, context: scope).toBool() == only, "\(name): \(w["id"] ?? "a tile")")
        }
    }
    #expect(buildActiveDocumentView(model: nil)["selection_is_only_text"] as? Bool == false)
}
