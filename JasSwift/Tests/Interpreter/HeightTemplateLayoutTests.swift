import Foundation
import Testing
@testable import JasLib

// Row 648, the reference's test_panel_layout_height_template.py row for row: a
// `height` and a `min_height` may be a template wherever they are read, as a
// `width` may, so a tile's size can follow its menu.

private let T = "{{if panel.big then 32 else 16}}"

private func h(_ child: [String: Any], _ path: [Int]) -> Int? {
    let content: [String: Any] = ["type": "container", "layout": "column", "style": ["alignment": "stretch"], "children": [child]]
    let rects = PanelLayout.layoutPanel(["content": content], availW: 100, ctx: ["panel": ["big": true, "h": 32] as [String: Any]])
    let r = rects.first { $0["path"] as? [Int] == path }
    return (r?["rect"] as? [String: Any])?["h"] as? Int
}

private func leaf(_ style: [String: Any]) -> [String: Any] { ["type": "brush_preview", "style": style] }
private func box(_ style: [String: Any]) -> [String: Any] {
    ["type": "container", "style": style, "children": [leaf(["width": 10, "height": 4])]]
}
private func row(_ style: [String: Any], _ kids: [[String: Any]]) -> [String: Any] {
    ["type": "container", "layout": "row", "style": style, "children": kids]
}

@Test func aHeightMayBeATemplate() {
    #expect(h(leaf(["height": T]), [0]) == 32)
    #expect(h(leaf(["height": "{{panel.h / 2}}"]), [0]) == 16)
    #expect(h(leaf(["height": 4, "min_height": T]), [0]) == 32)
    #expect(h(box(["height": T]), [0]) == 32)
    #expect(h(box(["min_height": T]), [0]) == 32)
    #expect(h(box(["height": "{{panel.none}}"]), [0]) == 4, "no number is no declaration")
}

@Test func aRowAndItsStretchedLeavesReadATemplateToo() {
    #expect(h(row(["height": T], [leaf(["width": 10])]), [0, 0]) == 32)
    #expect(h(row(["height": 60], [leaf(["width": 10, "height": T])]), [0, 0]) == 32)
    #expect(h(row([:], [leaf(["width": 10, "min_height": T]), leaf(["width": 10, "height": 20])]), [0, 0]) == 32)
    // In a row that says its own height the floor is all that holds the leaf up.
    #expect(h(row(["height": 20], [leaf(["width": 10, "min_height": T])]), [0, 0]) == 32)
}

/// The Mac's panels that are not planned read a dimension by the same rule.
@Test func aStyleDimensionIsANumberOrATemplateThatYieldsOne() {
    let ctx: [String: Any] = ["panel": ["big": true, "h": 32] as [String: Any]]
    #expect(styleDimension(48, ctx) == 48 && styleDimension(59.5, ctx) == 59.5)
    #expect(styleDimension(T, ctx) == 32 && styleDimension("{{panel.h / 2}}", ctx) == 16)
    #expect(styleDimension("100%", ctx) == nil && styleDimension("{{panel.none}}", ctx) == nil && styleDimension(nil, ctx) == nil)
}
