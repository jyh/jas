//! When a `color_swatch` is a button, and when Tab stops on it (row 752).
//!
//! The law is SCHEMA.md's "A swatch that is pressed"; the cases every app
//! shares are `test_fixtures/algorithms/swatch_press.json`. The mirror of
//! `workspace_interpreter/swatch_press.py`. NOT gated on `web`, as its
//! neighbour [`super::tile_selection`] is not.

use super::expr;
use serde_json::Value;

/// A swatch with a `click` of its own that is no item of a list. A list's
/// items (`bind.selected_in`) are pressed through their list.
pub fn is_button(node: &Value) -> bool {
    if node["bind"]["selected_in"].as_str().is_some_and(|s| !s.is_empty()) {
        return false;
    }
    // A behavior that names no event answers a click, as every app reads it.
    node["behavior"]
        .as_array()
        .is_some_and(|all| all.iter().any(|b| b.get("event").and_then(Value::as_str).unwrap_or("click") == "click"))
}

/// Whether Tab stops on the swatch: a button that is not disabled now.
pub fn is_stop(node: &Value, scope: &Value) -> bool {
    is_button(node)
        && !node["bind"]["disabled"].as_str().is_some_and(|d| !d.is_empty() && expr::eval(d, scope).to_bool())
}
