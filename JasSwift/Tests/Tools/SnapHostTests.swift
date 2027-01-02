import Foundation
import Testing
@testable import JasLib

// Smart Snapping in the tools (specification/SNAPPING.md). Twin of the tests in
// Rust `tools/yaml_tool.rs`.

private func toolOf(_ id: String) throws -> YamlTool {
    let tools = try #require(WorkspaceData.load()?.data["tools"] as? [String: Any])
    let spec = try #require(tools[id] as? [String: Any])
    return try #require(YamlTool.fromWorkspaceTool(spec))
}

/// A drawing of two rects, the left edges at 100 and at 300, and snapping on.
private func twoRects() -> (Model, ToolContext) {
    let black = Fill(color: .black)
    let model = Model(document: Document(layers: [Layer(name: "1", children: [
        .rect(Rect(x: 100, y: 100, width: 40, height: 30, fill: black)),
        .rect(Rect(x: 300, y: 300, width: 40, height: 30, fill: black)),
    ])]))
    model.snapping = Snapping(reach: 8, painted: false)
    return (model, gestureToolContext(model))
}

private func left(_ model: Model) -> Double { model.document.getElement([0, 1]).geometricBounds.x }

@Test func whatWasCaughtIsShownOnlyWhileTheButtonIsHeld() throws {
    let tool = try toolOf("selection"), (model, ctx) = twoRects()
    tool.activate(ctx)
    tool.onPress(ctx, x: 320, y: 315, shift: false, alt: false)
    #expect(tool.snap.marks.isEmpty)
    tool.onMove(ctx, x: 200, y: 515, shift: false, alt: false, dragging: true)
    #expect(tool.snap.marks.isEmpty, "nothing is near")
    tool.onMove(ctx, x: 123, y: 515, shift: false, alt: false, dragging: true)
    #expect(left(model) == 100 && tool.snap.marks.count == 3, "both edges and the middle")
    tool.onRelease(ctx, x: 123, y: 515, shift: false, alt: false)
    #expect(left(model) == 100 && tool.snap.marks.isEmpty)
    // The Pen looks for its next point with the button up: caught, not shown.
    let pen = try toolOf("pen")
    pen.activate(ctx)
    pen.onMove(ctx, x: 103, y: 98, shift: false, alt: false, dragging: false)
    #expect((pen.toolState("mouse_x") as? NSNumber)?.doubleValue == 100 && pen.snap.marks.isEmpty)
    pen.onPress(ctx, x: 103, y: 98, shift: false, alt: false)
    #expect(!pen.snap.marks.isEmpty)
}

/// The Pen takes hold of its anchor again with a press that was caught on it from
/// further away than 8 pixels: the anchor does not jump. And it catches on a shape
/// that is selected, which stays where it is.
@Test func anAnchorThatThePenHoldsAgainCatches() throws {
    let pen = try toolOf("pen"), (model, ctx) = twoRects()
    model.snapping = Snapping(reach: 20, painted: false)
    Controller(model: model).setSelection([.all([0, 0])])
    let anchor = { anchorBuffersAnchors("pen").map { [$0.x, $0.y] } }
    pen.activate(ctx)
    pen.onPress(ctx, x: 103, y: 440, shift: false, alt: false)
    pen.onRelease(ctx, x: 103, y: 440, shift: false, alt: false)
    #expect(anchor() == [[100, 440]])
    pen.onPress(ctx, x: 109, y: 440, shift: false, alt: false)
    pen.onMove(ctx, x: 209, y: 490, shift: false, alt: false, dragging: true)
    #expect(anchor() == [[200, 490]], "by as much as the hand")
    pen.onMove(ctx, x: 154, y: 490, shift: false, alt: false, dragging: true)
    #expect(anchor() == [[140, 490]], "the right edge of the selected rect")
    #expect(!pen.snap.marks.isEmpty)
}

@Test func theKeyThatLetsGoRunsTheLastMoveAgain() throws {
    let tool = try toolOf("rect"), (model, ctx) = twoRects(), on = model.snapping
    tool.activate(ctx)
    tool.onPress(ctx, x: 103, y: 200, shift: false, alt: false)
    tool.onMove(ctx, x: 137, y: 240, shift: false, alt: false, dragging: true)
    #expect(tool.moveToRepeat(shift: false, alt: false, snapping: on) == nil, "as it was")
    #expect(tool.moveToRepeat(shift: false, alt: false, snapping: nil)?.x == 137)
    model.snapping = nil
    tool.onMove(ctx, x: 137, y: 240, shift: false, alt: false, dragging: true)
    #expect(tool.moveToRepeat(shift: false, alt: false, snapping: on)?.dragging == true)
    // A tool that lets nothing catch does not ask for it.
    let other = try toolOf("lasso")
    other.onMove(ctx, x: 5, y: 6, shift: false, alt: false, dragging: false)
    #expect(other.moveToRepeat(shift: false, alt: false, snapping: on) == nil)
}

/// Every drag looks around anew: a second one of the same shape catches on things
/// where they are now. And Escape takes the pink lines away.
@Test func theSecondDragLooksAroundAnew() throws {
    let tool = try toolOf("selection"), (model, ctx) = twoRects()
    tool.activate(ctx)
    tool.onPress(ctx, x: 320, y: 315, shift: false, alt: false)
    tool.onMove(ctx, x: 123, y: 515, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 123, y: 515, shift: false, alt: false)
    #expect(left(model) == 100)
    Controller(model: model).setSelection([.all([0, 0])])
    opApply(model, Controller(model: model), ["op": "move_selection", "dx": 50.0, "dy": 0.0])
    tool.onPress(ctx, x: 120, y: 515, shift: false, alt: false)
    tool.onMove(ctx, x: 173, y: 415, shift: false, alt: false, dragging: true)
    #expect(left(model) == 150 && !tool.snap.marks.isEmpty)
    _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
    #expect(left(model) == 100 && tool.snap.marks.isEmpty)
}

@Test func somethingElseThatMovesTheShapeEndsTheCatching() throws {
    let tool = try toolOf("selection"), (model, ctx) = twoRects()
    tool.activate(ctx)
    tool.onPress(ctx, x: 320, y: 315, shift: false, alt: false)
    tool.onMove(ctx, x: 300, y: 415, shift: false, alt: false, dragging: true)
    opApply(model, Controller(model: model), ["op": "move_selection", "dx": 1.0, "dy": 0.0])
    tool.onMove(ctx, x: 123, y: 415, shift: false, alt: false, dragging: true)
    #expect(tool.snap.marks.isEmpty && left(model) != 100)
}
