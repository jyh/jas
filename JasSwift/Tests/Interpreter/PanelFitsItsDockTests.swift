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

/// A text field that the panel drew: its text, its frame, and the width that
/// its text needs beside the width that the field has for it.
private struct DrawnField { let text: String; let frame: CGRect; let needs: CGFloat; let has: CGFloat; let enabled: Bool }

/// The width in which a panel's menu shows `words` whole: the words at the small
/// size, with the edges and the arrow of AppKit's own small menu. (SwiftUI draws
/// its menu itself, so there is no cell to ask; it needs some 3 points less.)
@MainActor
private func menuNeeds(_ words: String) -> CGFloat {
    let menu = NSPopUpButton(frame: .zero, pullsDown: false)
    menu.controlSize = .small
    menu.font = .systemFont(ofSize: NSFont.systemFontSize(for: .small))
    menu.addItem(withTitle: words)
    let wide = (words as NSString).size(withAttributes: [.font: menu.font!]).width
    // The cell answers for the menu's own frame, so the menu is given one, too
    // narrow for its words: what is not the words' is the edges and the arrow.
    menu.frame = NSRect(x: 0, y: 0, width: 50, height: menu.intrinsicContentSize.height)
    let room = (menu.cell as! NSPopUpButtonCell).titleRect(forBounds: menu.bounds).width
    precondition(room > 0 && room < wide + 1, "the menu's cell gave its words \(room)")
    return wide + 50 - room
}

/// Where every widget of `panel` that has an id was drawn, in the dock.
@MainActor
private func drawnFrames(_ panel: String, state: [String: Any] = [:]) throws -> [String: CGRect] {
    try drawn(panel, state: state).frames
}

@MainActor
private func drawn(_ panel: String, state: [String: Any] = [:], also: [String] = []) throws -> (frames: [String: CGRect], fields: [DrawnField], picture: NSBitmapImageRep?) {
    let ws = try #require(WorkspaceData.load())
    let spec = try #require(ws.panel(panel))
    var content = try #require(spec["content"] as? [String: Any])
    if !also.isEmpty {
        // A tile's id names its library too, and an id that reads an OUTER loop's
        // variable is withheld (`rowId`), so a tile records no place. Shortened to
        // its own variable, it does; nothing else of the panel is changed.
        let text = String(decoding: try JSONSerialization.data(withJSONObject: content), as: UTF8.self)
        content = try #require(try JSONSerialization.jsonObject(
            with: Data(text.replacingOccurrences(of: "_{{lib.id}}_", with: "_").utf8)) as? [String: Any])
    }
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
    for id in ids(in: content) + also {
        if let f = FifoTargets.frame(id) { out[id] = f }
    }
    var fields: [DrawnField] = []
    func walk(_ v: NSView) {
        // A disabled menu's arrow is a text field too.
        if let f = v as? NSTextField, f.isEditable || !f.isEnabled, f.stringValue != "\u{2304}", let cell = f.cell {
            // The field's own words in its own font, on one line, and the room
            // that its cell leaves them (2 points a side is the cell's own).
            let needs = (f.stringValue as NSString).size(withAttributes: [.font: f.font ?? .systemFont(ofSize: 13)]).width
            fields.append(DrawnField(text: f.stringValue, frame: f.convert(f.bounds, to: host), needs: needs,
                                     has: cell.drawingRect(forBounds: f.bounds).width - 4, enabled: f.isEnabled))
        }
        v.subviews.forEach(walk)
    }
    walk(host)
    let picture = host.bitmapImageRepForCachingDisplay(in: host.bounds)
    if let picture { host.cacheDisplay(in: host.bounds, to: picture) }
    window.contentView = nil
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    return (out, fields, picture)
}

/// How many pixels of `frame` are light: a dark panel's words and drawings.
private func lightPixels(_ picture: NSBitmapImageRep?, _ frame: CGRect) -> Int {
    guard let picture else { return 0 }
    let k = CGFloat(picture.pixelsWide) / dockWidth
    var n = 0
    for y in Int(frame.minY * k)..<Int(frame.maxY * k) {
        for x in Int(frame.minX * k)..<Int(frame.maxX * k) where (picture.colorAt(x: x, y: y)?.brightnessComponent ?? 0) > 0.6 { n += 1 }
    }
    return n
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

    /// Row 648: a brush's tile stands in the size that the menu names, List View
    /// draws a row for each brush and no tile, and a type that "Show ... Brushes"
    /// leaves out is in neither. The menu said all of it and nothing moved.
    @Test func theBrushesPanelShowsWhatItsMenuSays() throws {
        let slugs = ["basic", "round_3pt", "round_7pt", "flat_5pt", "oval_5pt", "round_10pt", "art_tapered", "pattern_diamonds", "bristle_round"]
        func frames(_ state: [String: Any]) throws -> (tiles: [String: CGRect], rows: [String: CGRect], ink: [String: Int]) {
            let d = try drawn("brushes_panel_content", state: state, also: slugs.flatMap { ["bp_tile_\($0)", "bp_row_\($0)"] })
            func pick(_ prefix: String) -> [String: CGRect] {
                Dictionary(uniqueKeysWithValues: slugs.compactMap { s in d.frames[prefix + s].map { (s, $0) } })
            }
            let tiles = pick("bp_tile_"), rows = pick("bp_row_")
            return (tiles, rows, tiles.merging(rows) { a, _ in a }.mapValues { lightPixels(d.picture, $0.insetBy(dx: 2, dy: 2)) })
        }
        for (size, w, h) in [("small", 48.0, 16.0), ("medium", 72.0, 24.0), ("large", 96.0, 32.0)] {
            let f = try frames(["thumbnail_size": size])
            #expect(f.tiles.count == slugs.count && f.rows.isEmpty, "\(size): \(f.tiles.count) tiles, \(f.rows.count) rows")
            for (slug, r) in f.tiles {
                #expect(abs(r.width - w) <= 0.5 && abs(r.height - h) <= 0.5, "\(size): \(slug) is \(r.width) x \(r.height)")
                #expect(r.minX >= 0 && r.maxX <= dockWidth, "\(size): \(slug) leaves the dock at \(r)")
                #expect(f.ink[slug]! > 10, "\(size): \(slug) draws nothing")
            }
            let all = Array(f.tiles.values)
            for i in all.indices { for j in all.indices where j > i { #expect(all[i].intersection(all[j]).isEmpty || all[i].intersection(all[j]).width < 0.5, "\(size): two tiles overlap") } }
        }
        let list = try frames(["view_mode": "list"])
        #expect(list.tiles.isEmpty && list.rows.count == slugs.count, "\(list.tiles.count) tiles, \(list.rows.count) rows")
        for (slug, n) in list.ink { #expect(n > 10, "the row of \(slug) is empty") }
        for state in [["category_filter": ["art", "bristle"]], ["category_filter": ["art", "bristle"], "view_mode": "list"]] as [[String: Any]] {
            let f = try frames(state)
            #expect(Set(f.tiles.keys).union(f.rows.keys) == ["art_tapered", "bristle_round"], "\(state)")
        }
    }

    /// Row 648: a field shows its whole value. The Mac's Paragraph fields read
    /// as blank and its dashes as `12` where the web reads `0` and `12 pt`: the
    /// value was there, in a field with no room for it.
    @Test func aFieldShowsItsWholeValue() throws {
        let widest: [String: [String: Any]] = ["paragraph_panel_content": [
            "left_indent": 1296, "right_indent": 1296, "first_line_indent": -1296,
            "space_before": 1296, "space_after": 1296, "text_selected": true, "area_text_selected": true,
        ]]
        var asked = 0
        for panel in Self.panels {
            for state in [[:], widest[panel] ?? [:]] {
                for f in try drawn(panel, state: state).fields where !f.text.isEmpty {
                    asked += 1
                    #expect(f.needs <= f.has + 0.5, "\(panel): `\(f.text)` at \(f.frame) needs \(f.needs) and has \(f.has)")
                }
            }
        }
        #expect(asked >= 30, "only \(asked) fields were asked")
    }

    /// Row 648: a planned field stands in the whole of its place. It left 24
    /// points of it empty, a gap from before the plan placed what is beside it.
    @Test func aPlannedFieldFillsItsPlace() throws {
        let ws = try #require(WorkspaceData.load())
        var asked = 0
        for panel in Self.planned + ["paragraph_panel_content"] {
            let content = try #require(ws.panel(panel)?["content"] as? [String: Any])
            let plan = PanelLayout.renderPlan(["content": content], availW: 228, availH: 0,
                                              ctx: buildPanelFitContext(ws, panel))
            let fields = try drawn(panel).fields
            for leaf in plan.leaves where ["number_input", "length_input"].contains(leaf.node["type"] as? String ?? "") {
                asked += 1
                let place = CGRect(x: leaf.x, y: leaf.y, width: leaf.w, height: leaf.h)
                let f = fields.first { place.insetBy(dx: -1, dy: -4).contains(CGPoint(x: $0.frame.minX, y: $0.frame.midY)) }
                let width = f?.frame.width ?? 0
                // The menu of its proposals stands in the same place.
                let menu: CGFloat = leaf.node["options"] == nil ? 0 : 14
                #expect(width >= CGFloat(leaf.w) - 9 - menu, "\(panel): \(leaf.node["id"] ?? "?") is \(width) wide in a place of \(leaf.w)")
            }
        }
        #expect(asked >= 15, "only \(asked) fields were asked")
    }

    /// Row 648: with no text selected the Paragraph panel is wholly disabled
    /// (PARAGRAPH.md), and each of its fields says so.
    @Test func aDisabledFieldIsDrawnDisabled() throws {
        for (selected, want) in [(false, false), (true, true)] {
            let fields = try drawn("paragraph_panel_content",
                                   state: ["text_selected": selected, "area_text_selected": selected]).fields
            #expect(fields.count == 5 && fields.allSatisfy { $0.enabled == want },
                    "text selected: \(selected): \(fields.map(\.enabled))")
        }
        let dashes = try drawn("stroke_panel_content", state: ["dashed": false]).fields.filter { $0.frame.width < 40 }
        #expect(dashes.count >= 6 && dashes.allSatisfy { !$0.enabled }, "\(dashes.map(\.enabled))")
    }

    /// Row 648: and so do the words beside a disabled checkbox: they kept the
    /// full colour of the text while their box was dimmed.
    @Test func aDisabledCheckboxsWordsAreDimmed() throws {
        func brightest(_ selected: Bool) throws -> CGFloat {
            let d = try drawn("paragraph_panel_content", state: ["text_selected": selected, "area_text_selected": selected])
            let f = try #require(d.frames["pg_hyphenate"]), rep = try #require(d.picture)
            let scale = CGFloat(rep.pixelsWide) / dockWidth
            var most: CGFloat = 0
            // The words alone: the box is the first 20 points.
            for x in Int((f.minX + 20) * scale)..<Int(f.maxX * scale) {
                for y in Int(f.minY * scale)..<Int(f.maxY * scale) {
                    guard let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.deviceRGB) else { continue }
                    most = max(most, c.redComponent * c.alphaComponent)
                }
            }
            return most
        }
        let on = try brightest(true), off = try brightest(false)
        #expect(on > 0.6, "the words of an enabled checkbox are drawn: \(on)")
        #expect(off > 0.2 && off < on * 0.75, "disabled \(off), enabled \(on)")
    }

    /// Row 648: the fill and stroke squares have their three mode buttons in the
    /// panels too, below the squares and inside the column that holds them.
    @Test func theSquaresOfAPanelHaveTheirModeButtons() throws {
        for (panel, prefix, beside) in [("color_panel_content", "cp_", "cp_sliders_col"),
                                        ("gradient_panel_content", "grad_", "grad_linear_button"),
                                        ("swatches_panel_content", "sp_", "")] {
            let frames = try drawnFrames(panel)
            let row = ["solid_btn", "gradient_btn", "none_btn"].compactMap { frames[prefix + $0] }
            #expect(row.count == 3, "\(panel): \(frames.keys.filter { $0.hasSuffix("_btn") }.sorted())")
            guard row.count == 3 else { continue }
            let edge = beside.isEmpty ? dockWidth : try #require(frames[beside]).minX
            #expect(row[0].maxX <= row[1].minX + 0.5 && row[1].maxX <= row[2].minX + 0.5 && row[2].maxX <= edge + 0.5,
                    "\(panel): \(row) beside \(edge)")
            #expect(row.allSatisfy { $0.width > 0 && $0.height > 0 && $0.minX >= -0.5 }, "\(panel): \(row)")
        }
    }

    /// Row 656: a label's place is wide enough for its words. The Stroke
    /// panel's row of two menus gave "Arrowheads" 56 points of the 64 that its
    /// spec declares, and the panel read `Arrowhea...`.
    @Test func aLabelStandsWholeInItsPlace() throws {
        let ws = try #require(WorkspaceData.load())
        var asked = 0
        for panel in Self.planned {
            let content = try #require(ws.panel(panel)?["content"] as? [String: Any])
            let ctx = buildPanelFitContext(ws, panel)
            for leaf in PanelLayout.renderPlan(["content": content], availW: 228, availH: 0, ctx: ctx).leaves
            where leaf.node["type"] as? String == "text" {
                let words = evaluateText(leaf.node["content"] as? String ?? "", context: leaf.ctx)
                let size = ((leaf.node["style"] as? [String: Any])?["font_size"] as? NSNumber)?.doubleValue ?? 12
                let needs = (words as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: size)]).width
                asked += 1
                #expect(needs <= CGFloat(leaf.w), "\(panel): `\(words)` needs \(needs) in a place of \(leaf.w)")
            }
        }
        #expect(asked >= 20, "only \(asked) labels were asked")
    }

    /// Row 656: a label stands beside the middle of its field, not above it:
    /// every app put a planned label at the top of its place. Asked of the light
    /// that each label draws in its own place.
    @Test func aLabelStandsBesideTheMiddleOfItsField() throws {
        let ws = try #require(WorkspaceData.load())
        var asked = 0
        for panel in Self.planned {
            let content = try #require(ws.panel(panel)?["content"] as? [String: Any])
            let plan = PanelLayout.renderPlan(["content": content], availW: 228, availH: 0,
                                              ctx: buildPanelFitContext(ws, panel))
            let picture = try #require(try drawn(panel).picture)
            let k = CGFloat(picture.pixelsWide) / dockWidth
            for leaf in plan.leaves where leaf.node["type"] as? String == "text" {
                let words = leaf.node["content"] as? String ?? ""
                // A word with a tail below the line has its light lower down, and
                // the sign of a degree stands above it (2 points here, 1.5 on
                // GitHub's Mac).
                guard !words.contains("{{"), !words.contains(where: { "gjpqy,;()Q°".contains($0) }) else { continue }
                let rows = (Int(CGFloat(leaf.y) * k)..<Int(CGFloat(leaf.y + leaf.h) * k)).filter { y in
                    (Int(CGFloat(leaf.x) * k)..<Int(CGFloat(leaf.x + leaf.w) * k)).contains {
                        (picture.colorAt(x: $0, y: y)?.brightnessComponent ?? 0) > 0.6
                    }
                }
                let top = try #require(rows.first, "\(panel): `\(words)` draws nothing"), bottom = try #require(rows.last)
                let middle = CGFloat(top + bottom + 1) / 2 / k - CGFloat(leaf.y)
                asked += 1
                #expect(abs(middle - CGFloat(leaf.h) / 2) <= 1.5,
                        "\(panel): `\(words)` stands at \(middle) in a place \(leaf.h) high")
            }
        }
        #expect(asked >= 12, "only \(asked) labels were asked")
    }

    /// Row 656: a menu is as high as its place and shows whole what it holds at
    /// first, and Opacity's mode menu each of its sixteen modes.
    @Test func aMenusChoiceIsReadWhole() throws {
        let ws = try #require(WorkspaceData.load())
        var asked = 0
        for panel in Self.planned {
            let content = try #require(ws.panel(panel)?["content"] as? [String: Any])
            let ctx = buildPanelFitContext(ws, panel), drawn = try drawnFrames(panel)
            for leaf in PanelLayout.renderPlan(["content": content], availW: 228, availH: 0, ctx: ctx).leaves
            where leaf.node["type"] as? String == "select" {
                let id = leaf.node["id"] as? String ?? "?", frame = try #require(drawn[id], "\(id) is not drawn")
                #expect(frame.height <= CGFloat(leaf.h) + 0.5, "\(panel): \(id) is \(frame.height) high in a place of \(leaf.h)")
                let options = (leaf.node["options"] as? [[String: Any]] ?? (leaf.node["options"] as? [Any])?.compactMap { $0 as? [String: Any] } ?? [])
                let held = evaluate((leaf.node["bind"] as? [String: Any])?["value"] as? String ?? "", context: leaf.ctx).toStringCoerce()
                for option in options where id == "op_mode" || option["value"] as? String == held {
                    let label = option["label"] as? String ?? ""
                    asked += 1
                    #expect(menuNeeds(label) <= frame.width + 0.5, "\(panel): `\(label)` needs \(menuNeeds(label)) in \(id), \(frame.width) wide")
                }
            }
        }
        #expect(asked >= 16 + 4, "only \(asked) choices were asked")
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
