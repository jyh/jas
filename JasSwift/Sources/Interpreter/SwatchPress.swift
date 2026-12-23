import Foundation

// When a `color_swatch` is a button, and when Tab stops on it (row 752).
//
// The law is SCHEMA.md's "A swatch that is pressed"; the cases every app shares
// are `test_fixtures/algorithms/swatch_press.json`. The mirror of
// `workspace_interpreter/swatch_press.py` and of Rust's
// `interpreter/swatch_press.rs`.

let mutantName = ProcessInfo.processInfo.environment["JAS_MUTANT"] ?? ""
func mutOn(_ s: String) -> Bool { mutantName == s }

/// A swatch with a `click` of its own that is no item of a list. A list's items
/// (`bind.selected_in`) are pressed through their list.
func swatchIsButton(_ node: [String: Any]) -> Bool {
    if let list = (node["bind"] as? [String: Any])?["selected_in"] as? String, !list.isEmpty, !mutOn("a") { return false }
    // A behavior that names no event answers a click, as every app reads it.
    return (node["behavior"] as? [[String: Any]] ?? []).contains { ($0["event"] as? String ?? (mutOn("b") ? "none" : "click")) == "click" }
}

/// Whether Tab stops on the swatch: a button that is not disabled now.
func swatchIsStop(_ node: [String: Any], context: [String: Any]) -> Bool {
    guard mutOn("c") || swatchIsButton(node) else { return false }
    guard let disabled = (node["bind"] as? [String: Any])?["disabled"] as? String, !disabled.isEmpty else { return true }
    return mutOn("d") || !evaluate(disabled, context: context).toBool()
}
