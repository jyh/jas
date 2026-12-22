/// Schema loader for workspace state fields.
///
/// Mirrors the field definitions in `workspace/state.yaml` for the
/// schema-driven `set:` effect. Port of workspace_interpreter/schema.py.

import Foundation

// MARK: - Types

enum FieldType: Equatable {
    case bool
    case number
    case string
    case color
    case enumType([String])
    case list
    case object

    static func == (lhs: FieldType, rhs: FieldType) -> Bool {
        switch (lhs, rhs) {
        case (.bool, .bool), (.number, .number), (.string, .string),
             (.color, .color), (.list, .list), (.object, .object):
            return true
        case (.enumType(let a), .enumType(let b)):
            return a == b
        default:
            return false
        }
    }
}

struct SchemaEntry {
    let fieldType: FieldType
    let nullable: Bool
    let writable: Bool
}

struct Diagnostic {
    let level: String   // "warning" or "error"
    let key: String
    let reason: String
}

// MARK: - Schema table (derived from workspace.json)

private func schemaBoolFlag(_ raw: Any?, default defaultValue: Bool) -> Bool {
    guard let n = raw as? NSNumber, CFGetTypeID(n) == CFBooleanGetTypeID() else {
        return defaultValue
    }
    return n.boolValue
}

/// Build a SchemaEntry from a compiled `workspace/state.yaml` or panel `state:`
/// field definition. Mirrors Rust's `schema::declared_entry`.
private func declaredSchemaEntry(_ def: [String: Any]) -> SchemaEntry {
    let fieldType: FieldType
    switch def["type"] as? String ?? "" {
    case "bool":
        fieldType = .bool
    case "number":
        fieldType = .number
    case "color":
        fieldType = .color
    case "enum":
        let values = (def["values"] as? [Any])?.compactMap { $0 as? String } ?? []
        fieldType = .enumType(values)
    case "list":
        fieldType = .list
    case "object", "path":
        fieldType = .object
    default:
        fieldType = .string
    }
    let nullable = schemaBoolFlag(def["nullable"], default: false)
    let writable = schemaBoolFlag(def["writable"], default: true)
    return SchemaEntry(fieldType: fieldType, nullable: nullable, writable: writable)
}

/// Global `state:` schema table loaded once from the compiled bundle
/// (`workspace/workspace.json`), plus `gradient_<field>` entries derived from
/// `panels.gradient_panel_content.state`.
private let bundleStateSchema: [String: SchemaEntry] = {
    var table: [String: SchemaEntry] = [:]
    guard let ws = WorkspaceData.load() else { return table }
    if let defs = ws.data["state"] as? [String: Any] {
        for (key, raw) in defs {
            if let def = raw as? [String: Any] {
                table[key] = declaredSchemaEntry(def)
            }
        }
    }
    if let gradState = ws.panel("gradient_panel_content")?["state"] as? [String: Any] {
        for (field, raw) in gradState {
            let globalKey = "gradient_\(field)"
            if table[globalKey] == nil, let def = raw as? [String: Any] {
                table[globalKey] = declaredSchemaEntry(def)
            }
        }
    }
    return table
}()

/// The tools that the spec's `state.active_tool` names, and no other
/// (`theToolsAreTheOnesTheSpecNames`), read from the compiled bundle.
let activeToolValues: [String] = {
    if case .enumType(let vals) = bundleStateSchema["active_tool"]?.fieldType {
        return vals
    }
    return []
}()

/// Look up the schema entry for a global `state:` field by name from the
/// compiled workspace bundle (every key of `workspace/state.yaml`, plus
/// `gradient_*` panel-state keys). Returns `nil` for undeclared keys.
func getSchemaEntry(_ key: String) -> SchemaEntry? {
    bundleStateSchema[key]
}

// MARK: - Coercion

private let hexColorRegex = try! NSRegularExpression(pattern: "^#[0-9a-fA-F]{6}$")

private func isHexColor(_ s: String) -> Bool {
    let range = NSRange(s.startIndex..., in: s)
    return hexColorRegex.firstMatch(in: s, range: range) != nil
}

/// Coerce a value from the state bag to match the schema entry's declared type.
///
/// Returns the coerced value (Any?) and an optional error reason string.
/// On success, errorReason is nil.
func coerceValue(_ value: Any?, entry: SchemaEntry) -> (Any?, String?) {
    if value == nil || value is NSNull {
        if entry.nullable { return (nil, nil) }
        return (nil, "null_on_non_nullable")
    }

    switch entry.fieldType {
    case .bool:
        if let b = value as? Bool { return (b, nil) }
        if let s = value as? String {
            if s == "true" { return (true, nil) }
            if s == "false" { return (false, nil) }
        }
        return (nil, "type_mismatch")

    case .number:
        // Reject Bool before trying numeric coercion
        if value is Bool { return (nil, "type_mismatch") }
        if let n = value as? Double { return (n, nil) }
        if let n = value as? Int { return (Double(n), nil) }
        if let n = value as? NSNumber {
            if !(value is Bool) { return (n.doubleValue, nil) }
        }
        // The regex-then-Double pair this line used to spell out inline now
        // lives in WidgetCommit.swift as `numericStringValue`, so the
        // `number_input` widget commits through the same grammar. Same strings
        // accepted, same values.
        if let s = value as? String, let n = numericStringValue(s) {
            return (n, nil)
        }
        return (nil, "type_mismatch")

    case .string:
        if let s = value as? String { return (s, nil) }
        return (nil, "type_mismatch")

    case .color:
        if let s = value as? String, isHexColor(s) { return (s, nil) }
        return (nil, "type_mismatch")

    case .enumType(let allowed):
        if let s = value as? String, allowed.contains(s) { return (s, nil) }
        return (nil, "enum_value_not_in_values")

    case .list:
        if let arr = value as? [Any] { return (arr, nil) }
        return (nil, "type_mismatch")

    case .object:
        if let dict = value as? [String: Any] { return (dict, nil) }
        return (nil, "type_mismatch")
    }
}

// MARK: - Schema-driven set:

/// Apply a schema-driven `set:` effect from already-evaluated values.
///
/// `setMap` values are native Swift types (not expression strings).
/// Coercion and scope resolution happen here; expression evaluation
/// is the caller's responsibility.
func applySetSchemadriven(
    _ setMap: [String: Any],
    store: StateStore,
    diagnostics: inout [Diagnostic],
    activePanel: String? = nil
) {
    let resolvedPanel = activePanel ?? store.getActivePanelId()
    var pending: [(String, String, Any?)] = []  // (scope, field, value)

    for (key, value) in setMap {
        let resolved = resolveKey(key, activePanel: resolvedPanel, store: store)
        switch resolved {
        case .notFound:
            diagnostics.append(Diagnostic(level: "warning", key: key, reason: "unknown_key"))
        case .ambiguous:
            diagnostics.append(Diagnostic(level: "error", key: key, reason: "ambiguous_key"))
        case .found(let scope, let fieldName, let entry):
            if !entry.writable {
                diagnostics.append(Diagnostic(level: "warning", key: key, reason: "field_not_writable"))
                continue
            }
            let (coerced, error) = coerceValue(value, entry: entry)
            if let reason = error {
                diagnostics.append(Diagnostic(level: "error", key: key, reason: reason))
            } else {
                pending.append((scope, fieldName, coerced))
            }
        }
    }

    // Apply all successful writes as a batch
    for (scope, fieldName, value) in pending {
        if scope == "state" {
            store.set(fieldName, value)
        } else {
            let panelId = String(scope.dropFirst("panel:".count))
            store.setPanel(panelId, fieldName, value)
        }
    }
}

// MARK: - Key resolution (mirrors SET_EFFECT.md §4)

private enum ResolvedKey {
    case notFound
    case ambiguous
    case found(scope: String, fieldName: String, entry: SchemaEntry)
}

private func resolveKey(_ key: String, activePanel: String?, store: StateStore) -> ResolvedKey {
    if key.contains(".") {
        let parts = key.split(separator: ".", maxSplits: 1).map(String.init)
        let prefix = parts[0]
        let rest = parts[1]
        let panelId = prefix == "panel" ? activePanel : prefix
        guard let pid = panelId else { return .notFound }
        // Panel fields are validated via the bundle's panel state schema first,
        // falling back to global schema for shared field names.
        _ = store.getPanel(pid, rest)  // panel exists?
        if let panelState = WorkspaceData.load()?.panel(StateStore.panelContentId(pid))?["state"] as? [String: Any],
           let def = panelState[rest] as? [String: Any] {
            return .found(scope: "panel:\(pid)", fieldName: rest, entry: declaredSchemaEntry(def))
        }
        if let entry = getSchemaEntry(rest) {
            return .found(scope: "panel:\(pid)", fieldName: rest, entry: entry)
        }
        return .notFound
    }

    // Bare key: resolve against the global schema.
    //
    // Shadowing note: since Swift/Python/OCaml use a flat global schema
    // (no per-panel schemas), bare keys found in the global schema
    // always resolve to state scope, regardless of the active panel.
    if let entry = getSchemaEntry(key) {
        return .found(scope: "state", fieldName: key, entry: entry)
    }
    return .notFound
}
