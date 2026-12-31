import CoreGraphics
import Foundation
import Testing
@testable import JasLib

// A locked or hidden layer takes no new drawing, and jas says so
// (`workspace/dialogs/drawing_refused_notice.yaml`). Rust:
// `a_press_where_nothing_can_be_drawn_says_so`, `the_pen_says_that_its_layer_took_no_path`.

private func makeTool(_ id: String) throws -> CanvasTool {
    switch id {
    case "type": return TypeTool()
    case "type_on_path": return TypeOnPathTool()
    default:
        let tools = try #require(WorkspaceData.load()?.data["tools"] as? [String: Any])
        let spec = try #require(tools[id] as? [String: Any])
        return try #require(YamlTool.fromWorkspaceTool(spec))
    }
}

private func makeCtx(_ model: Model) -> ToolContext {
    ToolContext(model: model, controller: Controller(model: model), hitTestSelection: { _ in false },
                hitTestHandle: { _ in nil }, hitTestText: { _ in nil }, hitTestPathCurve: { _, _ in nil },
                requestUpdate: {}, drawElementOverlay: { _, _, _ in })
}

private func model(locked: Bool, _ visibility: Visibility = .preview) -> Model {
    Model(document: Document(layers: [Layer(children: [], locked: locked, visibility: visibility)], selectedLayer: 0, selection: []))
}

/// The buffers of a tool belong to the thread, and the next test on it finds what this one leaves there.
private func leftOnThisThread() -> [String] {
    ["pen"].filter { anchorBuffersLength($0) > 0 } + ["pencil", "paintbrush", "blob_brush"].filter { pointBuffersLength($0) > 0 }
}

/// The buffers empty, whatever the test before on this thread has left in them.
private func emptyThisThread() {
    anchorBuffersClear("pen")
    for name in ["pencil", "paintbrush", "blob_brush"] { pointBuffersClear(name) }
}

@Test func aPressWhereNothingCanBeDrawnSaysSo() throws {
    emptyThisThread()
    for id in ["line", "rect", "ellipse", "polygon", "star", "rounded_rect", "pencil", "paintbrush", "blob_brush", "pen",
               "type", "type_on_path"] {
        for (locked, visibility) in [(true, Visibility.preview), (false, .invisible), (false, .preview)] {
            let tool = try makeTool(id), ctx = makeCtx(model(locked: locked, visibility))
            tool.activate(ctx)
            tool.onPress(ctx, x: 60, y: 40, shift: false, alt: false)
            let refused = locked || visibility == .invisible
            #expect(tool.takeOpenedDialog()?.id == (refused ? "drawing_refused_notice" : nil),
                    "\(id), locked: \(locked), \(visibility)")
            #expect(tool.takeOpenedDialog() == nil, "\(id): handed over once")
            tool.deactivate(ctx)
            #expect(leftOnThisThread() == [], "\(id), locked: \(locked), \(visibility)")
        }
    }
}

@Test func thePenSaysThatItsLayerTookNoPath() throws {
    emptyThisThread()
    let ends: [(String, (CanvasTool, ToolContext) -> Void)] = [
        ("Enter", { _ = $0.onKeyEvent($1, "Enter", KeyMods()) }),
        ("Escape", { _ = $0.onKeyEvent($1, "Escape", KeyMods()) }),
        ("another tool", { $0.deactivate($1) }),
        ("closed", { $0.onPress($1, x: 10, y: 10, shift: false, alt: false) }),
        ("double click", { $0.onDoubleClick($1, x: 90, y: 90) }),
    ]
    for (what, end) in ends {
        for locked in [true, false] {
            let tool = try makeTool("pen"), m = model(locked: false), ctx = makeCtx(m)
            tool.activate(ctx)
            for (x, y) in [(10.0, 10.0), (90.0, 10.0), (90.0, 90.0)] {
                tool.onPress(ctx, x: x, y: y, shift: false, alt: false)
                tool.onRelease(ctx, x: x, y: y, shift: false, alt: false)
            }
            m.setDocumentForTest(m.document.replacing(layers: [Layer(children: [], locked: locked)]))
            end(tool, ctx)
            #expect(tool.takeOpenedDialog()?.id == (locked ? "drawing_refused_notice" : nil), "\(what), locked: \(locked)")
            #expect(m.document.layers[0].children.count == (locked ? 0 : 1), "\(what), locked: \(locked)")
            #expect(leftOnThisThread() == [], "\(what), locked: \(locked)")
        }
    }
}

/// The canvas, given another tool, shows what the pen says as it ends.
@Test @MainActor func theCanvasShowsWhatALeftToolSays() throws {
    emptyThisThread()
    let m = model(locked: false)
    let view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
    view.controller = Controller(model: m)
    view.document = m.document
    view.currentTool = .pen
    let ctx = try #require(view.toolContext)
    for (x, y) in [(10.0, 10.0), (90.0, 10.0), (90.0, 90.0)] {
        view.activeTool.onPress(ctx, x: x, y: y, shift: false, alt: false)
        view.activeTool.onRelease(ctx, x: x, y: y, shift: false, alt: false)
    }
    m.setDocumentForTest(m.document.replacing(layers: [Layer(children: [], locked: true)]))
    view.currentTool = .selection
    #expect(m.stateStore.getDialogId() == "drawing_refused_notice")
    #expect(leftOnThisThread() == [])
}

/// A stroke of width 0 paints no line, as on the web (Rust: `a_stroke_of_no_width_paints_no_line`).
@Test func aStrokeOfNoWidthPaintsNoLine() throws {
    func inked(_ e: Element) throws -> Bool {
        let n = 120
        let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        drawElement(cg, e)
        let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
        return (0..<(n * n)).contains { px[$0 * 4 + 3] > 0 }
    }
    for width in [0.0, 2.0] {
        for align in [StrokeAlign.center, .inside, .outside] {
            for dash in [[], [4.0, 2.0]] {
                let s = Stroke(color: .black, width: width, align: align, dashPattern: dash)
                for e in [Element.rect(Rect(x: 20, y: 20, width: 60, height: 40, stroke: s)),
                          .ellipse(Ellipse(cx: 60, cy: 60, rx: 30, ry: 20, stroke: s)),
                          .path(Path(d: [.moveTo(20, 20), .lineTo(90, 60), .lineTo(20, 90), .closePath], stroke: s, fillRule: .nonzero)),
                          .text(Text(x: 20, y: 20, content: "Ab", fontSize: 40, stroke: s))] {
                    #expect(try inked(e) == (width > 0), "\(width) \(align) \(dash) \(e)")
                }
            }
        }
    }
}
