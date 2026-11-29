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
    // Concepts' row as `markedAsChrome` builds it: a container, its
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

// Row 341: the Path B ForEach frames each chrome box at the plan's w x h, but a
// container paints its background on its OWN content, and a chrome copy is
// childless with no numeric width (Concepts' row style is `height: 24`), so the
// selection highlight drew 0 wide inside a 228-wide frame: slot `ax333` read
// Artboards' chrome at (1286.5, 1227, 0, 24). The chrome copy now carries the
// plan's size in its style, which `containerNumericDim` frames BEFORE the
// background. The three chrome-able nodes in Path B panels (the Artboards,
// Concepts and Symbols row highlights) all take this route.
@Test func aChromeBoxCarriesThePlansSize() throws {
    for (panel, list) in [("concepts_panel_content", "concepts_list"), ("artboards_panel_content", "ap_list"),
                          ("symbols_panel_content", "sym_list")] {
        let spec = try #require(WorkspaceData.load()?.panel(panel), "\(panel) loads")
        guard let node = specNodeWithId(spec, list), let row = node["do"] as? [String: Any] else {
            Issue.record("\(panel): no `\(list)` with a row template; re-derive the census"); continue
        }
        let box = YamlElementView.chromeBoxNode(row, w: 228, h: 24)
        let style = try #require(box["style"] as? [String: Any], "\(panel): a style")
        #expect(style["width"] as? Int == 228 && style["height"] as? Int == 24, "\(panel): the plan's size, as numbers")
        let declared = row["style"] as? [String: Any] ?? [:]
        for (k, v) in declared where k != "width" && k != "height" {
            #expect("\(style[k] ?? "nil")" == "\(v)", "\(panel): style.\(k) is kept")
        }
        #expect(box["children"] == nil && box["do"] == nil && box["foreach"] == nil, "\(panel): stripped")
        #expect(box[YamlElementView.chromeMarkKey] as? Bool == true, "\(panel): marked")
        #expect((box["bind"] as? [String: Any])?["background"] != nil, "\(panel): the highlight's bind is kept")
    }
    let bare = YamlElementView.chromeBoxNode(["type": "container"], w: 10, h: 5)
    #expect((bare["style"] as? [String: Any])?["width"] as? Int == 10, "a node with no style gains one")
    let sized = YamlElementView.chromeBoxNode(["type": "container", "style": ["width": 40, "height": 8]], w: 228, h: 24)
    #expect((sized["style"] as? [String: Any])?["width"] as? Int == 228, "the plan's size wins: the plan already read the declared one")
}

/// The ForEach that draws the chrome boxes builds each one by `chromeBoxNode`
/// with the box's own size (SwiftUI views are not built headlessly, so this
/// reads the source; the live witness is the slot's `ax333` frame).
@Test func thePathBForEachDrawsEachChromeBoxAtItsSize() throws {
    let tests = ((#filePath as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    let path = ((tests as NSString).deletingLastPathComponent as NSString)
        .appendingPathComponent("Sources/Interpreter/YamlPanelBodyView.swift")
    let src = try String(contentsOfFile: path, encoding: .utf8)
    let site = "element: YamlElementView.chromeBoxNode(box.node, w: box.w, h: box.h)"
    #expect(src.components(separatedBy: site).count - 1 == 1, "the ForEach passes each box's size, once")
    #expect(!src.contains("strippedChromeNode("), "no chrome copy is built without its size")
}
