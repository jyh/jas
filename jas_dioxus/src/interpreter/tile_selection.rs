//! A tile's selection outline: `bind.selected_in` (the accent outline on a
//! `color_swatch` and on the brush-tile `container`), and what a swatch's
//! colour says: a colour, none, or an empty slot.
//!
//! NOT gated on `web`. The web's renderer reads it, and so will the engine's
//! panel plan, which a shell with no expression evaluator draws from.
//! Pinned for every port by `test_fixtures/algorithms/tile_selected_in.json`.

use super::expr;
use super::expr_types::Value;

/// True when the tile is selected. Its identity is its click behaviour's
/// first `select.target`, so authors do not repeat it. The tile is selected
/// when that identity is a member of the `selected_in` list, AND, when that
/// `select` names a `scope` (a panel key) with a `scope_value`, when
/// `panel.<scope>` equals the tile's `scope_value`. The scope clause is the
/// `select` effect's own: it resets the list whenever the scope changes
/// (`effects::apply_select`), so the list's indices belong to that scope
/// alone, and the same index in another library is a different swatch.
pub fn selected_in(el: &serde_json::Value, ctx: &serde_json::Value) -> bool {
    let Some(list_expr) = el.get("bind").and_then(|b| b.get("selected_in")).and_then(|v| v.as_str()) else {
        return false;
    };
    let Some(select) = first_select(el) else { return false };
    let Some(target) = select.get("target").and_then(|v| v.as_str()) else { return false };
    let id_val = expr::eval(target, ctx);
    if !list_contains_value(&expr::eval(list_expr, ctx), Some(&id_val)) {
        return false;
    }
    match select.get("scope").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        None => true,
        Some(scope) => {
            let scope_value = select.get("scope_value").and_then(|v| v.as_str()).unwrap_or("");
            let current = super::effects::value_to_json(&expr::eval(&format!("panel.{scope}"), ctx));
            let mine = super::effects::value_to_json(&expr::eval(scope_value, ctx));
            !current.is_null() && current == mine
        }
    }
}

/// Does a NULL from this colour bind mean "explicitly no paint", or "no
/// such entry"?
///
/// The value cannot tell them apart, and they must render differently:
/// `state.fill_color` is null because the user set the attribute to None
/// (draw the red-diagonal indicator), while `active_document.recent_colors.3` is null
/// because that slot has never been filled (draw a hollow placeholder). So
/// decide from the bind's own DECLARATION instead: a global `state.<key>`
/// read whose `workspace/state.yaml` schema entry is a NULLABLE COLOUR
/// carries the "none" meaning; every other bind keeps the placeholder.
///
/// Before CPTRIAGE the distinction rode on an empty-string sentinel that
/// only one of the two producers emitted, which is how the Color panel's
/// None controls came to change state and paint nothing.
pub(crate) fn null_color_means_none(bind_expr: &str) -> bool {
    let key = bind_expr.strip_prefix("state.").unwrap_or(bind_expr);
    super::schema::get_entry(key).is_some_and(|e| {
        e.nullable && matches!(e.field_type, super::schema::FieldType::Color)
    })
}

/// The colour a swatch's `bind.color` resolves to, and whether "no colour"
/// means an EXPLICIT none.
///
/// Returns `(colour, explicit_none)`. `explicit_none = true` is the
/// "intentionally no paint" case — the red-diagonal indicator — as distinct
/// from "missing bind / unset slot", which also has no colour but renders as a
/// hollow PLACEHOLDER. Two producers encode the intentional case: an empty
/// string (a dialog's hex field cleared), and a NULL from a bind that declares
/// a nullable state colour (`null_color_means_none`).
///
/// Bare hex strings without a leading '#' (recent_colors stores them that way)
/// get one prepended. `"#dialog.hex"` means `"#" + eval("dialog.hex")`.
///
/// Pulled out of `render_color_swatch` so the decision is reachable without a
/// DOM: `color_panel_content` is Path-B-excluded, so no widget_tree golden sees
/// this widget, and the render half of the COLORTIERS work was pinned by
/// NOTHING — reverting the whole `explicit_none` plumbing left every test, every
/// golden and every gui_drive check green. Mirrored in JasSwift by
/// `swatchColorBind`. The engine's panel plan says its answer in `display.face`.
pub(crate) fn swatch_color_bind(
    el: &serde_json::Value,
    ctx: &serde_json::Value,
) -> (String, bool) {
    let Some(bind_color) = el.get("bind").and_then(|b| b.get("color")).and_then(|v| v.as_str())
    else { return (String::new(), false) };
    // Handle "#expr" pattern: "#dialog.hex" means "#" + eval("dialog.hex")
    let hash_prefixed = bind_color.starts_with('#') && bind_color.contains('.');
    let inner = if hash_prefixed { &bind_color[1..] } else { bind_color };
    match expr::eval(inner, ctx) {
        Value::Color(c) => (c, false),
        Value::Str(s) if s.starts_with('#') && !hash_prefixed => (s, false),
        Value::Str(s) if !s.is_empty() => (format!("#{s}"), false),
        Value::Str(_) => (String::new(), true),
        Value::Null => (String::new(), null_color_means_none(inner)),
        _ => (String::new(), false),
    }
}

/// What a toggle or a checkbox shows and writes: `bind.value`, `bind.checked`,
/// or a bare-string bind (`bind: "dialog.x"`).
pub(crate) fn toggle_bind(el: &serde_json::Value) -> &str {
    let bind = el.get("bind");
    ["value", "checked"].iter().find_map(|k| bind?.get(*k)?.as_str())
        .or_else(|| bind?.as_str())
        .unwrap_or("")
}

/// The click behaviour's first `select` effect that names a `target`.
fn first_select(el: &serde_json::Value) -> Option<&serde_json::Map<String, serde_json::Value>> {
    el.get("behavior")?.as_array()?.iter().find_map(|b| {
        b.get("effects")?.as_array()?.iter().find_map(|e| {
            e.get("select").and_then(|s| s.as_object()).filter(|s| s.get("target").and_then(|v| v.as_str()).is_some())
        })
    })
}

/// Test whether `id` is a member of the list `list`.
fn list_contains_value(list: &Value, id: Option<&Value>) -> bool {
    let Some(id) = id else { return false; };
    let id_json = super::effects::value_to_json(id);
    match list {
        Value::List(items) => items.iter().any(|item| item == &id_json),
        _ => false,
    }
}
