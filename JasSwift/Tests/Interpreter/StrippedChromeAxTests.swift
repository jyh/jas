import Foundation
import Testing
@testable import JasLib

// Row 339 (found by the 16-panel AX census, row 333): a `foreach` row's Path B
// chrome (its container drawn with the children stripped) reached VoiceOver as
// a childless, unnamed AXUnknown under the panel root when the row had no
// summary: Concepts' 4 rows. A LABELLED one is the row's own element, named by
// its summary (Artboards' "Artboard 1"), and stays. The web draws the same row
// as a container with its children, and Chrome ignores an unnamed one.

private let concept: [String: Any] = ["concept": ["id": "c1", "name": "Line"]]

@Test func anUnlabelledStrippedChromeNodeIsHidden() {
    // Concepts' row as `strippedChromeNode` builds it: a container, its
    // content keys removed, MARKED as chrome; no summary, no id.
    let row = YamlElementView.markedAsChrome(["type": "container", "layout": "row", "style": ["height": 24],
                                              "children": [["type": "text", "content": "x"]]])
    #expect(row["children"] == nil && row["do"] == nil && row["foreach"] == nil, "the content keys are stripped")
    #expect(YamlElementView.hidesStrippedChrome(row, concept))
}

/// The regression the first version shipped to a slot: a `foreach` container
/// (Swatches' grid, Brushes' tiles) has no `children` key either, and hiding
/// it hid its 164 + 9 NAMED tiles. Only a node the chrome builder MARKED is
/// chrome; an absent key is not evidence.
@Test func aForeachContainerIsNotChrome() {
    let grid: [String: Any] = ["type": "container", "foreach": ["source": "swatches"], "do": ["type": "color_swatch"]]
    #expect(!YamlElementView.hidesStrippedChrome(grid, concept), "a repeat container contains its rows")
    let bare: [String: Any] = ["type": "container", "layout": "row"]
    #expect(!YamlElementView.hidesStrippedChrome(bare, concept), "an unmarked childless container is not inferred to be chrome")
}

@Test func aLabelledOrIdentifiedOrPopulatedNodeIsNotHidden() {
    let labelled = YamlElementView.markedAsChrome(["type": "container", "summary": "Artboard 1"])
    #expect(!YamlElementView.hidesStrippedChrome(labelled, concept), "named by its summary: the row's own element")
    let identified = YamlElementView.markedAsChrome(["type": "container", "id": "lp_row_x"])
    #expect(!YamlElementView.hidesStrippedChrome(identified, concept), "a driver finds it by its identifier")
    let populated: [String: Any] = ["type": "container", "children": [["type": "text", "content": "x"]]]
    #expect(!YamlElementView.hidesStrippedChrome(populated, concept), "a container with children contains them")
    let leaf: [String: Any] = ["type": "text", "content": "Line"]
    #expect(!YamlElementView.hidesStrippedChrome(leaf, concept), "a leaf is not chrome")
}

/// The rule sits in `YamlElementView.body`, after the labelled-chrome branch,
/// as `.accessibilityHidden(true)`, once.
@Test func theBodyHidesUnlabelledChromeOnce() throws {
    let tests = ((#filePath as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    let path = ((tests as NSString).deletingLastPathComponent as NSString)
        .appendingPathComponent("Sources/Interpreter/YamlPanelBodyView.swift")
    let src = try String(contentsOfFile: path, encoding: .utf8)
    let rule = "} else if Self.hidesStrippedChrome(element, context) {"
    #expect(src.components(separatedBy: rule).count - 1 == 1, "the branch, once")
    let labelled = try #require(src.range(of: "} else if axLabel != nil {"), "the labelled-chrome branch")
    let mine = try #require(src.range(of: rule), "the rule")
    #expect(labelled.lowerBound < mine.lowerBound, "a labelled node is decided first")
}
