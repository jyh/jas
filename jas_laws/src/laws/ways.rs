//! *ways*: the menu's action does what the operation of the log does.

use crate::compare::{Tolerance, values};
use crate::deed;
use crate::found::Found;
use crate::laws::one_step::with_numbered_ids;
use crate::run::does_not_end;
use jas_dioxus::app_driver::AppDriver;
use jas_dioxus::document::document::Document;
use jas_dioxus::document::model::Model;
use jas_dioxus::document::op_apply::selection_clipboard_svg;
use serde_json::{Value, json};

const LAW: &str = "ways";

/// Actions without parameters, and the operation that says the same.
const SAME: &[(&str, &str)] = &[
    ("group", "group_selection"),
    ("ungroup", "ungroup_selection"),
    ("ungroup_all", "ungroup_all"),
    ("lock", "lock_selection"),
    ("unlock_all", "unlock_all"),
    ("hide_selection", "hide_selection"),
    ("show_all", "show_all"),
    ("swap_arrowheads", "swap_selection_arrowheads"),
    ("boolean_union", "boolean_union"),
    ("release_opacity_mask", "release_mask"),
    ("disable_opacity_mask", "toggle_mask_disabled"),
    ("unlink_opacity_mask", "toggle_mask_linked"),
    ("release_transform", "x_release_transform"),
    ("release_compound_shape", "x_release_compound"),
    ("expand_compound_shape", "x_expand_compound"),
    ("select_all", "select_all"),
];

/// One of the pairs on this drawing; `choice` says which.
pub fn check(doc: &Document, choice: u64, found: &mut Found) {
    let clipboard = selection_clipboard_svg(doc);
    let mut pairs: Vec<(&str, Value, Value)> =
        SAME.iter().map(|(action, op)| (*action, json!({}), json!({"op": op}))).collect();
    pairs.push(("nudge_selection", json!({"dx": 1, "dy": 0}), json!({"op": "move_selection", "dx": 1.0, "dy": 0.0})));
    pairs.push(("swap_fill_stroke", json!({}), json!({"op": "edit_selection_color", "edit": "swap"})));
    for (action, offset, keep_layers) in
        [("paste", 24.0, false), ("paste_in_place", 0.0, false), ("paste_preserving_layers", 24.0, true)]
    {
        let op = json!({"op": "paste", "svg": clipboard, "offset": offset, "preserve_layers": keep_layers});
        pairs.push((action, json!({"clipboard": clipboard}), op));
    }
    let (action, params, op) = &pairs[choice as usize % pairs.len()];
    let needs_selection = !action.contains("all");
    if needs_selection && doc.selection.is_empty() || action.starts_with("paste") && clipboard.is_none() {
        return;
    }
    if does_not_end(&json!({"action": action}), doc) {
        return;
    }
    found.asked(format!("{LAW}: {action}"));
    deed::restart_ids();
    let by_operation = deed::after(doc, std::slice::from_ref(op));
    deed::restart_ids();
    let mut app = AppDriver::new(Model::new(doc.clone(), None));
    app.act(action, params.as_object().unwrap(), None);
    let by_menu = app.model().document();
    let (want, have) = (with_numbered_ids(&by_operation, doc), with_numbered_ids(by_menu, doc));
    let first = found.breaks.len();
    found.add_all(LAW, action, values(&want, &have, Tolerance::Exact));
    found.note_circumstances(first, doc, by_menu);
}
