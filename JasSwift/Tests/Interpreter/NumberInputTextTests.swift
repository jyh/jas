import Foundation
import Testing
@testable import JasLib

// Row 183 (WIDGET_EVENTS.md §Showing a number): a number_input shows its number
// with at most four decimals and no float noise, by the rule the web
// (`number_input_text`) and the panel plan's `display` share. The view itself
// is SwiftUI, so its source is read for the call instead.

@Test func aNumberInputShowsItsNumberWithoutFloatNoise() throws {
    #expect(numberInputText(15.999975000000001) == "16")
    #expect(numberInputText(14.399999999999999) == "14.4")
    #expect(numberInputText(100.0) == "100")
    #expect(numberInputText(0.125) == "0.125")
    // No number, a blank field; a word (Kerning's Auto) shows the least.
    let ctx: [String: Any] = ["panel": ["v": NSNull(), "n": 7, "w": "Auto"] as [String: Any]]
    let shown = { numberInputText(numberInputValue($0, least: 1, context: ctx)) }
    #expect(["panel.v", "panel.n", "panel.w", nil].map(shown) == ["", "7", "1", "1"])
    let here = URL(fileURLWithPath: #filePath)
    let view = here.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("Sources/Interpreter/YamlPanelBodyView.swift")
    let src = try String(contentsOf: view, encoding: .utf8)
    #expect(src.count > 10_000, "read the view")
    #expect(src.contains("externalValue: numberInputText(currentValue)"), "the number field shows the formatted text")
    #expect(!src.contains("externalValue: numberToCanonicalString(currentValue)"), "it shows the raw float")
}
