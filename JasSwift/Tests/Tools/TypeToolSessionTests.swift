import Testing
import AppKit
import Foundation
@testable import JasLib

// Session-based TypeTool / TypeOnPathTool integration tests. Mirrors the
// OCaml `tool_interaction_test.ml` cases for type tool sessions.

private func makeCtx(_ model: Model = Model(),
                     hitTestText: @escaping (NSPoint) -> (ElementPath, Text)? = { _ in nil },
                     hitTestPathCurve: @escaping (Double, Double) -> (ElementPath, Element)? = { _, _ in nil })
                     -> (ToolContext, Model, Controller) {
    let ctrl = Controller(model: model)
    let ctx = ToolContext(
        model: model,
        controller: ctrl,
        hitTestSelection: { _ in false },
        hitTestHandle: { _ in nil },
        hitTestText: hitTestText,
        hitTestPathCurve: hitTestPathCurve,
        requestUpdate: {},
        drawElementOverlay: { _, _, _ in }
    )
    return (ctx, model, ctrl)
}

// MARK: - TypeTool session tests

@Test func typeToolDragCreatesEmptyAreaTextAndSession() {
    let tool = TypeTool()
    let (ctx, model, _) = makeCtx()
    tool.onPress(ctx, x: 10, y: 20, shift: false, alt: false)
    tool.onMove(ctx, x: 110, y: 70, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 110, y: 70, shift: false, alt: false)
    let children = model.document.layers[0].children
    #expect(children.count == 1)
    if case .text(let t) = children[0] {
        #expect(t.content == "")
        #expect(t.width == 100)
        #expect(t.height == 50)
    } else {
        Issue.record("Expected empty area text element")
    }
    #expect(tool.isEditing())
}

/// TYPING.md: a new text appears where it was drawn, also in a layer that has a
/// transform; a turned one gives it the transform that undoes it.
@Test func aNewTextLiesUnderThePointerInALayerWithATransform() throws {
    func drag(_ layer: Transform) throws -> Text {
        let model = Model(document: Document(layers: [Layer(children: [], transform: layer)]))
        let tool = TypeTool()
        let (ctx, _, _) = makeCtx(model)
        tool.onPress(ctx, x: 95, y: 40, shift: false, alt: false)
        tool.onMove(ctx, x: 135, y: 80, shift: false, alt: false, dragging: true)
        tool.onRelease(ctx, x: 135, y: 80, shift: false, alt: false)
        guard case .text(let t)? = model.document.tryGetElement([0, 0]) else { throw CancellationError() }
        return t
    }
    let moved = try drag(Transform(a: 2, d: 2, e: 75))
    #expect([moved.x, moved.y, moved.width, moved.height, moved.fontSize] == [10, 20, 20, 20, 12])
    #expect(moved.transform == nil)
    let layer = Transform(a: 0, b: 2, c: -2, d: 0)
    let turned = try drag(layer)
    #expect([turned.x, turned.y, turned.width, turned.height, turned.fontSize] == [47.5, 20, 20, 20, 12])
    let seen = layer.multiply(try #require(turned.transform)).applyPoint(47.5, 20)
    #expect(seen.0 == 95 && seen.1 == 40, "seen where it was drawn")
}

/// TYPING.md, *A new text*: in the font, style and size that the panel shows; where the
/// selected texts differ, in the panel's own. Rust `a_new_text_has_the_font_that_the_panel_shows`.
@Test func aNewTextHasTheFontThatThePanelShows() throws {
    let line: [PathCommand] = [.moveTo(300, 300), .lineTo(400, 300)]
    for (selected, tool, want) in [(0, TypeTool(), ("Georgia", 30, "bold", "italic")),
                                   (1, TypeTool(), ("Courier", 48, "normal", "normal")),
                                   (2, TypeTool(), ("Georgia", 48, "normal", "normal")),
                                   (3, TypeTool(), ("Georgia", 30, "bold", "italic")),
                                   (1, TypeOnPathTool(), ("Courier", 48, "normal", "normal")),
                                   (0, TypeOnPathTool(), ("Georgia", 30, "bold", "italic"))]
        as [(Int, CanvasTool, (String, Double, String, String))] {
        let model = Model(document: Document(layers: [Layer(children: [
            .text(Text(x: 0, y: 0, content: "a", fontFamily: "Courier", fontSize: 48)),
            .text(Text(x: 0, y: 100, content: "b", fontFamily: "Arial", fontSize: 48)),
            .text(Text(x: 0, y: 200, content: "c", fontFamily: "Arial", fontSize: 12, fontWeight: "bold")),
            .path(Path(d: line, fillRule: .nonzero))])], selection: (0..<selected).map { ElementSelection.all([0, $0]) }))
        model.stateStore.initPanel("character_panel_content",
            defaults: ["font_family": "Georgia", "font_size": 30.0, "style_name": "Bold Italic"])
        let (ctx, _, _) = makeCtx(model, hitTestPathCurve: { _, _ in ([0, 3], model.document.getElement([0, 3])) })
        tool.onPress(ctx, x: 350, y: 300, shift: false, alt: false)
        tool.onRelease(ctx, x: 350, y: 300, shift: false, alt: false)
        let made: (String, Double, String, String)
        switch model.document.getElement(try #require(model.document.selection.first).path) {
        case .text(let t): made = (t.fontFamily, t.fontSize, t.fontWeight, t.fontStyle)
        case .textPath(let t): made = (t.fontFamily, t.fontSize, t.fontWeight, t.fontStyle)
        default: throw CancellationError()
        }
        #expect(made == want, "\(selected) selected, \(type(of: tool)): \(made)")
    }
}

/// TYPING.md: a new text goes into the layer, also while a mask is edited.
@Test func aNewTextGoesIntoTheLayerWhileAMaskIsEdited() {
    let mask = Mask(subtreeElement: .group(Group(children: [])), clip: true, invert: false,
                    disabled: false, linked: true, unlinkTransform: nil)
    let model = Model(document: Document(layers: [Layer(children: [
        .rect(Rect(x: 200, y: 200, width: 10, height: 10, mask: mask))])]))
    model.editingTarget = .mask([0, 0])
    let tool = TypeTool()
    let (ctx, _, _) = makeCtx(model)
    tool.onPress(ctx, x: 10, y: 20, shift: false, alt: false)
    tool.onRelease(ctx, x: 10, y: 20, shift: false, alt: false)
    let children = model.document.layers[0].children
    #expect(children.count == 2)
    guard case .text? = children.last else { Issue.record("no text in the layer"); return }
}

/// So it is the layer that is asked then, and a locked one takes none.
@Test func aNewTextWhileAMaskIsEditedAsksTheLayer() {
    let mask = Mask(subtreeElement: .group(Group(children: [])), clip: true, invert: false,
                    disabled: false, linked: true, unlinkTransform: nil)
    for make in [{ TypeTool() }, { TypeOnPathTool() }] as [() -> CanvasTool] {
        for locked in [false, true] {
            let tool = make()
            let model = Model(document: Document(layers: [Layer(children: [
                .rect(Rect(x: 200, y: 200, width: 10, height: 10, mask: mask))], locked: locked)]))
            model.editingTarget = .mask([0, 0])
            let (ctx, _, _) = makeCtx(model)
            tool.onPress(ctx, x: 300, y: 300, shift: false, alt: false)
            tool.onMove(ctx, x: 380, y: 340, shift: false, alt: false, dragging: true)
            tool.onRelease(ctx, x: 380, y: 340, shift: false, alt: false)
            #expect(model.document.layers[0].children.count == (locked ? 1 : 2), "\(type(of: tool)), locked: \(locked)")
        }
    }
}

/// A mask whose subtree is a layer takes what is drawn, as a group does (Rust
/// asks only whether it is a container).
@Test func aMaskWhoseSubtreeIsALayerTakesWhatIsDrawn() {
    let mask = Mask(subtreeElement: .layer(Layer(children: [])), clip: true, invert: false,
                    disabled: false, linked: true, unlinkTransform: nil)
    let model = Model(document: Document(layers: [Layer(children: [
        .rect(Rect(x: 200, y: 200, width: 10, height: 10, mask: mask))], locked: true)]))
    model.editingTarget = .mask([0, 0])
    #expect(!model.drawingRefused)
    Controller(model: model).drawElement(.rect(Rect(x: 0, y: 0, width: 5, height: 5)))
    #expect(model.document.layers[0].children.count == 1)
    guard case .layer(let l)? = model.document.tryGetElement([0, 0])?.mask?.subtreeElement else {
        Issue.record("no layer in the mask"); return
    }
    #expect(l.children.count == 1)
}

@Test func typeToolClickCreatesEmptyPointTextAndSession() {
    let tool = TypeTool()
    let (ctx, model, _) = makeCtx()
    tool.onPress(ctx, x: 30, y: 40, shift: false, alt: false)
    tool.onRelease(ctx, x: 31, y: 41, shift: false, alt: false)
    let children = model.document.layers[0].children
    #expect(children.count == 1)
    if case .text(let t) = children[0] {
        #expect(t.content == "")
    } else {
        Issue.record("Expected text element")
    }
    #expect(tool.isEditing())
}

@Test func typeToolClickOnExistingTextStartsSession() {
    // Seed a Text element. (x, y) is the top of the layout box, so the
    // visible bbox is (0, 0, ~27, 16). Click within that box.
    let existing = Text(x: 0, y: 0, content: "hello",
                        fill: Fill(color: Color(r: 0, g: 0, b: 0)))
    let layer = Layer(name: "L", children: [.text(existing)])
    let model = Model()
    model.setDocumentForTest(Document(layers: [layer]))
    let (ctx, _, _) = makeCtx(model, hitTestText: { _ in ([0, 0], existing) })
    let tool = TypeTool()
    tool.onPress(ctx, x: 5, y: 5, shift: false, alt: false)
    tool.onRelease(ctx, x: 5, y: 5, shift: false, alt: false)
    #expect(tool.isEditing())
    #expect(tool.currentSession?.content == "hello")
}

@Test func typeToolTypingIntoSessionUpdatesModel() {
    let tool = TypeTool()
    let (ctx, model, _) = makeCtx()
    // Start a fresh empty session via click.
    tool.onPress(ctx, x: 10, y: 20, shift: false, alt: false)
    tool.onRelease(ctx, x: 10, y: 20, shift: false, alt: false)
    #expect(tool.isEditing())
    _ = tool.onKeyEvent(ctx, "a", KeyMods())
    _ = tool.onKeyEvent(ctx, "b", KeyMods())
    if case .text(let t) = model.document.layers[0].children[0] {
        #expect(t.content == "ab")
    } else {
        Issue.record("Expected text element with content")
    }
}

@Test func typeToolEscapeEndsSessionKeepsElement() {
    let tool = TypeTool()
    let (ctx, model, _) = makeCtx()
    tool.onPress(ctx, x: 5, y: 5, shift: false, alt: false)
    tool.onRelease(ctx, x: 5, y: 5, shift: false, alt: false)
    _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
    #expect(!tool.isEditing())
    #expect(model.document.layers[0].children.count == 1)
}

// MARK: - TypeOnPathTool session tests

@Test func typeOnPathToolDragCreatesEmptyTextPathAndSession() {
    let tool = TypeOnPathTool()
    let (ctx, model, _) = makeCtx()
    tool.onPress(ctx, x: 10, y: 20, shift: false, alt: false)
    tool.onMove(ctx, x: 60, y: 80, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 60, y: 80, shift: false, alt: false)
    let children = model.document.layers[0].children
    #expect(children.count == 1)
    if case .textPath(let tp) = children[0] {
        #expect(tp.content == "")
    } else {
        Issue.record("Expected text-path element")
    }
    #expect(tool.isEditing())
}

/// TYPING.md: a new curve lies where it was drawn, also in a layer that has a
/// transform.
@Test func aNewCurveLiesUnderThePointerInALayerWithATransform() {
    let model = Model(document: Document(layers: [Layer(children: [], transform: Transform(a: 2, d: 2, e: 75))]))
    let tool = TypeOnPathTool()
    let (ctx, _, _) = makeCtx(model)
    tool.onPress(ctx, x: 95, y: 100, shift: false, alt: false)
    tool.onMove(ctx, x: 195, y: 100, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 195, y: 100, shift: false, alt: false)
    guard case .textPath(let t)? = model.document.tryGetElement([0, 0]) else { Issue.record("no text"); return }
    #expect(t.d.first == .moveTo(10, 50))
}

@Test func typeOnPathToolClickOnExistingPathStartsSession() {
    // Existing Path element that the curve hit-test resolves to.
    let p = Path(d: [.moveTo(0, 0), .lineTo(100, 0)],
                 stroke: Stroke(color: Color(r: 0, g: 0, b: 0)), fillRule: .nonzero)
    let layer = Layer(name: "L", children: [.path(p)])
    let model = Model()
    model.setDocumentForTest(Document(layers: [layer]))
    let pathElem: Element = .path(p)
    let (ctx, _, _) = makeCtx(model, hitTestPathCurve: { _, _ in ([0, 0], pathElem) })
    let tool = TypeOnPathTool()
    tool.onPress(ctx, x: 50, y: 0, shift: false, alt: false)
    tool.onRelease(ctx, x: 50, y: 0, shift: false, alt: false)
    #expect(tool.isEditing())
    if case .textPath(let tp) = model.document.layers[0].children[0] {
        #expect(tp.content == "")
    } else {
        Issue.record("Expected text-path conversion")
    }
}

@Test func typeOnPathToolClickOnEmptyCanvasDoesNothing() {
    let tool = TypeOnPathTool()
    let (ctx, model, _) = makeCtx()
    tool.onPress(ctx, x: 10, y: 20, shift: false, alt: false)
    tool.onRelease(ctx, x: 11, y: 21, shift: false, alt: false)
    #expect(model.document.layers[0].children.isEmpty)
    #expect(!tool.isEditing())
}

@Test func typeOnPathToolTypingIntoSessionUpdatesModel() {
    let tool = TypeOnPathTool()
    let (ctx, model, _) = makeCtx()
    tool.onPress(ctx, x: 10, y: 20, shift: false, alt: false)
    tool.onMove(ctx, x: 80, y: 80, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 80, y: 80, shift: false, alt: false)
    #expect(tool.isEditing())
    _ = tool.onKeyEvent(ctx, "H", KeyMods())
    _ = tool.onKeyEvent(ctx, "i", KeyMods())
    if case .textPath(let tp) = model.document.layers[0].children[0] {
        #expect(tp.content == "Hi")
    } else {
        Issue.record("Expected text-path element with content")
    }
}

@Test func typeOnPathToolEscapeEndsSession() {
    let tool = TypeOnPathTool()
    let (ctx, _, _) = makeCtx()
    tool.onPress(ctx, x: 10, y: 20, shift: false, alt: false)
    tool.onMove(ctx, x: 80, y: 80, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 80, y: 80, shift: false, alt: false)
    _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
    #expect(!tool.isEditing())
}

// MARK: - Text being typed is unsaved work (row 531)

/// Until 2026-12-18 the document read unmodified before the session ended, so
/// closing it lost the text without asking. A save in the middle keeps what it
/// wrote. Mirrors Rust `text_being_typed_is_unsaved` (tools/type_tool.rs).
private func expectTypingIsUnsaved(_ tool: CanvasTool, _ ctx: ToolContext, _ content: (Element) -> String?) throws {
    let m = ctx.model
    func text() throws -> String { try #require(content(m.document.layers[0].children[0])) }
    #expect(tool.isEditing() && !m.isModified, "CONTROL: a session, nothing typed")
    _ = tool.onKeyEvent(ctx, "X", KeyMods())
    #expect(m.isModified)
    m.markSaved()
    let saved = try text()
    #expect(!m.isModified && saved.contains("X"))
    _ = tool.onKeyEvent(ctx, "Y", KeyMods())
    _ = tool.onKeyEvent(ctx, "Z", KeyMods())
    let typed = try text()
    #expect(m.isModified && typed.contains("YZ"), "typed after the save")
    tool.deactivate(ctx)
    #expect(m.isModified)
    m.undo()
    let undone = try text()
    #expect(undone == saved && !m.isModified, "one Undo for both letters: the saved text")
}

@Test func textBeingTypedIsUnsaved() throws {
    let existing = Text(x: 0, y: 0, content: "hello", fill: Fill(color: Color(r: 0, g: 0, b: 0)))
    let model = Model(document: Document(layers: [Layer(name: "L", children: [.text(existing)])]))
    let (ctx, _, _) = makeCtx(model, hitTestText: { _ in ([0, 0], existing) })
    let tool = TypeTool()
    tool.onPress(ctx, x: 5, y: 5, shift: false, alt: false)
    tool.onRelease(ctx, x: 5, y: 5, shift: false, alt: false)
    try expectTypingIsUnsaved(tool, ctx) { if case .text(let t) = $0 { return t.content } else { return nil } }
}

@Test func textBeingTypedOnAPathIsUnsaved() throws {
    let existing = Element.textPath(TextPath(d: [.moveTo(0, 100), .lineTo(200, 100)], content: "hello", startOffset: 0,
                                             fontSize: 16, fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    let model = Model(document: Document(layers: [Layer(name: "L", children: [existing])]))
    let (ctx, _, _) = makeCtx(model, hitTestPathCurve: { _, _ in ([0, 0], existing) })
    let tool = TypeOnPathTool()
    tool.onPress(ctx, x: 50, y: 100, shift: false, alt: false)
    tool.onRelease(ctx, x: 50, y: 100, shift: false, alt: false)
    try expectTypingIsUnsaved(tool, ctx) { if case .textPath(let t) = $0 { return t.content } else { return nil } }
}

@Test func row861SoftReturnsPastedAndTypedInSessionsBecomeLineFeeds() throws {
    let existing = Text(x: 0, y: 0, content: "ab", fill: Fill(color: Color(r: 0, g: 0, b: 0)))
    let model = Model(document: Document(layers: [Layer(name: "L", children: [.text(existing)])]))
    let (ctx, _, _) = makeCtx(model, hitTestText: { _ in ([0, 0], existing) })
    let tool = TypeTool()
    let pb = NSPasteboard(name: NSPasteboard.Name(rawValue: "jas.tests.row861.\(UUID().uuidString)"))
    pb.clearContents()
    tool.pasteboard = pb
    tool.onPress(ctx, x: 5, y: 5, shift: false, alt: false)
    tool.onRelease(ctx, x: 5, y: 5, shift: false, alt: false)
    let s = try #require(tool.currentSession)
    s.setInsertion(1, extend: false)

    // Flat paste carrying U+000B, U+2028, U+000C, CRLF, CR, U+2029, U+0085.
    let pasted = "1\u{000B}2\u{2028}3\u{000C}4\r\n5\r6\u{2029}7\u{0085}8"
    #expect(tool.pasteText(ctx, pasted))
    let expected = "a1\n2\n3\n4\n5\n6\n7\n8b"
    #expect(s.content.utf8.elementsEqual(expected.utf8))
    #expect(s.insertion == expected.unicodeScalars.count - 1)
    let lay = layoutText(s.content, maxWidth: 0.0, fontSize: 16.0,
                         measure: { Double($0.unicodeScalars.count) * 8.0 })
    #expect(lay.lines.count == 8)

    // Typing soft-return characters directly also inserts LF.
    s.setInsertion(expected.unicodeScalars.count, extend: false)
    for key in ["\u{000B}", "\u{2028}", "\u{000C}"] {
        #expect(tool.onKeyEvent(ctx, key, KeyMods()))
        #expect(tool.onKeyEvent(ctx, "x", KeyMods()))
    }
    let afterType = expected + "\nx\nx\nx"
    #expect(s.content.utf8.elementsEqual(afterType.utf8))

    // Rich paste from NSPasteboard (application/x-jas-tspans + image/svg+xml)
    // normalizes soft returns while preserving overrides and caret position.
    let richPb = NSPasteboard(name: NSPasteboard.Name(rawValue: "jas.tests.row861.rich.\(UUID().uuidString)"))
    let richTspans = [
        Tspan(id: 0, content: "A\u{000B}B\r", fontWeight: "bold"),
        Tspan(id: 1, content: "\nC\u{2028}D", fontStyle: "italic"),
    ]
    richClipboardWrite(flat: "A\u{000B}B\r\nC\u{2028}D", tspans: richTspans, pasteboard: richPb)
    let richBase = Text(x: 0, y: 0, content: "start", fill: Fill(color: Color(r: 0, g: 0, b: 0)))
    let richModel = Model(document: Document(layers: [Layer(name: "L", children: [.text(richBase)])]))
    let (richCtx, _, _) = makeCtx(richModel, hitTestText: { _ in ([0, 0], richBase) })
    let richTool = TypeTool()
    richTool.pasteboard = richPb
    richTool.onPress(richCtx, x: 5, y: 5, shift: false, alt: false)
    richTool.onRelease(richCtx, x: 5, y: 5, shift: false, alt: false)
    let rs = try #require(richTool.currentSession)
    rs.setInsertion(5, extend: false)
    #expect(richTool.pasteText(richCtx, "A\u{000B}B\r\nC\u{2028}D"))
    let richExpected = "startA\nB\nC\nD"
    #expect(rs.content.utf8.elementsEqual(richExpected.utf8))
    #expect(rs.insertion == richExpected.unicodeScalars.count)
    if case .text(let t) = richModel.document.layers[0].children[0] {
        #expect(t.tspans.contains { $0.fontWeight == "bold" && $0.content.contains("A\nB\n") })
        #expect(t.tspans.contains { $0.fontStyle == "italic" && $0.content.utf8.elementsEqual("C\nD".utf8) })
    } else {
        Issue.record("expected Text element")
    }

    // TypeOnPathTool paste + typing normalize soft returns too.
    let pathElem = Element.textPath(TextPath(d: [.moveTo(0, 100), .lineTo(200, 100)], content: "ab",
                                             startOffset: 0, fontSize: 16,
                                             fill: Fill(color: Color(r: 0, g: 0, b: 0))))
    let pathModel = Model(document: Document(layers: [Layer(name: "L", children: [pathElem])]))
    let (pathCtx, _, _) = makeCtx(pathModel, hitTestPathCurve: { _, _ in ([0, 0], pathElem) })
    let pathTool = TypeOnPathTool()
    pathTool.pasteboard = pb
    pathTool.onPress(pathCtx, x: 50, y: 100, shift: false, alt: false)
    pathTool.onRelease(pathCtx, x: 50, y: 100, shift: false, alt: false)
    let ps = try #require(pathTool.currentSession)
    ps.setInsertion(1, extend: false)
    #expect(pathTool.pasteText(pathCtx, "1\u{000B}2\u{2028}3\u{000C}4\r\n5"))
    #expect(ps.content.utf8.elementsEqual("a1\n2\n3\n4\n5b".utf8))
    #expect(ps.insertion == 10)
    #expect(pathTool.onKeyEvent(pathCtx, "\u{000B}", KeyMods()))
    #expect(ps.content.utf8.elementsEqual("a1\n2\n3\n4\n5\nb".utf8))
}
