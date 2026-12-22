import AppKit
import Foundation
import SwiftUI
import Testing
@testable import JasLib

// Every panel of the running app stands in a dock 240 points wide (its body in
// 240, a planned one in 228). Until 2026-12-22 nothing asked what a widget's
// DRAWN frame was: a menu kept its natural width whatever its place gave it, so
// the Stroke panel's two arrowhead menus lay over each other, Opacity's mode
// menu over the word beside it, and Gradient's size menu left the dock; the
// Color panel's top row was wider than the dock and pushed the whole panel out
// at both edges. Each panel is hosted here as the dock hosts it, and each
// widget that has an id says where it was drawn (`FifoTargets`).

private let dockWidth: CGFloat = 240

/// Where every widget of `panel` that has an id was drawn, in the dock.
@MainActor
private func drawnFrames(_ panel: String, state: [String: Any] = [:]) throws -> [String: CGRect] {
    let ws = try #require(WorkspaceData.load())
    let spec = try #require(ws.panel(panel))
    let content = try #require(spec["content"] as? [String: Any])
    let model = Model()
    var ctx = buildPanelFitContext(ws, panel)
    if var p = ctx["panel"] as? [String: Any] {
        for (k, v) in state { p[k] = v }
        ctx["panel"] = p
    }
    let was = FifoTargets.enabled
    FifoTargets.enabled = true
    defer { FifoTargets.enabled = was }
    let body = YamlPanelBodyView(contentSpec: content, context: ctx, model: model, panelId: panel,
                                 theme: resolveAppearance("dark_gray"))
        .frame(width: dockWidth, alignment: .topLeading)
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: dockWidth, height: 1000),
                          styleMask: [.borderless], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    let host = NSHostingView(rootView: VStack(spacing: 0) { body; Spacer(minLength: 0) })
    host.frame = NSRect(x: 0, y: 0, width: dockWidth, height: 1000)
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    host.layoutSubtreeIfNeeded()
    var out: [String: CGRect] = [:]
    for id in ids(in: content) {
        if let f = FifoTargets.frame(id) { out[id] = f }
    }
    window.contentView = nil
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    return out
}

/// The literal ids a panel's spec declares.
private func ids(in node: Any?) -> [String] {
    if let d = node as? [String: Any] {
        let own = (d["id"] as? String).map { $0.contains("{{") ? [] : [$0] } ?? []
        return own + d.sorted { $0.key < $1.key }.flatMap { ids(in: $0.value) }
    }
    return (node as? [Any])?.flatMap { ids(in: $0) } ?? []
}

/// The spec's defaults: the scope that a panel has before anything is chosen.
@MainActor
private func buildPanelFitContext(_ ws: WorkspaceData, _ panel: String) -> [String: Any] {
    ["state": ws.stateDefaults(), "panel": ws.panelStateDefaults(panel), "data": ws.data,
     "active_document": ["recent_colors": []] as [String: Any],
     "theme": ["colors": [:] as [String: Any]]]
}

@Suite(.serialized) @MainActor struct PanelFitsItsDockTests {
    static let panels = [
        "align", "artboards", "boolean", "brushes", "character", "color", "concepts", "gradient",
        "layers", "magic_wand", "opacity", "paragraph", "properties", "stroke", "swatches", "symbols",
    ].map { $0 + "_panel_content" }

    @Test func noWidgetLeavesTheDock() throws {
        for panel in Self.panels {
            let drawn = try drawnFrames(panel)
            #expect(!drawn.isEmpty, "\(panel): no widget said where it was drawn")
            for (id, f) in drawn.sorted(by: { $0.key < $1.key }) where f.width > 0 {
                #expect(f.minX >= -0.5 && f.maxX <= dockWidth + 0.5,
                        "\(panel): \(id) is drawn from \(f.minX) to \(f.maxX)")
            }
        }
    }

    /// A planned panel's widget stands in the place that the shared plan gives
    /// it, so that what is beside it is not drawn over. (The words beside
    /// Opacity's mode menu have no id: this arm is the one that sees them.)
    @Test func aMenuIsNoWiderThanItsPlace() throws {
        let ws = try #require(WorkspaceData.load())
        var asked = 0
        for panel in Self.planned {
            let content = try #require(ws.panel(panel)?["content"] as? [String: Any])
            let plan = PanelLayout.renderPlan(["content": content], availW: 228, availH: 0,
                                              ctx: buildPanelFitContext(ws, panel))
            let drawn = try drawnFrames(panel)
            for leaf in plan.leaves where leaf.node["type"] as? String == "select" {
                guard let id = leaf.node["id"] as? String, let f = drawn[id] else { continue }
                asked += 1
                #expect(f.width <= CGFloat(leaf.w) + 0.5, "\(panel): \(id) is \(f.width) wide in a place of \(leaf.w)")
            }
        }
        #expect(asked >= 6, "only \(asked) menus were asked")
    }

    static let planned = ["character", "opacity", "properties", "stroke"].map { $0 + "_panel_content" }

    /// The four tiles of the library that opens first, at each size its menu
    /// names: no tile lies over another, and none leaves the dock. (They have no
    /// id, so the row's own frame says it: as many lines as the plan has.)
    @Test func theLibrarysTilesStandBesideEachOther() throws {
        for (size, height) in [("small", 16.0), ("medium", 32.0), ("large", 64.0 * 2 + 2)] {
            let row = try #require(try drawnFrames("gradient_panel_content", state: ["thumbnail_size": size])["grad_tiles_row"])
            #expect(row.minX >= -0.5 && row.maxX <= dockWidth + 0.5, "\(size): \(row)")
            #expect(abs(row.height - height) <= 0.5, "\(size): the row is \(row.height) high, not \(height)")
        }
    }

    @Test func theMenusOfARowDoNotLieOverEachOther() throws {
        let stroke = try drawnFrames("stroke_panel_content")
        let start = try #require(stroke["stk_start_arrowhead"]), end = try #require(stroke["stk_end_arrowhead"])
        #expect(start.maxX <= end.minX + 0.5, "the start menu ends at \(start.maxX), the end menu begins at \(end.minX)")
        let swap = try #require(stroke["stk_swap_arrowheads"])
        #expect(end.maxX <= swap.minX + 0.5, "the end menu ends at \(end.maxX), the swap button begins at \(swap.minX)")
    }
}

@Test func aTilesSideIsTheSizeItsMenuNames() {
    // The two shipped spellings, and what stands without a name.
    for (name, side) in [("small", 16.0), ("medium", 32.0), ("large", 64.0)] {
        let ctx: [String: Any] = ["panel": ["thumbnail_size": name]]
        let tile: [String: Any] = ["type": "gradient_tile", "size": "{{panel.thumbnail_size}}"]
        let swatch: [String: Any] = ["type": "color_swatch", "size": "{{panel.thumbnail_size}}"]
        #expect(gradientTileSide(tile, ctx) == side && swatchSide(swatch, ctx) == side, "\(name)")
        #expect(wrapTileWidth(tile, ctx) == side && wrapTileWidth(swatch, ctx) == side, "\(name)")
    }
    #expect(gradientTileSide(["type": "gradient_tile"], [:]) == 64)
    #expect(swatchSide(["type": "color_swatch"], [:]) == 16)
    #expect(swatchSide(["type": "color_swatch", "style": ["size": 20]], [:]) == 20)
    #expect(wrapTileWidth(["type": "gradient_tile"], [:]) == 64, "a tile with no name is large, and its column with it")
    #expect(wrapTileWidth(["type": "container", "style": ["width": 40, "height": 40]], [:]) == 40, "the brush tile")
    #expect(wrapTileWidth(["type": "container"], [:]) == 16)
}
