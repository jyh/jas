import Foundation
import Testing
@testable import JasLib

// MARK: - Set effect

@Test func setEffect() {
    let store = StateStore(defaults: ["x": 0])
    runEffects([["set": ["x": "5"]]], ctx: [:], store: store)
    #expect(store.get("x") as? Int == 5)
}

@Test func setStringValue() {
    let store = StateStore(defaults: ["name": ""])
    runEffects([["set": ["name": "\"hello\""]]], ctx: [:], store: store)
    #expect(store.get("name") as? String == "hello")
}

@Test func setFromExpression() {
    let store = StateStore(defaults: ["a": 10, "b": 0])
    runEffects([["set": ["b": "state.a"]]], ctx: [:], store: store)
    #expect(store.get("b") as? Int == 10)
}

// MARK: - Toggle effect

@Test func toggleTrueToFalse() {
    let store = StateStore(defaults: ["flag": true])
    runEffects([["toggle": "flag"]], ctx: [:], store: store)
    #expect(store.get("flag") as? Bool == false)
}

@Test func toggleFalseToTrue() {
    let store = StateStore(defaults: ["flag": false])
    runEffects([["toggle": "flag"]], ctx: [:], store: store)
    #expect(store.get("flag") as? Bool == true)
}

// MARK: - Swap effect

@Test func swapEffect() {
    let store = StateStore(defaults: ["a": "#ff0000", "b": "#00ff00"])
    runEffects([["swap": ["a", "b"]]], ctx: [:], store: store)
    #expect(store.get("a") as? String == "#00ff00")
    #expect(store.get("b") as? String == "#ff0000")
}

// MARK: - Increment / Decrement

@Test func incrementEffect() {
    let store = StateStore(defaults: ["count": 5])
    runEffects([["increment": ["key": "count", "by": 3]]], ctx: [:], store: store)
    #expect(store.get("count") as? Double == 8.0)
}

@Test func decrementEffect() {
    let store = StateStore(defaults: ["count": 5])
    runEffects([["decrement": ["key": "count", "by": 2]]], ctx: [:], store: store)
    #expect(store.get("count") as? Double == 3.0)
}

// MARK: - If effect

@Test func ifTrueBranch() {
    let store = StateStore(defaults: ["flag": true, "result": ""])
    runEffects([["if": [
        "condition": "state.flag",
        "then": [["set": ["result": "\"yes\""]]],
        "else": [["set": ["result": "\"no\""]]],
    ] as [String: Any]]], ctx: [:], store: store)
    #expect(store.get("result") as? String == "yes")
}

@Test func ifFalseBranch() {
    let store = StateStore(defaults: ["flag": false, "result": ""])
    runEffects([["if": [
        "condition": "state.flag",
        "then": [["set": ["result": "\"yes\""]]],
        "else": [["set": ["result": "\"no\""]]],
    ] as [String: Any]]], ctx: [:], store: store)
    #expect(store.get("result") as? String == "no")
}

// MARK: - Dispatch effect

@Test func dispatchEffect() {
    let store = StateStore(defaults: ["x": 0])
    let actions: [String: Any] = [
        "set_x_to_42": ["effects": [["set": ["x": "42"]]]]
    ]
    runEffects([["dispatch": "set_x_to_42"]], ctx: [:], store: store, actions: actions)
    #expect(store.get("x") as? Int == 42)
}

/// `params: {target: artboard}` means the STRING "artboard": a bare identifier
/// that evaluates to null is its own name. A null from a PATH stays null, a
/// path that resolves keeps its value, and a YAML literal is that value.
/// Mirrors Rust `a_dispatch_param_that_is_a_bare_identifier_is_its_own_name`
/// and the reference's `_dispatch_param`. Swift fell back to the raw string for
/// ANY null, so `state.zz_absent` dispatched as the text "state.zz_absent".
@Test func aDispatchParamThatIsABareIdentifierIsItsOwnName() {
    let store = StateStore(defaults: ["five": 5])
    let actions: [String: Any] = [
        "zz_take": ["effects": [["set": [
            "got": "param.target", "dotted": "param.dotted",
            "known": "param.known", "flag": "param.flag",
        ]]]]
    ]
    runEffects([["dispatch": ["action": "zz_take", "params": [
        "target": "artboard",
        "dotted": "state.zz_absent",
        "known": "state.five",
        "flag": true,
    ] as [String: Any]] as [String: Any]]], ctx: [:], store: store, actions: actions)
    #expect(store.get("got") as? String == "artboard")
    let dotted = store.get("dotted")
    #expect(dotted == nil || dotted is NSNull, "a null from a path stays null, got \(String(describing: dotted))")
    #expect(store.get("known") as? Int == 5)
    #expect(store.get("flag") as? Bool == true)
}

// MARK: - Sequential effects

@Test func sequentialEffects() {
    let store = StateStore(defaults: ["a": 0, "b": 0])
    runEffects([
        ["set": ["a": "10"]],
        ["set": ["b": "state.a"]],
    ], ctx: [:], store: store)
    #expect(store.get("a") as? Int == 10)
    #expect(store.get("b") as? Int == 10)
}

// MARK: - Open dialog

@Test func openDialogSetsDefaults() {
    let store = StateStore()
    let dialogs: [String: Any] = [
        "simple": [
            "summary": "Simple",
            "state": ["name": ["type": "string", "default": ""]],
            "content": ["type": "container"],
        ] as [String: Any]
    ]
    runEffects(
        [["open_dialog": ["id": "simple"]]],
        ctx: [:], store: store, dialogs: dialogs
    )
    #expect(store.getDialogId() == "simple")
    #expect(store.getDialog("name") as? String == "")
}

@Test func openDialogWithParamsAndInit() {
    let store = StateStore(defaults: ["fill_color": "#00ff00", "stroke_color": "#0000ff"])
    let dialogs: [String: Any] = [
        "picker": [
            "summary": "Pick",
            "params": ["target": ["type": "enum", "values": ["fill", "stroke"]]],
            "state": [
                "h": ["type": "number", "default": 0],
                "color": ["type": "color", "default": "#ffffff"],
            ] as [String: Any],
            "init": [
                "color": "if param.target == \"fill\" then state.fill_color else state.stroke_color",
                "h": "hsb_h(dialog.color)",
            ] as [String: Any],
            "content": ["type": "container"],
        ] as [String: Any]
    ]
    runEffects(
        [["open_dialog": ["id": "picker", "params": ["target": "\"fill\""]]]],
        ctx: [:], store: store, dialogs: dialogs
    )
    #expect(store.getDialogId() == "picker")
    #expect(store.getDialog("color") as? String == "#00ff00")
    // hsb_h("#00ff00") = 120
    #expect(store.getDialog("h") as? Int == 120)
}

// MARK: - Close dialog

@Test func closeDialogClearsState() {
    let store = StateStore()
    store.initDialog("test", defaults: ["x": 1], params: ["p": "v"])
    runEffects([["close_dialog": nil as Any? as Any]], ctx: [:], store: store)
    #expect(store.getDialogId() == nil)
    #expect(store.getDialog("x") == nil)
}

// MARK: - Preview snapshot/restore (Phase 0)

@Test func openDialogCapturesPreviewSnapshot() {
    let store = StateStore(defaults: ["left_indent": 12, "right_indent": 0])
    let dialogs: [String: Any] = [
        "para_indent": [
            "summary": "Indents",
            "state": [
                "left": ["type": "number", "default": 0],
                "right": ["type": "number", "default": 0],
            ] as [String: Any],
            "preview_targets": [
                "left": "left_indent",
                "right": "right_indent",
            ] as [String: Any],
            "content": ["type": "container"],
        ] as [String: Any]
    ]
    runEffects([["open_dialog": ["id": "para_indent"]]],
               ctx: [:], store: store, dialogs: dialogs)
    let snap = store.getDialogSnapshot()
    #expect(snap?["left_indent"] as? Int == 12)
    #expect(snap?["right_indent"] as? Int == 0)
}

@Test func openDialogWithoutPreviewTargetsNoSnapshot() {
    let store = StateStore()
    let dialogs: [String: Any] = [
        "plain": [
            "summary": "Plain",
            "state": ["name": ["type": "string", "default": ""]],
            "content": ["type": "container"],
        ] as [String: Any]
    ]
    runEffects([["open_dialog": ["id": "plain"]]],
               ctx: [:], store: store, dialogs: dialogs)
    #expect(!store.hasDialogSnapshot())
}

@Test func closeDialogRestoresFromSnapshot() {
    let store = StateStore(defaults: ["left_indent": 12])
    let dialogs: [String: Any] = [
        "para_indent": [
            "summary": "Indents",
            "state": ["left": ["type": "number", "default": 0]],
            "preview_targets": ["left": "left_indent"],
            "content": ["type": "container"],
        ] as [String: Any]
    ]
    runEffects([["open_dialog": ["id": "para_indent"]]],
               ctx: [:], store: store, dialogs: dialogs)
    // Simulate Preview live-applying an edit
    store.set("left_indent", 99)
    // Cancel restores
    runEffects([["close_dialog": nil as Any? as Any]], ctx: [:], store: store)
    #expect(store.get("left_indent") as? Int == 12)
    #expect(store.getDialogId() == nil)
    #expect(!store.hasDialogSnapshot())
}

@Test func clearDialogSnapshotPreventsRestore() {
    let store = StateStore(defaults: ["left_indent": 12])
    let dialogs: [String: Any] = [
        "para_indent": [
            "summary": "Indents",
            "state": ["left": ["type": "number", "default": 0]],
            "preview_targets": ["left": "left_indent"],
            "content": ["type": "container"],
        ] as [String: Any]
    ]
    runEffects([["open_dialog": ["id": "para_indent"]]],
               ctx: [:], store: store, dialogs: dialogs)
    store.set("left_indent", 99)
    // OK action equivalent: clear snapshot, then close
    runEffects([
        ["clear_dialog_snapshot": nil as Any? as Any],
        ["close_dialog": nil as Any? as Any],
    ], ctx: [:], store: store)
    #expect(store.get("left_indent") as? Int == 99)
    #expect(store.getDialogId() == nil)
}

// MARK: - Phase 3: let and foreach effects

@Test func letBindsForSubsequentEffect() {
    let store = StateStore(defaults: ["x": 0])
    runEffects([
        ["let": ["n": "5"]],
        ["set": ["x": "n"]],
    ], ctx: [:], store: store)
    #expect(store.get("x") as? Int == 5)
}

@Test func letShadowsOuterScope() {
    let store = StateStore(defaults: ["x": 0])
    runEffects([
        ["let": ["v": "1"]],
        ["let": ["v": "2"]],
        ["set": ["x": "v"]],
    ], ctx: [:], store: store)
    #expect(store.get("x") as? Int == 2)
}

@Test func foreachIteratesOverList() {
    let store = StateStore(defaults: ["sum": 0])
    runEffects([
        ["foreach": ["source": "[1, 2, 3]", "as": "n"],
         "do": [["set": ["sum": "state.sum + n"]]]],
    ], ctx: [:], store: store)
    #expect(store.get("sum") as? Int == 6)
}

@Test func foreachEmptyListDoesNothing() {
    let store = StateStore(defaults: ["touched": false])
    runEffects([
        ["foreach": ["source": "[]", "as": "x"],
         "do": [["set": ["touched": "true"]]]],
    ], ctx: [:], store: store)
    #expect(store.get("touched") as? Bool == false)
}

// MARK: - Pop effect

@Test func popPanelRemovesLast() {
    let store = StateStore()
    store.initPanel("layers", defaults: ["isolation_stack": [["id": "a"], ["id": "b"]] as [[String: String]]])
    store.setActivePanel("layers")
    runEffects([["pop": "panel.isolation_stack"]], ctx: [:], store: store)
    let result = store.getPanel("layers", "isolation_stack") as? [[String: String]]
    #expect(result?.count == 1)
    #expect(result?.first?["id"] == "a")
}

@Test func popPanelEmptyIsNoop() {
    let store = StateStore()
    store.initPanel("layers", defaults: ["isolation_stack": [] as [Any]])
    store.setActivePanel("layers")
    runEffects([["pop": "panel.isolation_stack"]], ctx: [:], store: store)
    let result = store.getPanel("layers", "isolation_stack") as? [Any]
    #expect(result?.count == 0)
}

@Test func popGlobalList() {
    let store = StateStore(defaults: ["my_stack": [1, 2, 3] as [Int]])
    runEffects([["pop": "my_stack"]], ctx: [:], store: store)
    let result = store.get("my_stack") as? [Int]
    #expect(result == [1, 2])
}

// MARK: - Dialog + global effects

@Test func setFromDialogState() {
    let store = StateStore(defaults: ["fill_color": nil as Any? as Any])
    let dialogs: [String: Any] = [
        "picker": [
            "summary": "Pick",
            "state": ["color": ["type": "color", "default": "#aabbcc"]],
            "content": ["type": "container"],
        ] as [String: Any]
    ]
    runEffects([["open_dialog": ["id": "picker"]]], ctx: [:], store: store, dialogs: dialogs)
    #expect(store.getDialog("color") as? String == "#aabbcc")
    runEffects([["set": ["fill_color": "dialog.color"]]], ctx: [:], store: store)
    #expect(store.get("fill_color") as? String == "#aabbcc")
}

// MARK: - notify_panel_state_changed hook

@Test func setPanelStateFiresNotifyHook() {
    let store = StateStore()
    store.initPanel("character_panel_content", defaults: ["font_family": "sans-serif"])
    // The hook payload names the panel AND the field written: the Stroke
    // panel's apply is field-scoped, so a write must be attributed to the
    // key it actually wrote.
    var notified: [String] = []
    var fields: [String?] = []
    let hook: PlatformEffect = { payload, _, _ in
        if let (pid, field) = parseNotifyPayload(payload) {
            notified.append(pid)
            fields.append(field)
        }
        return nil
    }
    // set_panel_state names the panel by its short kind ("character");
    // runEffects resolves it to the content id "character_panel_content"
    // (the bucket panel.<key> reads from), matching how real YAML
    // actions in workspace.json name panels (swatches, stroke, ...).
    runEffects(
        [["set_panel_state": ["key": "font_family", "value": "\"Arial\"", "panel": "character"]]],
        ctx: [:], store: store,
        platformEffects: ["notify_panel_state_changed": hook]
    )
    #expect(store.getPanel("character_panel_content", "font_family") as? String == "Arial")
    #expect(notified == ["character_panel_content"])
    #expect(fields == ["font_family"])
}

@Test func setPanelXFiresNotifyHookForActivePanel() {
    let store = StateStore()
    // Spelled as the app spells it: the store canonicalises every panel id
    // to the content id at its boundary (`StateStore.panelContentId`), and
    // the hook is told the id the scope is actually keyed by — the same
    // answer the `panel: character` write above gets.
    store.initPanel("stroke_panel_content", defaults: ["cap": "butt"])
    store.setActivePanel("stroke_panel_content")
    var notified: [String] = []
    var fields: [String?] = []
    let hook: PlatformEffect = { payload, _, _ in
        if let (pid, field) = parseNotifyPayload(payload) {
            notified.append(pid)
            fields.append(field)
        }
        return nil
    }
    // Non-schema path: writes directly to the store keyed by "panel.cap".
    // The hook detects the `panel.` prefix and fires for the active panel.
    runEffects(
        [["set": ["panel.cap": "\"round\""]]],
        ctx: [:], store: store,
        platformEffects: ["notify_panel_state_changed": hook]
    )
    #expect(notified == ["stroke_panel_content"])
    #expect(fields == ["cap"], "the notify names the field it wrote")
}

@Test func notifyHookSilentWhenUnregistered() {
    let store = StateStore()
    store.initPanel("character_panel_content", defaults: ["font_family": "sans-serif"])
    // Should not crash or error when no hook is registered. Panel named
    // by short kind ("character") → content id "character_panel_content".
    runEffects(
        [["set_panel_state": ["key": "font_family", "value": "\"Arial\"", "panel": "character"]]],
        ctx: [:], store: store
    )
    #expect(store.getPanel("character_panel_content", "font_family") as? String == "Arial")
}

// set_panel_state follows `set:`'s rule (SET_EFFECT.md section 4): a STRING
// value is an expression and is evaluated; any other YAML value (bool,
// number, null, list, map) is stored as itself, and a list or map is not
// walked. Twin of Rust's `set_bare_literal_tests::
// set_panel_state_keeps_non_string_literal_and_evaluates_string` (G41, which
// gave the reference and Rust the rule), plus a list and a map: the Mac read
// those through `evalExpr`, which takes anything but a string or a number as
// the empty expression, so they stored null (STATUS-jas row 444; row 442 is
// the same defect in `set:`). The effects are parsed from JSON so each value
// has the type the app's YAML loader gives it (a bool is an NSNumber).
@Test func setPanelStateKeepsNonStringLiteralAndEvaluatesString() throws {
    let store = StateStore()
    store.initPanel("stroke_panel_content", defaults: [
        "profile_flipped": true, "active_flag": true, "count": 0, "expr_bool": false,
        "cleared": true, "list_value": "unset", "map_value": "unset",
    ])
    store.setActivePanel("stroke_panel_content")
    let json = """
    [{"set_panel_state": {"panel": "stroke", "key": "profile_flipped", "value": false}},
     {"set_panel_state": {"key": "active_flag", "value": false}},
     {"set_panel_state": {"panel": "stroke", "key": "count", "value": 3}},
     {"set_panel_state": {"panel": "stroke", "key": "expr_bool", "value": "true"}},
     {"set_panel_state": {"panel": "stroke", "key": "cleared", "value": null}},
     {"set_panel_state": {"panel": "stroke", "key": "list_value", "value": [1, "a", "1 + 1"]}},
     {"set_panel_state": {"panel": "stroke", "key": "map_value", "value": {"k": "v", "n": 2}}}]
    """
    let effects = try #require(try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [Any])
    runEffects(effects, ctx: [:], store: store)

    func text(_ key: String) -> String {
        let v: Any = store.getPanel("stroke_panel_content", key) ?? NSNull()
        guard let d = try? JSONSerialization.data(withJSONObject: v, options: [.sortedKeys, .fragmentsAllowed]),
              let t = String(data: d, encoding: .utf8) else { return "<unserialisable \(v)>" }
        return t
    }
    let want: [(String, String)] = [
        ("profile_flipped", "false"), ("active_flag", "false"), ("count", "3"), ("expr_bool", "true"),
        ("cleared", "null"), ("list_value", "[1,\"a\",\"1 + 1\"]"), ("map_value", "{\"k\":\"v\",\"n\":2}"),
    ]
    for (key, expected) in want {
        #expect(text(key) == expected, "set_panel_state \(key): the panel holds \(text(key)), want \(expected)")
    }
}

// MARK: - Scope-routed set targets (Phase 1 of Swift YAML tool runtime)

@Test func setRoutesToolScopedTarget() {
    let store = StateStore()
    runEffects(
        [["set": ["tool.selection.mode": "\"marquee\""]]],
        ctx: [:], store: store
    )
    #expect(store.getTool("selection", "mode") as? String == "marquee")
}

@Test func setStripsLeadingDollarFromTarget() {
    let store = StateStore()
    runEffects(
        [["set": ["$tool.selection.mode": "\"idle\""]]],
        ctx: [:], store: store
    )
    #expect(store.getTool("selection", "mode") as? String == "idle")
}

@Test func setRoutesStateScopedTarget() {
    let store = StateStore()
    runEffects(
        [["set": ["state.fill_color": "\"#ff0000\""]]],
        ctx: [:], store: store
    )
    #expect(store.get("fill_color") as? String == "#ff0000")
}

@Test func setBareKeyStaysGlobalState() {
    // Backward compat: existing callers pass bare keys like "x"
    // and expect them in global state, not in a tool scope.
    let store = StateStore()
    runEffects(
        [["set": ["x": "42"]]],
        ctx: [:], store: store
    )
    #expect(store.get("x") as? Int == 42)
    #expect(store.getToolScopes().isEmpty)
}

@Test func setPanelScopedTargetWritesToActivePanel() {
    let store = StateStore()
    store.initPanel("color", defaults: ["mode": "hsb"])
    store.setActivePanel("color")
    runEffects(
        [["set": ["panel.mode": "\"rgb\""]]],
        ctx: [:], store: store
    )
    #expect(store.getPanel("color", "mode") as? String == "rgb")
}

// MARK: - Dialog-scoped set targets (SCALE-DIALOG radio routing)

@Test func setRoutesDialogScopedTarget() {
    // A radio's on_check `set: { dialog.uniform: "false" }` must route
    // to the open dialog's scope — not a bogus global "dialog.uniform"
    // key. The on_check value is an EXPRESSION STRING ("false") that the
    // set-path evaluates to a bool, mirroring every other set value.
    let store = StateStore()
    store.initDialog("scale_options", defaults: ["uniform": true])
    runEffects(
        [["set": ["dialog.uniform": "false"]]],
        ctx: [:], store: store
    )
    #expect(store.getDialog("uniform") as? Bool == false)
    // Nothing leaked to the global state map under the scoped key.
    #expect(store.get("dialog.uniform") == nil)
}

@Test func setDialogScopedTargetEvaluatesTrueExpr() {
    // The companion radio writes the string "true"; the set-path
    // must evaluate it to a real bool, not the literal string "true".
    let store = StateStore()
    store.initDialog("scale_options", defaults: ["uniform": false])
    runEffects(
        [["set": ["dialog.uniform": "true"]]],
        ctx: [:], store: store
    )
    #expect(store.getDialog("uniform") as? Bool == true)
}

@Test func setDialogScopedTargetNoopWhenNoDialogOpen() {
    // set_dialog no-ops when no dialog is open, and these targets only
    // occur in dialog content — so a stray write must not crash or
    // pollute the global state map.
    let store = StateStore()
    runEffects(
        [["set": ["dialog.uniform": "true"]]],
        ctx: [:], store: store
    )
    #expect(store.getDialogId() == nil)
    #expect(store.get("dialog.uniform") == nil)
}

@Test func setDialogScopedTargetStringValue() {
    // The Shear options axis radios write quoted-string exprs
    // ('horizontal' / 'vertical'); the set-path evaluates the
    // expression to the bare string and stores it in dialog scope.
    let store = StateStore()
    store.initDialog("shear_options", defaults: ["axis": "horizontal"])
    runEffects(
        [["set": ["dialog.axis": "'vertical'"]]],
        ctx: [:], store: store
    )
    #expect(store.getDialog("axis") as? String == "vertical")
}

@Test func evalContextReadsToolScope() {
    // After writing to tool.sel.mode, the evaluator should resolve
    // `tool.sel.mode` through the scope built by evalContext().
    let store = StateStore()
    runEffects(
        [["set": ["tool.sel.mode": "\"drag\""]]],
        ctx: [:], store: store
    )
    let ctx = store.evalContext()
    let toolDict = ctx["tool"] as? [String: [String: Any]]
    #expect(toolDict?["sel"]?["mode"] as? String == "drag")
}

@Test func toolWriteThenExpressionRead() {
    // End-to-end: handler writes $tool.sel.mode, a later expression
    // reads it.
    let store = StateStore()
    runEffects(
        [["set": ["tool.sel.mode": "\"marquee\""]]],
        ctx: [:], store: store
    )
    let v = evaluate("tool.sel.mode == \"marquee\"", context: store.evalContext())
    if case .bool(let b) = v {
        #expect(b == true)
    } else {
        Issue.record("expected Value.bool, got \(v)")
    }
}

@Test func setRoutesMultipleScopesInOneEffect() {
    let store = StateStore()
    runEffects(
        [[
            "set": [
                "tool.sel.mode": "\"idle\"",
                "state.fill_color": "\"#000000\"",
                "recent_count": "5",
            ]
        ]],
        ctx: [:], store: store
    )
    #expect(store.getTool("sel", "mode") as? String == "idle")
    #expect(store.get("fill_color") as? String == "#000000")
    #expect(store.get("recent_count") as? Int == 5)
}

// MARK: - StateStore tool-scope API

@Test func initToolSeedsDefaults() {
    let store = StateStore()
    store.initTool("pen", defaults: ["mode": "idle", "count": 0])
    #expect(store.getTool("pen", "mode") as? String == "idle")
    #expect(store.getTool("pen", "count") as? Int == 0)
}

@Test func setToolAutoCreatesNamespace() {
    // Callers that haven't run initTool still get their write
    // accepted — matches Rust's set_tool behavior.
    let store = StateStore()
    store.setTool("fresh_tool", "value", 42)
    #expect(store.getTool("fresh_tool", "value") as? Int == 42)
}

@Test func destroyToolRemovesScope() {
    let store = StateStore()
    store.setTool("pen", "x", 1)
    store.destroyTool("pen")
    #expect(store.getTool("pen", "x") == nil)
    #expect(store.hasTool("pen") == false)
}
