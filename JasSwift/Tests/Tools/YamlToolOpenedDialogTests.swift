import Testing
import Foundation
@testable import JasLib

// A dialog a TOOL opens is handed to its host (flask STATUS §285, Rust's
// `a_tool_opened_dialog_reaches_the_engine`): Scale's Alt-held click without a
// drag opens `scale_options` (scale.yaml). The tool runs on its own private
// store, so the host takes the dialog with `takeOpenedDialog` and opens it in
// the model's store. Before this the tool's runEffects had no dialog table and
// the open was dropped.

private func scaleTool() -> YamlTool? {
    guard let ws = WorkspaceData.load(),
          let tools = ws.data["tools"] as? [String: Any],
          let spec = tools["scale"] as? [String: Any] else { return nil }
    return YamlTool.fromWorkspaceTool(spec)
}

private func makeCtx(model: Model) -> ToolContext {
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

@Test func anAltClickWithScaleHandsOverItsOptionsDialog() throws {
    for alt in [false, true] {
        let tool = try #require(scaleTool())
        let model = Model(document: Document(layers: [Layer(name: "L", children: [])],
                                             selectedLayer: 0, selection: []))
        let ctx = makeCtx(model: model)
        tool.activate(ctx)
        tool.onPress(ctx, x: 80, y: 80, shift: false, alt: alt)
        tool.onRelease(ctx, x: 80, y: 80, shift: false, alt: alt)
        let opened = tool.takeOpenedDialog()
        if alt {
            #expect(opened?.id == "scale_options", "Alt opens the options")
            #expect(tool.takeOpenedDialog() == nil, "handed over once, closed in the tool")
        } else {
            #expect(opened == nil, "the control: no Alt, no dialog")
        }
    }
}

// The host half: the handed-over dialog opens in the MODEL's store, and a
// param resolved in the tool's scope arrives as itself (Artboard Options
// passes `artboard_id`).
@Test func aHandedOverDialogOpensInTheModelsStore() throws {
    let model = Model(document: Document(layers: [Layer(name: "L", children: [])],
                                         selectedLayer: 0, selection: []))
    #expect(model.stateStore.getDialogId() == nil, "the control: nothing open")
    #expect(openToolDialog((id: "scale_options", params: [:]), model: model))
    #expect(model.stateStore.getDialogId() == "scale_options")
    #expect(toolParamLiteral("ab12") == "'ab12'")
    #expect(toolParamLiteral("it's") == nil, "a quote cannot be escaped")
    #expect(toolParamLiteral(3.5 as NSNumber) == "3.5")
    #expect(toolParamLiteral(true as NSNumber) == "true")
    #expect(toolParamLiteral([1]) == nil)
}

// Bug 17: an Alt+click hands the options dialog the clicked point, and the
// dialog works about it; opened from the toolbar it has none and works about
// the middle of the selection, whatever the tool's own point is. Rust
// `an_alt_click_gives_the_transform_dialog_its_point`,
// `transform_dialogs_work_about_the_point_they_are_given`.
@Test func aTransformDialogWorksAboutThePointItWasOpenedFor() throws {
    let ws = try #require(WorkspaceData.load())
    let tools = try #require(ws.data["tools"] as? [String: Any])
    for id in ["scale", "rotate", "shear"] {
        for alt in [false, true] {
            let spec = try #require(tools[id] as? [String: Any])
            let tool = try #require(YamlTool.fromWorkspaceTool(spec))
            let rect = Element.rect(Rect(x: 0, y: 0, width: 40, height: 20, fill: Fill(color: .black)))
            let model = Model(document: Document(layers: [Layer(name: "L", children: [rect])],
                                                 selectedLayer: 0, selection: [ElementSelection.all([0, 0])]))
            let ctx = makeCtx(model: model)
            tool.activate(ctx)
            tool.onPress(ctx, x: 300, y: 200, shift: false, alt: alt)
            tool.onRelease(ctx, x: 300, y: 200, shift: false, alt: alt)
            handOffToolEvent(tool, model: model)
            #expect((model.stateStore.getDialogId() == "\(id)_options") == alt, "\(id) alt=\(alt)")
            if !alt { #expect(openToolDialog((id: "\(id)_options", params: [:]), model: model)) }

            var params = model.stateStore.getDialogState()
            if id == "scale" { params["uniform"] = true; params["uniform_pct"] = 200.0 } else { params["angle"] = 30.0 }
            if id == "shear" { params["axis"] = "horizontal"; params["axis_angle"] = 0.0 }
            params["copy"] = false
            model.stateStore.set("transform_reference_point", [1.0, 2.0])
            let effects = try #require((ws.actions()["\(id)_options_confirm"] as? [String: Any])?["effects"] as? [Any])
            runEffects(effects.compactMap { $0 as? [String: Any] }, ctx: ["param": params], store: model.stateStore,
                       actions: ws.actions(), dialogs: ws.data["dialogs"] as? [String: Any],
                       platformEffects: buildYamlToolEffects(model: model), model: model)
            let op = try #require(model.journal.last?.ops.last, "\(id): OK journals")
            let at = ["rx", "ry"].map { (op.params[$0] as? NSNumber)?.doubleValue }
            #expect(at == (alt ? [300, 200] : [20, 10]), "\(id) alt=\(alt): \(at)")
        }
    }
}
