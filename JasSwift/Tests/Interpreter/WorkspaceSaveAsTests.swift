import Testing
@testable import JasLib

/// Row 729: Save Workspace As warns when overwriting a saved workspace and
/// refuses trimmed, case-insensitive "Workspace" (and whitespace-only names).
private func findWidget(_ node: [String: Any], id: String) -> [String: Any]? {
    if (node["id"] as? String) == id { return node }
    for child in (node["children"] as? [[String: Any]]) ?? [] {
        if let found = findWidget(child, id: id) { return found }
    }
    return nil
}

@Test func workspaceSaveAsOverwriteWarningAndReservedName() throws {
    let ws = try #require(WorkspaceData.load())
    let dlg = try #require(ws.dialog("workspace_save_as"))
    let content = try #require(dlg["content"] as? [String: Any])

    let resWarn = try #require(findWidget(content, id: "ws_name_warning"))
    let ovwWarn = try #require(findWidget(content, id: "ws_overwrite_warning"))
    let saveBtn = try #require(findWidget(content, id: "ws_save"))

    let resExpr = try #require((resWarn["bind"] as? [String: Any])?["visible"] as? String)
    let ovwExpr = try #require((ovwWarn["bind"] as? [String: Any])?["visible"] as? String)
    let disExpr = try #require((saveBtn["bind"] as? [String: Any])?["disabled"] as? String)
    let lblExpr = try #require((saveBtn["bind"] as? [String: Any])?["label"] as? String)

    let saved = ["Pale", "Editorial"]

    for empty in ["", "   ", "\t\n "] {
        let ctx: [String: Any] = ["dialog": ["name": empty], "workspace": ["saved_layouts": saved]]
        #expect(!evaluate(resExpr, context: ctx).toBool())
        #expect(!evaluate(ovwExpr, context: ctx).toBool())
        #expect(evaluate(disExpr, context: ctx).toBool())
        #expect(evaluate(lblExpr, context: ctx) == .string("Save"))
    }

    for reserved in ["Workspace", " Workspace ", "workspace", "  wOrKsPaCe\t", "WORKSPACE"] {
        let ctx: [String: Any] = [
            "dialog": ["name": reserved],
            "workspace": ["saved_layouts": ["Workspace"] + saved],
        ]
        #expect(evaluate(resExpr, context: ctx).toBool())
        #expect(!evaluate(ovwExpr, context: ctx).toBool())
        #expect(evaluate(disExpr, context: ctx).toBool())
        #expect(evaluate(lblExpr, context: ctx) == .string("Save"))
    }

    for existing in ["Pale", " Pale ", "\tEditorial "] {
        let ctx: [String: Any] = ["dialog": ["name": existing], "workspace": ["saved_layouts": saved]]
        #expect(!evaluate(resExpr, context: ctx).toBool())
        #expect(evaluate(ovwExpr, context: ctx).toBool())
        #expect(!evaluate(disExpr, context: ctx).toBool())
        #expect(evaluate(lblExpr, context: ctx) == .string("Overwrite"))
    }

    let ctxNew: [String: Any] = ["dialog": ["name": "Studio"], "workspace": ["saved_layouts": saved]]
    #expect(!evaluate(resExpr, context: ctxNew).toBool())
    #expect(!evaluate(ovwExpr, context: ctxNew).toBool())
    #expect(!evaluate(disExpr, context: ctxNew).toBool())
    #expect(evaluate(lblExpr, context: ctxNew) == .string("Save"))
}

@Test @MainActor func workspaceStateSaveLayoutAsRefusesReservedAndTrims() {
    let wsDoc = WorkspaceState()
    wsDoc.saveLayoutAs("Pale")
    #expect(wsDoc.appConfig.activeLayout == "Pale")
    for bad in ["Workspace", " Workspace ", "workspace", "  WORKSPACE\t", "   ", ""] {
        wsDoc.saveLayoutAs(bad)
        #expect(wsDoc.appConfig.activeLayout == "Pale", "bad name \(bad) must not overwrite active layout")
    }
    wsDoc.saveLayoutAs(" Studio ")
    #expect(wsDoc.appConfig.activeLayout == "Studio")
    #expect(wsDoc.appConfig.savedLayouts.contains("Studio"))
    #expect(!wsDoc.appConfig.savedLayouts.contains(" Studio "))
}

/// It opens with the name of the saved layout in use, and empty when there is none.
@Test func theDialogProposesTheNameOfTheLayoutInUse() throws {
    for (active, name) in [("Studio", "Studio"), ("", "")] {
        let open = try #require(openYamlDialogWithOuter(dialogId: "workspace_save_as", params: [:], liveState: [:],
                                                        outerScope: ["workspace": ["active_layout_name": active]]))
        #expect(open.state["name"] as? String == name)
    }
}
