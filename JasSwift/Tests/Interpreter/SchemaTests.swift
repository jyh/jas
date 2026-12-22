import Testing
import Foundation
@testable import JasLib

// MARK: - coerceValue: bool

@Test func coerceBoolFromBool() {
    let entry = getSchemaEntry("fill_on_top")!
    let (val, err) = coerceValue(true, entry: entry)
    #expect(val as? Bool == true)
    #expect(err == nil)
}

@Test func coerceBoolFromString() {
    let entry = getSchemaEntry("fill_on_top")!
    let (t, _) = coerceValue("true", entry: entry)
    let (f, _) = coerceValue("false", entry: entry)
    #expect(t as? Bool == true)
    #expect(f as? Bool == false)
}

@Test func coerceBoolRejectsInvalid() {
    let entry = getSchemaEntry("fill_on_top")!
    let (_, err1) = coerceValue("yes", entry: entry)
    let (_, err2) = coerceValue(1, entry: entry)
    #expect(err1 == "type_mismatch")
    #expect(err2 == "type_mismatch")
}

// MARK: - coerceValue: number

@Test func coerceNumberFromDouble() {
    let entry = getSchemaEntry("stroke_width")!
    let (val, err) = coerceValue(3.5, entry: entry)
    #expect(val as? Double == 3.5)
    #expect(err == nil)
}

@Test func coerceNumberFromInt() {
    let entry = getSchemaEntry("stroke_width")!
    let (val, err) = coerceValue(2, entry: entry)
    #expect(val as? Double == 2.0)
    #expect(err == nil)
}

@Test func coerceNumberFromNumericString() {
    let entry = getSchemaEntry("stroke_width")!
    let (val, err) = coerceValue("2.5", entry: entry)
    #expect(val as? Double == 2.5)
    #expect(err == nil)
}

/// The strings a number-typed field REFUSES: the live reference accepts a string
/// for `type: number` only if it matches `_NUMBER_STR_RE` (`^-?\d+(\.\d+)?$`,
/// `workspace_interpreter/schema.py`). This port has always applied that
/// grammar; the pair that applies it moved to `WidgetCommit.swift` as
/// `numericStringValue` so the `number_input` widget could share it, and this
/// pins that the move did not widen it. jas_dioxus used a bare
/// `str::parse::<f64>` here and now calls the same rule.
@Test func coerceNumberRejectsStringsTheReferenceRejects() {
    let entry = getSchemaEntry("stroke_width")!
    for s in ["1e10", "+5", ".5", "12.", " 12 ", "inf", "NaN", "0x1p3", "1,5", "--5", ""] {
        let (_, err) = coerceValue(s, entry: entry)
        #expect(err == "type_mismatch", "coerceValue should reject \(s.debugDescription)")
    }
}

@Test func coerceNumberAcceptsTheReferenceGrammar() {
    let entry = getSchemaEntry("stroke_width")!
    for (s, want) in [("12", 12.0), ("12.50", 12.5), ("-2.25", -2.25), ("0", 0.0)] {
        let (val, err) = coerceValue(s, entry: entry)
        #expect(err == nil, "coerceValue should accept \(s.debugDescription)")
        #expect(val as? Double == want, "coerceValue(\(s.debugDescription))")
    }
}

@Test func coerceNumberRejectsBool() {
    let entry = getSchemaEntry("stroke_width")!
    let (_, err) = coerceValue(true, entry: entry)
    #expect(err == "type_mismatch")
}

/// Row 675 (Item 36a): JSONSerialization boxes JSON `0`/`1`/`1.0` as `__NSCFNumber`
/// that answers `is Bool == true` and bridges to `as? Bool`. `.number` must accept
/// JSON 0/1/1.0 (never reject them as bools) and reject JSON true/false; `.bool`
/// must accept JSON true/false and reject JSON 0/1/1.0; native Swift values match.
@Test func coerceJsonZeroAndOneAndBool() throws {
    let raw = #"{"z":0,"o":1,"of":1.0,"t":true,"f":false}"#.data(using: .utf8)!
    let obj = try #require(try JSONSerialization.jsonObject(with: raw) as? [String: Any])
    let numEntry = try #require(getSchemaEntry("stroke_width"))
    let boolEntry = try #require(getSchemaEntry("fill_on_top"))

    for (k, want) in [("z", 0.0), ("o", 1.0), ("of", 1.0)] {
        let (v, err) = coerceValue(obj[k], entry: numEntry)
        #expect(err == nil, "JSON \(k) must be accepted by .number (got \(String(describing: err)))")
        #expect(v as? Double == want, "JSON \(k) coerced value")
        let (_, bErr) = coerceValue(obj[k], entry: boolEntry)
        #expect(bErr == "type_mismatch", "JSON \(k) must be rejected by .bool")
    }
    for (k, want) in [("t", true), ("f", false)] {
        let (v, err) = coerceValue(obj[k], entry: boolEntry)
        #expect(err == nil, "JSON \(k) must be accepted by .bool")
        #expect(v as? Bool == want, "JSON \(k) coerced value")
        let (_, nErr) = coerceValue(obj[k], entry: numEntry)
        #expect(nErr == "type_mismatch", "JSON \(k) must be rejected by .number")
    }
    // Native Swift values must keep working identically.
    #expect(coerceValue(0, entry: numEntry).1 == nil)
    #expect(coerceValue(1, entry: numEntry).1 == nil)
    #expect(coerceValue(1.0, entry: numEntry).1 == nil)
    #expect(coerceValue(0, entry: boolEntry).1 == "type_mismatch")
    #expect(coerceValue(1, entry: boolEntry).1 == "type_mismatch")
    #expect(coerceValue(true, entry: numEntry).1 == "type_mismatch")
    #expect(coerceValue(true, entry: boolEntry).0 as? Bool == true)
}

// MARK: - coerceValue: color

@Test func coerceColorValidHex() {
    let entry = getSchemaEntry("fill_color")!
    let (val, err) = coerceValue("#ff0000", entry: entry)
    #expect(val as? String == "#ff0000")
    #expect(err == nil)
}

@Test func coerceColorNullNullable() {
    let entry = getSchemaEntry("fill_color")!
    let (val, err) = coerceValue(nil, entry: entry)
    #expect(val == nil)
    #expect(err == nil)
}

@Test func coerceColorRejectsInvalidHex() {
    let entry = getSchemaEntry("fill_color")!
    let (_, err1) = coerceValue("red", entry: entry)
    let (_, err2) = coerceValue("#gg0000", entry: entry)
    #expect(err1 == "type_mismatch")
    #expect(err2 == "type_mismatch")
}

// MARK: - coerceValue: enum

@Test func coerceEnumValid() {
    let entry = getSchemaEntry("stroke_cap")!
    let (val, err) = coerceValue("round", entry: entry)
    #expect(val as? String == "round")
    #expect(err == nil)
}

@Test func coerceEnumInvalid() {
    let entry = getSchemaEntry("stroke_cap")!
    let (_, err) = coerceValue("triangle", entry: entry)
    #expect(err == "enum_value_not_in_values")
}

// MARK: - coerceValue: null on non-nullable

@Test func nullOnNonNullableIsError() {
    let entry = getSchemaEntry("stroke_width")!
    let (_, err) = coerceValue(nil, entry: entry)
    #expect(err == "null_on_non_nullable")
}

// MARK: - writable flag

@Test func dragPaneIsNotWritable() {
    let entry = getSchemaEntry("_drag_pane")!
    #expect(!entry.writable)
}

@Test func fillColorIsWritable() {
    let entry = getSchemaEntry("fill_color")!
    #expect(entry.writable)
}

// MARK: - unknown key

@Test func unknownKeyReturnsNil() {
    #expect(getSchemaEntry("nonexistent_field") == nil)
}

// MARK: - applySetSchemadriven

private func makeStore(_ initial: [String: Any] = [:]) -> StateStore {
    StateStore(defaults: initial)
}

@Test func applySetSchemadrivenValidKey() {
    let store = makeStore()
    var diags: [Diagnostic] = []
    applySetSchemadriven(["fill_on_top": true], store: store, diagnostics: &diags)
    #expect(store.get("fill_on_top") as? Bool == true)
    #expect(diags.isEmpty)
}

@Test func applySetSchemadrivenUnknownKeyWarning() {
    let store = makeStore()
    var diags: [Diagnostic] = []
    applySetSchemadriven(["unknown_xyz": "val"], store: store, diagnostics: &diags)
    #expect(diags.count == 1)
    #expect(diags[0].level == "warning")
    #expect(diags[0].reason == "unknown_key")
}

@Test func applySetSchemadrivenNonWritableWarning() {
    let store = makeStore()
    var diags: [Diagnostic] = []
    applySetSchemadriven(["_drag_pane": "left"], store: store, diagnostics: &diags)
    #expect(diags.count == 1)
    #expect(diags[0].level == "warning")
    #expect(diags[0].reason == "field_not_writable")
}

@Test func applySetSchemadrivenTypeMismatchError() {
    let store = makeStore()
    var diags: [Diagnostic] = []
    applySetSchemadriven(["stroke_width": "not-a-number"], store: store, diagnostics: &diags)
    #expect(diags.count == 1)
    #expect(diags[0].level == "error")
    #expect(diags[0].reason == "type_mismatch")
}

@Test func applySetSchemadrivenBatchSemanticsPartialSuccess() {
    let store = makeStore(["fill_on_top": false])
    var diags: [Diagnostic] = []
    // One valid, one invalid — valid should apply, invalid should not
    applySetSchemadriven(
        ["fill_on_top": true, "stroke_width": "bad"],
        store: store,
        diagnostics: &diags
    )
    #expect(store.get("fill_on_top") as? Bool == true)
    #expect(diags.count == 1)
    #expect(diags[0].key == "stroke_width")
}

/// A panel's own field is checked by the panel's own declaration, whichever of
/// its two names the panel goes by: the store holds the active one's content id.
@Test func aPanelsFieldIsCheckedByItsPanelsDeclaration() {
    for active in ["brushes", "brushes_panel_content"] {
        let store = makeStore()
        store.initPanel("brushes", defaults: ["view_mode": "thumbnail"])
        store.setActivePanel(active)
        var diags: [Diagnostic] = []
        applySetSchemadriven(["panel.view_mode": "list"], store: store, diagnostics: &diags, activePanel: active)
        #expect(diags.isEmpty && store.getPanel("brushes", "view_mode") as? String == "list", "\(active): \(diags)")
        applySetSchemadriven(["panel.view_mode": "sideways"], store: store, diagnostics: &diags, activePanel: active)
        #expect(diags.map(\.reason) == ["enum_value_not_in_values"], "\(active)")
        #expect(store.getPanel("brushes", "view_mode") as? String == "list", "\(active): refused, so unchanged")
    }
}

// MARK: - Bundle-driven state schema (every state.yaml key & enum)

@Test func everyDeclaredStateKeyAndEnumResolvesFromBundle() throws {
    let ws = try #require(WorkspaceData.load(), "workspace bundle must load")
    let defs = try #require(ws.data["state"] as? [String: Any], "bundle has state definitions")
    #expect(defs.count > 100, "expected > 100 declared state keys, got \(defs.count)")

    var enumCount = 0
    for (key, rawDef) in defs.sorted(by: { $0.key < $1.key }) {
        guard let def = rawDef as? [String: Any] else { continue }
        let entry = getSchemaEntry(key)
        #expect(entry != nil, "declared state.yaml key \(key) returned nil from getSchemaEntry")
        guard let entry else { continue }

        let writable = (def["writable"] as? Bool) ?? true
        #expect(entry.writable == writable, "writable mismatch for \(key)")
        let nullable = (def["nullable"] as? Bool) ?? false
        #expect(entry.nullable == nullable, "nullable mismatch for \(key)")

        if (def["type"] as? String) == "enum" {
            enumCount += 1
            let values = (def["values"] as? [Any])?.compactMap { $0 as? String } ?? []
            #expect(!values.isEmpty, "enum key \(key) has no string values")
            for v in values {
                let (coerced, err) = coerceValue(v, entry: entry)
                #expect(err == nil, "enum key \(key) should accept spec value \(v)")
                #expect(coerced as? String == v)
            }
            let (_, badErr) = coerceValue("__not_a_spec_enum_value__", entry: entry)
            #expect(badErr == "enum_value_not_in_values",
                    "enum key \(key) must reject values outside its spec enum")
            let (_, nullErr) = coerceValue(nil, entry: entry)
            if nullable {
                #expect(nullErr == nil, "nullable enum key \(key) should accept nil")
            } else {
                #expect(nullErr == "null_on_non_nullable",
                        "non-nullable enum key \(key) must reject nil")
            }
        }
    }
    #expect(enumCount >= 13, "expected at least 13 spec enum keys, got \(enumCount)")

    // Gradient panel enum keys written via set: { gradient_type: ..., gradient_method: ..., gradient_stroke_sub_mode: ... }
    let gradPanel = try #require(ws.panel("gradient_panel_content"))
    let gradState = try #require(gradPanel["state"] as? [String: Any])
    for (globalKey, panelField) in [
        ("gradient_type", "type"),
        ("gradient_method", "method"),
        ("gradient_stroke_sub_mode", "stroke_sub_mode"),
    ] {
        let fieldDef = try #require(gradState[panelField] as? [String: Any])
        let values = (fieldDef["values"] as? [Any])?.compactMap { $0 as? String } ?? []
        let entry = getSchemaEntry(globalKey)
        #expect(entry != nil, "gradient key \(globalKey) returned nil from getSchemaEntry")
        if let entry {
            for v in values {
                let (coerced, err) = coerceValue(v, entry: entry)
                #expect(err == nil, "\(globalKey) should accept \(v)")
                #expect(coerced as? String == v)
            }
            let (_, badErr) = coerceValue("__not_a_spec_enum_value__", entry: entry)
            #expect(badErr == "enum_value_not_in_values", "\(globalKey) must reject bogus enum")
        }
    }

    // applySetSchemadriven with bundle-declared enum keys
    let store = makeStore()
    var diags: [Diagnostic] = []
    applySetSchemadriven(["last_boolean_op": "union", "align_to": "artboard"],
                         store: store, diagnostics: &diags)
    #expect(diags.isEmpty)
    #expect(store.get("last_boolean_op") as? String == "union")
    #expect(store.get("align_to") as? String == "artboard")

    var badDiags: [Diagnostic] = []
    applySetSchemadriven(["last_boolean_op": "bogus_op"], store: store, diagnostics: &badDiags)
    #expect(badDiags.count == 1)
    #expect(badDiags[0].reason == "enum_value_not_in_values")

    #expect(getSchemaEntry("no_such_state_key_r470") == nil)
}
