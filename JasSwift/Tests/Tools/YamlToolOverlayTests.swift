import Testing
import AppKit
import Foundation
import CoreGraphics
@testable import JasLib

// Phase 5b of the Swift YAML tool-runtime migration. Covers overlay
// rendering — style parsing, color parsing, and the end-to-end path
// that drawOverlay takes for each shape type.

// MARK: - parseOverlayColor

@Test func parseOverlayColorHex() {
    let c = parseOverlayColor("#ff0000")
    #expect(c != nil)
    if let components = c?.components {
        #expect(abs(components[0] - 1) < 1e-6)
        #expect(abs(components[1] - 0) < 1e-6)
        #expect(abs(components[2] - 0) < 1e-6)
    }
}

@Test func parseOverlayColorRgba() {
    let c = parseOverlayColor("rgba(74,144,217,0.5)")
    #expect(c != nil)
    if let components = c?.components {
        #expect(abs(components[0] - 74.0 / 255) < 1e-3)
        #expect(abs(components[3] - 0.5) < 1e-6)
    }
}

@Test func parseOverlayColorNone() {
    #expect(parseOverlayColor("none") == nil)
}

@Test func parseOverlayColorInvalid() {
    #expect(parseOverlayColor("banana") == nil)
}

// MARK: - Named CSS colors in overlay styles (pencil / paintbrush parity)
//
// The pencil and paintbrush freehand-preview specs style their
// `buffer_polyline` overlay with `stroke: black` — a CSS named color.
// `parseOverlayColor` must resolve it; otherwise the stroke is nil and
// `drawBufferPolylineOverlay` skips the whole preview, so nothing is
// visible mid-drag and the stroke only appears on mouseup. Rust renders
// these because it hands the raw "black" string to the browser canvas
// (`set_stroke_style_str`), which understands named colors; Swift
// converts to a CGColor eagerly and so must resolve the name itself.
// Shape tools use `rgba()` / `#hex`, which always parsed — which is why
// the smoke saw shape previews draw and the pencil preview blank. This
// is a color-parser parity gap, NOT an SH-5 repaint regression (the
// pencil requests a repaint per drag event exactly as the shapes do).

@Test func parseOverlayColorNamedBlack() {
    let c = parseOverlayColor("black")
    #expect(c != nil, "named color 'black' must resolve or the preview draws nothing")
    if let comp = c?.components {
        #expect(abs(comp[0]) < 1e-6)
        #expect(abs(comp[1]) < 1e-6)
        #expect(abs(comp[2]) < 1e-6)
        #expect(abs(comp[3] - 1) < 1e-6)
    }
}

@Test func parseOverlayColorNamedWhite() {
    let c = parseOverlayColor("white")
    #expect(c != nil)
    if let comp = c?.components {
        #expect(abs(comp[0] - 1) < 1e-6)
        #expect(abs(comp[1] - 1) < 1e-6)
        #expect(abs(comp[2] - 1) < 1e-6)
    }
}

@Test func parseOverlayColorNamedIsCaseInsensitive() {
    #expect(parseOverlayColor("Black") != nil)
}

@Test func parseOverlayStyleNamedStrokeResolves() {
    // The exact style string the pencil / paintbrush specs carry.
    let s = parseOverlayStyle("stroke: black; stroke-width: 1;")
    #expect(s.stroke != nil, "named-color stroke must resolve or the preview is blank")
    #expect(s.strokeWidth == 1)
}

// MARK: - parseOverlayStyle

@Test func parseOverlayStyleDashArray() {
    let s = parseOverlayStyle("stroke: #ff0000; stroke-width: 2; stroke-dasharray: 4 4;")
    #expect(s.strokeWidth == 2)
    #expect(s.dash == [4, 4])
    #expect(s.stroke != nil)
}

@Test func parseOverlayStyleFillNone() {
    let s = parseOverlayStyle("stroke: #000; fill: none;")
    #expect(s.fill == nil)
    #expect(s.stroke != nil)
}

@Test func parseOverlayStyleCommaSeparatedDash() {
    let s = parseOverlayStyle("stroke-dasharray: 4, 2, 1, 2;")
    #expect(s.dash == [4, 2, 1, 2])
}

// MARK: - drawOverlay end-to-end smoke tests

private func makeBitmapContext(_ size: Int = 64) -> CGContext {
    let cs = CGColorSpaceCreateDeviceRGB()
    return CGContext(
        data: nil, width: size, height: size,
        bitsPerComponent: 8, bytesPerRow: size * 4,
        space: cs,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
}

private func makeCtxFor(_ model: Model) -> ToolContext {
    ToolContext(
        model: model,
        controller: Controller(model: model),
        hitTestSelection: { _ in false },
        hitTestHandle: { _ in nil },
        hitTestText: { _ in nil },
        hitTestPathCurve: { _, _ in nil },
        requestUpdate: {},
        drawElementOverlay: { _, _, _ in }
    )
}

@Test func yamlToolDrawOverlayRectWhileDrawingDoesNotCrash() {
    // Rect tool: overlay draws only while mode == drawing.
    guard let ws = WorkspaceData.load(),
          let tools = ws.data["tools"] as? [String: Any],
          let rect = tools["rect"] as? [String: Any],
          let tool = YamlTool.fromWorkspaceTool(rect) else {
        Issue.record("couldn't load rect tool")
        return
    }
    let model = Model(document: Document(
        layers: [Layer(children: [])], selectedLayer: 0, selection: []
    ))
    let ctx = makeCtxFor(model)
    tool.onPress(ctx, x: 10, y: 10, shift: false, alt: false)
    tool.onMove(ctx, x: 30, y: 40, shift: false, alt: false, dragging: true)
    // mode is now "drawing" — overlay will render.
    let bmp = makeBitmapContext()
    tool.drawOverlay(ctx, bmp)
    #expect(tool.toolState("mode") as? String == "drawing")
}

@Test func yamlToolDrawOverlayGuardFalseIsNoop() {
    guard let ws = WorkspaceData.load(),
          let tools = ws.data["tools"] as? [String: Any],
          let rect = tools["rect"] as? [String: Any],
          let tool = YamlTool.fromWorkspaceTool(rect) else {
        Issue.record("couldn't load rect tool")
        return
    }
    // Without a mousedown, mode is idle → guard `mode == 'drawing'` false.
    let model = Model()
    let ctx = makeCtxFor(model)
    let bmp = makeBitmapContext()
    // Should not crash.
    tool.drawOverlay(ctx, bmp)
}

/// Count pixels that received any ink (alpha > 0) in a
/// transparent-backed context.
private func inkPixelCount(_ ctx: CGContext, _ size: Int) -> Int {
    guard let data = ctx.data else { return 0 }
    let ptr = data.bindMemory(to: UInt8.self, capacity: size * size * 4)
    var n = 0
    for i in stride(from: 0, to: size * size * 4, by: 4) where ptr[i + 3] > 0 { n += 1 }
    return n
}

private func loadTool(_ id: String) -> YamlTool? {
    guard let ws = WorkspaceData.load(),
          let tools = ws.data["tools"] as? [String: Any],
          let spec = tools[id] as? [String: Any] else { return nil }
    return YamlTool.fromWorkspaceTool(spec)
}

/// The Zoom tool's rectangle says what a marquee will fit; a drag that zooms as it goes
/// (`preferences.viewport.scrubby_zoom`, the default) has none.
@Test func aZoomDragDrawsItsRectangleOnlyWhenItIsAMarquee() throws {
    for (overrides, drawn) in [("{\"viewport.scrubby_zoom\": false}", true), ("{}", false)] {
        try Preferences.$store.withValue(Preferences.Store()) {
            Preferences.importOverrides(overrides)
            let tool = try #require(loadTool("zoom"))
            let ctx = makeCtxFor(Model(document: Document(
                layers: [Layer(children: [])], selectedLayer: 0, selection: [])))
            tool.onPress(ctx, x: 10, y: 10, shift: false, alt: false)
            tool.onMove(ctx, x: 50, y: 40, shift: false, alt: false, dragging: true)
            let bmp = makeBitmapContext(64)
            tool.drawOverlay(ctx, bmp)
            #expect((inkPixelCount(bmp, 64) > 0) == drawn, "\(overrides)")
        }
    }
}

@Test func pencilBufferPolylineOverlayDrawsInkMidDrag() throws {
    // End-to-end regression: a pencil drag must render a visible preview
    // polyline BEFORE mouseup. The `stroke: black` named-color gap left
    // this overlay resolving to a nil stroke → zero ink drawn.
    let tool = try #require(loadTool("pencil"))
    let model = Model(document: Document(
        layers: [Layer(children: [])], selectedLayer: 0, selection: []))
    let ctx = makeCtxFor(model)
    let size = 128
    tool.onPress(ctx, x: 10, y: 10, shift: false, alt: false)
    for i in 1...10 {
        tool.onMove(ctx, x: Double(10 + i * 10), y: Double(10 + i * 8),
                    shift: false, alt: false, dragging: true)
    }
    let bmp = makeBitmapContext(size)
    tool.drawOverlay(ctx, bmp)
    #expect(inkPixelCount(bmp, size) > 0,
            "pencil preview polyline must draw ink mid-drag (stroke: black)")
}

@Test func paintbrushBufferPolylineOverlayDrawsInkMidDrag() throws {
    // Same named-color gap affects the paintbrush preview.
    let tool = try #require(loadTool("paintbrush"))
    let model = Model(document: Document(
        layers: [Layer(children: [])], selectedLayer: 0, selection: []))
    let ctx = makeCtxFor(model)
    let size = 128
    tool.onPress(ctx, x: 10, y: 10, shift: false, alt: false)
    for i in 1...10 {
        tool.onMove(ctx, x: Double(10 + i * 10), y: Double(10 + i * 8),
                    shift: false, alt: false, dragging: true)
    }
    let bmp = makeBitmapContext(size)
    tool.drawOverlay(ctx, bmp)
    #expect(inkPixelCount(bmp, size) > 0,
            "paintbrush preview polyline must draw ink mid-drag (stroke: black)")
}

@Test func yamlToolDrawOverlayStarShape() {
    // Star overlay goes through drawStarOverlay → strokePolygonOverlay.
    guard let ws = WorkspaceData.load(),
          let tools = ws.data["tools"] as? [String: Any],
          let starSpec = tools["star"] as? [String: Any],
          let tool = YamlTool.fromWorkspaceTool(starSpec) else {
        Issue.record("couldn't load star tool")
        return
    }
    let model = Model(document: Document(
        layers: [Layer(children: [])], selectedLayer: 0, selection: []
    ))
    let ctx = makeCtxFor(model)
    tool.onPress(ctx, x: 0, y: 0, shift: false, alt: false)
    tool.onMove(ctx, x: 50, y: 50, shift: false, alt: false, dragging: true)
    let bmp = makeBitmapContext()
    tool.drawOverlay(ctx, bmp)
}

/// An artboard that moves with the pointer has no outline beside it, and one that
/// waits for the release has it where it will go (ARTBOARD_TOOL.md "Update while
/// dragging"). Twin of Rust `a_dragged_artboard_has_an_outline_only_when_it_does_not_move_live`.
@Test func aDraggedArtboardHasAnOutlineOnlyWhenItDoesNotMoveLive() throws {
    for live in [true, false] {
        let ws = try #require(WorkspaceData.load())
        let spec = try #require((ws.data["tools"] as? [String: Any])?["artboard"] as? [String: Any])
        let tool = try #require(YamlTool.fromWorkspaceTool(spec))
        let model = Model(document: Document(
            layers: [Layer(children: [])], selectedLayer: 0, selection: [],
            artboards: [Artboard(id: "A", name: "A", x: 0, y: 0, width: 200, height: 200)],
            artboardOptions: ArtboardOptions(fadeRegionOutsideArtboard: true, updateWhileDragging: live)))
        let ctx = makeCtxFor(model)
        tool.activate(ctx)
        tool.setDocumentFacts(["artboards_panel_selection_ids": ["A"]])
        tool.onPress(ctx, x: 100, y: 100, shift: false, alt: false)
        tool.onMove(ctx, x: 160, y: 140, shift: false, alt: false, dragging: true)
        let size = 300, bmp = makeBitmapContext(size)
        tool.drawOverlay(ctx, bmp)
        // The column at 170 is off every handle, and an outline crosses it whether it
        // stands at the pointer's place (60) or, drawn beside an artboard that has
        // already moved, at twice it (120).
        let data = try #require(bmp.data).assumingMemoryBound(to: UInt8.self)
        let inked = (0..<size).filter { data[($0 * size + 170) * 4 + 3] > 0 }
        #expect(inked.isEmpty == live, "moving live: \(live), rows \(inked)")
        #expect(model.document.artboards[0].x == (live ? 60 : 0), "control: the artboard itself")
    }
}

/// What the Gradient tool draws over the drawing, against the reference's places
/// on the screen (test_fixtures/gradient_tool/overlay.json), read from the pixels
/// at one and at two a point: a white mark at each handle, a line or an oval
/// between them, nothing beyond them, and nothing at all where nothing has handles.
/// Rust reads the same corpus (`gradient_tool_overlay_corpus`).
@Test func gradientToolOverlayCorpus() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
    let read = { (p: String) in try String(contentsOf: root.appendingPathComponent(p), encoding: .utf8) }
    let corpus = try #require(JSONSerialization.jsonObject(with: Data(read("gradient_tool/overlay.json").utf8)) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 13)
    for c in cases {
        let name = c["name"] as? String ?? "?"
        let from = try (c["setup_test_json"] as? String).map { try testJsonToDocument(read("expected/\($0)")) }
            ?? svgToDocument(read("svg/\(try #require(c["setup_svg"] as? String))"))
        let paths = try #require(c["selection"] as? [[Int]])
        let model = Model(document: from.replacing(selection: paths.map { ElementSelection(path: $0) }))
        let view = try #require(c["view"] as? [String: Double])
        (model.zoomLevel, model.viewOffsetX, model.viewOffsetY) = (view["zoom_level"]!, view["view_offset_x"]!, view["view_offset_y"]!)
        model.stateStore.set("fill_on_top", c["fill_on_top"] as? Bool)
        let tool = try #require(loadTool("gradient"))
        let ctx = makeCtxFor(model)
        tool.activate(ctx)
        let marks = try #require(c["marks"] as? [String: [Double]]), oval = try #require(c["oval"] as? [[Double]])
        for scale in [1, 2] {
            let side = 420 * scale
            let bmp = makeBitmapContext(side)
            bmp.translateBy(x: 0, y: CGFloat(side)); bmp.scaleBy(x: CGFloat(scale), y: -CGFloat(scale))
            tool.drawOverlay(ctx, bmp)
            let px = try #require(bmp.data).bindMemory(to: UInt8.self, capacity: side * side * 4)
            func pixel(_ x: Double, _ y: Double) -> (r: UInt8, b: UInt8, a: UInt8) {
                let i = (Int(y * Double(scale)) * side + Int(x * Double(scale))) * 4
                return (px[i], px[i + 2], px[i + 3])
            }
            for (h, p) in marks {
                let at = pixel(p[0], p[1])
                #expect(at.r == 255 && at.a == 255, "\(name) at \(scale)x: the middle of \(h) is white")
            }
            for p in oval { #expect(pixel(p[0], p[1]).a > 0, "\(name) at \(scale)x: the oval passes \(p)") }
            // Everything that is drawn lies within what is expected, and reaches it.
            let xs = marks.values.map { $0[0] } + oval.map { $0[0] }, ys = marks.values.map { $0[1] } + oval.map { $0[1] }
            var (x0, y0, x1, y1) = (Double.infinity, Double.infinity, -Double.infinity, -Double.infinity)
            for y in 0..<side { for x in 0..<side where px[(y * side + x) * 4 + 3] > 0 {
                (x0, y0) = (min(x0, Double(x) / Double(scale)), min(y0, Double(y) / Double(scale)))
                (x1, y1) = (max(x1, Double(x) / Double(scale)), max(y1, Double(y) / Double(scale)))
            } }
            #expect((x1 >= x0) == !marks.isEmpty, "\(name) at \(scale)x: something is drawn")
            guard let left = xs.min(), let right = xs.max(), let top = ys.min(), let bottom = ys.max() else { continue }
            #expect(abs(x0 - left) < 8 && abs(x1 - right) < 8 && abs(y0 - top) < 8 && abs(y1 - bottom) < 8,
                    "\(name) at \(scale)x: drawn in \((x0, y0, x1, y1)), not \((left, top, right, bottom))")
        }
    }
}

/// The handles are those of the paint that is on top when the FRAME is drawn: no
/// event reaches the tool between the choice and the frame (row 643's fault, of
/// another fact). Rust: `the_gradient_tool_shows_and_edits_the_paint_on_top`.
@Test func theGradientHandlesFollowThePaintOnTopWithNoEvent() throws {
    let tool = try #require(loadTool("gradient"))
    let gradient = try #require(parseGradient(["type": "linear", "angle": 0]))
    let model = Model(document: Document(layers: [Layer(children: [
        withStrokeGradient(.rect(Rect(x: 40, y: 40, width: 60, height: 40, stroke: Stroke(color: .black, width: 2))), strokeGradient: gradient)])],
        selectedLayer: 0, selection: [ElementSelection(path: [0, 0])]))
    let ctx = makeCtxFor(model)
    tool.activate(ctx)
    for fillOnTop in [true, false, true] {
        model.stateStore.set("fill_on_top", fillOnTop)
        let bmp = makeBitmapContext(128)
        tool.drawOverlay(ctx, bmp)
        #expect((inkPixelCount(bmp, 128) > 0) == !fillOnTop, "the \(fillOnTop ? "fill" : "stroke") is on top")
    }
}

/// What a tool draws over the drawing after some events
/// (test_fixtures/tool_overlays/overlays.json): places with ink and places
/// without. Rust reads the same file (`tool_overlay_corpus`).
@Test func toolOverlayCorpus() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
    let read = { (p: String) in try String(contentsOf: root.appendingPathComponent(p), encoding: .utf8) }
    let corpus = try #require(JSONSerialization.jsonObject(with: Data(read("tool_overlays/overlays.json").utf8)) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 14)
    for c in cases {
        let name = c["name"] as? String ?? "?"
        let from = try svgToDocument(read("svg/\(try #require(c["setup_svg"] as? String))"))
        let paths = c["selection"] as? [[Int]] ?? []
        let model = Model(document: from.replacing(selection: paths.map { ElementSelection(path: $0) }))
        let view = try #require(c["view"] as? [String: Double])
        (model.zoomLevel, model.viewOffsetX, model.viewOffsetY) = (view["zoom_level"]!, view["view_offset_x"]!, view["view_offset_y"]!)
        let id = try #require(c["tool"] as? String)
        let tool = try #require(loadTool(id))
        let ctx = makeCtxFor(model)
        tool.activate(ctx)
        for e in try #require(c["events"] as? [[String: Any]]) {
            let flag = { (k: String) in e[k] as? Bool ?? false }
            if e["kind"] as? String == "modifier" {
                let key = try #require(e["key"] as? String), down = flag("down")
                tool.onModifierKey(ctx, key, down: down, KeyMods(
                    shift: down && key == "Shift", ctrl: false, alt: down && key == "Alt"))
                continue
            }
            let x = try #require(e["x"] as? Double), y = try #require(e["y"] as? Double)
            switch e["kind"] as? String {
            case "press": tool.onPress(ctx, x: x, y: y, shift: flag("shift"), alt: flag("alt"))
            case "move": tool.onMove(ctx, x: x, y: y, shift: flag("shift"), alt: flag("alt"), dragging: flag("dragging"))
            case "release": tool.onRelease(ctx, x: x, y: y, shift: flag("shift"), alt: flag("alt"))
            default: Issue.record("\(name): \(e)")
            }
        }
        let scale = 2, side = 420 * scale
        let bmp = makeBitmapContext(side)
        bmp.translateBy(x: 0, y: CGFloat(side)); bmp.scaleBy(x: CGFloat(scale), y: -CGFloat(scale))
        tool.drawOverlay(ctx, bmp)
        let px = try #require(bmp.data).bindMemory(to: UInt8.self, capacity: side * side * 4)
        // Whether a pixel with its middle at most r from (x, y) is drawn. A
        // smooth edge reaches half a pixel further than the shape itself.
        func ink(_ at: [Double]) -> Bool {
            let s = Double(scale), (x, y, r) = (at[0] * s, at[1] * s, at[2] * s)
            for row in max(0, Int(y - r))...min(side - 1, Int(y + r)) {
                for col in max(0, Int(x - r))...min(side - 1, Int(x + r))
                where hypot(Double(col) + 0.5 - x, Double(row) + 0.5 - y) <= r && px[(row * side + col) * 4 + 3] > 0 {
                    return true
                }
            }
            return false
        }
        for (key, wanted) in [("ink", true), ("clear", false)] {
            for at in try #require(c[key] as? [[Double]]) { #expect(ink(at) == wanted, "\(name): \(key) at \(at)") }
        }
        tool.deactivate(ctx)
    }
}

/// Alt acts on a side that is being dragged as soon as the key goes down, and
/// lets go of it as soon as it goes up: the pointer has not moved. Rust:
/// `alt_resizes_an_artboard_by_its_middle_at_the_key`.
@Test func altResizesAnArtboardByItsMiddleAtTheKey() throws {
    let tool = try #require(loadTool("artboard"))
    let model = Model(document: Document(
        layers: [Layer(children: [])], selectedLayer: 0, selection: [],
        artboards: [Artboard(id: "A", name: "A", x: 100, y: 100, width: 200, height: 200)],
        artboardOptions: ArtboardOptions(fadeRegionOutsideArtboard: true, updateWhileDragging: true)))
    (model.zoomLevel, model.viewOffsetX, model.viewOffsetY) = (2, -50, 30)
    let ctx = makeCtxFor(model)
    tool.activate(ctx)
    tool.setDocumentFacts(["artboards_panel_selection_ids": ["A"]])
    // The middle of the right side, 300, 200 on the page, pulled to 320.
    tool.onPress(ctx, x: 550, y: 430, shift: false, alt: false)
    tool.onMove(ctx, x: 590, y: 430, shift: false, alt: false, dragging: true)
    func side() -> [Double] { [model.document.artboards[0].x, model.document.artboards[0].width] }
    #expect(side() == [100, 220])
    tool.onModifierKey(ctx, "Alt", down: true, KeyMods(shift: false, ctrl: false, alt: true))
    #expect(side() == [80, 240], "the middle stays")
    tool.onModifierKey(ctx, "Alt", down: false, KeyMods(shift: false, ctrl: false, alt: false))
    #expect(side() == [100, 220], "the left side stays")
    tool.onRelease(ctx, x: 590, y: 430, shift: false, alt: false)
    #expect(side() == [100, 220])
}

/// Which key a `flagsChanged` event is about, and whether it went down.
@Test func aModifierKeyIsKnownByItsCode() {
    for (code, flags, key, down) in [
        (58, [.option], "Alt", true), (61, [], "Alt", false), (56, [.shift, .option], "Shift", true),
        (59, [.control], "Control", true), (55, [], "Meta", false),
    ] as [(UInt16, NSEvent.ModifierFlags, String, Bool)] {
        let change = modifierKeyChange(keyCode: code, flags: flags)
        #expect(change?.key == key && change?.down == down, "\(code)")
    }
    #expect(modifierKeyChange(keyCode: 57, flags: [.capsLock]) == nil, "Caps Lock is none")
}
