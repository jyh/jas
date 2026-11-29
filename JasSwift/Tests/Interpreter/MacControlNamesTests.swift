import Foundation
import Testing
@testable import JasLib

// Rows 336 and 337 (found by the 16-panel AX census, row 333): two Mac controls
// that VoiceOver reached with no name. SwiftUI views cannot be built
// headlessly, so the names' SOURCES are tested here and the slot's AX read
// (mode `ax333`) is the live witness.

/// Row 337: the native `FillStrokeWidget` replaces the `fill_stroke_widget`
/// template on the Mac, so it takes its swap and reset buttons' names from the
/// template's own summaries, never from literals. Read from the shipped bundle.
@Test func fillStrokeButtonNamesComeFromTheTemplate() throws {
    let ws = try #require(WorkspaceData.load(), "the workspace bundle loads")
    #expect(fillStrokeTemplateSummary("swap_btn", data: ws.data) == "Swap")
    #expect(fillStrokeTemplateSummary("reset_btn", data: ws.data) == "Default")
    #expect(fillStrokeTemplateSummary("no_such_btn", data: ws.data) == nil,
            "a node the template does not have is named nothing")
}

/// Row 337: the helper reads the TEMPLATE, by suffix, and refuses an
/// ambiguous suffix rather than taking the first hit.
@Test func fillStrokeTemplateSummaryReadsOnlyTheTemplateAndRefusesAmbiguity() {
    let data: [String: Any] = [
        "templates": ["fill_stroke_widget": ["children": [
            ["id": "${id_prefix}swap_btn", "summary": "Swap here"],
            ["id": "${id_prefix}pair_btn", "summary": "One"],
            ["id": "${id_prefix}other_pair_btn", "summary": "Two"],
        ]]],
        "panels": ["p": ["id": "x_swap_btn", "summary": "Not the template"]],
    ]
    #expect(fillStrokeTemplateSummary("swap_btn", data: data) == "Swap here")
    #expect(fillStrokeTemplateSummary("pair_btn", data: data) == nil, "two nodes end with the suffix")
    #expect(fillStrokeTemplateSummary("swap_btn", data: ["panels": data["panels"]!]) == nil,
            "no template, no name, even when a panel has the id")
}

private func source(_ relative: String) throws -> String {
    let tests = ((#filePath as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    let path = ((tests as NSString).deletingLastPathComponent as NSString).appendingPathComponent(relative)
    return try String(contentsOfFile: path, encoding: .utf8)
}

/// Row 337: each of the widget's two buttons carries its template name, once.
@Test func fillStrokeWidgetButtonsCarryTheTemplateNames() throws {
    let src = try source("Sources/Canvas/ContentView.swift")
    #expect(src.count > 10_000, "read \(src.count) characters of ContentView.swift")
    for suffix in ["swap_btn", "reset_btn"] {
        let use = ".accessibilityLabel(SwiftUI.Text(fillStrokeTemplateSummary(\"\(suffix)\") ?? \"\"))"
        #expect(src.components(separatedBy: use).count - 1 == 1, "the \(suffix) button is named from the template, once")
    }
}

/// Row 336: a `combo_box` is ONE accessibility element containing its field and
/// its preset menu, so the central label lands on the container and the field
/// VoiceOver focuses had no name. `renderComboBox` labels the field itself,
/// with the same `leafAxLabel` the web's `render_combo_box` puts on its input.
@Test func comboBoxLabelsTheFieldItContains() throws {
    let src = try source("Sources/Interpreter/YamlPanelBodyView.swift")
    let start = try #require(src.range(of: "private func renderComboBox() -> some View {"), "renderComboBox")
    let rest = src[start.upperBound...]
    let end = try #require(rest.range(of: "\n    private func ") ?? rest.range(of: "\n    @ViewBuilder"), "its end")
    let body = String(rest[..<end.lowerBound])
    #expect(body.contains("BufferedTextField("), "control: the body read is the combo's")
    let field = try #require(body.range(of: "BufferedTextField("), "the field")
    let afterField = String(body[field.upperBound...])
    let menu = afterField.range(of: "Menu {")?.lowerBound ?? afterField.endIndex
    #expect(afterField[..<menu].contains(".modifier(YamlAxLabelModifier(label: leafAxLabel(element, context)))"),
            "the field, before the menu, is labelled by leafAxLabel")
}
