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

/// Row 357 (the Tab census on the row-353 build): the toolbar's three fill
/// mode buttons are Tab stops whose only name was a tooltip (AXHelp "Color",
/// "None"), never a label. The template names all three; each resolves, once.
@Test func fillModeButtonNamesComeFromTheTemplate() throws {
    let ws = try #require(WorkspaceData.load(), "the workspace bundle loads")
    #expect(fillStrokeTemplateSummary("solid_btn", data: ws.data) == "Color")
    #expect(fillStrokeTemplateSummary("gradient_btn", data: ws.data) == "Gradient")
    #expect(fillStrokeTemplateSummary("none_btn", data: ws.data) == "None")
}

/// Row 357: `toolbarModeButton` labels its button (and its tooltip) from the
/// template by the suffix each call names, and no call carries a literal name.
@Test func fillModeButtonsCarryTheTemplateNames() throws {
    let src = try source("Sources/Canvas/ContentView.swift")
    #expect(src.count > 10_000, "read \(src.count) characters of ContentView.swift")
    let start = try #require(src.range(of: "private func toolbarModeButton("), "toolbarModeButton")
    let rest = src[start.upperBound...]
    let end = try #require(rest.range(of: "\n    }\n"), "its end")
    let body = String(rest[..<end.lowerBound])
    #expect(body.contains("Button(action: action)"), "control: the body read is the mode button's")
    #expect(body.contains("let name = fillStrokeTemplateSummary(summarySuffix)"), "the name is the template's, by suffix")
    #expect(body.contains(".accessibilityLabel(SwiftUI.Text(name ?? \"\"))"), "the button is labelled by it")
    #expect(body.contains(".help(name ?? \"\")"), "and its tooltip is the same name")
    for suffix in ["solid_btn", "gradient_btn", "none_btn"] {
        let call = "toolbarModeButton(label: "
        let calls = src.components(separatedBy: call).dropFirst().filter { $0.contains("summarySuffix: \"\(suffix)\"") && $0.prefix(80).contains(suffix) }
        #expect(calls.count == 1, "one mode button names \(suffix)")
    }
    #expect(!src.contains("tooltip: \"Color\"") && !src.contains("tooltip: \"None\"") && !src.contains("tooltip: \"Gradient\""),
            "no mode button carries a literal name")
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

/// Row 357 (the Tab census on the row-353 build): the combo's preset menu is a
/// Tab stop titled only by its glyph, `⌄`. It takes the combo's own name, the
/// field's: the web's preset list is part of its named `<input>` (a datalist),
/// so the spec's one name covers both affordances and no string is invented.
@Test func comboBoxLabelsItsPresetMenu() throws {
    let src = try source("Sources/Interpreter/YamlPanelBodyView.swift")
    let start = try #require(src.range(of: "private func renderComboBox() -> some View {"), "renderComboBox")
    let rest = src[start.upperBound...]
    let end = try #require(rest.range(of: "\n    private func ") ?? rest.range(of: "\n    @ViewBuilder"), "its end")
    let body = String(rest[..<end.lowerBound])
    let menu = try #require(body.range(of: "Menu {"), "the preset menu")
    let afterMenu = String(body[menu.upperBound...])
    #expect(afterMenu.contains("SwiftUI.Text(\"\\u{2304}\")"), "control: the menu read is the one drawn as the glyph")
    // The menu's modifier run: from its `.fixedSize()` to the HStack's own
    // `.padding(.horizontal, 4)`, which follows the menu's closing brace.
    let close = try #require(afterMenu.range(of: ".fixedSize()"), "the menu's modifiers")
    let stack = try #require(afterMenu.range(of: ".padding(.horizontal, 4)"), "the HStack's modifiers")
    #expect(close.lowerBound < stack.lowerBound, "control: the menu's run ends before the HStack's")
    let mods = String(afterMenu[close.lowerBound..<max(close.lowerBound, stack.lowerBound)])
    #expect(mods.contains(".modifier(YamlAxLabelModifier(label: leafAxLabel(element, context)))"),
            "the preset menu is labelled by the combo's leafAxLabel")
}
