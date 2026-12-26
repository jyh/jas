//! The single op dispatcher — `op_apply` (OP_LOG.md §4 / §9, Increment 3b-B).
//!
//! STAGED-ASTERISK: this is the promoted, production-shared form of what was
//! the `#[cfg(test)]` `apply_op` dispatcher. It is the §4 single-path end-state
//! built in the increment that needs it. In 3b-B it is adopted from production
//! for **exactly three replay-safe verbs** — `select_rect`, `copy_selection`,
//! and `move_selection` — which are the ones `RecordedElem.capture_recipe`
//! consumes. Those three populate `targets:[common.id]` (Fork 4); EVERY OTHER
//! verb here keeps `targets: Vec::new()` and is reachable only from the
//! `#[cfg(test)]` cross-language harness (which shims through this module so
//! harness + production share ONE dispatcher and ONE `record_op` site). The
//! other ~30 `doc.*` production verbs, the `renderer.rs::run_yaml_effect`
//! AppState-level handlers (Layers-panel Duplicate / Duplicate Artboard), the
//! per-frame drag coalescing, and the full 33-verb unification are explicitly
//! deferred per OP_LOG.md §9.
//!
//! Production input must never panic, so every param read is hardened: numbers
//! resolve with `as_f64().unwrap_or(0.0)`; a missing REQUIRED field (a path, an
//! id, a transform) early-returns/skips rather than unwrapping. The harness
//! fixtures (which always carry well-formed params) replay byte-identically.

use crate::document::controller::{self, Controller};
use crate::document::document::ElementPath;
use crate::document::model::Model;

/// The eight print-config field setters (PRINT.md §1–§6). OP_LOG.md §9 Phase P1
/// (the actions.yaml↔op_apply unification proving ground): these journal real
/// ops through `op_apply`, so the renderer.rs production handler and the replay
/// harness share ONE mutation body. Each value is a RESOLVED literal
/// (`serde_json::Value`) — replay has no eval context, so the YAML expr is
/// resolved to a number/string/bool BEFORE it reaches here. Type mismatches
/// (a string where a bool is wanted, etc.) SKIP rather than mutating, exactly
/// like the pre-P1 inline renderer blocks. Returns `true` iff a field matched
/// AND the value coerced — the caller records the op only on `true`, so a
/// type-mismatch skip journals nothing (the document is unchanged, so an empty
/// journal entry would add no information).
pub const PRINT_CONFIG_VERBS: &[&str] = &[
    "set_color_management_field",
    "set_document_setup_field",
    "set_graphics_field",
    "set_marks_and_bleed_field",
    "set_output_field",
    "set_output_ink_field",
    "set_print_preferences_field",
    "set_advanced_field",
];

/// Apply one print-config field setter to `model`, self-bracketing through
/// `edit_document` (joins an open transaction; opens its own otherwise — the
/// same write path the Controller mutators use). `verb` selects which of the
/// four print-config structs to dispatch into; `field` names the field; `value`
/// is the RESOLVED literal; `index` is the ink index (only `set_output_ink_field`
/// reads it). Returns `true` iff the field matched and the value coerced.
///
/// SHARED between `renderer.rs::run_yaml_effect` (production) and `op_apply`
/// (replay) so the field-match + type-coerce + write are byte-identical on both
/// paths (the checkpoint_equivalence gate, OP_LOG.md §6). Behavior-preserving vs
/// the pre-P1 inline blocks: every match arm and every type-mismatch skip below
/// mirrors the renderer.rs code it replaced.
pub fn apply_print_config_field(
    model: &mut Model,
    verb: &str,
    field: &str,
    value: &serde_json::Value,
    index: usize,
) -> bool {
    use crate::document::print_preferences as pp;
    // Hardened reads: a malformed production payload never panics — a
    // type-mismatch yields `None`, which the per-field arms treat as "skip".
    let as_num = value.as_f64();
    let as_bool = value.as_bool();
    let as_str = value.as_str();
    let mut new_doc = model.document().clone();
    let applied: bool = match verb {
        "set_print_preferences_field" => {
            let p = &mut new_doc.print_preferences;
            match field {
                "preset_name" => match as_str {
                    Some(s) => { p.preset_name = s.to_string(); true }
                    None => false,
                },
                "printer_name" => match as_str {
                    // Numbers/bools were explicitly rejected in the inline
                    // block; a string (incl. empty → None) is the only accept.
                    Some(s) => {
                        p.printer_name = if s.is_empty() { None } else { Some(s.to_string()) };
                        true
                    }
                    None => false,
                },
                "copies" => match as_num {
                    Some(n) => { p.copies = (n as i64).max(0) as u32; true }
                    None => false,
                },
                "collate" => match as_bool { Some(b) => { p.collate = b; true } None => false },
                "reverse_order" => match as_bool { Some(b) => { p.reverse_order = b; true } None => false },
                // Enum-string fields strict-reject an unknown value (the helper
                // returns None) → skip → BadParamType, mirroring JasSwift.
                "artboard_range_mode" => match as_str.and_then(pp::artboard_range_mode_from) {
                    Some(v) => { p.artboard_range_mode = v; true }
                    None => false,
                },
                "artboard_range" => match as_str {
                    Some(s) => { p.artboard_range = s.to_string(); true }
                    None => false,
                },
                "ignore_artboards" => match as_bool { Some(b) => { p.ignore_artboards = b; true } None => false },
                "skip_blank_artboards" => match as_bool { Some(b) => { p.skip_blank_artboards = b; true } None => false },
                "media_size" => match as_str.and_then(pp::media_size_from) {
                    Some(v) => { p.media_size = v; true }
                    None => false,
                },
                "media_width" => match as_num { Some(n) => { p.media_width = n; true } None => false },
                "media_height" => match as_num { Some(n) => { p.media_height = n; true } None => false },
                "orientation" => match as_str.and_then(pp::orientation_from) {
                    Some(v) => { p.orientation = v; true }
                    None => false,
                },
                "auto_rotate" => match as_bool { Some(b) => { p.auto_rotate = b; true } None => false },
                "transverse" => match as_bool { Some(b) => { p.transverse = b; true } None => false },
                "print_layers" => match as_str.and_then(pp::print_layers_from) {
                    Some(v) => { p.print_layers = v; true }
                    None => false,
                },
                "placement_x" => match as_num { Some(n) => { p.placement_x = n; true } None => false },
                "placement_y" => match as_num { Some(n) => { p.placement_y = n; true } None => false },
                "scaling_mode" => match as_str.and_then(pp::scaling_mode_from) {
                    Some(v) => { p.scaling_mode = v; true }
                    None => false,
                },
                "custom_scale" => match as_num { Some(n) => { p.custom_scale = n; true } None => false },
                "tile_overlap_h" => match as_num { Some(n) => { p.tile_overlap_h = n; true } None => false },
                "tile_overlap_v" => match as_num { Some(n) => { p.tile_overlap_v = n; true } None => false },
                "tile_range" => match as_str {
                    Some(s) => { p.tile_range = s.to_string(); true }
                    None => false,
                },
                _ => false,
            }
        }
        "set_marks_and_bleed_field" => {
            let m = &mut new_doc.print_preferences.marks_and_bleed;
            match field {
                "all_printer_marks" => match as_bool { Some(b) => { m.all_printer_marks = b; true } None => false },
                "trim_marks" => match as_bool { Some(b) => { m.trim_marks = b; true } None => false },
                "registration_marks" => match as_bool { Some(b) => { m.registration_marks = b; true } None => false },
                "color_bars" => match as_bool { Some(b) => { m.color_bars = b; true } None => false },
                "page_information" => match as_bool { Some(b) => { m.page_information = b; true } None => false },
                "printer_mark_type" => match as_str.and_then(pp::printer_mark_type_from) {
                    Some(v) => { m.printer_mark_type = v; true }
                    None => false,
                },
                "trim_mark_weight" => match as_num { Some(n) => { m.trim_mark_weight = n; true } None => false },
                "mark_offset" => match as_num { Some(n) => { m.mark_offset = n; true } None => false },
                "use_document_bleed" => match as_bool { Some(b) => { m.use_document_bleed = b; true } None => false },
                "bleed_top" => match as_num { Some(n) => { m.bleed_top = n; true } None => false },
                "bleed_right" => match as_num { Some(n) => { m.bleed_right = n; true } None => false },
                "bleed_bottom" => match as_num { Some(n) => { m.bleed_bottom = n; true } None => false },
                "bleed_left" => match as_num { Some(n) => { m.bleed_left = n; true } None => false },
                _ => false,
            }
        }
        "set_output_field" => {
            let o = &mut new_doc.print_preferences.output;
            match field {
                "mode" => match as_str.and_then(pp::output_mode_from) { Some(v) => { o.mode = v; true } None => false },
                "emulsion" => match as_str.and_then(pp::emulsion_from) { Some(v) => { o.emulsion = v; true } None => false },
                "image_polarity" => match as_str.and_then(pp::image_polarity_from) { Some(v) => { o.image_polarity = v; true } None => false },
                "printer_resolution" => match as_str { Some(s) => { o.printer_resolution = s.to_string(); true } None => false },
                "convert_spot_to_process" => match as_bool { Some(b) => { o.convert_spot_to_process = b; true } None => false },
                "overprint_black" => match as_bool { Some(b) => { o.overprint_black = b; true } None => false },
                _ => false,
            }
        }
        "set_output_ink_field" => {
            let inks = &mut new_doc.print_preferences.output.inks;
            match inks.get_mut(index) {
                Some(ink) => match field {
                    "print" => match as_bool { Some(b) => { ink.print = b; true } None => false },
                    "frequency" => match as_num { Some(n) => { ink.frequency = n; true } None => false },
                    "angle" => match as_num { Some(n) => { ink.angle = n; true } None => false },
                    "dot_shape" => match as_str.and_then(pp::dot_shape_from) { Some(v) => { ink.dot_shape = v; true } None => false },
                    "name" => match as_str { Some(s) => { ink.name = s.to_string(); true } None => false },
                    _ => false,
                },
                // An out-of-range index is a skip (the inline block early-returned).
                None => false,
            }
        }
        "set_graphics_field" => {
            let g = &mut new_doc.print_preferences.graphics;
            match field {
                "flatness" => match as_num { Some(n) => { g.flatness = n; true } None => false },
                "font_download" => match as_str.and_then(pp::font_download_from) { Some(v) => { g.font_download = v; true } None => false },
                "postscript_level" => match as_str.and_then(pp::postscript_level_from) { Some(v) => { g.postscript_level = v; true } None => false },
                "data_format" => match as_str.and_then(pp::data_format_from) { Some(v) => { g.data_format = v; true } None => false },
                "compatible_gradient_printing" => match as_bool { Some(b) => { g.compatible_gradient_printing = b; true } None => false },
                "raster_effects_resolution" => match as_num { Some(n) => { g.raster_effects_resolution = n; true } None => false },
                _ => false,
            }
        }
        "set_color_management_field" => {
            let c = &mut new_doc.print_preferences.color_management;
            match field {
                "document_profile" => match as_str { Some(s) => { c.document_profile = s.to_string(); true } None => false },
                "color_handling" => match as_str.and_then(pp::color_handling_from) { Some(v) => { c.color_handling = v; true } None => false },
                "printer_profile" => match as_str { Some(s) => { c.printer_profile = s.to_string(); true } None => false },
                "rendering_intent" => match as_str.and_then(pp::rendering_intent_from) { Some(v) => { c.rendering_intent = v; true } None => false },
                "preserve_rgb_numbers" => match as_bool { Some(b) => { c.preserve_rgb_numbers = b; true } None => false },
                _ => false,
            }
        }
        "set_advanced_field" => {
            let a = &mut new_doc.print_preferences.advanced;
            match field {
                "print_as_bitmap" => match as_bool { Some(b) => { a.print_as_bitmap = b; true } None => false },
                "overprint_flattener_preset" => match as_str.and_then(pp::flattener_preset_from) {
                    Some(v) => { a.overprint_flattener_preset = v; true }
                    None => false,
                },
                _ => false,
            }
        }
        "set_document_setup_field" => {
            let d = &mut new_doc.document_setup;
            match field {
                "bleed_top" => match as_num { Some(n) => { d.bleed_top = n; true } None => false },
                "bleed_right" => match as_num { Some(n) => { d.bleed_right = n; true } None => false },
                "bleed_bottom" => match as_num { Some(n) => { d.bleed_bottom = n; true } None => false },
                "bleed_left" => match as_num { Some(n) => { d.bleed_left = n; true } None => false },
                "bleed_uniform" => match as_bool { Some(b) => { d.bleed_uniform = b; true } None => false },
                "show_images_outline" => match as_bool { Some(b) => { d.show_images_outline = b; true } None => false },
                "highlight_substituted_glyphs" => match as_bool { Some(b) => { d.highlight_substituted_glyphs = b; true } None => false },
                "simulate_colored_paper" => match as_bool { Some(b) => { d.simulate_colored_paper = b; true } None => false },
                "discard_white_overprint" => match as_bool { Some(b) => { d.discard_white_overprint = b; true } None => false },
                "page_isolated_blending" => match as_bool { Some(b) => { d.page_isolated_blending = b; true } None => false },
                "page_knockout_group" => match as_bool { Some(b) => { d.page_knockout_group = b; true } None => false },
                "grid_size" => match as_num { Some(n) => { d.grid_size = n; true } None => false },
                // grid_color/paper_color accept any string (the inline block
                // accepted both Value::Str and the hex-coerced Value::Color,
                // which both serialize to a JSON string).
                "grid_color" => match as_str { Some(s) => { d.grid_color = s.to_string(); true } None => false },
                "paper_color" => match as_str { Some(s) => { d.paper_color = s.to_string(); true } None => false },
                "transparency_flattener_preset" => match as_str.and_then(pp::flattener_preset_from) {
                    Some(v) => { d.transparency_flattener_preset = v; true }
                    None => false,
                },
                _ => false,
            }
        }
        _ => false,
    };
    if applied {
        model.edit_document(new_doc);
    }
    applied
}

// ── Artboard doc.* setters (OP_LOG.md §9 Phase P2) ────────────────────────────
//
// The five no-id-minting artboard verbs journal real ops through `op_apply`, so
// the renderer.rs production handler and the replay harness share ONE mutation
// body (the P1 print-config pattern, applied to artboards). Each op carries
// RESOLVED literals (the renderer evals the YAML exprs before building the op;
// replay has no eval context). Hardened reads: a malformed payload SKIPS rather
// than panicking, and a no-op edit (type mismatch / missing id / boundary swap /
// missing delete) journals nothing — the caller records only on an effective
// change. The id-minting verbs `create_artboard` / `duplicate_artboard` are
// handled separately below (Phase P3, VALUE-IN-OP id strategy): the id is minted
// at production time and recorded as a LITERAL, so this layer NEVER mints on
// replay. Artboards live in `document.artboards` (String ids), NOT the element
// tree, so `targets` carries the written artboard id(s) (delete → the deleted id;
// set_artboard_field → the written id; move → the moved ids; create/duplicate →
// the new id), and `set_artboard_options_field` carries [] (document-global). The
// byte-gate ignores `targets`; this is best-effort merge metadata.

/// Apply one field of one artboard (by id) to `model`, self-bracketing through
/// `edit_document`. `value` is a RESOLVED literal. Returns `true` iff the
/// artboard exists AND the field matched AND the value coerced — the caller
/// records the op only on `true`. Field types mirror renderer.rs's
/// `apply_artboard_override` (the create/duplicate path), kept at the document
/// layer here so `op_apply` does not reach up into the interpreter layer.
pub fn apply_set_artboard_field(
    model: &mut Model,
    id: &str,
    field: &str,
    value: &serde_json::Value,
) -> bool {
    use crate::document::artboard::ArtboardFill;
    let as_num = value.as_f64();
    let as_bool = value.as_bool();
    let as_str = value.as_str();
    let mut new_doc = model.document().clone();
    let Some(ab) = new_doc.artboards.iter_mut().find(|a| a.id == id) else {
        return false;
    };
    let applied = match field {
        "name" => match as_str { Some(s) => { ab.name = s.to_string(); true } None => false },
        "x" => match as_num { Some(n) => { ab.x = n; true } None => false },
        "y" => match as_num { Some(n) => { ab.y = n; true } None => false },
        "width" => match as_num { Some(n) => { ab.width = n; true } None => false },
        "height" => match as_num { Some(n) => { ab.height = n; true } None => false },
        // A hex color and a plain string both arrive here as a JSON string;
        // ArtboardFill::from_canonical handles both (matching the renderer's
        // Str/Color acceptance for create/duplicate).
        "fill" => match as_str { Some(s) => { ab.fill = ArtboardFill::from_canonical(s); true } None => false },
        "show_center_mark" => match as_bool { Some(b) => { ab.show_center_mark = b; true } None => false },
        "show_cross_hairs" => match as_bool { Some(b) => { ab.show_cross_hairs = b; true } None => false },
        "show_video_safe_areas" => match as_bool { Some(b) => { ab.show_video_safe_areas = b; true } None => false },
        "video_ruler_pixel_aspect_ratio" => match as_num { Some(n) => { ab.video_ruler_pixel_aspect_ratio = n; true } None => false },
        _ => false,
    };
    if applied {
        model.edit_document(new_doc);
    }
    applied
}

/// Apply one document-global artboard-options field (PRINT-adjacent; bool only).
/// Returns `true` iff the field matched and the value coerced to a bool.
pub fn apply_set_artboard_options_field(
    model: &mut Model,
    field: &str,
    value: &serde_json::Value,
) -> bool {
    let Some(flag) = value.as_bool() else { return false; };
    let mut new_doc = model.document().clone();
    let applied = match field {
        "fade_region_outside_artboard" => { new_doc.artboard_options.fade_region_outside_artboard = flag; true }
        "update_while_dragging" => { new_doc.artboard_options.update_while_dragging = flag; true }
        _ => false,
    };
    if applied {
        model.edit_document(new_doc);
    }
    applied
}

/// Delete the artboard whose id == `id`. Returns `true` iff an artboard was
/// removed (a missing id is a no-op that journals nothing).
pub fn apply_delete_artboard_by_id(model: &mut Model, id: &str) -> bool {
    let mut new_doc = model.document().clone();
    let before = new_doc.artboards.len();
    new_doc.artboards.retain(|a| a.id != id);
    if new_doc.artboards.len() < before {
        model.edit_document(new_doc);
        true
    } else {
        false
    }
}

/// Swap-with-neighbor-skipping-selected for Move Up (ARTBOARDS.md §Reordering),
/// in-place on `artboards`. Returns `true` iff any swap occurred. Pure helper
/// (no Model) so renderer.rs's create-time path and the unit test can call it.
pub fn move_artboards_up_in_place(
    artboards: &mut [crate::document::artboard::Artboard],
    selected_ids: &[String],
) -> bool {
    let selected: std::collections::HashSet<&str> =
        selected_ids.iter().map(|s| s.as_str()).collect();
    let mut changed = false;
    for i in 0..artboards.len() {
        if !selected.contains(artboards[i].id.as_str()) {
            continue;
        }
        if i == 0 {
            continue;
        }
        if selected.contains(artboards[i - 1].id.as_str()) {
            continue;
        }
        artboards.swap(i - 1, i);
        changed = true;
    }
    changed
}

/// Symmetric Move Down. Returns `true` iff any swap occurred.
pub fn move_artboards_down_in_place(
    artboards: &mut [crate::document::artboard::Artboard],
    selected_ids: &[String],
) -> bool {
    let selected: std::collections::HashSet<&str> =
        selected_ids.iter().map(|s| s.as_str()).collect();
    let mut changed = false;
    let n = artboards.len();
    for i in (0..n).rev() {
        if !selected.contains(artboards[i].id.as_str()) {
            continue;
        }
        if i + 1 >= n {
            continue;
        }
        if selected.contains(artboards[i + 1].id.as_str()) {
            continue;
        }
        artboards.swap(i, i + 1);
        changed = true;
    }
    changed
}

/// Apply Move Up to `model`'s artboards. Returns `true` iff any swap occurred.
pub fn apply_move_artboards_up(model: &mut Model, ids: &[String]) -> bool {
    let mut new_doc = model.document().clone();
    if move_artboards_up_in_place(&mut new_doc.artboards, ids) {
        model.edit_document(new_doc);
        true
    } else {
        false
    }
}

/// Apply Move Down to `model`'s artboards. Returns `true` iff any swap occurred.
pub fn apply_move_artboards_down(model: &mut Model, ids: &[String]) -> bool {
    let mut new_doc = model.document().clone();
    if move_artboards_down_in_place(&mut new_doc.artboards, ids) {
        model.edit_document(new_doc);
        true
    } else {
        false
    }
}

// ── OP_LOG.md §9 Phase P3 — the TWO id-minting artboard verbs ──────────────
//
// `create_artboard` / `duplicate_artboard` are the first id-MINTING verbs to
// journal through `op_apply`, under the VALUE-IN-OP id strategy (REFERENCE_GRAPH.md
// §4 / OP_LOG.md §7): the id is minted ONCE at production capture time (the
// renderer.rs handler keeps the entropic collision-retry mint), then written into
// the op params as a LITERAL — `create_artboard.id` / `duplicate_artboard.new_id`.
// These two Model-level helpers REPLAY from that recorded id and the other RESOLVED
// params VERBATIM: they NEVER call generate_artboard_id, NEVER tap platform
// entropy, and NEVER run the collision-retry, so replay is a pure deterministic
// function of the journal even though the original mint was entropic. Both write
// via `edit_document` (self-bracketing: joins an open transaction, opens its own
// otherwise) so the renderer.rs handler (after it mints) and the op_apply arm share
// ONE mutation body — the checkpoint_equivalence gate (OP_LOG.md §6) then proves the
// captured-id replay reproduces the minted-id production byte-identically.

/// Append a new artboard with the GIVEN (already-minted) `id`, applying the
/// RESOLVED `fields` overrides on top of the canonical default. `id` is taken
/// VERBATIM — no minting, no collision-retry, no entropy. Each field is a RESOLVED
/// literal; a type mismatch on any field SKIPS that field (matching the renderer's
/// create-path tolerance) without failing the create. The default name is the
/// canonical `Artboard 1` from `Artboard::default_with_id`; a `name` override (if
/// present and a string) replaces it. Always an effective change (an artboard is
/// always appended), so this returns `()` — the caller always records the op.
pub fn apply_create_artboard(
    model: &mut Model,
    id: &str,
    fields: &serde_json::Value,
) {
    use crate::document::artboard::Artboard;
    let mut new_doc = model.document().clone();
    let mut ab = Artboard::default_with_id(id.to_string());
    // Apply the RESOLVED field overrides (the same field set + types as
    // `apply_set_artboard_field`, so the create-path and the set-path coerce a
    // value identically). A non-object `fields` (or a missing one) leaves the
    // default artboard untouched.
    if let Some(map) = fields.as_object() {
        for (field, value) in map {
            apply_artboard_field_in_place(&mut ab, field, value);
        }
    }
    new_doc.artboards.push(ab);
    model.edit_document(new_doc);
}

/// Clone the artboard whose id == `source_id`, assign the GIVEN (already-minted)
/// `new_id` and `name` VERBATIM, and offset its position by `(ox, oy)`. Returns
/// `true` iff the source existed (a missing source is a no-op that journals
/// nothing). No minting / no name-derivation / no entropy here — both the id and
/// the name are recorded literals (the renderer derives the name via
/// `next_artboard_name` at production time and journals the result).
pub fn apply_duplicate_artboard(
    model: &mut Model,
    source_id: &str,
    new_id: &str,
    name: &str,
    ox: f64,
    oy: f64,
) -> bool {
    use crate::document::artboard::Artboard;
    let mut new_doc = model.document().clone();
    let Some(source) = new_doc.artboards.iter().find(|a| a.id == source_id).cloned() else {
        return false;
    };
    let mut dup = Artboard { id: new_id.to_string(), ..source };
    dup.name = name.to_string();
    dup.x += ox;
    dup.y += oy;
    new_doc.artboards.push(dup);
    model.edit_document(new_doc);
    true
}

/// Apply one RESOLVED field literal to an in-flight `Artboard` (the create-path
/// field application). Mirrors `apply_set_artboard_field`'s field set + type
/// coercion exactly, but operates on a bare `Artboard` (no Model / no id lookup)
/// because the create path is building a NOT-YET-INSERTED artboard. A type
/// mismatch or unknown field is silently skipped (the field keeps its default),
/// matching renderer.rs's `apply_artboard_override` tolerance.
fn apply_artboard_field_in_place(
    ab: &mut crate::document::artboard::Artboard,
    field: &str,
    value: &serde_json::Value,
) {
    use crate::document::artboard::ArtboardFill;
    let as_num = value.as_f64();
    let as_bool = value.as_bool();
    let as_str = value.as_str();
    match field {
        "name" => if let Some(s) = as_str { ab.name = s.to_string(); },
        "x" => if let Some(n) = as_num { ab.x = n; },
        "y" => if let Some(n) = as_num { ab.y = n; },
        "width" => if let Some(n) = as_num { ab.width = n; },
        "height" => if let Some(n) = as_num { ab.height = n; },
        "fill" => if let Some(s) = as_str { ab.fill = ArtboardFill::from_canonical(s); },
        "show_center_mark" => if let Some(b) = as_bool { ab.show_center_mark = b; },
        "show_cross_hairs" => if let Some(b) = as_bool { ab.show_cross_hairs = b; },
        "show_video_safe_areas" => if let Some(b) = as_bool { ab.show_video_safe_areas = b; },
        "video_ruler_pixel_aspect_ratio" => if let Some(n) = as_num { ab.video_ruler_pixel_aspect_ratio = n; },
        _ => {}
    }
}

// ── OP_LOG.md §9 Phase P4 — the structural tree-mutation verbs ──────────────
//
// `delete_at` / `delete_selection` / `insert_after` / `insert_at` are the first
// verbs that mutate the ELEMENT TREE (not the artboard list / print config) to
// journal through `op_apply`, so the renderer.rs production handler and the replay
// harness share ONE mutation body. The two INSERTING verbs use the VALUE-IN-OP
// strategy at full strength (OP_LOG.md §7): the op carries the ENTIRE element to
// insert as LITERAL serde JSON in the params (exactly as P3 carried the minted id,
// but now the value is a whole `Element`). In production the element comes from a
// preceding NON-JOURNALED binder — `clone_at` (binds a clone of an existing
// element as JSON in ctx) or `create_layer` (a deterministic factory producing a
// Layer as JSON). Those binders stay non-journaled (they only produce ctx values);
// only the resulting `insert_after`/`insert_at` journals, carrying the produced
// element JSON. On replay these helpers deserialize the element from the op JSON
// via `serde_json::from_value::<Element>` (Element derives Deserialize, so this
// layer is self-contained — no interpreter import) and insert it BYTE-IDENTICALLY:
// whatever id the op's element JSON carries is the id replay inserts
// (value-in-op ⇒ production and replay agree byte for byte), which the
// checkpoint_equivalence gate (OP_LOG.md §6) proves via document_to_test_json.
// This layer takes NO position on WHICH id that is: `clone_at` now clears the
// clone's ids before binding it (a copy is born id-less — see
// `element::clear_ids` and transcripts/EDIT_SEMANTICS_FREEZE.md §3.7), so in
// practice a duplicate's element JSON carries none. The sentence this replaced
// read "the clone keeps whatever id it had", which invited the opposite
// reading: that the insert layer is where a duplicated id is meant to survive. Hardened reads: a malformed/absent element or path SKIPS
// rather than panicking; an effective-change check (delete a present path / a
// non-empty selection) means a no-op edit journals nothing. Elements live in the
// `document.layers` tree (paths, not ids), so `targets` carries the affected
// element's `common.id` when it has one, else `[]` (delete_selection carries the
// pre-deletion selection ids).

/// Deserialize the `element` op param into an [`Element`]. Returns `None` if the
/// field is absent or is not a valid serialized Element (a malformed production
/// payload skips the op rather than panicking — the value-in-op element must
/// round-trip, so a non-Element value is a hard skip).
fn parse_element(op: &serde_json::Value) -> Option<crate::geometry::element::Element> {
    let v = op.get("element")?;
    serde_json::from_value::<crate::geometry::element::Element>(v.clone()).ok()
}

/// The `common.id` of an Element, or `None` when id-less. Used to populate
/// `targets` for the inserting verbs (Fork 4 merge metadata; the byte-gate
/// ignores it).
fn element_id(el: &crate::geometry::element::Element) -> Option<String> {
    el.common().id.clone()
}

fn remap_path_after_delete(path: &[usize], del_path: &[usize]) -> Option<ElementPath> {
    if path.starts_with(del_path) {
        return None;
    }
    let (&d, parent) = del_path.split_last()?;
    let k = parent.len();
    if path.len() > k && path[..k] == *parent && path[k] > d {
        let mut out = path.to_vec();
        out[k] -= 1;
        return Some(out);
    }
    Some(path.to_vec())
}

fn remap_path_after_insert(path: &[usize], parent: &[usize], index: usize) -> ElementPath {
    let k = parent.len();
    if path.len() > k && path[..k] == *parent && path[k] >= index {
        let mut out = path.to_vec();
        out[k] += 1;
        return out;
    }
    path.to_vec()
}

/// Map from old document paths to new document paths after a structural edit,
/// with an exact [`PathRemap::inverse`] for undo.
#[derive(Clone, Debug)]
pub enum PathRemap {
    Delete {
        del_path: ElementPath,
    },
    Insert {
        parent: ElementPath,
        index: usize,
    },
    UnpackGroup {
        path: ElementPath,
        child_count: usize,
    },
    RewrapGroup {
        path: ElementPath,
        child_count: usize,
    },
    UnpackWrappedGroup {
        path: ElementPath,
        target: ElementPath,
        child_count: usize,
    },
    RewrapWrappedGroup {
        path: ElementPath,
        target: ElementPath,
        child_count: usize,
    },
    WrapInGroup {
        removed: Vec<ElementPath>,
        deleted_rev: Vec<ElementPath>,
        insert_parent: ElementPath,
        insert_index: usize,
    },
    UnwrapGroup {
        removed: Vec<ElementPath>,
        deleted_rev: Vec<ElementPath>,
        insert_parent: ElementPath,
        insert_index: usize,
    },
    WrapInLayer {
        removed: Vec<ElementPath>,
        deleted_rev: Vec<ElementPath>,
        new_layer_index: usize,
    },
    UnwrapLayer {
        removed: Vec<ElementPath>,
        deleted_rev: Vec<ElementPath>,
        new_layer_index: usize,
    },
    MoveElements {
        roots: Vec<ElementPath>,
        at: ElementPath,
        index: usize,
    },
    UnmoveElements {
        roots: Vec<ElementPath>,
        at: ElementPath,
        index: usize,
    },
    DeleteMany {
        deleted_paths: Vec<ElementPath>,
    },
    UndeleteMany {
        deleted_paths: Vec<ElementPath>,
    },
    InsertMany {
        inserted_paths: Vec<ElementPath>,
    },
    UninsertMany {
        inserted_paths: Vec<ElementPath>,
    },
    Sequence(Vec<PathRemap>),
    ClearAll,
    ClearSubtree {
        path: ElementPath,
    },
}

impl PathRemap {
    /// Exact inverse map for undo.
    pub fn inverse(&self) -> PathRemap {
        match self {
            PathRemap::Delete { del_path } => {
                if let Some((&d, parent)) = del_path.split_last() {
                    PathRemap::Insert { parent: parent.to_vec(), index: d }
                } else {
                    self.clone()
                }
            }
            PathRemap::Insert { parent, index } => {
                let mut del_path = parent.clone();
                del_path.push(*index);
                PathRemap::Delete { del_path }
            }
            PathRemap::UnpackGroup { path, child_count } => {
                PathRemap::RewrapGroup { path: path.clone(), child_count: *child_count }
            }
            PathRemap::RewrapGroup { path, child_count } => {
                PathRemap::UnpackGroup { path: path.clone(), child_count: *child_count }
            }
            PathRemap::UnpackWrappedGroup { path, target, child_count } => {
                PathRemap::RewrapWrappedGroup {
                    path: path.clone(),
                    target: target.clone(),
                    child_count: *child_count,
                }
            }
            PathRemap::RewrapWrappedGroup { path, target, child_count } => {
                PathRemap::UnpackWrappedGroup {
                    path: path.clone(),
                    target: target.clone(),
                    child_count: *child_count,
                }
            }
            PathRemap::WrapInGroup { removed, deleted_rev, insert_parent, insert_index } => {
                PathRemap::UnwrapGroup {
                    removed: removed.clone(),
                    deleted_rev: deleted_rev.clone(),
                    insert_parent: insert_parent.clone(),
                    insert_index: *insert_index,
                }
            }
            PathRemap::UnwrapGroup { removed, deleted_rev, insert_parent, insert_index } => {
                PathRemap::WrapInGroup {
                    removed: removed.clone(),
                    deleted_rev: deleted_rev.clone(),
                    insert_parent: insert_parent.clone(),
                    insert_index: *insert_index,
                }
            }
            PathRemap::WrapInLayer { removed, deleted_rev, new_layer_index } => {
                PathRemap::UnwrapLayer {
                    removed: removed.clone(),
                    deleted_rev: deleted_rev.clone(),
                    new_layer_index: *new_layer_index,
                }
            }
            PathRemap::UnwrapLayer { removed, deleted_rev, new_layer_index } => {
                PathRemap::WrapInLayer {
                    removed: removed.clone(),
                    deleted_rev: deleted_rev.clone(),
                    new_layer_index: *new_layer_index,
                }
            }
            PathRemap::MoveElements { roots, at, index } => {
                PathRemap::UnmoveElements {
                    roots: roots.clone(),
                    at: at.clone(),
                    index: *index,
                }
            }
            PathRemap::UnmoveElements { roots, at, index } => {
                PathRemap::MoveElements {
                    roots: roots.clone(),
                    at: at.clone(),
                    index: *index,
                }
            }
            PathRemap::DeleteMany { deleted_paths } => {
                PathRemap::UndeleteMany { deleted_paths: deleted_paths.clone() }
            }
            PathRemap::UndeleteMany { deleted_paths } => {
                PathRemap::DeleteMany { deleted_paths: deleted_paths.clone() }
            }
            PathRemap::InsertMany { inserted_paths } => {
                PathRemap::UninsertMany { inserted_paths: inserted_paths.clone() }
            }
            PathRemap::UninsertMany { inserted_paths } => {
                PathRemap::InsertMany { inserted_paths: inserted_paths.clone() }
            }
            PathRemap::Sequence(steps) => {
                PathRemap::Sequence(steps.iter().rev().map(|s| s.inverse()).collect())
            }
            PathRemap::ClearAll => PathRemap::ClearAll,
            PathRemap::ClearSubtree { path } => PathRemap::ClearSubtree { path: path.clone() },
        }
    }

    /// Map an old document path to its new path, or `None` if deleted.
    pub fn map_path(&self, path: &[usize]) -> Option<ElementPath> {
        match self {
            PathRemap::Delete { del_path } => remap_path_after_delete(path, del_path),
            PathRemap::Insert { parent, index } => Some(remap_path_after_insert(path, parent, *index)),
            PathRemap::UnpackGroup { path: gpath, child_count } => {
                let Some((&g, parent)) = gpath.split_last() else {
                    return Some(path.to_vec());
                };
                if path == gpath.as_slice() {
                    return None;
                }
                let k = parent.len();
                if path.len() > gpath.len() && path.starts_with(gpath) {
                    let mut out = parent.to_vec();
                    out.push(g + path[k + 1]);
                    out.extend_from_slice(&path[k + 2..]);
                    return Some(out);
                }
                if path.len() > k && path[..k] == *parent && path[k] > g {
                    let mut out = path.to_vec();
                    out[k] = out[k] - 1 + *child_count;
                    return Some(out);
                }
                Some(path.to_vec())
            }
            PathRemap::RewrapGroup { path: gpath, child_count } => {
                let Some((&g, parent)) = gpath.split_last() else {
                    return Some(path.to_vec());
                };
                let k = parent.len();
                if path.len() > k && path[..k] == *parent {
                    if path[k] >= g && path[k] < g + *child_count {
                        let mut out = gpath.clone();
                        out.push(path[k] - g);
                        out.extend_from_slice(&path[k + 1..]);
                        return Some(out);
                    }
                    if path[k] >= g + *child_count {
                        let mut out = path.to_vec();
                        out[k] = out[k] + 1 - *child_count;
                        return Some(out);
                    }
                }
                Some(path.to_vec())
            }
            PathRemap::UnpackWrappedGroup { path: gpath, target, child_count } => {
                let Some((&g, parent)) = target.split_last() else {
                    return Some(path.to_vec());
                };
                if path.len() > gpath.len() && path.starts_with(gpath) {
                    let mut out = parent.to_vec();
                    out.push(g + path[gpath.len()]);
                    out.extend_from_slice(&path[gpath.len() + 1..]);
                    return Some(out);
                }
                if path.len() >= target.len() && path.starts_with(target) {
                    return None;
                }
                let k = parent.len();
                if path.len() > k && path[..k] == *parent && path[k] > g {
                    let mut out = path.to_vec();
                    out[k] = out[k] - 1 + *child_count;
                    return Some(out);
                }
                Some(path.to_vec())
            }
            PathRemap::RewrapWrappedGroup { path: gpath, target, child_count } => {
                let Some((&g, parent)) = target.split_last() else {
                    return Some(path.to_vec());
                };
                let k = parent.len();
                if path.len() > k && path[..k] == *parent {
                    if path[k] >= g && path[k] < g + *child_count {
                        let mut out = gpath.clone();
                        out.push(path[k] - g);
                        out.extend_from_slice(&path[k + 1..]);
                        return Some(out);
                    }
                    if path[k] >= g + *child_count {
                        let mut out = path.to_vec();
                        out[k] = out[k] + 1 - *child_count;
                        return Some(out);
                    }
                }
                Some(path.to_vec())
            }
            PathRemap::WrapInGroup { removed, deleted_rev, insert_parent, insert_index } => {
                let mut group_path = insert_parent.clone();
                group_path.push(*insert_index);
                for (j, r) in removed.iter().enumerate() {
                    if path.starts_with(r) {
                        let mut out = group_path;
                        out.push(j);
                        out.extend_from_slice(&path[r.len()..]);
                        return Some(out);
                    }
                }
                let mut q = path.to_vec();
                for d in deleted_rev {
                    q = remap_path_after_delete(&q, d)?;
                }
                Some(remap_path_after_insert(&q, insert_parent, *insert_index))
            }
            PathRemap::UnwrapGroup { removed, deleted_rev, insert_parent, insert_index } => {
                let mut group_path = insert_parent.clone();
                group_path.push(*insert_index);
                if path == group_path.as_slice() {
                    return None;
                }
                if path.len() > group_path.len() && path.starts_with(&group_path) {
                    let j = path[group_path.len()];
                    let r = removed.get(j)?;
                    let mut out = r.clone();
                    out.extend_from_slice(&path[group_path.len() + 1..]);
                    return Some(out);
                }
                let mut q = remap_path_after_delete(path, &group_path)?;
                for d in deleted_rev.iter().rev() {
                    if let Some((&idx, parent)) = d.split_last() {
                        q = remap_path_after_insert(&q, parent, idx);
                    }
                }
                Some(q)
            }
            PathRemap::WrapInLayer { removed, deleted_rev, new_layer_index } => {
                for (j, r) in removed.iter().enumerate() {
                    if path.starts_with(r) {
                        let mut out = vec![*new_layer_index, j];
                        out.extend_from_slice(&path[r.len()..]);
                        return Some(out);
                    }
                }
                let mut q = path.to_vec();
                for d in deleted_rev {
                    q = remap_path_after_delete(&q, d)?;
                }
                Some(q)
            }
            PathRemap::UnwrapLayer { removed, deleted_rev, new_layer_index } => {
                let layer_path = vec![*new_layer_index];
                if path == layer_path.as_slice() {
                    return None;
                }
                if path.len() >= 2 && path[0] == *new_layer_index {
                    let j = path[1];
                    let r = removed.get(j)?;
                    let mut out = r.clone();
                    out.extend_from_slice(&path[2..]);
                    return Some(out);
                }
                let mut q = remap_path_after_delete(path, &layer_path)?;
                for d in deleted_rev.iter().rev() {
                    if let Some((&idx, parent)) = d.split_last() {
                        q = remap_path_after_insert(&q, parent, idx);
                    }
                }
                Some(q)
            }
            PathRemap::MoveElements { roots, at, index } => {
                let k = at.len();
                for (j, r) in roots.iter().enumerate() {
                    if path.starts_with(r) {
                        let mut out = at.clone();
                        out.push(*index + j);
                        out.extend_from_slice(&path[r.len()..]);
                        return Some(out);
                    }
                }
                let mut q = path.to_vec();
                for r in roots.iter().rev() {
                    q = remap_path_after_delete(&q, r)?;
                }
                if q.len() > k && q[..k] == at[..] && q[k] >= *index {
                    q[k] += roots.len();
                }
                Some(q)
            }
            PathRemap::UnmoveElements { roots, at, index } => {
                let landed: Vec<ElementPath> = (0..roots.len())
                    .map(|j| {
                        let mut p = at.clone();
                        p.push(*index + j);
                        p
                    })
                    .collect();
                for (j, lp) in landed.iter().enumerate() {
                    if path.starts_with(lp) {
                        let mut out = roots[j].clone();
                        out.extend_from_slice(&path[lp.len()..]);
                        return Some(out);
                    }
                }
                let mut q = path.to_vec();
                for lp in landed.iter().rev() {
                    q = remap_path_after_delete(&q, lp)?;
                }
                for r in roots {
                    if let Some((&idx, parent)) = r.split_last() {
                        q = remap_path_after_insert(&q, parent, idx);
                    }
                }
                Some(q)
            }
            PathRemap::DeleteMany { deleted_paths } => {
                let mut q = path.to_vec();
                for d in deleted_paths {
                    q = remap_path_after_delete(&q, d)?;
                }
                Some(q)
            }
            PathRemap::UndeleteMany { deleted_paths } => {
                let mut q = path.to_vec();
                for d in deleted_paths.iter().rev() {
                    if let Some((&idx, parent)) = d.split_last() {
                        q = remap_path_after_insert(&q, parent, idx);
                    }
                }
                Some(q)
            }
            PathRemap::InsertMany { inserted_paths } => {
                let mut q = path.to_vec();
                for ip in inserted_paths {
                    if let Some((&idx, parent)) = ip.split_last() {
                        q = remap_path_after_insert(&q, parent, idx);
                    }
                }
                Some(q)
            }
            PathRemap::UninsertMany { inserted_paths } => {
                let mut q = path.to_vec();
                for ip in inserted_paths.iter().rev() {
                    if !ip.is_empty() {
                        q = remap_path_after_delete(&q, ip)?;
                    }
                }
                Some(q)
            }
            PathRemap::Sequence(steps) => {
                let mut q = path.to_vec();
                for step in steps {
                    q = step.map_path(&q)?;
                }
                Some(q)
            }
            PathRemap::ClearAll => None,
            PathRemap::ClearSubtree { path: prefix } => {
                if path.starts_with(prefix) {
                    None
                } else {
                    Some(path.to_vec())
                }
            }
        }
    }
}

/// Normalize `paths` into the Layers-panel drop roots matching `layers_drop::moved`.
fn move_elements_remap(
    doc: &crate::document::document::Document,
    paths: &[ElementPath],
    parent: &ElementPath,
    index: usize,
) -> PathRemap {
    use crate::geometry::element::Element;
    use crate::geometry::live::LiveVariant;
    let panel_row = |p: &ElementPath| -> ElementPath {
        (1..p.len())
            .map(|n| p[..n].to_vec())
            .find(|pref| matches!(doc.get_element(pref), Some(Element::Live(LiveVariant::Transformed(_)))))
            .unwrap_or_else(|| p.clone())
    };
    let mut named: Vec<ElementPath> = paths.iter().map(panel_row).collect();
    named.sort();
    named.dedup();
    let mut roots: Vec<ElementPath> = Vec::new();
    for p in named {
        if !roots.iter().any(|r| p.starts_with(r)) {
            roots.push(p);
        }
    }
    let parent_row = if parent.is_empty() { Vec::new() } else { panel_row(parent) };
    let at: ElementPath = parent_row
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            i - roots.iter().filter(|r| r.len() == k + 1 && r[..k] == parent_row[..k] && r[k] < i).count()
        })
        .collect();
    PathRemap::MoveElements { roots, at, index }
}

/// Carry `old_doc.selection` and `old_doc.selected_layer` onto `new_doc` via
/// `remap`: surviving selected elements keep their new paths, deleted ones
/// leave the selection, and `selected_layer` tracks its top-level layer
/// (clamped if that layer was deleted). Returns `(updated_doc, remap)`.
pub fn remap_selection_and_layer(
    old_doc: &crate::document::document::Document,
    mut new_doc: crate::document::document::Document,
    remap: PathRemap,
) -> (crate::document::document::Document, PathRemap) {
    use crate::document::document::ElementSelection;
    new_doc.selection = old_doc
        .selection
        .iter()
        .filter_map(|es| {
            remap.map_path(&es.path).map(|path| ElementSelection { path, kind: es.kind.clone() })
        })
        .collect();
    new_doc.selected_layer = if new_doc.layers.is_empty() {
        0
    } else {
        let max_layer = new_doc.layers.len() - 1;
        match remap.map_path(&[old_doc.selected_layer]) {
            Some(mapped) if !mapped.is_empty() => mapped[0].min(max_layer),
            _ => old_doc.selected_layer.min(max_layer),
        }
    };
    (new_doc, remap)
}

/// Delete the element at `path`. Returns `true` iff an element was present and
/// removed (an absent path is a no-op that journals nothing). Self-bracketing
/// through `edit_document` (joins an open transaction; opens its own otherwise),
/// so the renderer.rs handler and this arm share ONE mutation body. The deleted
/// element's id (if any) is returned to the caller for `targets`.
pub fn apply_delete_element_at(
    model: &mut Model,
    path: &ElementPath,
) -> (bool, Vec<String>) {
    let doc = model.document().clone();
    let Some(existing) = doc.get_element(path) else {
        return (false, Vec::new());
    };
    let targets: Vec<String> = element_id(existing).into_iter().collect();
    let actual_del = doc.deletion_target(path);
    let (new_doc, remap) = remap_selection_and_layer(
        &doc,
        doc.delete_element(path),
        PathRemap::Delete { del_path: actual_del },
    );
    model.edit_document_with_remap(new_doc, remap);
    (true, targets)
}

/// Delete every currently-selected element (reference-aware delete path). Returns
/// the pre-deletion selection ids (for `targets`) and `true` iff the selection
/// was non-empty (an empty selection is a no-op that journals nothing). The
/// document's serialized selection IS the operand — no params.
pub fn apply_delete_selection(model: &mut Model) -> (bool, Vec<String>) {
    let doc = model.document().clone();
    if doc.selection.is_empty() {
        return (false, Vec::new());
    }
    let targets = controller::selection_to_ids(&doc);
    let mut paths: Vec<ElementPath> = doc
        .selection
        .iter()
        .filter(|es| doc.get_element(&es.path).is_some())
        .map(|es| doc.deletion_target(&es.path))
        .collect();
    paths.sort();
    paths.dedup();
    paths.reverse();
    let mut sim = doc.clone();
    let mut deleted: Vec<ElementPath> = Vec::new();
    for path in paths {
        if sim.get_element(&path).is_some() {
            let actual = sim.deletion_target(&path);
            sim = sim.delete_element(&path);
            deleted.push(actual);
        }
    }
    let new_doc = doc.delete_selection();
    model.edit_document_with_remap(new_doc, PathRemap::DeleteMany { deleted_paths: deleted });
    (true, targets)
}

/// Insert `element` immediately after the element at `path`. The element is taken
/// VERBATIM (value-in-op): whatever id it carries is inserted as-is, so replay is
/// byte-identical to production. Returns the inserted element's id (if any) for
/// `targets`. An empty path is a no-op at the document layer
/// (`insert_element_after` returns the document unchanged); we still journal it
/// only on the renderer's resolved-path contract — the harness fixtures always
/// supply a well-formed path, and the gate would catch a non-effective insert.
pub fn apply_insert_element_after(
    model: &mut Model,
    path: &ElementPath,
    element: crate::geometry::element::Element,
) -> Vec<String> {
    let targets: Vec<String> = element_id(&element).into_iter().collect();
    let doc = model.document().clone();
    let new_doc = doc.insert_element_after(path, element);
    if let Some((&last, parent)) = path.split_last() {
        let parent_len = if parent.is_empty() {
            Some(doc.layers.len())
        } else {
            doc.get_element(&parent.to_vec()).and_then(|e| e.children()).map(|c| c.len())
        };
        if let Some(len) = parent_len {
            let ins_idx = (last + 1).min(len);
            let (remapped, remap) = remap_selection_and_layer(
                &doc,
                new_doc,
                PathRemap::Insert { parent: parent.to_vec(), index: ins_idx },
            );
            model.edit_document_with_remap(remapped, remap);
        } else {
            model.edit_document(new_doc);
        }
    } else {
        model.edit_document(new_doc);
    }
    targets
}

/// Insert `element` at `index` under `parent_path` (an empty `parent_path` inserts
/// into the top-level `layers` array). The element is taken VERBATIM (value-in-op).
/// Returns the inserted element's id (if any) for `targets`. Mirrors renderer.rs's
/// `insert_element_at` body exactly so the production and replay paths agree.
pub fn apply_insert_element_at(
    model: &mut Model,
    parent_path: &ElementPath,
    index: usize,
    element: crate::geometry::element::Element,
) -> Vec<String> {
    let targets: Vec<String> = element_id(&element).into_iter().collect();
    let doc = model.document().clone();
    let mut new_doc = doc.clone();
    if parent_path.is_empty() {
        let idx = index.min(new_doc.layers.len());
        new_doc.layers.insert(idx, element);
        let (remapped, remap) = remap_selection_and_layer(
            &doc,
            new_doc,
            PathRemap::Insert { parent: Vec::new(), index: idx },
        );
        model.edit_document_with_remap(remapped, remap);
    } else {
        let parent_len = doc.get_element(parent_path).and_then(|e| e.children()).map(|c| c.len());
        let mut insert_path = parent_path.clone();
        insert_path.push(index);
        new_doc = new_doc.insert_element_at(&insert_path, element);
        if let Some(len) = parent_len {
            let actual_idx = index.min(len);
            let (remapped, remap) = remap_selection_and_layer(
                &doc,
                new_doc,
                PathRemap::Insert { parent: parent_path.clone(), index: actual_idx },
            );
            model.edit_document_with_remap(remapped, remap);
        } else {
            model.edit_document(new_doc);
        }
    }
    targets
}

// ── OP_LOG.md §9 Phase P5 — the group/layer wrapping verbs ──────────────────
//
// `wrap_in_group` / `wrap_in_layer` / `unpack_group_at` are the highest-structural-
// complexity verbs to journal through `op_apply`: each is a MULTI-STEP mutation
// (collect elements at paths, reverse-delete them, build a container, insert it)
// that must replay as ONE deterministic op. The multi-step algorithm — sort paths
// in document order, collect clones, delete in REVERSE order, build the container,
// insert at the topmost source index (group) / append (layer) — lives ENTIRELY in
// these three Model-level helpers, so the renderer.rs production handlers and the
// op_apply replay arms share ONE mutation body (the byte-gate, OP_LOG.md §6, then
// proves they agree). Each op carries enough to replay byte-identically:
//   - `paths`: the RESOLVED plain index arrays (`[[..],..]`). The renderer
//     represents path lists internally as `{__path__:[..]}` markers; it normalizes
//     them to plain arrays BEFORE building the op, so this layer parses uniformly.
//   - `name` (wrap_in_layer only): the RESOLVED name LITERAL. The renderer evals
//     `active_document.next_layer_name` against the LIVE doc FIRST and journals the
//     result; replay reuses that literal rather than re-deriving a possibly-
//     colliding name from the (now-mutated) tree.
//   - `id` (optional, value-in-op): when the action assigns a container id, it is a
//     LITERAL in the op; absent ⇒ the container is born id-less.
// Hardened reads: a malformed `paths` (not an array of index arrays) or a missing/
// non-Group target SKIPS rather than panicking, and an empty/non-effective edit
// journals nothing (the caller records only on `true`). Elements live in the
// `document.layers` tree (paths, not ids), so `targets` carries the wrapped
// element ids PLUS the container id when assigned (wrap_*), or the unpacked
// children ids (unpack); the byte-gate ignores `targets` (merge metadata).

/// Parse the `paths` op param — a JSON array of index arrays (`[[..],..]`) — into
/// a `Vec<ElementPath>`. Returns `None` if the field is absent or is not an array
/// of arrays of non-negative integers (a malformed payload skips the op rather
/// than panicking). An empty top-level array yields `Some(vec![])`, which the
/// caller treats as a no-op (journals nothing).
fn parse_path_list(v: Option<&serde_json::Value>) -> Option<Vec<ElementPath>> {
    // One entry that is no path makes the whole list malformed (hard skip — no
    // partial wraps).
    v?.as_array()?.iter().map(|item| parse_path(Some(item))).collect()
}

/// The Layers panel's drop: the elements at `paths` under `parent`, by
/// `layers_drop::moved`. A move that the drawing's rules refuse is Ok and
/// changes nothing; a path or a place that does not exist is `MissingTarget`.
/// Returns `(changed, targets)`: the moved elements' ids.
pub fn apply_move_elements(
    model: &mut Model,
    paths: &[ElementPath],
    parent: &ElementPath,
    index: usize,
) -> Result<(bool, Vec<String>), OpError> {
    use super::layers_drop::{moved, Move};
    match moved(model.document(), paths, parent, index) {
        Move::NotThere => Err(OpError::MissingTarget { id: format!("{paths:?} to {index} of {parent:?}") }),
        Move::Refused(_) => Ok((false, Vec::new())),
        Move::Moved(doc, landed) => {
            let remap = move_elements_remap(model.document(), paths, parent, index);
            let ids = landed.iter().filter_map(|p| doc.get_element(p).and_then(element_id)).collect();
            model.edit_document_with_remap(doc, remap);
            Ok((true, ids))
        }
    }
}

/// The `common.id` of an Element-like container's common props, helper for targets.
fn opt_id(common: &crate::geometry::element::CommonProps) -> Option<String> {
    common.id.clone()
}

/// Collect (in sorted document order) clones of the elements at `paths`, plus
/// their ids for `targets`. Returns `(children, child_ids, sorted_paths)`. A path
/// that resolves to nothing is silently dropped (matching the renderer's
/// `get_element` filter); `sorted_paths` is the input sorted ascending (the order
/// both the collect and the reverse-delete depend on).
fn collect_children_for_wrap(
    doc: &crate::document::document::Document,
    paths: &[ElementPath],
) -> (
    Vec<std::rc::Rc<crate::geometry::element::Element>>,
    Vec<String>,
    Vec<ElementPath>,
) {
    use std::rc::Rc;
    let mut sorted: Vec<ElementPath> = paths
        .iter()
        .filter(|p| doc.get_element(p).is_some())
        .map(|p| doc.deletion_target(p))
        .collect();
    sorted.sort();
    let mut children: Vec<Rc<crate::geometry::element::Element>> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut resolved: Vec<ElementPath> = Vec::new();
    for p in sorted {
        if resolved.iter().any(|r| p.starts_with(r.as_slice())) {
            continue;
        }
        if let Some(elem) = doc.get_element(&p) {
            if let Some(id) = element_id(elem) {
                ids.push(id);
            }
            children.push(Rc::new(elem.clone()));
            resolved.push(p);
        }
    }
    (children, ids, resolved)
}

/// Wrap the elements at `paths` in a new Group (OP_LOG.md §9 Phase P5). Collects
/// clones in document order, reverse-deletes the sources, builds a Group carrying
/// them as children (with the optional value-in-op `id`), and inserts it at the
/// TOPMOST source index under the shared parent. Self-bracketing through
/// `edit_document` (joins an open transaction; opens its own otherwise), so the
/// renderer.rs handler and the op_apply arm share ONE mutation body. Returns
/// `(changed, targets)`: `changed` is `false` (no-op, journals nothing) when no
/// source element resolved or the topmost path is empty; `targets` is the wrapped
/// child ids plus the group id when assigned.
pub fn apply_wrap_in_group(
    model: &mut Model,
    paths: &[ElementPath],
    id: Option<&str>,
) -> (bool, Vec<String>) {
    use crate::geometry::element::{Element, GroupElem, CommonProps};
    let doc = model.document().clone();
    let (children, child_ids, sorted) = collect_children_for_wrap(&doc, paths);
    // No source resolved ⇒ nothing to wrap (no-op, journals nothing).
    if children.is_empty() {
        return (false, Vec::new());
    }
    // The insertion site is the topmost (smallest) source path, lifted out of
    // any TransformedElem wrapper (which deletion_target removes along with its
    // child). An empty topmost path is malformed.
    let first = doc.deletion_target(&sorted[0]);
    if first.is_empty() {
        return (false, Vec::new());
    }
    let insert_parent: ElementPath = first[..first.len() - 1].to_vec();
    let insert_index = first[first.len() - 1];
    // Reverse-delete the sources (descending paths keep indices valid).
    let mut new_doc = doc.clone();
    let mut deleted_rev: Vec<ElementPath> = Vec::new();
    for p in sorted.iter().rev() {
        if new_doc.get_element(p).is_some() {
            let actual = new_doc.deletion_target(p);
            new_doc = new_doc.delete_element(p);
            deleted_rev.push(actual);
        }
    }
    // Build the group (value-in-op id when assigned, else id-less).
    let common = CommonProps {
        id: id.map(|s| s.to_string()),
        ..Default::default()
    };
    let mut targets = child_ids;
    if let Some(group_id) = opt_id(&common) {
        targets.push(group_id);
    }
    let group = Element::Group(GroupElem {
        children,
        common,
        isolated_blending: false,
        knockout_group: false,
    });
    // Insert at the topmost index (empty parent ⇒ top-level layers array).
    let (actual_idx, group_path): (usize, ElementPath) = if insert_parent.is_empty() {
        let idx = insert_index.min(new_doc.layers.len());
        new_doc.layers.insert(idx, group);
        (idx, vec![idx])
    } else {
        let idx = new_doc
            .get_element(&insert_parent)
            .and_then(|e| e.children())
            .map_or(insert_index, |c| insert_index.min(c.len()));
        let mut insert_path = insert_parent.clone();
        insert_path.push(insert_index);
        new_doc = new_doc.insert_element_at(&insert_path, group);
        let mut gp = insert_parent.clone();
        gp.push(idx);
        (idx, gp)
    };
    let moves: Vec<(ElementPath, ElementPath)> = sorted
        .iter()
        .enumerate()
        .map(|(j, old_p)| {
            let mut to = group_path.clone();
            to.push(j);
            (old_p.clone(), to)
        })
        .collect();
    new_doc = super::keep_place::keep_place_from_moves(&doc, new_doc, &moves);
    let (new_doc, remap) = remap_selection_and_layer(
        &doc,
        new_doc,
        PathRemap::WrapInGroup {
            removed: sorted,
            deleted_rev,
            insert_parent,
            insert_index: actual_idx,
        },
    );
    model.edit_document_with_remap(new_doc, remap);
    (true, targets)
}

/// Wrap the elements at `paths` in a new top-level Layer with the RESOLVED `name`
/// LITERAL (OP_LOG.md §9 Phase P5). Parallel to `apply_wrap_in_group` but always
/// APPENDS the new Layer to the top-level `layers` array. The `name` is taken
/// VERBATIM — the renderer resolved `next_layer_name` against the live doc before
/// journaling, so replay never re-derives a colliding name. Optional value-in-op
/// `id`. Returns `(changed, targets)`: `changed` is `false` (no-op) when no source
/// resolved; `targets` is the wrapped child ids plus the layer id when assigned.
pub fn apply_wrap_in_layer(
    model: &mut Model,
    paths: &[ElementPath],
    name: &str,
    id: Option<&str>,
) -> (bool, Vec<String>) {
    use crate::geometry::element::{Element, LayerElem, CommonProps};
    let doc = model.document().clone();
    let (children, child_ids, sorted) = collect_children_for_wrap(&doc, paths);
    if children.is_empty() {
        return (false, Vec::new());
    }
    let mut new_doc = doc.clone();
    let mut deleted_rev: Vec<ElementPath> = Vec::new();
    for p in sorted.iter().rev() {
        if new_doc.get_element(p).is_some() {
            let actual = new_doc.deletion_target(p);
            new_doc = new_doc.delete_element(p);
            deleted_rev.push(actual);
        }
    }
    let common = CommonProps {
        name: Some(name.to_string()),
        id: id.map(|s| s.to_string()),
        ..Default::default()
    };
    let mut targets = child_ids;
    if let Some(layer_id) = opt_id(&common) {
        targets.push(layer_id);
    }
    let new_layer = Element::Layer(LayerElem {
        children,
        common,
        isolated_blending: false,
        knockout_group: false,
        color: None,
    });
    let new_layer_idx = new_doc.layers.len();
    new_doc.layers.push(new_layer);
    let moves: Vec<(ElementPath, ElementPath)> = sorted
        .iter()
        .enumerate()
        .map(|(j, old_p)| (old_p.clone(), vec![new_layer_idx, j]))
        .collect();
    let (new_doc, wrapped) =
        super::keep_place::keep_place_from_moves_preserving_off(&doc, new_doc, &moves);
    let (new_doc, base_remap) = remap_selection_and_layer(
        &doc,
        new_doc,
        PathRemap::WrapInLayer { removed: sorted, deleted_rev, new_layer_index: new_layer_idx },
    );
    let remap = if wrapped.is_empty() {
        base_remap
    } else {
        let mut seq = Vec::with_capacity(1 + wrapped.len());
        seq.push(base_remap);
        for wp in wrapped {
            seq.push(PathRemap::RewrapGroup { path: wp, child_count: 1 });
        }
        PathRemap::Sequence(seq)
    };
    model.edit_document_with_remap(new_doc, remap);
    (true, targets)
}

// ── PASTE — R2 and R3 (LAYER_STRUCTURE.md, ratified 2026-07-28) ─────────────
//
// ONE paste body, shared by production (`workspace::clipboard`) and the
// `paste` op verb, so the corpus drives the same code the user does. Before
// this the paste sink lived inside `clipboard_read_and_paste`'s `spawn_local`
// closure over an `Rc<RefCell<AppState>>` and a Dioxus `Signal`, unreachable
// from `cargo test --lib` — LAYER_STRUCTURE.md §8.4 named that gap explicitly.
// Lifting the body out is what closes it; the closure is now a thin caller.

/// One entry of a paste fragment, normalized: an optional LAYER NAME plus the
/// elements that layer held. A fragment entry that is not a layer (a bare
/// element from an internal-clipboard payload) has no name.
///
/// This normalization is the whole reason one body can serve both paste
/// sources. `svg_to_document(text).layers` yields `Element::Layer` entries
/// (named or not); `TabState.clipboard` yields bare elements. Both become the
/// same shape here, so R2/R3 cannot diverge between the two paths.
///
/// **What a layer WEARS comes with what it held.** Flattening drops a layer's
/// name and its place in the stack; its transform, opacity, blend and mask are
/// how its elements look. Another program's turned or scaled group is a layer
/// here (the reader promotes it), and landed without its turn. Such a layer's
/// elements arrive in one group that wears what the layer wore. Its lock is
/// not worn: a paste locks nothing. A layer a live copy draws (its id is in
/// `drawn`) comes as a group too: it has to stay the one thing the copy names.
fn split_fragment_entry(
    entry: &crate::geometry::element::Element,
    drawn: &[String],
) -> (Option<String>, Vec<crate::geometry::element::Element>) {
    use crate::geometry::element::{BlendMode, CommonProps, Element, GroupElem, Transform};
    match entry {
        Element::Layer(l) => {
            let name = l.common.name.as_deref().filter(|n| !n.is_empty()).map(String::from);
            let c = &l.common;
            let wears = c.transform.is_some_and(|t| t != Transform::IDENTITY) || c.opacity != 1.0 || c.mode != BlendMode::default()
                || c.mask.is_some() || l.isolated_blending || l.knockout_group
                || c.id.as_ref().is_some_and(|id| drawn.contains(id));
            if wears && !l.children.is_empty() {
                let group = GroupElem {
                    children: l.children.clone(),
                    common: CommonProps { locked: false, ..c.clone() },
                    isolated_blending: l.isolated_blending,
                    knockout_group: l.knockout_group,
                };
                return (name, vec![Element::Group(group)]);
            }
            (name, l.children.iter().map(|rc| (**rc).clone()).collect())
        }
        other => (None, vec![other.clone()]),
    }
}

/// The layer index a paste that targets the ACTIVE layer would land in, or
/// `None` when it must refuse.
///
/// **THE ONE PLACE THE R2 LOCK REFUSAL LIVES IN THIS PORT.** Both bodies that
/// paste into the active layer call it — [`paste_fragment_into`] (artwork) and
/// [`paste_text_element_into`] (a plain-text clipboard payload) — so a guard on
/// one of them could not leave the other open. `paste_clipboard_text_into`
/// dispatches between exactly those two, and production reaches both.
///
/// Two distinct reasons to refuse, deliberately collapsed into one `None`
/// because both mean "this paste lands nothing": a document with no layers at
/// all, and — RULED by JYH 2026-07-28, LAYER_STRUCTURE.md §15 — an active layer
/// that is effectively locked. The clamp for an out-of-range `selected_layer`
/// is inside
/// [`crate::document::document::Document::active_layer_locked`].
///
/// The twin is JasSwift `activePasteTarget`.
fn active_paste_target(doc: &crate::document::document::Document) -> Option<usize> {
    if doc.layers.is_empty() || doc.active_layer_locked() {
        return None;
    }
    Some(doc.selected_layer.min(doc.layers.len() - 1))
}

/// R3's target layer for a fragment layer named `name`, CREATING it in
/// `new_doc` when it has to. Never refuses: the fragment chose this target, not
/// the artist, so a locked one is diverted around rather than declined (§15.2).
///
/// The walk, in one sentence: take the first of `name`, `name 2`, `name 3`, …
/// that either does not exist (create it, verbatim) or exists and is not
/// effectively locked (append into it).
///
/// **WHY A WALK AND NOT A MINT.** JYH ruled the suffix — "Sky" locked ⇒
/// "Sky 2" — and the precedent named for the shape is
/// [`crate::document::model::advance_next_untitled_past`], which likewise
/// finds a free N rather than always adding one. Stopping at an EXISTING open
/// "Sky 2" instead of minting "Sky 3" is what keeps a repeated paste from
/// manufacturing a layer per repetition; that is the same proliferation
/// argument the VERBATIM naming rule above rests on, applied one step along.
///
/// It terminates by pigeonhole: every iteration either returns or increments
/// `n`, and a document with `k` layers can block at most `k` candidate names.
///
/// The suffix is the ONE place R3's ratified verbatim naming does not hold, and
/// §15.3 states it as an exception rather than leaving it silent.
///
/// The twin is JasSwift `preservingLayerTarget`.
fn preserving_layer_target(
    new_doc: &mut crate::document::document::Document,
    name: &str,
) -> usize {
    use crate::geometry::element::{CommonProps, Element, LayerElem};
    let mut candidate = name.to_string();
    let mut n: usize = 1;
    loop {
        // Match against the WORKING document (see the doc comment), so two
        // fragment layers of one name collapse into one target.
        let found = new_doc.layers.iter().position(|l| match l {
            Element::Layer(le) => le.name() == candidate,
            _ => false,
        });
        match found {
            None => {
                new_doc.layers.push(Element::Layer(LayerElem {
                    children: Vec::new(),
                    common: CommonProps {
                        name: Some(candidate),
                        ..CommonProps::default()
                    },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None,
                }));
                return new_doc.layers.len() - 1;
            }
            // HIDDEN IS NOT LOCKED: only the lock diverts.
            Some(i) if !new_doc.effective_locked(&vec![i]) => return i,
            Some(_) => {
                n += 1;
                candidate = format!("{name} {n}");
            }
        }
    }
}

/// Apply a paste to `doc`, returning the new document, or `None` when nothing
/// was pasted (an empty fragment, or a document with no layers to paste into).
/// PURE — no `Model`, no transaction, no signal.
///
/// `fragment` is the pasted content's top level: layers for an SVG payload,
/// bare elements for an internal-clipboard payload. `offset` is applied to
/// every pasted element in both axes (`paste_in_place` passes 0). The pasted
/// elements become the returned document's selection, in fragment order.
///
/// # `preserve_layers == false` — R2, plain Paste
///
/// Every pasted element lands in the ACTIVE layer, regardless of what layer it
/// came from and regardless of whether the fragment names a layer this document
/// also has. This is Rust's pre-ruling behaviour promoted to canon: where
/// artwork lands must not depend on an invisible property of where it came
/// from, and renaming a layer must not change where paste lands. Swift's
/// name-matching used to fire HERE and no longer does.
///
/// # `preserve_layers == true` — R3, "Paste, preserving layers"
///
/// A fragment layer with a name **appends into the document layer of the same
/// name**, and **creates that layer when no such layer exists**. Reached only
/// from the explicit command — deliberately not a persistent preference, since
/// a hidden mode that changes what Cmd+V does is the same defect R2 rejects.
///
/// Three sub-decisions, each conservative and each BANKED rather than ruled
/// (LAYER_STRUCTURE.md §6 open questions 1 and 2):
///
/// 1. **A created layer takes the fragment's name VERBATIM** — no
///    disambiguation suffix. Verbatim is what "preserving" means, and a
///    disambiguated name would make the second paste of the same fragment
///    create a THIRD layer rather than append. Open question 1 is unresolved:
///    two documents' "Layer 1" can mean different things and this fuses them.
/// 2. **A created layer is appended at the END of `layers`** (top of the
///    z-order), matching `apply_wrap_in_layer`. Nothing has ruled on placement.
/// 3. **An UNNAMED fragment layer, and any bare element, falls back to the
///    ACTIVE layer** — there is no name to preserve or create, so preserve mode
///    degenerates to R2 for it. This is the case that matters most in practice:
///    an in-app copy emits an unnamed layer in both ports (LAYER_STRUCTURE.md
///    §8.1), so "Paste, preserving layers" over an in-app copy behaves exactly
///    like plain Paste. R3 bites on FOREIGN fragments, which is what §2 says it
///    is for.
///
/// Matching is against the WORKING document, so two fragment layers sharing one
/// name collapse into a single created layer (the first creates, the second
/// matches) rather than creating two layers with the same name.
///
/// # A LOCKED TARGET — §15, RULED by JYH 2026-07-28
///
/// **Refuse when the ARTIST chose the target, divert when the FRAGMENT chose
/// it.** The two arms above differ in exactly that, so the lock answer differs
/// with them:
///
/// * **R2's target is the ACTIVE layer, which the artist picked.** A locked one
///   REFUSES — this returns `None`, so nothing lands, nothing is journalled and
///   the paste run does not advance. Landing the artwork somewhere else would
///   silently override an explicit choice, which is worse than declining. The
///   read is [`crate::document::document::Document::active_layer_locked`], the
///   SAME function the greyed-out menu item reads.
/// * **R3's target was named by the incoming fragment.** A locked one DIVERTS
///   to a numerically suffixed sibling — see [`preserving_layer_target`].
/// * **HIDDEN IS NOT LOCKED**, on either arm. Hidden is a visibility state, not
///   a protection, so a hidden target is appended into normally and the artist
///   unhides. Diverting there would manufacture layers to avoid a condition
///   that protects nothing; the asymmetry is deliberate and is JYH's.
///
/// **THE REFUSAL IS WHOLESALE.** A preserving paste whose fragment carries both
/// a divertible named layer and a loose element bound for the locked active
/// layer lands NOTHING, rather than landing the half it can. Everything below
/// mutates a local clone, so any `return None` discards the whole paste
/// atomically. DECIDED HERE, not ruled: §15 speaks about a paste, not about
/// half of one, and a partial paste that silently drops content is the failure
/// mode the whole ruling is written against. Banked in §15 for JYH.
///
/// **IDS ARE TAKEN AS THEY ARE** here. A drawing comes through
/// [`paste_drawing_into`], which has made every one of them free in `doc`.
pub fn paste_fragment_into(
    doc: &crate::document::document::Document,
    fragment: &[crate::geometry::element::Element],
    offset: f64,
    preserve_layers: bool,
) -> Option<crate::document::document::Document> {
    use crate::document::document::ElementSelection;
    use crate::geometry::element::translate_element;
    if doc.layers.is_empty() {
        return None;
    }
    let active = active_paste_target(doc);
    let mut new_doc = doc.clone();
    let mut new_selection: Vec<ElementSelection> = Vec::new();
    let drawn = originals_named(fragment);
    let entries: Vec<_> = fragment.iter().map(|entry| split_fragment_entry(entry, &drawn)).collect();
    // A live copy pasted with its original stays as far from it.
    let moves = crate::document::together::Moves::of(
        entries.iter().flat_map(|(_, children)| children).map(|c| (c, (offset, offset))));

    for (name, children) in entries {
        if children.is_empty() {
            continue;
        }
        let idx = match (preserve_layers, name) {
            (true, Some(n)) => preserving_layer_target(&mut new_doc, &n),
            // R2's target is the artist's own ACTIVE layer, so a locked one
            // REFUSES (§15). `new_doc` is a local clone, so this discards the
            // whole paste — including any sibling an earlier entry created.
            _ => active?,
        };
        for child in &children {
            let mut translated = translate_element(child, offset, offset);
            moves.settle(&mut translated);
            let Some(kids) = new_doc.layers[idx].children_mut() else {
                continue;
            };
            let at = kids.len();
            kids.push(std::rc::Rc::new(translated));
            new_selection.push(ElementSelection::all(vec![idx, at]));
        }
    }

    if new_selection.is_empty() {
        return None;
    }
    // A payload stands on the page: what the layer it lands in wears is taken out.
    let moved = new_selection.iter().map(|es| (es.path.clone(), Vec::new())).collect();
    let mut new_doc = super::keep_place::keep_place(new_doc, &moved);
    new_doc.selection = new_selection;
    Some(new_doc)
}

// ── A LIVE COPY COMES WITH ITS ORIGINAL, AND NO TWO THINGS SHARE AN ID ──────
// SYMBOLS.md §7, Copy and paste. The family is operations/paste_live_copies.json.

/// The ids the live copies in `elems` name, in order (including inside masks).
/// A recording names its sources too, but no file holds its recipe, so none is ever pasted.
fn originals_named<'a>(elems: impl IntoIterator<Item = &'a crate::geometry::element::Element>) -> Vec<String> {
    use crate::geometry::element::{for_each_part_including_masks, Element};
    let mut out = Vec::new();
    for top in elems {
        for_each_part_including_masks(top, &mut |e| {
            if let Element::Live(crate::geometry::live::LiveVariant::Reference(r)) = e {
                out.push(r.target.0.clone());
            }
        });
    }
    out
}

/// The originals the live copies in `elems` need that are not among them, each
/// with those it draws in turn: what a payload has to carry beside `elems` to
/// draw what they draw.
fn originals_needed(
    doc: &crate::document::document::Document,
    elems: &[std::rc::Rc<crate::geometry::element::Element>],
) -> Vec<crate::geometry::element::Element> {
    use crate::geometry::element::{for_each_part_including_masks, Element};
    let ids = |e: &Element| {
        let mut out = std::collections::HashSet::new();
        for_each_part_including_masks(e, &mut |p| out.extend(p.common().id.clone()));
        out
    };
    let mut held: std::collections::HashSet<String> = elems.iter().flat_map(|e| ids(e)).collect();
    let mut waiting = originals_named(elems.iter().map(|e| &**e));
    let mut out: Vec<Element> = Vec::new();
    while let Some(id) = waiting.pop() {
        if held.contains(&id) {
            continue;
        }
        let Some(original) = crate::document::controller::find_element_by_id(doc, &id) else { continue };
        waiting.extend(originals_named([&original]));
        let its = ids(&original);
        // One found before inside this one comes with this one.
        out.retain(|o| !o.common().id.as_ref().is_some_and(|o| its.contains(o)));
        held.extend(its);
        out.push(original);
    }
    out
}

/// A pasted `drawing` fitted to `doc`: its layers, and the originals the
/// document has to be given with them, every id in both free in the document.
///
/// * **Only what is drawn comes.** An original nothing pasted draws is left.
/// * **One the document has is used, not brought:** when the payload was copied
///   from this document (they share a page), whatever was done to the original
///   since; else when it is the same here, down to all it draws in turn. Two
///   files can name two different things alike.
/// * **An id that is taken gets a number** (ruled 2026-07-28: a paste never
///   duplicates an id), the next one nothing here or in the drawing has: `a`
///   becomes `a-2`, `a-2` becomes `a-3`. The live copies that came with it
///   follow. An id that is free stays, so what was cut comes back as itself.
///
/// Swift's twin is `settleNames`.
fn settle_names(
    doc: &crate::document::document::Document,
    drawing: crate::document::document::Document,
) -> (Vec<crate::geometry::element::Element>, Vec<crate::geometry::element::Element>) {
    use crate::geometry::element::{
        for_each_part_including_masks, for_each_part_including_masks_mut, Element,
    };
    use std::collections::{HashMap, HashSet};
    let here = doc.element_ids();
    let ours = drawing.artboards.iter().any(|a| doc.artboards.iter().any(|b| a.id == b.id));
    let find_with_masks = |d: &crate::document::document::Document, target: &str| -> Option<Element> {
        let mut sorted_syms: Vec<&Element> = d.symbols.iter().collect();
        sorted_syms.sort_by(|a, b| {
            a.common().id.as_deref().unwrap_or("")
                .cmp(b.common().id.as_deref().unwrap_or(""))
        });
        let mut found: Option<Element> = None;
        for top in sorted_syms.into_iter().chain(d.layers.iter()) {
            for_each_part_including_masks(top, &mut |e| {
                if found.is_none() && e.common().id.as_deref() == Some(target) {
                    found = Some(e.clone());
                }
            });
            if found.is_some() {
                break;
            }
        }
        found
    };
    let is_the_documents = |id: &str| {
        let (mut seen, mut waiting) = (HashSet::new(), vec![id.to_string()]);
        while let Some(id) = waiting.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            let theirs = find_with_masks(&drawing, &id);
            if theirs != find_with_masks(doc, &id) {
                return false;
            }
            waiting.extend(originals_named(&theirs));
        }
        true
    };
    let mut seen: HashSet<String> = HashSet::new();
    for layer in &drawing.layers {
        for_each_part_including_masks(layer, &mut |e| seen.extend(e.common().id.clone()));
    }
    let mut brought = vec![false; drawing.symbols.len()];
    let mut waiting = originals_named(&drawing.layers);
    while let Some(id) = waiting.pop() {
        if !seen.insert(id.clone()) || (here.contains(&id) && (ours || is_the_documents(&id))) {
            continue;
        }
        for (original, brought) in drawing.symbols.iter().zip(&mut brought) {
            let mut holds = false;
            for_each_part_including_masks(original, &mut |e| holds |= e.common().id.as_ref() == Some(&id));
            if holds && !*brought {
                *brought = true;
                waiting.extend(originals_named([original]));
            }
        }
    }

    let mut taken = drawing.element_ids();
    taken.extend(here.iter().cloned());
    let mut names: HashMap<String, String> = HashMap::new();
    let mut last: HashMap<String, u32> = HashMap::new();
    let mut layers = drawing.layers;
    let mut originals: Vec<Element> = drawing.symbols.into_iter().zip(brought)
        .filter_map(|(original, brought)| brought.then_some(original)).collect();
    for top in layers.iter().chain(&originals) {
        for_each_part_including_masks(top, &mut |e| {
            let Some(old) = e.common().id.as_ref().filter(|id| here.contains(*id) && !names.contains_key(*id)) else { return };
            let (base, n) = match old.rsplit_once('-') {
                Some((base, n)) if !base.is_empty() && (1..=6).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) =>
                    (base, n.parse().unwrap_or(1)),
                _ => (old.as_str(), 1),
            };
            let last = last.entry(base.to_string()).or_insert(1);
            *last = (*last).max(n) + 1;
            while taken.contains(&format!("{base}-{last}")) {
                *last += 1;
            }
            names.insert(old.clone(), format!("{base}-{last}"));
        });
    }
    if !names.is_empty() {
        for top in layers.iter_mut().chain(&mut originals) {
            for_each_part_including_masks_mut(top, &mut |e| {
                if let Some(new) = e.common().id.as_ref().and_then(|id| names.get(id)) {
                    e.common_mut().id = Some(new.clone());
                }
                if let Element::Live(crate::geometry::live::LiveVariant::Reference(r)) = e
                    && let Some(new) = names.get(&r.target.0)
                {
                    r.target.0 = new.clone();
                }
            });
        }
    }
    (layers, originals)
}

/// The pasted document for a drawing's markup, or `None` when nothing lands:
/// refuses ill-formed XML via `try_svg_to_document` rather than allocating a
/// fallback empty layer, then [`settle_names`] and [`paste_fragment_into`].
fn paste_drawing_into(
    doc: &crate::document::document::Document,
    svg: &str,
    offset: f64,
    preserve_layers: bool,
) -> Option<crate::document::document::Document> {
    let drawing = crate::geometry::svg::try_svg_to_document(svg)?;
    let (layers, originals) = settle_names(doc, drawing);
    let mut new_doc = paste_fragment_into(doc, &layers, offset, preserve_layers)?;
    new_doc.symbols.extend(originals);
    Some(new_doc)
}

// ── THE PASTE RUN — "Repeated pastes stack with cumulative offsets" ─────────
//
// `workspace/actions.yaml` §paste has required that sentence since it was
// written, and NEITHER active port implemented it: the second paste landed
// exactly on the first. Both ports were wrong together, so the written
// requirement governs (JYH, 2026-07-28: "follow the spec").
//
// `paste_run_apply` below is THE ONLY PLACE the run moves, in this port. Both
// model-level paste entry points route through it, so the corpus-only `svg`
// param and the production `text` param cannot drift apart — a run implemented
// in one of them would have gone green in half the corpus while production kept
// pasting on one spot.

/// Apply a paste under the run, and advance the run if it landed.
///
/// `payload` is the RAW CLIPBOARD STRING the run is keyed to — see
/// [`crate::document::model::PasteRun`] for why that, and not a copy hook, is
/// what makes the reset rule hold. `base` is the BASE STEP (24pt), not the
/// distance travelled: the Nth consecutive paste of one payload lands at
/// `N * base` from the source, so three pastes sit at 24, 48, 72 and never on
/// top of each other. `body` receives the EFFECTIVE offset and answers with the
/// pasted document, or `None` when there was nothing to paste.
///
/// Four decisions, each stated because the spec sentence says only "repeated
/// pastes stack" and something had to be chosen (the artist-facing prose is in
/// `actions.yaml` §paste; the corpus family is
/// `test_fixtures/operations/paste_stacking.json`):
///
/// 1. **RESET IS KEYED TO WHAT IS PASTED.** A payload that differs from the one
///    the run is counting starts a new run. A copy of DIFFERENT artwork
///    therefore resets it — including an EXTERNAL copy from another
///    application, which no in-app copy hook could see. A copy of the SAME
///    artwork does not, because the slot at `+base` already holds the previous
///    paste. A selection change does NOT reset: paste itself SETS the
///    selection, so a selection-keyed reset would fire after every paste and
///    the requirement would be unimplementable — it could never reach step two.
/// 2. **`paste_in_place` DOES NOT PARTICIPATE.** It passes `base == 0.0` and is
///    ruled to apply no offset; its copy lands on the source, which is not a run
///    slot. So it neither advances the run nor restarts it: 24, 0, 48.
/// 3. **"Paste, Preserving Layers" SHARES THE ONE RUN.** R2 and R3 differ in
///    WHICH LAYER artwork lands in, never in the offset — `actions.yaml` says
///    preserving-layers offsets "exactly as plain Paste does". One `base`, one
///    run, nothing to diverge.
/// 4. **A PASTE THAT LANDS NOTHING DOES NOT ADVANCE THE RUN.** The early return
///    below is before any run write, so an empty clipboard leaves it where it
///    was.
///
/// UNDO restores the run (see [`crate::document::model::Model::undo`]): the
/// `begin_txn` inside `edit_document` captures the PRE-paste run and the advance
/// below happens after the write, so undoing a paste puts the next one exactly
/// where the undone one was rather than skipping a slot.
fn paste_run_apply(
    model: &mut Model,
    payload: &str,
    base: f64,
    body: impl FnOnce(&crate::document::document::Document, f64)
        -> Option<crate::document::document::Document>,
) -> bool {
    let effective = model.paste_run_offset(payload, base);
    let Some(new_doc) = body(model.document(), effective) else {
        return false;
    };
    model.edit_document(new_doc);
    model.advance_paste_run(payload, base);
    true
}

/// `paste_fragment_into` against a `Model`, self-bracketing through
/// `edit_document` and participating in the paste run. Returns `false` (a no-op
/// that journals nothing) when nothing was pasted.
///
/// Takes the fragment MARKUP rather than a parsed fragment, for two reasons: the
/// markup is what the run is keyed to (see [`paste_run_apply`]), and moving the
/// parse in here means the two ports' call sites are identical where they used
/// to differ in shape (`Vec<Element>` vs `[Element]` mapping). Reached only from
/// the `svg` op param, which presupposes the SVG branch was already chosen; the
/// production payload dispatch is [`apply_paste_clipboard_text`].
pub fn apply_paste(
    model: &mut Model,
    svg: &str,
    offset: f64,
    preserve_layers: bool,
) -> bool {
    paste_run_apply(model, svg, offset, |doc, effective| paste_drawing_into(doc, svg, effective, preserve_layers))
}

// ── WHAT THE CLIPBOARD HOLDS DECIDES WHAT PASTE DOES ────────────────────────
// D4 and D5, ratified 2026-07-28: SWIFT IS CANON, Rust drops its
// internal-clipboard fallback (LAYER_STRUCTURE.md §8.3 / §8.6 item 1).
//
// `paste_fragment_into` above answers "where does this fragment land". The two
// functions below answer the question BEFORE it: given the raw clipboard
// payload, is there a fragment at all? Rust used to answer that question with
// INVISIBLE STATE — a non-SVG payload fell through to `TabState.clipboard` and
// re-pasted the last in-app copy, so the artist got artwork they had not
// copied and lost the text they had. That is ruling R2 one level up, and it is
// gone: `TabState.clipboard` no longer exists.
//
// Lifting the dispatch out of `clipboard_read_and_paste`'s `spawn_local`
// closure is also what makes it TESTABLE — `test_fixtures/operations/
// paste_clipboard_text.json` drives these two functions through the `paste`
// verb's `text` param in both ports.

/// The clipboard COPY payload: the selected elements, in SELECTION order, as
/// the children of ONE unnamed layer, serialised as SVG. `None` when nothing
/// is selected (or nothing selected resolves). The originals its live copies
/// need come with them in `<defs>`, and then the document's pages do too: they
/// are how a paste knows its own document ([`settle_names`]). This is the one definition the
/// web app's `selection_to_svg` and the engine's copy reply both use, and it
/// is the shape JasSwift's `copySelection` writes. Not web-gated, so the
/// engine build (the Windows shell's clipboard channel) has it.
pub fn selection_clipboard_svg(doc: &crate::document::document::Document) -> Option<String> {
    use crate::geometry::element::{CommonProps, Element, LayerElem};
    let pairs: Vec<(ElementPath, std::rc::Rc<Element>)> = doc.selection.iter()
        .filter_map(|es| doc.get_element(&es.path).map(|e| (es.path.clone(), std::rc::Rc::new(e.clone()))))
        .collect();
    if pairs.is_empty() {
        return None;
    }
    let moves: Vec<(ElementPath, ElementPath)> = pairs
        .iter()
        .enumerate()
        .map(|(j, (old_p, _))| (old_p.clone(), vec![0, j]))
        .collect();
    let elements: Vec<std::rc::Rc<Element>> = pairs.into_iter().map(|(_, e)| e).collect();
    let symbols = originals_needed(doc, &elements);
    let temp = crate::document::document::Document {
        // NO artboard without an original: `Document::default()` mints one with
        // a fresh id, which made two copies of one selection differ and
        // restarted the paste run on a re-copy. JasSwift's carries none either.
        artboards: if symbols.is_empty() { Vec::new() } else { doc.artboards.clone() },
        symbols,
        layers: vec![Element::Layer(LayerElem {
            children: elements,
            common: CommonProps::default(),
            isolated_blending: false,
            knockout_group: false,
            color: None,
        })],
        selected_layer: 0,
        selection: Vec::new(),
        ..crate::document::document::Document::default()
    };
    let temp = super::keep_place::keep_place_from_moves(doc, temp, &moves);
    Some(crate::geometry::svg::document_to_svg(&temp))
}

/// Does this clipboard payload announce itself as SVG?
///
/// Deliberately a test of how the payload BEGINS (its first element, past the
/// comments and the DOCTYPE other programs write first) rather than a parse
/// attempt: markup copied from a browser (`<b>…</b>`, an HTML fragment) is
/// text the artist wants as text, and handing it to `svg_to_document` would
/// silently yield an empty fragment — a paste that looks like it did nothing.
/// The mirror is Swift `clipboardTextIsSvg`; the corpus pins BOTH accepted
/// prefixes and a rejected-markup case so neither arm can be dropped unseen.
pub fn clipboard_text_is_svg(text: &str) -> bool {
    text.trim().starts_with("<?xml") || crate::geometry::svg::begins_an_svg(text)
}

/// Paste a non-SVG clipboard payload as a Text element in the ACTIVE layer.
///
/// Swift's canon verbatim: the element sits at `(offset, offset + 16)` — the
/// baseline is one 16pt line below the paste origin, so `paste_in_place` puts
/// it at `(0, 16)` — and takes every other parameter's default. It carries NO
/// FILL (SVG's implicit black); that is pinned rather than invented, and
/// banked in LAYER_STRUCTURE.md rather than decided here.
///
/// Field-preserving by construction: it mutates the target layer through
/// `children_mut()` and never rebuilds it from a field list, which is the shape
/// §9.5 of the brief had to repair on the SVG path.
///
/// **A LOCKED ACTIVE LAYER REFUSES** (§15), through the same
/// [`active_paste_target`] the artwork path reads. Text carries no layer
/// structure to preserve, so `preserve_layers` never diverts it and R2's answer
/// is the only one available here.
fn paste_text_element_into(
    doc: &crate::document::document::Document,
    text: &str,
    offset: f64,
) -> Option<crate::document::document::Document> {
    use crate::document::document::ElementSelection;
    use crate::geometry::element::{CommonProps, Element, TextElem};
    let active = active_paste_target(doc)?;
    let mut new_doc = doc.clone();
    let normalized = crate::geometry::tspan::normalize_text_line_breaks(text);
    let elem = Element::Text(TextElem::from_string(
        offset,
        offset + 16.0,
        normalized.into_owned(),
        "sans-serif",
        16.0,
        "normal",
        "normal",
        "none",
        0.0,
        0.0,
        None,
        None,
        CommonProps::default(),
    ));
    let kids = new_doc.layers[active].children_mut()?;
    let at = kids.len();
    kids.push(std::rc::Rc::new(elem));
    new_doc.selection = vec![ElementSelection::all(vec![active, at])];
    let moved = std::collections::HashMap::from([(vec![active, at], Vec::new())]);
    Some(super::keep_place::keep_place(new_doc, &moved))
}

/// Row 862: when clipboard text announces itself as SVG yet is not well-formed
/// XML, return the parameters of `workspace/dialogs/open_refused_notice.yaml`;
/// otherwise `None`. Well-formed SVG (including an empty `<svg/>`), plain text,
/// empty and unreadable clipboards stay silent. Mirrors Swift
/// `pasteRefusedNoticeParams` and Python `paste_refused_notice_params`.
pub fn paste_refused_notice_params(
    text: Option<&str>,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let text = text.filter(|t| !t.is_empty())?;
    if clipboard_text_is_svg(text) && crate::geometry::svg::try_svg_to_document(text).is_none() {
        Some(serde_json::Map::from_iter([(
            "from_clipboard".to_string(),
            serde_json::Value::Bool(true),
        )]))
    } else {
        None
    }
}

/// THE DISPATCH. Given the raw clipboard payload, produce the pasted document
/// — or `None` when there is nothing to paste. PURE: no `Model`, no
/// transaction, no `web_sys`, no `AppState`.
///
/// `text` is `None` when the clipboard READ ITSELF FAILED (the JS promise
/// rejected; Swift's `NSPasteboard.string(forType:)` returned nil) and
/// `Some("")` when the clipboard was readable but empty. **D5 rules both the
/// same way: nothing to paste.** They are kept as distinct inputs rather than
/// collapsed at the call site so the corpus can pin each — an empty clipboard
/// and a broken clipboard are different states, and a future ruling that wants
/// them to differ has a seam to move.
///
/// **D4**: a payload that is not SVG becomes a TEXT ELEMENT holding it. It does
/// NOT fall back to any internal buffer — that fallback was the whole defect.
pub fn paste_clipboard_text_into(
    doc: &crate::document::document::Document,
    text: Option<&str>,
    offset: f64,
    preserve_layers: bool,
) -> Option<crate::document::document::Document> {
    // D5 — unreadable, and readable-but-empty.
    let text = text?;
    if text.is_empty() {
        return None;
    }
    if clipboard_text_is_svg(text) {
        // The same body the `svg` op param reaches. The corpus pins that by
        // file identity: the `text` case and the `svg` case share one golden.
        paste_drawing_into(doc, text, offset, preserve_layers)
    } else {
        // D4. `preserve_layers` has nothing to bite on — there is no fragment
        // layer, therefore no name to preserve — so it degenerates to plain
        // Paste, exactly as an unnamed fragment layer does.
        paste_text_element_into(doc, text, offset)
    }
}

/// `paste_clipboard_text_into` against a `Model`, self-bracketing through
/// `edit_document` and participating in the paste run. Returns `false` (a no-op
/// that journals nothing) when there was nothing on the clipboard to paste.
/// Mirrors `apply_paste`.
///
/// **THE PRODUCTION ENTRY POINT.** `workspace::clipboard::clipboard_read_and_paste`
/// and Swift's `EditClipboard.pasteClipboard` both land here, so this is where
/// the paste run has to reach the artist. The run is keyed to the RAW PAYLOAD —
/// the same string the port read off the system clipboard — which is exactly the
/// identity "the same clipboard content" the spec sentence is about.
///
/// An UNREADABLE clipboard (`None`) returns before the run is consulted at all:
/// there is no payload to key on, and nothing to paste.
pub fn apply_paste_clipboard_text(
    model: &mut Model,
    text: Option<&str>,
    offset: f64,
    preserve_layers: bool,
) -> bool {
    let Some(payload) = text else {
        return false;
    };
    paste_run_apply(model, payload, offset, |doc, effective| {
        paste_clipboard_text_into(doc, Some(payload), effective, preserve_layers)
    })
}

/// Unpack the Group at `path` (OP_LOG.md §9 Phase P5): extract its children,
/// delete the group, and re-insert the children at the vacated position with
/// ascending indices (children keep their ids — NO minting). Self-bracketing
/// through `edit_document`. A non-Group target (or an absent path) is a no-op that
/// journals nothing. Returns `(changed, targets)` where `targets` is the unpacked
/// children's ids.
pub fn apply_unpack_group_at(
    model: &mut Model,
    path: &ElementPath,
) -> (bool, Vec<String>) {
    use crate::geometry::element::Element;
    let doc = model.document().clone();
    // The target must be a Group; anything else (incl. an absent path) is a no-op.
    let children: Vec<Element> = match doc.get_element(path) {
        Some(Element::Group(g)) => g.children.iter().map(|rc| (**rc).clone()).collect(),
        _ => return (false, Vec::new()),
    };
    let targets: Vec<String> = children.iter().filter_map(element_id).collect();
    let n = children.len();
    let del_target = doc.deletion_target(path);
    let mut new_doc = doc.delete_element(path);
    // Insert children at the vacated position, ascending the final index so they
    // land in their original document order at the group's former slot.
    let mut insert_path = del_target.clone();
    let mut moves: Vec<(ElementPath, ElementPath)> = Vec::with_capacity(children.len());
    for (j, child) in children.into_iter().enumerate() {
        let mut old_p = path.clone();
        old_p.push(j);
        moves.push((old_p, insert_path.clone()));
        new_doc = new_doc.insert_element_at(&insert_path, child);
        let last = insert_path.len() - 1;
        insert_path[last] += 1;
    }
    let (new_doc, wrapped) =
        super::keep_place::keep_place_from_moves_preserving_off(&doc, new_doc, &moves);
    if !del_target.is_empty() {
        let unpack_remap = if del_target == *path {
            PathRemap::UnpackGroup { path: path.clone(), child_count: n }
        } else {
            PathRemap::UnpackWrappedGroup {
                path: path.clone(),
                target: del_target,
                child_count: n,
            }
        };
        let (remapped, base_remap) = remap_selection_and_layer(&doc, new_doc, unpack_remap);
        let remap = if wrapped.is_empty() {
            base_remap
        } else {
            let mut seq = Vec::with_capacity(1 + wrapped.len());
            seq.push(base_remap);
            for wp in wrapped {
                seq.push(PathRemap::RewrapGroup { path: wp, child_count: 1 });
            }
            PathRemap::Sequence(seq)
        };
        model.edit_document_with_remap(remapped, remap);
    } else {
        model.edit_document(new_doc);
    }
    (true, targets)
}

// ── OP_LOG.md §9 Phase P6 — set_attr_on_selection ───────────────────────────
//
// `set_attr_on_selection` is a Model-runner verb (effects.rs::run_doc_effect,
// like the already-routed select_rect / copy_selection / move_selection): it
// applies one attribute to every selected element through a `Controller`
// mutator that self-brackets via `edit_document`. Phase 1 supports the two
// brush attributes only — `stroke_brush` (the brush slug) and
// `stroke_brush_overrides` (a compact-JSON override blob); both are path-only
// (non-Path selected elements are left unchanged by the Controller). The op
// carries the RESOLVED value LITERAL (replay has no eval context): the
// production handler evaluates the YAML `value` expr FIRST, then journals the
// resulting string. The empty-string ⇒ clear (None) mapping mirrors the
// pre-P6 inline handler (an empty resolved string switched the brush off).
// Hardened reads: an unknown `attr` or an absent `value` key SKIPS (records
// nothing, never panics — the prior handler treated a missing value as a
// silent clear, which P6 hardens to a no-op skip so the journal carries only
// effective edits). targets = the PRE-mutation selection ids (resolved BEFORE
// the mutation, matching copy/move).

/// Apply one `set_attr_on_selection` brush attribute to `model` (OP_LOG.md §9
/// Phase P6). `attr` selects the Controller mutator; `value` is the RESOLVED
/// literal — `Some(s)` sets, `None` (an empty resolved string) clears. SHARED
/// between `effects.rs::run_doc_effect` (production) and `op_apply` (replay) so
/// the mutation is byte-identical on both paths (the checkpoint_equivalence
/// gate, OP_LOG.md §6). Returns `(changed, targets)`: `changed` is `false`
/// (no-op, journals nothing) for an unknown `attr` OR when the attribute write
/// left every selected element unchanged (e.g. setting the brush a path already
/// carries, or clearing an already-clear brush); `targets` is the pre-mutation
/// selection ids.
pub fn apply_set_attr_on_selection(
    model: &mut Model,
    attr: &str,
    value: Option<String>,
) -> (bool, Vec<String>) {
    // Phase 1: only the two brush attributes are supported. An unknown attr is
    // a hard skip (records nothing) rather than a silent clear.
    if attr != "stroke_brush" && attr != "stroke_brush_overrides" {
        return (false, Vec::new());
    }
    // targets resolve BEFORE the mutation (the brush set never changes which
    // ids are selected, but pre-mutation is the uniform Fork-4 convention and
    // avoids any post-mutation-id hazard).
    let targets = controller::selection_to_ids(model.document());
    // Snapshot the pre-edit layers so we can detect an effective change. The
    // canonical no-op rule (commit_txn) is BLIND to stroke_brush —
    // document_to_test_json omits it — so a stroke_brush-only edit cannot rely
    // on that gate to drop a no-op; we detect it here via Element equality so
    // an ineffective set journals nothing.
    let before = model.document().layers.clone();
    match attr {
        "stroke_brush" => Controller::set_selection_stroke_brush(model, value),
        "stroke_brush_overrides" => {
            Controller::set_selection_stroke_brush_overrides(model, value)
        }
        // Unreachable: guarded above.
        _ => return (false, Vec::new()),
    }
    let changed = model.document().layers != before;
    (changed, targets)
}

// ── OP_LOG.md §9 Phase P7 — the transform trio (scale / rotate / shear) ──────
//
// `scale_transform` / `rotate_transform` / `shear_transform` are the highest-RISK
// verbs to journal: unlike P1–P6 they were NOT bracketed edits at all. The CONFIRM
// apply used to write via `set_document_unbracketed` and inherited its undo step
// from the PREVIEW-SNAPSHOT channel, and no op recorded the matrix. P7 journals
// the CONFIRM by recording one transform op carrying the RESOLVED matrix params
// (the resolved sx/sy or angle or angle+axis+axis_angle, the resolved reference
// point rx/ry, and the resolved scale_strokes/scale_corners flags), and switches
// the confirm apply to a BRACKETED edit. The PREVIEW path stays OUT-OF-BAND
// (OP_LOG.md §8): it keeps writing through the preview-snapshot channel / the
// unbracketed apply and journals NOTHING.
//
// The matrix-application CORE lives in these Model-level helpers, which compose
// the SAME `transform_apply::*` matrix against the selected element paths through
// `edit_document` (self-bracketing: joins an open transaction, opens its own
// otherwise). BOTH the confirm production path (effects.rs) and the op_apply
// replay arms call them, so replay composes the IDENTICAL matrix (the
// checkpoint_equivalence gate, OP_LOG.md §6, proves byte-equality). The shared
// matrix builder + the in-place per-element compose live in `transform_doc_*`
// (the Document-level pure form) so the PREVIEW path can run the same compose
// against an unbracketed write without re-implementing the matrix.
//
// Every param is a RESOLVED LITERAL — replay has no eval context, no
// `state.scale_*`, no `state.transform_reference_point`, no drag coordinates. The
// confirm handler resolves all of them (incl. resolving the reference point from
// `transform_reference_point` at confirm time) BEFORE building the op. For
// `copy:true` the confirm handler FIRST routes `copy_selection` through op_apply
// (journaling a `copy_selection` op, exactly as the P3-era duplicate path does),
// THEN the transform op — TWO ops in the one transaction. Hardened reads: a
// malformed param resolves to a no-op default; an IDENTITY transform (sx=sy=1 /
// angle=0) is a no-op that journals nothing (matching the production identity
// short-circuit). Elements live in the `document.layers` tree (paths, not ids),
// so `targets` carries the PRE-mutation selection ids (resolved BEFORE the
// mutation, matching copy/move); the byte-gate ignores `targets`.

/// True when a scale is the identity (both factors ≈ 1.0). Mirrors the production
/// `scale_apply` short-circuit so a no-op scale journals nothing on both paths.
fn is_scale_identity(sx: f64, sy: f64) -> bool {
    (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9
}

/// Compose `matrix` against every element at `paths` in `doc` (pre-multiplying the
/// element's existing transform), returning the new document. Pure (no Model) so
/// BOTH the bracketed confirm/replay path and the unbracketed PREVIEW path run the
/// IDENTICAL compose. When `stroke_factor` is `Some`, each element's stroke width
/// is multiplied by it (scale_strokes); when `corners` is `Some((sx_abs,sy_abs))`,
/// rounded-rect rx/ry are scaled (scale_corners). Rotate/shear pass `None` for
/// both (they have no stroke/corner options). `paths` is the resolved selection
/// path list; an absent element at a path is silently skipped.
///
/// `pub` because the effects.rs PREVIEW path (out-of-band, unbracketed) calls the
/// SAME compose so the preview matrix is byte-identical to the journaled confirm
/// matrix without re-implementing it.
pub fn compose_matrix_over_paths(
    doc: &crate::document::document::Document,
    paths: &[ElementPath],
    matrix: &crate::geometry::element::Transform,
    stroke_factor: Option<f64>,
    corners: Option<(f64, f64)>,
) -> crate::document::document::Document {
    let mut new_doc = doc.clone();
    for path in paths {
        if let Some(elem) = new_doc.get_element_mut(path) {
            // Compose: matrix * existing (pre-multiply), matching scale_apply.
            let current = elem.common().transform.unwrap_or_default();
            elem.common_mut().transform = Some(matrix.multiply(&current));
            if let Some(f) = stroke_factor {
                scale_elem_stroke_width(elem, f);
            }
            if let Some((sx_abs, sy_abs)) = corners {
                scale_elem_corners(elem, sx_abs, sy_abs);
            }
        }
    }
    new_doc
}

/// ROUTE 4 SLICE 5 (the helm, 2026-10-16 20:27): apply a scale by WRAPPING
/// each element at `paths` in a Transformed wrapper (`matrix`, `scale_strokes`)
/// instead of composing it into a stored transform. The wrapper draws the
/// stroke by its own flag, so no stroke compensation is written. Pure, so preview and confirm run the
/// identical compose (as `compose_matrix_over_paths` does for rotate/shear).
///
/// - A leaf or group: the element, untouched, becomes the child. Scale
///   Corners OFF (`corners` is `Some`) divides the child's radii first, since
///   the wrapper maps them by the matrix. The wrapper carries no id; the child
///   keeps its own (Release Transform hands it back).
/// - An existing wrapper with the SAME flag whose own transform is at most a
///   translation ABSORBS the scale: matrix `S·W·M`, own transform cleared.
///   Any other wrapper is wrapped again. The test is the same for ON and OFF.
/// - A layer path (length 1) is never wrapped (a document's top level holds
///   layers); its children are.
/// - Each selection entry naming a wrapped path becomes `All` (a partial
///   entry's indices would otherwise name the wrapper's points).
/// Twin: JasSwift `wrapScaleOverPaths`.
/// Like [`wrap_scale_over_paths`], also returning the exact [`PathRemap`] for
/// the paths actually newly wrapped (in execution order), so focus paths track
/// them even when both an ancestor and a descendant are selected.
pub fn wrap_scale_over_paths_with_remap(
    doc: &crate::document::document::Document,
    paths: &[ElementPath],
    matrix: &crate::geometry::element::Transform,
    scale_strokes: bool,
    corners: Option<(f64, f64)>,
) -> (crate::document::document::Document, Option<PathRemap>) {
    use crate::document::document::{ElementSelection, SelectionKind};
    use crate::geometry::element::Element;
    use crate::geometry::live::{LiveVariant, TransformedElem};
    let mut targets: Vec<ElementPath> = Vec::new();
    for path in paths {
        if path.len() == 1 {
            let n = doc.get_element(path).and_then(|l| l.children()).map_or(0, |c| c.len());
            targets.extend((0..n).map(|i| vec![path[0], i]));
        } else {
            targets.push(path.clone());
        }
    }
    let mut new_doc = doc.clone();
    let mut steps: Vec<PathRemap> = Vec::new();
    for path in &targets {
        let Some(elem) = new_doc.get_element(path).cloned() else { continue };
        let wrapped = match elem {
            Element::Live(LiveVariant::Transformed(mut t))
                if t.scale_strokes == scale_strokes
                    // A linked mask scales with the element, so wrap outside both.
                    && t.common.mask.as_deref().is_none_or(|m| !m.linked)
                    && t.common.transform.is_none_or(|w| w.a == 1.0 && w.b == 0.0 && w.c == 0.0 && w.d == 1.0) =>
            {
                let w = t.common.transform.take().unwrap_or_default();
                t.matrix = matrix.multiply(&w).multiply(&t.matrix);
                if let Some((sx_abs, sy_abs)) = corners {
                    scale_elem_corners(std::rc::Rc::make_mut(&mut t.child), sx_abs, sy_abs);
                }
                Element::Live(LiveVariant::Transformed(t))
            }
            mut child => {
                if let Some((sx_abs, sy_abs)) = corners {
                    scale_elem_corners(&mut child, sx_abs, sy_abs);
                }
                steps.push(PathRemap::RewrapGroup {
                    path: path.clone(),
                    child_count: 1,
                });
                let lifted_id = child.common_mut().id.take();
                let mut t = TransformedElem::new(
                    std::rc::Rc::new(child), *matrix, scale_strokes);
                t.common.id = lifted_id;
                Element::Live(LiveVariant::Transformed(t))
            }
        };
        new_doc = new_doc.replace_element(path, wrapped);
    }
    new_doc.selection = new_doc.selection.iter().map(|es| {
        if targets.contains(&es.path) {
            ElementSelection { path: es.path.clone(), kind: SelectionKind::All }
        } else {
            es.clone()
        }
    }).collect();
    let remap = if steps.is_empty() {
        None
    } else {
        Some(PathRemap::Sequence(steps))
    };
    (new_doc, remap)
}

pub fn wrap_scale_over_paths(
    doc: &crate::document::document::Document,
    paths: &[ElementPath],
    matrix: &crate::geometry::element::Transform,
    scale_strokes: bool,
    corners: Option<(f64, f64)>,
) -> crate::document::document::Document {
    wrap_scale_over_paths_with_remap(doc, paths, matrix, scale_strokes, corners).0
}

/// The factor the STORED stroke width is multiplied by, so the DRAWN width is
/// what SCALE_TOOL.md § Apply behavior says. The scale is stored as a transform,
/// and a stroke is drawn in the transformed space (drawn = stored ×
/// √|det CTM|), so the transform alone already scales the drawn stroke by
/// √|sx·sy|. Scale Strokes ON: leave the width (`None`). OFF: divide by
/// √|sx·sy|. Exact for a uniform scale; a non-uniform scale under a stored
/// transform draws the stroke anisotropically, which only mapping the
/// coordinates could avoid (a spec question, his: 10-17 pack ask 4).
pub fn stroke_compensation(sx: f64, sy: f64, scale_strokes: bool) -> Option<f64> {
    let f = crate::algorithms::transform_apply::stroke_width_factor(sx, sy);
    // A degenerate scale (a zero factor) collapses the shape: nothing to
    // compensate, and 1/0 would write an infinite width.
    if scale_strokes || f == 0.0 { None } else { Some(1.0 / f) }
}

/// The factors a rounded rect's STORED rx/ry are multiplied by, so the DRAWN
/// radius is what SCALE_TOOL.md § Apply behavior says (Scale Corners ON: the
/// radii scale with the shape; OFF: they keep their size). Under the stored
/// transform the radii are already drawn ×|sx|, ×|sy|: ON leaves them (`None`),
/// OFF divides. Exact for an axis-aligned scale, non-uniform included.
pub fn corner_compensation(sx: f64, sy: f64, scale_corners: bool) -> Option<(f64, f64)> {
    // A degenerate scale (a zero factor) collapses the shape: there is nothing
    // to compensate, and dividing by it would write an infinite radius.
    if scale_corners || sx == 0.0 || sy == 0.0 { None } else { Some((1.0 / sx.abs(), 1.0 / sy.abs())) }
}

/// Multiply an element's stroke-width by `factor` in place (no-op without a
/// stroke). A container has no stroke of its own: the factor reaches every
/// leaf under it, since the container's transform scales them all. Document-layer twin of effects.rs's `scale_element_stroke_width`, kept
/// here so the shared compose does not reach up into the interpreter layer.
fn scale_elem_stroke_width(elem: &mut crate::geometry::element::Element, factor: f64) {
    use crate::geometry::element::Element;
    if let Some(kids) = elem.children_mut() {
        for k in kids.iter_mut() {
            scale_elem_stroke_width(std::rc::Rc::make_mut(k), factor);
        }
        return;
    }
    let strokes = match elem {
        Element::Line(e) => e.stroke.as_mut(),
        Element::Rect(e) => e.stroke.as_mut(),
        Element::Ellipse(e) => e.stroke.as_mut(),
        Element::Polyline(e) => e.stroke.as_mut(),
        Element::Polygon(e) => e.stroke.as_mut(),
        Element::Path(e) => e.stroke.as_mut(),
        Element::Text(e) => e.stroke.as_mut(),
        Element::TextPath(e) => e.stroke.as_mut(),
        _ => None,
    };
    if let Some(s) = strokes {
        s.width *= factor;
    }
}

/// Scale a rounded-rect's rx/ry in place (no-op on other element types). Corner
/// radii are only modeled on the RectElem variant.
fn scale_elem_corners(elem: &mut crate::geometry::element::Element, sx_abs: f64, sy_abs: f64) {
    use crate::geometry::element::Element;
    // A container's transform scales the rects under it, so the factor reaches
    // them, as the stroke factor does.
    if let Some(kids) = elem.children_mut() {
        for k in kids.iter_mut() {
            scale_elem_corners(std::rc::Rc::make_mut(k), sx_abs, sy_abs);
        }
        return;
    }
    if let Element::Rect(e) = elem {
        e.rx *= sx_abs;
        e.ry *= sy_abs;
    }
}

/// The resolved selection path list (in selection order). Both the transform
/// helpers and the production confirm path read this so the compose order is
/// identical.
fn selection_paths(doc: &crate::document::document::Document) -> Vec<ElementPath> {
    doc.selection.iter().map(|es| es.path.clone()).collect()
}

/// Apply a scale around `(rx, ry)` with RESOLVED factors + flags to the selection,
/// self-bracketing through `edit_document` (OP_LOG.md §9 Phase P7). Returns
/// `(changed, targets)`: `changed` is `false` (no-op, journals nothing) for an
/// IDENTITY scale; `targets` is the PRE-mutation selection ids. SHARED between the
/// production confirm path and the op_apply replay arm so the matrix compose is
/// byte-identical (the checkpoint_equivalence gate). Does NOT handle `copy` — the
/// caller journals `copy_selection` as a separate op first (TWO-op transaction).
pub fn apply_scale(
    model: &mut Model,
    sx: f64,
    sy: f64,
    rx: f64,
    ry: f64,
    scale_strokes: bool,
    scale_corners: bool,
    wrap: bool,
) -> (bool, Vec<String>) {
    use crate::algorithms::transform_apply;
    if is_scale_identity(sx, sy) {
        return (false, Vec::new());
    }
    let targets = controller::selection_to_ids(model.document());
    let matrix = transform_apply::scale_matrix(sx, sy, rx, ry);
    let stroke_factor = stroke_compensation(sx, sy, scale_strokes);
    let corners = corner_compensation(sx, sy, scale_corners);
    let paths = selection_paths(model.document());
    // `wrap` (route 4 slice 5, opt-in on the op so recorded ops without it
    // replay as they always did): a wrapper, and no stroke compensation.
    if wrap {
        let (new_doc, remap) =
            wrap_scale_over_paths_with_remap(model.document(), &paths, &matrix, scale_strokes, corners);
        if let Some(rm) = remap {
            model.edit_document_with_remap(new_doc, rm);
        } else {
            model.edit_document(new_doc);
        }
    } else {
        let new_doc = compose_matrix_over_paths(model.document(), &paths, &matrix, stroke_factor, corners);
        model.edit_document(new_doc);
    }
    (true, targets)
}

/// Apply a rotation of `theta_deg` around `(rx, ry)` to the selection,
/// self-bracketing through `edit_document` (OP_LOG.md §9 Phase P7). Rigid — no
/// stroke/corner options. Returns `(changed, targets)`: `changed` is `false` for
/// a zero-angle no-op; `targets` is the PRE-mutation selection ids.
pub fn apply_rotate(
    model: &mut Model,
    theta_deg: f64,
    rx: f64,
    ry: f64,
) -> (bool, Vec<String>) {
    use crate::algorithms::transform_apply;
    if theta_deg.abs() < 1e-9 {
        return (false, Vec::new());
    }
    let targets = controller::selection_to_ids(model.document());
    let matrix = transform_apply::rotate_matrix(theta_deg, rx, ry);
    let paths = selection_paths(model.document());
    let new_doc = compose_matrix_over_paths(model.document(), &paths, &matrix, None, None);
    model.edit_document(new_doc);
    (true, targets)
}

/// Apply a shear of `angle_deg` along `axis` (with `axis_angle_deg` for the custom
/// axis) around `(rx, ry)` to the selection, self-bracketing through
/// `edit_document` (OP_LOG.md §9 Phase P7). Pure shear has determinant 1 so
/// strokes are preserved naturally — no stroke/corner options. Returns
/// `(changed, targets)`: `changed` is `false` for a zero-angle no-op; `targets` is
/// the PRE-mutation selection ids.
pub fn apply_shear(
    model: &mut Model,
    angle_deg: f64,
    axis: &str,
    axis_angle_deg: f64,
    rx: f64,
    ry: f64,
) -> (bool, Vec<String>) {
    use crate::algorithms::transform_apply;
    if angle_deg.abs() < 1e-9 {
        return (false, Vec::new());
    }
    let targets = controller::selection_to_ids(model.document());
    let matrix = transform_apply::shear_matrix(angle_deg, axis, axis_angle_deg, rx, ry);
    let paths = selection_paths(model.document());
    let new_doc = compose_matrix_over_paths(model.document(), &paths, &matrix, None, None);
    model.edit_document(new_doc);
    (true, targets)
}

/// Read a JSON array-of-strings field (the `ids` payload for the move verbs).
/// Non-string entries are dropped; a missing/non-array field yields `[]`.
fn str_list_field(op: &serde_json::Value, key: &str) -> Vec<String> {
    op.get(key)
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// Parse a JSON array of indices into an [`ElementPath`]. Returns `None` if the
/// field is absent or not an array of non-negative integers (a malformed
/// production payload skips the op rather than panicking).
fn parse_path(v: Option<&serde_json::Value>) -> Option<ElementPath> {
    v?.as_array()?.iter().map(|i| {
        // 1.0 is a whole number; `as_u64` knows only one written without a point.
        let f = i.as_f64()?;
        (f >= 0.0 && f.fract() == 0.0).then_some(f as usize)
    }).collect()
}

/// Read a string field, or `None` if absent / not a string.
fn str_field<'a>(op: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    op.get(key).and_then(|v| v.as_str())
}

/// Parse a `transform` field — a 6-element matrix `[a,b,c,d,e,f]` — into a
/// `Transform`, defaulting to identity when absent or malformed (CONCEPTS.md §10
/// `promote`). Hardened: a wrong-length / non-numeric array is identity, never a
/// panic.
fn parse_transform(v: Option<&serde_json::Value>) -> crate::geometry::element::Transform {
    let ident = crate::geometry::element::Transform::IDENTITY;
    let Some(arr) = v.and_then(|v| v.as_array()) else {
        return ident;
    };
    if arr.len() != 6 {
        return ident;
    }
    let m: Vec<f64> = arr.iter().map(|n| n.as_f64().unwrap_or(0.0)).collect();
    crate::geometry::element::Transform {
        a: m[0],
        b: m[1],
        c: m[2],
        d: m[3],
        e: m[4],
        f: m[5],
    }
}

// ── OP_LOG.md §5 Fork 4 / RECORDED_ELEMENTS.md — the id-primary op family ─────
//
// The id-primary verbs `select_by_ids` / `move_by_ids` / `copy_by_ids` promote the
// recorded-recipe vocabulary (input-addressed, side-effect-free) to a first-class
// op family `op_apply` can execute, so a captured recipe IS a replayable journal
// segment (RECORDED_ELEMENTS.md §7) and `capture_recipe` collapses to a pass-through.
// They are ADDITIVE: the selection-relative verbs (`select_rect` / `move_selection`
// / `copy_selection`) keep their params VERBATIM (OP_LOG.md §7 — selection is
// serialized Document state, so the byte-gate reproduces it); this is a NEW family,
// not a params rewrite. The decisive property (OP_LOG.md §7 determinism rule):
// the operand ids come from the OP'S OWN PARAMS, never inferred from doc.selection,
// so snapshot and replay apply identical operands and a recorded recipe survives
// source edits with NO selection dependency.
//
// THE BYTE-GATE RECONCILIATION (OP_LOG.md §6, the gate compares
// document_to_test_json INCLUDING selection): the family is committed as the
// canonical PAIR `[select_by_ids, <op>_by_ids]`, AND each `<op>_by_ids` ALSO
// re-establishes the working selection from its OWN ids before mutating. So the
// replayed selection is byte-identical to `[select_rect, move_selection]` for the
// same elements: `select_by_ids` resolves ids to paths and writes
// `ElementSelection::all(path)` in DOCUMENT ORDER (the same order
// `select_flat`/`select_rect` produces), then the mutator routes through the SAME
// shared `Controller` body (no divergent second mutation path). Hardened reads:
// an unknown id / a non-array params is SKIPPED, never a panic.

/// Walk the element tree (Group/Layer children only — the SAME descent discipline
/// as the IdIndex builder `collect_ref_ids`) collecting `(common.id, path)` for
/// every id-bearing element, in DOCUMENT ORDER. The id-primary selection builder
/// uses this so a `select_by_ids` produces the SAME ordered selection a
/// `select_rect` over the same elements would — the byte-gate reconciliation.
/// Top-level layer ids are NOT resolution targets (mirroring the IdIndex), so the
/// walk starts at each layer's children, exactly like `rebuild_id_index`.
fn id_paths_in_document_order(
    doc: &crate::document::document::Document,
) -> Vec<(String, ElementPath)> {
    fn walk(
        elem: &crate::geometry::element::Element,
        path: &mut ElementPath,
        out: &mut Vec<(String, ElementPath)>,
    ) {
        if let Some(id) = &elem.common().id {
            out.push((id.clone(), path.clone()));
        }
        if let Some(children) = elem.children() {
            for (i, child) in children.iter().enumerate() {
                path.push(i);
                walk(child, path, out);
                path.pop();
            }
        }
    }
    let mut out: Vec<(String, ElementPath)> = Vec::new();
    for (li, layer) in doc.layers.iter().enumerate() {
        if let Some(children) = layer.children() {
            for (ci, child) in children.iter().enumerate() {
                let mut path: ElementPath = vec![li, ci];
                walk(child, &mut path, &mut out);
            }
        }
    }
    out
}

/// Build the selection (in DOCUMENT ORDER) for the elements whose `common.id` is
/// in `ids`, as `ElementSelection::all(path)` entries. Document order — NOT the
/// order of `ids` — so the result is byte-identical to what `select_rect` would
/// produce for the same set (the byte-gate reconciliation). An id that resolves
/// to no element is silently dropped (hardened: a stale/unknown id is a skip).
fn selection_for_ids(
    doc: &crate::document::document::Document,
    ids: &[String],
) -> crate::document::document::Selection {
    use crate::document::document::ElementSelection;
    let wanted: std::collections::HashSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    id_paths_in_document_order(doc)
        .into_iter()
        .filter(|(id, _)| wanted.contains(id.as_str()))
        .map(|(_, path)| ElementSelection::all(path))
        .collect()
}

/// The SELECTION-ONLY verbs: they change `doc.selection` and nothing else, so
/// they are non-undoable and must stay journal-neutral (no transaction is
/// opened for them). Named ONCE so a new selection verb has one place to
/// register. Mirrors JasSwift `isSelectionOnlyVerb`.
fn is_selection_only_verb(name: &str) -> bool {
    matches!(
        name,
        "select_rect" | "select_by_ids" | "select_element" | "select_path" | "select_all"
            | "add_to_selection" | "set_target_layer"
    )
}

/// Resolve `ids` to their selection and write it BY PATH (selection-only,
/// non-undoable — like `select_rect`, this goes through the unbracketed selection
/// write). The id-primary `select_by_ids` body, SHARED by the standalone
/// `select_by_ids` op and by `move_by_ids`/`copy_by_ids` (which re-establish the
/// working selection from their own ids before the mutation). Returns the resolved
/// selection ids (in document order) for `targets`.
pub fn apply_select_by_ids(model: &mut Model, ids: &[String]) -> Vec<String> {
    let selection = selection_for_ids(model.document(), ids);
    Controller::set_selection(model, selection);
    controller::selection_to_ids(model.document())
}

/// Read an f64 field, defaulting to 0.0 (the non-panicking number form).
fn num_field(op: &serde_json::Value, key: &str) -> f64 {
    op.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

// ── The op-error channel (Arc 1 S3) ─────────────────────────────────────────
//
// `op_apply` SIGNALS a rejected op without changing document behavior: the
// silent-skip DOCUMENT semantics are golden-pinned spec (every skip below
// mutates nothing and journals nothing, exactly as before), but the dispatcher
// now reports WHY an op was skipped. The invariant: an op Errs exactly when the
// dispatcher rejects it for a FAULT before `record_op` — a malformed envelope,
// an unknown verb, a missing/mistyped required param, or an addressed target
// that does not exist. Benign no-ops (empty-selection delete, identity
// transforms, move-up-at-top, empty wrap paths) and by-design defaults (missing
// numerics → 0.0, missing index → 0, missing name → "", dangling reference ids,
// field-level type-mismatch skips inside `create_artboard.fields`) stay `Ok` —
// they are fully processed ops whose effect is legitimately nothing. Journals
// only ever contain succeeded ops, so replaying a journal must never Err (the
// fixture runner asserts this, strengthening the checkpoint_equivalence gate).
//
// The five classes are FROZEN (the cross-language taxonomy; fixtures assert the
// bare class name via per-op `expected_error` fields). Detail payloads (the
// param name / verb / target id) are Display-only diagnostics, never asserted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpError {
    /// The op envelope has no string `"op"` verb (or is not an object).
    MalformedEnvelope,
    /// The verb is not in the dispatch vocabulary.
    UnknownVerb { name: String },
    /// A required param is absent from the op object.
    MissingParam { name: &'static str },
    /// A required param is present but has the wrong type / an unaccepted value.
    BadParamType { name: &'static str },
    /// The op addresses a target (id or path) that does not exist.
    MissingTarget { id: String },
}

impl OpError {
    /// The bare class name — the cross-language `expected_error` contract
    /// (fixtures assert exactly this string; detail payloads are diagnostics).
    pub fn class_name(&self) -> &'static str {
        match self {
            OpError::MalformedEnvelope => "MalformedEnvelope",
            OpError::UnknownVerb { .. } => "UnknownVerb",
            OpError::MissingParam { .. } => "MissingParam",
            OpError::BadParamType { .. } => "BadParamType",
            OpError::MissingTarget { .. } => "MissingTarget",
        }
    }
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpError::MalformedEnvelope => write!(f, "MalformedEnvelope"),
            OpError::UnknownVerb { name } => write!(f, "UnknownVerb({name})"),
            OpError::MissingParam { name } => write!(f, "MissingParam({name})"),
            OpError::BadParamType { name } => write!(f, "BadParamType({name})"),
            OpError::MissingTarget { id } => write!(f, "MissingTarget({id})"),
        }
    }
}

/// Classify a failed required-param read: absent key ⇒ `MissingParam`,
/// present-but-unparsable (wrong type / unaccepted value) ⇒ `BadParamType`.
/// The parse helpers (`parse_path` / `str_field` / `parse_element` / …) merge
/// both cases into `None`/failure; this splits them for the error channel.
fn req_err(op: &serde_json::Value, name: &'static str) -> OpError {
    if op.get(name).is_none() {
        OpError::MissingParam { name }
    } else {
        OpError::BadParamType { name }
    }
}

/// Production-routing convenience (OP_LOG.md §9), NOT a dispatch arm: journal a
/// native no-orphan Delete/Cut gesture (the `menu_bar.rs` / `keyboard.rs` fast
/// paths) as a real `delete_selection` op, so the gesture is captured for
/// replay/versioning instead of mutating the document directly. Opens exactly
/// ONE named transaction (one undo step) and routes through `op_apply` — the
/// same path the YAML orphan-confirm action and the sibling apps use. Pass the
/// gesture verb as `txn_name` (e.g. `delete_selection` / `cut_selection`).
/// The op result is discarded: `delete_selection` has no Err path (an
/// empty-selection delete is a benign Ok no-op by the S3 taxonomy), so there
/// is nothing to propagate to the gesture caller.
pub fn journal_delete_selection(model: &mut Model, txn_name: &str) {
    model.with_txn(|m| {
        m.name_txn(txn_name);
        let _ = op_apply(m, &serde_json::json!({ "op": "delete_selection" }));
    });
}

/// The single op dispatcher (OP_LOG.md §4). Applies one primitive op to the
/// model and records it into the open transaction (the `checkpoint_equivalence`
/// gate, §5-6). History-navigation ops (`snapshot`/`undo`/`redo`) manage the
/// transaction boundary / journal cursor and are NOT primitive ops, so they
/// early-return WITHOUT being journaled. `record_op` is a no-op when no
/// transaction is open, so this is safe to call unconditionally.
///
/// Returns `Err(OpError)` exactly when the op was rejected for a fault before
/// `record_op` (Arc 1 S3 — a SIGNAL, not a behavior change: every Err path
/// mutates nothing and journals nothing, byte-identical to the prior silent
/// skip). Benign no-ops and by-design defaults return `Ok(())` — see the
/// `OpError` doc for the frozen taxonomy. Production callers discard the
/// result (`let _ =`); the fixture runners assert it against the per-op
/// `expected_error` fields, and journal replay asserts every op is Ok.
pub fn op_apply(model: &mut Model, op: &serde_json::Value) -> Result<(), OpError> {
    let Some(name) = op["op"].as_str() else {
        // A primitive op with no verb is malformed; skip it (never panic).
        return Err(OpError::MalformedEnvelope);
    };
    // History-navigation ops (OP_LOG.md §5): they manage transaction
    // boundaries / the journal cursor and are NOT primitive ops, so they
    // are never journaled. `snapshot` commits the prior action's
    // transaction (relocated redo-clear) and opens a new one, so the
    // mutator ops that follow JOIN one checkpoint; undo/redo end the open
    // context and move the cursor.
    match name {
        "snapshot" => {
            model.commit_txn();
            model.begin_txn();
            return Ok(());
        }
        "undo" => {
            model.undo();
            return Ok(());
        }
        "redo" => {
            model.redo();
            return Ok(());
        }
        _ => {}
    }
    // OP_LOG.md §9 (Increment 3b-B) — close the subsequent-drag-frame
    // journaling hole. Every verb below except `select_rect` is an UNDOABLE
    // mutation that writes through `edit_document`, which SELF-BRACKETS
    // (begin/write/commit) when no transaction is open. On a bare drag frame
    // (selection.yaml emits `doc.snapshot` only on the FIRST mousemove), that
    // self-commit closes the transaction BEFORE `record_op` runs (so the op is
    // dropped) and before the batch owner's `name_txn`/`commit_txn` fires (so
    // the txn is unnamed). Opening the transaction HERE — and leaving it OPEN —
    // makes `edit_document` JOIN it (in_txn==true ⇒ no self-commit), so
    // `record_op` lands the op and the batch owner (run_effects /
    // run_yaml_effects) names + commits the single transaction. `begin_txn` is
    // a no-op while one is already open, so the harness (which always brackets
    // around `op_apply`) and the snapshot-led first frame are byte-unchanged.
    // `select_rect` is EXCLUDED: it only changes selection (non-undoable,
    // serialized state), so a bare marquee must stay journal-neutral — opening a
    // txn for it would spuriously journal a selection-only batch as an
    // undoable step. `select_by_ids` is the id-primary twin (selection-only,
    // non-undoable), so it is excluded for the identical reason.
    // `select_element` is the path-addressed click seam — selection-only for
    // exactly the same reason as `select_rect`, and excluded on the same
    // grounds. `select_all` (LAYER_STRUCTURE.md §16) and `add_to_selection`
    // join the list for the same reason; the set is named once, in
    // `is_selection_only_verb`, so a new selection verb has ONE place to
    // register rather than a growing `&&` chain that is easy to miss.
    if !is_selection_only_verb(name) && !model.in_txn() {
        model.begin_txn();
    }
    // Fork-4 `targets` (OP_LOG.md §9). Populated for the THREE replay-safe
    // verbs `capture_recipe` consumes; every other verb keeps it empty.
    // `move_selection`/`copy_selection` resolve the source ids BEFORE the
    // mutation (a copy is born id-less; a move can change which ids are
    // selected — pre-mutation avoids the post-mutation-id hazard).
    // `select_rect` resolves AFTER its Controller call (the selection it just
    // established IS the keystone targets).
    let mut targets: Vec<String> = Vec::new();
    if name == "move_selection" || name == "copy_selection" {
        targets = controller::selection_to_ids(model.document());
    }
    match name {
        // ── id-primary op family (OP_LOG.md §5 Fork 4 / RECORDED_ELEMENTS.md) ──
        // Operand ids come from the OP'S OWN PARAMS (never doc.selection), so
        // snapshot and replay apply identical operands (the §7 determinism rule).
        // Each `*_by_ids` re-establishes the working selection from its own ids
        // (via the SHARED `apply_select_by_ids` body) BEFORE routing through the
        // SAME `Controller` mutator the selection-relative verb uses, so the
        // replayed document+selection is byte-identical to `[select_rect, move]`
        // (the byte-gate reconciliation, OP_LOG.md §6).
        "select_by_ids" => {
            // Selection-only / non-undoable (like select_rect): write the
            // resolved selection BY PATH in document order; targets = the
            // resolved ids (the keystone the recipe seeds its working set from).
            let ids = str_list_field(op, "ids");
            targets = apply_select_by_ids(model, &ids);
        }
        "move_by_ids" => {
            // Set the working selection from the OP's ids, then run the SAME
            // mutator `move_selection` uses. targets = the operand ids (from
            // params, resolved to the selection) — never inferred post-mutation.
            let ids = str_list_field(op, "ids");
            targets = apply_select_by_ids(model, &ids);
            Controller::move_selection(model, num_field(op, "dx"), num_field(op, "dy"));
        }
        "copy_by_ids" => {
            // Resolve source selection directly without an intermediate
            // unbracketed selection write so focus/typing state stays aligned
            // until the single remapped copy edit runs.
            let from = str_list_field(op, "from");
            let mut src_sel = selection_for_ids(model.document(), &from);
            crate::document::document::outermost(&mut src_sel);
            targets = src_sel
                .iter()
                .filter_map(|es| model.document().get_element(&es.path).and_then(|e| e.common().id.clone()))
                .collect();
            Controller::copy_selection_of(model, &src_sel, num_field(op, "dx"), num_field(op, "dy"));
        }
        "select_rect" => {
            // `root` (G11): the innermost isolation entry, written by the
            // marquee effect ONLY while isolated, so every op recorded outside
            // isolation carries no key. A present root must be an array of
            // non-negative integers; anything else is BadParamType and the op
            // does not run unscoped (the reference skips it the same way).
            let root: Option<Vec<usize>> = match op.get("root") {
                None => None,
                Some(v) => Some(
                    v.as_array()
                        .and_then(|a| a.iter().map(|i| i.as_u64().map(|n| n as usize)).collect())
                        .ok_or(OpError::BadParamType { name: "root" })?,
                ),
            };
            Controller::select_rect_in(
                model,
                num_field(op, "x"),
                num_field(op, "y"),
                num_field(op, "width"),
                num_field(op, "height"),
                op["extend"].as_bool().unwrap_or(false),
                root.as_deref(),
            );
            // Keystone: the resolved selection is this op's targets, so
            // `capture_recipe` can seed its working set (empty targets ⇒
            // empty recipe). Resolved AFTER the Controller call.
            targets = controller::selection_to_ids(model.document());
        }
        // The path-addressed CLICK seam — the same `Controller::select_element`
        // the Type / Type-on-Path tools call after they create an element, and
        // the site transcripts/LAYER_STRUCTURE.md §13 rules on (its own-flag
        // `locked` read sat one line above an INHERITED `effective_visibility`
        // read). Selection-only and non-undoable, exactly like `select_rect`.
        // Routed through the production Controller mutator, never a copy of it.
        "select_element" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            // A path that names no element is an addressed target that does not
            // exist — the MissingTarget class, not a benign no-op. (A REFUSED
            // select is a different thing: the element is there and the answer
            // is "no", which is `Ok` with an unchanged selection.)
            if model.document().get_element(&path).is_none() {
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            Controller::select_element(model, &path);
            targets = controller::selection_to_ids(model.document());
        }
        // The Layers select square's DIRECT selection (STATUS-jas item 38): the
        // selection becomes exactly the element at `path`. Unlike `select_element`
        // it never lifts a grouped child to its group, as both native trees'
        // squares do not. An absent or empty path is MissingTarget, as for select_element.
        "select_path" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            if path.is_empty() || model.document().get_element(&path).is_none() {
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            Controller::set_selection(
                model,
                vec![crate::document::document::ElementSelection::all(path)],
            );
            targets = controller::selection_to_ids(model.document());
        }
        // The document's TARGET layer, where a new element lands (STATUS-jas
        // item 38 (iii)): the top-level index of `path`, the layer a Layers row
        // belongs to. Selection-class, so a row click costs no undo step, as
        // the web's has since 05-01. An empty path or an absent layer is
        // MissingTarget.
        "set_target_layer" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(&layer) = path.first().filter(|&&i| i < model.document().layers.len()) else {
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            };
            let mut doc = model.document().clone();
            doc.selected_layer = layer;
            model.set_document_unbracketed(doc, crate::document::model::NonUndoableIntent::ActiveLayer);
        }
        // SELECT ALL — transcripts/LAYER_STRUCTURE.md §16 (RULED 2026-07-28):
        // it selects TOP-LEVEL objects, a group counting as ONE. Before this
        // verb nothing shared could reach `select_all` in either port, which is
        // how JasSwift's group-expanding version (a selection containing an
        // element AND its own descendants) survived unadjudicated. Routed
        // through the production `Controller::select_all`, never a copy of it.
        // Selection-only and non-undoable, exactly like `select_rect`.
        "select_all" => {
            Controller::select_all(model);
            targets = controller::selection_to_ids(model.document());
        }
        // The ADDITIVE selection seam — the same `Controller::add_to_selection`
        // the YAML effect `doc.add_to_selection` calls (shift-click). It is the
        // one production site whose contract is "idempotent: no-op if the path
        // is already selected", so it is what a corpus case can use to watch the
        // DEDUP guard that `Selection` being an ordered Vec makes manual
        // (LAYER_STRUCTURE.md §10, "THE MIGRATION HAZARD").
        "add_to_selection" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            if model.document().get_element(&path).is_none() {
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            Controller::add_to_selection(model, &path);
            targets = controller::selection_to_ids(model.document());
        }
        "move_selection" => {
            Controller::move_selection(model, num_field(op, "dx"), num_field(op, "dy"));
        }
        "copy_selection" => {
            Controller::copy_selection(model, num_field(op, "dx"), num_field(op, "dy"));
        }
        "assign_id" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(id) = str_field(op, "id") else {
                return Err(req_err(op, "id"));
            };
            Controller::assign_id(model, &path, id);
        }
        "create_reference" => {
            let Some(target_path) = parse_path(op.get("target_path")) else {
                return Err(req_err(op, "target_path"));
            };
            let Some(target_id) = str_field(op, "target_id") else {
                return Err(req_err(op, "target_id"));
            };
            let Some(ref_id) = str_field(op, "ref_id") else {
                return Err(req_err(op, "ref_id"));
            };
            Controller::create_reference(model, &target_path, target_id, ref_id);
        }
        // Symbols P2 operations (SYMBOLS.md §7). Value-in-op: the ids and
        // paths are read literally from the fixture payload, exactly like
        // the create_reference arm.
        "make_symbol" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(master_id) = str_field(op, "master_id") else {
                return Err(req_err(op, "master_id"));
            };
            let Some(ref_id) = str_field(op, "ref_id") else {
                return Err(req_err(op, "ref_id"));
            };
            Controller::make_symbol(model, &path, master_id, ref_id);
        }
        "place_instance" => {
            let Some(master_id) = str_field(op, "master_id") else {
                return Err(req_err(op, "master_id"));
            };
            let Some(ref_id) = str_field(op, "ref_id") else {
                return Err(req_err(op, "ref_id"));
            };
            Controller::place_instance(model, master_id, ref_id);
        }
        // ── Concept-pack ops (CONCEPTS.md §6-7) ──
        // The two verbs the Concepts panel emits, given journal-replay arms so a
        // placed/edited concept instance survives capture+replay byte-identically
        // (the §7 determinism rule). Both carry every operand VALUE-IN-OP: the
        // concept id, the RESOLVED default params, and the minted elem id (place);
        // the path, param name, and committed value (set). Nothing is re-derived
        // on replay (the registry could have changed), so replay reconstructs the
        // exact Generated instance the live edit produced. A malformed payload
        // SKIPS (never panics, never journals).
        "place_concept_instance" => {
            let Some(concept_id) = str_field(op, "concept_id") else {
                return Err(req_err(op, "concept_id"));
            };
            let Some(elem_id) = str_field(op, "elem_id") else {
                return Err(req_err(op, "elem_id"));
            };
            let params = op
                .get("params")
                .cloned()
                .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));
            Controller::place_concept_instance(model, concept_id, params, elem_id);
        }
        "set_concept_param" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(name) = str_field(op, "name") else {
                return Err(req_err(op, "name"));
            };
            let value = num_field(op, "value");
            Controller::set_concept_param(model, &path, name, value);
        }
        // Apply a concept operation (CONCEPTS.md §9). `op_id` rides as journal
        // metadata (the semantic verb); `changes` is the production-RESOLVED
        // param map (value-in-op) that is actually applied — replay merges it
        // and never re-evaluates the operation's expressions nor consults the
        // registry. Malformed/empty payloads SKIP (the controller no-ops on an
        // empty/non-object `changes`, so nothing journals).
        "apply_concept_operation" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(changes) = op.get("changes") else {
                return Err(OpError::MissingParam { name: "changes" });
            };
            Controller::apply_concept_operation(model, &path, changes);
        }
        // Promote a raw shape to a Generated concept instance (CONCEPTS.md §10 —
        // the fitter / `promote`). Every operand is value-in-op: the detection
        // ran at production time, so replay just rebuilds the element. The
        // `transform` is the 6-element matrix `[a,b,c,d,e,f]` (default identity).
        "promote_to_concept" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(concept_id) = str_field(op, "concept_id") else {
                return Err(req_err(op, "concept_id"));
            };
            let params = op
                .get("params")
                .cloned()
                .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));
            let transform = parse_transform(op.get("transform"));
            Controller::promote_to_concept(model, &path, concept_id, params, transform);
        }
        // The fill/stroke widget's Gradient button (GRADIENT.md §Fill-type
        // coupling): every selected member whose active attribute holds no
        // gradient takes its own solid colour's seed. Selection-relative: the
        // seed is a function of the document the op applies to, so replay
        // rebuilds it.
        "promote_to_gradient" => {
            let Some(fill_on_top) = op.get("fill_on_top").and_then(serde_json::Value::as_bool) else {
                return Err(req_err(op, "fill_on_top"));
            };
            Controller::promote_selection_to_gradient(model, fill_on_top);
        }
        // The fill/stroke widget's Color button (GRADIENT.md §Demotion to
        // solid): every selected member whose active attribute holds a
        // gradient takes its first stop as the solid. Selection-relative, as
        // promote_to_gradient.
        "demote_to_solid" => {
            let Some(fill_on_top) = op.get("fill_on_top").and_then(serde_json::Value::as_bool) else {
                return Err(req_err(op, "fill_on_top"));
            };
            Controller::demote_selection_to_solid(model, fill_on_top);
        }
        "set_selection_fill" => {
            let Some(raw_color) = op.get("color") else {
                return Err(req_err(op, "color"));
            };
            if raw_color.is_null() {
                Controller::set_selection_fill(model, None);
            } else if let Some(s) = raw_color.as_str() {
                if let Some(color) = crate::geometry::element::Color::from_hex(s.trim()) {
                    if let Some(opacity) = op.get("opacity").and_then(serde_json::Value::as_f64) {
                        Controller::set_selection_fill(
                            model,
                            Some(crate::geometry::element::Fill {
                                color,
                                opacity: opacity.clamp(0.0, 1.0),
                            }),
                        );
                    } else {
                        Controller::map_selection_fill(model, |f| {
                            Some(crate::interpreter::colour_host::recolor_fill(f, color))
                        });
                    }
                }
            }
        }
        "edit_selection_color" if str_field(op, "edit") == Some("swap") => Controller::swap_selection_paint(model),
        "swap_selection_arrowheads" => Controller::swap_selection_arrowheads(model),
        "edit_selection_color" => {
            let Some(edit) = str_field(op, "edit") else {
                return Err(req_err(op, "edit"));
            };
            let Some(fill_on_top) = op.get("fill_on_top").and_then(serde_json::Value::as_bool) else {
                return Err(req_err(op, "fill_on_top"));
            };
            let opacity = op.get("opacity").and_then(serde_json::Value::as_f64);
            if edit == "fill_opacity" && opacity.is_none() {
                return Err(req_err(op, "opacity"));
            }
            Controller::edit_selection_color(model, edit, fill_on_top, opacity);
        }
        "detach" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            Controller::detach(model, &path);
        }
        "redefine" => {
            let Some(master_id) = str_field(op, "master_id") else {
                return Err(req_err(op, "master_id"));
            };
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(ref_id) = str_field(op, "ref_id") else {
                return Err(req_err(op, "ref_id"));
            };
            Controller::redefine(model, master_id, &path, ref_id);
        }
        "delete_symbol" => {
            let Some(master_id) = str_field(op, "master_id") else {
                return Err(req_err(op, "master_id"));
            };
            Controller::delete_symbol(model, master_id);
        }
        // Symbols P4 (SYMBOLS.md §4 / Fork F2). Value-in-op: the instance
        // transform is carried in the payload as {a,b,c,d,e,f} (the same
        // matrix shape parsed elsewhere) and applied verbatim.
        "set_instance_transform" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let t = &op["transform"];
            if !t.is_object() {
                return Err(req_err(op, "transform"));
            }
            let transform = crate::geometry::element::Transform {
                a: num_field(t, "a"),
                b: num_field(t, "b"),
                c: num_field(t, "c"),
                d: num_field(t, "d"),
                e: num_field(t, "e"),
                f: num_field(t, "f"),
            };
            Controller::set_instance_transform(model, &path, transform);
        }
        // Structural tree-mutation verbs (OP_LOG.md §9 Phase P4). `delete_at` /
        // `delete_selection` / `insert_after` / `insert_at` mutate the element
        // TREE through the SHARED helpers (apply_delete_element_at /
        // apply_delete_selection / apply_insert_element_after /
        // apply_insert_element_at), so the renderer.rs handlers and these arms
        // share ONE mutation body. The inserting verbs carry the WHOLE element as
        // LITERAL serde JSON (value-in-op, OP_LOG.md §7) — `parse_element`
        // deserializes it defensively (a non-Element value SKIPS). Hardened reads:
        // a missing/malformed path or element early-returns BEFORE record_op, and
        // a no-op edit (absent delete path / empty selection) journals nothing.
        // targets carry the affected element's id (delete_selection → the
        // pre-deletion selection ids).
        "delete_at" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let (changed, t) = apply_delete_element_at(model, &path);
            if !changed {
                // The path resolves to no element — the addressed target is
                // missing (distinct from the benign empty-selection delete).
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            targets = t;
        }
        "delete_selection" => {
            let (changed, t) = apply_delete_selection(model);
            if !changed {
                // Benign no-op: an empty-selection delete is Ok by the S3
                // taxonomy (the operand set is legitimately empty).
                return Ok(());
            }
            targets = t;
        }
        "insert_after" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(element) = parse_element(op) else {
                return Err(req_err(op, "element"));
            };
            targets = apply_insert_element_after(model, &path, element);
        }
        "insert_at" => {
            let Some(parent_path) = parse_path(op.get("parent_path")) else {
                return Err(req_err(op, "parent_path"));
            };
            let Some(element) = parse_element(op) else {
                return Err(req_err(op, "element"));
            };
            // A missing/malformed index defaults to 0 (the renderer's contract:
            // index is a resolved usize; out-of-range clamps in the helper).
            let index = op.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            targets = apply_insert_element_at(model, &parent_path, index, element);
        }
        // Group/layer wrapping verbs (OP_LOG.md §9 Phase P5). The highest-
        // structural-complexity verbs: each is a MULTI-STEP mutation (collect,
        // reverse-delete, build container, insert) that replays as ONE
        // deterministic op through the SHARED helpers (apply_wrap_in_group /
        // apply_wrap_in_layer / apply_unpack_group_at), so the renderer.rs handlers
        // and these arms share ONE mutation body. `paths` is parsed defensively
        // (a malformed list SKIPS before any mutation; an empty list is a no-op
        // that journals nothing). `wrap_in_layer` carries the RESOLVED name LITERAL
        // (replay never re-derives next_layer_name). An optional value-in-op `id`
        // assigns the container's id. A no-op edit (no source resolved / non-Group
        // target) records nothing. targets carry the wrapped/unpacked element ids
        // plus the container id when assigned.
        "wrap_in_group" => {
            let Some(paths) = parse_path_list(op.get("paths")) else {
                return Err(req_err(op, "paths"));
            };
            if paths.is_empty() {
                // Benign no-op: an empty paths list is Ok by the S3 taxonomy
                // (like an empty-selection delete).
                return Ok(());
            }
            let id = str_field(op, "id");
            let (changed, t) = apply_wrap_in_group(model, &paths, id);
            if !changed {
                // Non-empty paths but no source element resolved (or the
                // topmost path is empty) — the addressed targets are missing.
                return Err(OpError::MissingTarget { id: format!("{paths:?}") });
            }
            targets = t;
        }
        // The Layers panel's drop (layers.yaml, Drag-and-Drop).
        "move_elements" => {
            let Some(paths) = parse_path_list(op.get("paths")) else {
                return Err(req_err(op, "paths"));
            };
            let Some(parent) = parse_path(op.get("parent")) else {
                return Err(req_err(op, "parent"));
            };
            let Some(index) = op.get("index").and_then(|v| v.as_u64()) else {
                return Err(req_err(op, "index"));
            };
            if paths.is_empty() {
                // Benign no-op (see wrap_in_group).
                return Ok(());
            }
            let (changed, t) = apply_move_elements(model, &paths, &parent, index as usize)?;
            if !changed {
                return Ok(());
            }
            targets = t;
        }
        "wrap_in_layer" => {
            let Some(paths) = parse_path_list(op.get("paths")) else {
                return Err(req_err(op, "paths"));
            };
            if paths.is_empty() {
                // Benign no-op (see wrap_in_group).
                return Ok(());
            }
            // The name is a RESOLVED literal; a missing name defaults to "" (the
            // renderer always supplies the resolved next_layer_name).
            let name = str_field(op, "name").unwrap_or("").to_string();
            let id = str_field(op, "id");
            let (changed, t) = apply_wrap_in_layer(model, &paths, &name, id);
            if !changed {
                return Err(OpError::MissingTarget { id: format!("{paths:?}") });
            }
            targets = t;
        }
        // PASTE (LAYER_STRUCTURE.md R2/R3). VALUE-IN-OP, and it has to be: the
        // clipboard is EXTERNAL state, so a journaled paste that re-read the
        // clipboard on replay would not be a function of the journal. `svg` is
        // therefore the fragment MARKUP, carried literally — the same string the
        // production path reads off the system clipboard, parsed by the same
        // `svg_to_document`. `preserve_layers` selects R3 over R2 and defaults to
        // false, so a payload that omits it means plain Paste. `offset` defaults
        // to 0.0, which is `paste_in_place`.
        //
        // This arm and `workspace::clipboard::clipboard_read_and_paste` call ONE
        // body (`apply_paste_clipboard_text`), which is the point:
        // LAYER_STRUCTURE.md §5 records that no corpus vector could reach ANY
        // paste behaviour, so R2/R3 would have landed unwatched. A verb that
        // re-implemented the paste instead of routing through the production
        // helper would be a decoy that never goes red.
        //
        // BOTH params also route through `paste_run_apply`, so the cumulative
        // offset run (`actions.yaml` §paste) is the same run whichever one a
        // vector uses. `offset` is therefore the BASE STEP, not the distance
        // travelled: a vector pasting one payload three times at offset 24 lands
        // at 24, 48, 72.
        "paste" => {
            let offset = num_field(op, "offset");
            let preserve = op
                .get("preserve_layers")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            // `text` = the RAW CLIPBOARD PAYLOAD, before any branch is chosen —
            // the D4/D5 dispatch (`paste_clipboard_text.json`). JSON null means
            // the clipboard read FAILED; the empty string means it succeeded and
            // was empty; both are no-ops, and they are distinct inputs so the
            // corpus can pin each. `svg` = the fragment MARKUP, which
            // presupposes the SVG branch was already taken
            // (`paste_layers.json`). Not two paths: a `text` payload that IS
            // SVG lands in the same `paste_fragment_into` body, which the two
            // families pin by SHARING one golden file.
            let changed = if op.get("text").is_some() {
                apply_paste_clipboard_text(
                    model,
                    op.get("text").and_then(|v| v.as_str()),
                    offset,
                    preserve,
                )
            } else {
                let Some(svg) = str_field(op, "svg") else {
                    return Err(req_err(op, "svg"));
                };
                apply_paste(model, svg, offset, preserve)
            };
            if !changed {
                // Benign no-op by the S3 taxonomy: an empty / unreadable
                // clipboard, or an empty / unparseable fragment, is not a
                // missing target.
                return Ok(());
            }
            // `targets` stays EMPTY: paste is not one of the replay-safe verbs
            // `capture_recipe` consumes.
        }
        "unpack_group_at" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let (changed, t) = apply_unpack_group_at(model, &path);
            if !changed {
                // No Group at the path (absent element or a non-Group) — the
                // addressed target is missing.
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            targets = t;
        }
        // The Layers-panel LOCK BUTTON's document work (`actions.yaml`
        // §toggle_element_lock). Until LOCKINHERIT this behaviour lived only
        // behind a Dioxus click handler and a SwiftUI closure, so NO shared
        // fixture could reach it and the materialization design it implemented
        // was watched by nothing cross-language. The verb routes through the
        // SAME pure `Document::toggling_element_lock` the panel calls.
        "toggle_element_lock" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            if model.document().get_element(&path).is_none() {
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            let new_doc = model.document().toggling_element_lock(&path);
            model.edit_document(new_doc);
        }
        // The Layers row's eye and rename commit (STATUS-jas item 38), through
        // the pure `Document::cycling_element_visibility` / `naming_element`.
        "cycle_element_visibility" | "set_element_name" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            if model.document().get_element(&path).is_none() {
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            let new_doc = if name == "cycle_element_visibility" {
                model.document().cycling_element_visibility(&path)
            } else {
                let n = op.get("name").and_then(|v| v.as_str()).unwrap_or("");
                model.document().naming_element(&path, n)
            };
            model.edit_document(new_doc);
        }
        // The Layers solo's write (STATUS-jas item 8): one element's own
        // visibility, by name. A path naming no element is a MissingTarget, as
        // the eye's is; an unknown name is a missing required argument.
        "set_element_visibility" => {
            use crate::geometry::element::Visibility;
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let vis = match op.get("visibility").and_then(|v| v.as_str()) {
                Some("preview") => Visibility::Preview,
                Some("outline") => Visibility::Outline,
                Some("invisible") => Visibility::Invisible,
                _ => return Err(req_err(op, "visibility")),
            };
            if model.document().get_element(&path).is_none() {
                return Err(OpError::MissingTarget { id: format!("{path:?}") });
            }
            let new_doc = model.document().setting_element_visibility(&path, vis);
            model.edit_document(new_doc);
        }
        "lock_selection" => {
            Controller::lock_selection(model);
        }
        "unlock_all" => {
            Controller::unlock_all(model);
        }
        // Row 169: the opacity-mask verbs by name (`doc.op`), each the
        // Controller law the Opacity panel's Make Mask / Release run. `clip`
        // and `invert` are the op's, defaulting false; an element that already
        // has a mask keeps it (`make_mask_on_selection`).
        "make_mask" => {
            let flag = |k: &str| op.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
            Controller::make_mask_on_selection(model, flag("clip"), flag("invert"));
        }
        "release_mask" => {
            Controller::release_mask_on_selection(model);
        }
        // The Opacity menu's Disable / Unlink Opacity Mask (row 172): first-wins
        // toggles of every selected mask, the Controller law.
        // The Opacity panel's Clip and Invert Mask checkboxes (row 169 slice 2):
        // set the field on every selected mask; an element with none is skipped.
        "set_mask_clip" => {
            let clip = op.get("clip").and_then(|v| v.as_bool()).unwrap_or(false);
            Controller::set_mask_clip_on_selection(model, clip);
        }
        "set_mask_invert" => {
            let invert = op.get("invert").and_then(|v| v.as_bool()).unwrap_or(false);
            Controller::set_mask_invert_on_selection(model, invert);
        }
        "toggle_mask_disabled" => {
            Controller::toggle_mask_disabled_on_selection(model);
        }
        "toggle_mask_linked" => {
            Controller::toggle_mask_linked_on_selection(model);
        }
        // The Opacity panel's Make Mask / Release button as ONE verb: release
        // when every selected element has a mask (`selection_has_mask`,
        // `mask_facts`), else make. A behavior `condition:` may read only the
        // event, so the branch on document state lives here.
        "toggle_mask" => {
            let flag = |k: &str| op.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
            if crate::interpreter::mask_facts::mask_facts(model.document()).0 {
                Controller::release_mask_on_selection(model);
            } else {
                Controller::make_mask_on_selection(model, flag("clip"), flag("invert"));
            }
        }
        "hide_selection" => {
            Controller::hide_selection(model);
        }
        "show_all" => {
            Controller::show_all(model);
        }
        // The Object menu's composite verbs by name (`doc.op`), each the
        // production Controller law; none mints an id, so replay re-derives
        // the same edit from the journaled selection.
        "group_selection" => {
            Controller::group_selection(model);
        }
        "ungroup_selection" => {
            Controller::ungroup_selection(model);
        }
        "ungroup_all" => {
            Controller::ungroup_all(model);
        }
        "set_character_attribute" => {
            let Some(path) = parse_path(op.get("path")) else {
                return Err(req_err(op, "path"));
            };
            let Some(attribute) = str_field(op, "attribute") else {
                return Err(req_err(op, "attribute"));
            };
            let Some(value) = str_field(op, "value") else {
                return Err(req_err(op, "value"));
            };
            let char_start = op.get("char_start").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let char_end = op.get("char_end").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            Controller::set_character_attribute(
                model, &path, char_start, char_end, attribute, value,
            );
        }
        // set_attr_on_selection (OP_LOG.md §9 Phase P6). A Model-runner verb
        // (effects.rs), routed through the SHARED `apply_set_attr_on_selection`
        // helper so production and replay run the SAME Controller mutator. The op
        // carries the RESOLVED `attr` + `value` LITERAL: an absent `value` key
        // SKIPS (the prior handler silently cleared on a missing value; P6
        // hardens that to a no-op skip), and an empty `value` string maps to a
        // CLEAR (None). An unknown attr or an ineffective edit records nothing.
        // targets = pre-mutation selection ids.
        "set_attr_on_selection" => {
            let Some(attr) = str_field(op, "attr") else {
                return Err(req_err(op, "attr"));
            };
            // An unsupported attribute is a param whose value is outside the
            // accepted domain — BadParamType (classified here so the helper's
            // merged `changed=false` can stay the benign ineffective-edit Ok
            // below). Behavior-identical: the helper skips the same way.
            if attr != "stroke_brush" && attr != "stroke_brush_overrides" {
                return Err(OpError::BadParamType { name: "attr" });
            }
            // A missing `value` key is a hard skip (no silent clear). When
            // present, an empty string clears (None); a non-empty string sets.
            let Some(value_field) = op.get("value") else {
                return Err(OpError::MissingParam { name: "value" });
            };
            let value = value_field
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            let attr = attr.to_string();
            let (changed, t) = apply_set_attr_on_selection(model, &attr, value);
            if !changed {
                // Benign no-op: the write left every selected element
                // unchanged (or the selection is empty) — Ok by the taxonomy.
                return Ok(());
            }
            targets = t;
        }
        // Transform trio (OP_LOG.md §9 Phase P7). `scale_transform` /
        // `rotate_transform` / `shear_transform` journal the CONFIRM apply of the
        // Scale/Rotate/Shear tools through the SHARED helpers (apply_scale /
        // apply_rotate / apply_shear), so the production confirm path and these
        // replay arms compose the IDENTICAL matrix (the byte-gate, OP_LOG.md §6).
        // Each op carries RESOLVED LITERALS only — the factors/angle/axis, the
        // resolved reference point rx/ry, and (scale) the scale_strokes/
        // scale_corners flags; replay never reads state.scale_* /
        // transform_reference_point / drag coordinates. An IDENTITY transform is a
        // no-op that journals nothing. The PREVIEW path does NOT route here (it
        // stays out-of-band on the preview-snapshot channel, OP_LOG.md §8). For
        // copy=true the production confirm path journals `copy_selection` as a
        // SEPARATE op before the transform op (two ops in one txn). targets =
        // pre-mutation selection ids.
        "scale_transform" => {
            let sx = num_field(op, "sx");
            let sy = num_field(op, "sy");
            let rx = num_field(op, "rx");
            let ry = num_field(op, "ry");
            // Flags default to the production defaults when absent (scale_strokes
            // on, scale_corners off) — but the op always carries them resolved.
            let scale_strokes = op.get("scale_strokes").and_then(|v| v.as_bool()).unwrap_or(true);
            let scale_corners = op.get("scale_corners").and_then(|v| v.as_bool()).unwrap_or(false);
            // `wrap` absent is the stored-transform scale every recorded op
            // before route 4 slice 5 meant; present and true, the wrapper.
            let wrap = op.get("wrap").and_then(|v| v.as_bool()).unwrap_or(false);
            let (changed, t) = apply_scale(model, sx, sy, rx, ry, scale_strokes, scale_corners, wrap);
            if !changed {
                // Benign no-op: an identity transform is Ok by the S3 taxonomy.
                return Ok(());
            }
            targets = t;
        }
        "rotate_transform" => {
            let angle = num_field(op, "angle");
            let rx = num_field(op, "rx");
            let ry = num_field(op, "ry");
            let (changed, t) = apply_rotate(model, angle, rx, ry);
            if !changed {
                // Benign no-op: a zero-angle rotation is Ok by the S3 taxonomy.
                return Ok(());
            }
            targets = t;
        }
        "shear_transform" => {
            let angle = num_field(op, "angle");
            // axis defaults to "horizontal" when absent; the production confirm
            // path always supplies a resolved axis string.
            let axis = str_field(op, "axis").unwrap_or("horizontal").to_string();
            let axis_angle = num_field(op, "axis_angle");
            let rx = num_field(op, "rx");
            let ry = num_field(op, "ry");
            let (changed, t) = apply_shear(model, angle, &axis, axis_angle, rx, ry);
            if !changed {
                // Benign no-op: a zero-angle shear is Ok by the S3 taxonomy.
                return Ok(());
            }
            targets = t;
        }
        // Boolean ops (OP_LOG.md §9 trap: these were NOT in apply_op — added
        // for the boolean_union_simplify_grouping pin). The destructive
        // boolean combines the ≥2 selected sibling paths; `simplify` refits
        // the (now-selected) output. Both write via edit_document, joining
        // the harness transaction so the pair is one journaled Transaction.
        "boolean_union" => {
            Controller::apply_destructive_boolean(
                model,
                "union",
                &crate::document::controller::BooleanOptions::default(),
            );
        }
        "simplify" => {
            let precision = op.get("precision").and_then(|v| v.as_f64()).unwrap_or(0.5);
            Controller::simplify_selection(model, precision);
        }
        // Print-config field setters (OP_LOG.md §9 Phase P1). The eight
        // doc.* print-config verbs journal real ops: each op carries a RESOLVED
        // `field`/`value` (and `index` for ink) — the value is a literal, NOT a
        // YAML expr (replay has no eval context). Routes through the SAME
        // `apply_print_config_field` helper as renderer.rs, so the mutation is
        // byte-identical on the production and replay paths. A type-mismatch
        // skip mutates nothing AND records nothing (early-return before
        // `record_op`), so the journal carries only effective edits.
        // `targets` stays EMPTY: this is document-global config, and the
        // checkpoint_equivalence gate compares documents, not metadata.
        v if PRINT_CONFIG_VERBS.contains(&v) => {
            let Some(field) = str_field(op, "field") else {
                return Err(req_err(op, "field"));
            };
            let Some(value) = op.get("value") else {
                return Err(OpError::MissingParam { name: "value" });
            };
            // `index` is read defensively (only set_output_ink_field uses it);
            // a missing/malformed index defaults to 0, which the helper's
            // `inks.get_mut(index)` bounds-checks (out-of-range ⇒ skip).
            let index = op.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            // Clone `field`/`value` out of the borrow so `apply_…` can take
            // `&mut model` (the helper borrows the model mutably).
            let field = field.to_string();
            let value = value.clone();
            if !apply_print_config_field(model, v, &field, &value, index) {
                // Type-mismatch / unknown-field / out-of-range-ink-index skip:
                // nothing mutated, so journal nothing. The helper merges the
                // three; the class is BadParamType (the field/value pair did
                // not apply) with `value` as the best-effort detail name.
                return Err(OpError::BadParamType { name: "value" });
            }
        }
        // Artboard doc.* setters (OP_LOG.md §9 Phase P2). Each carries RESOLVED
        // literals; the helper skips (returns false) on a malformed payload, a
        // type mismatch, a missing id, or a no-op edit, in which case we journal
        // nothing. `targets` carries the written artboard id(s); the
        // document-global options setter keeps it empty.
        "set_artboard_field" => {
            let Some(id) = str_field(op, "id") else {
                return Err(req_err(op, "id"));
            };
            let Some(field) = str_field(op, "field") else {
                return Err(req_err(op, "field"));
            };
            let Some(value) = op.get("value") else {
                return Err(OpError::MissingParam { name: "value" });
            };
            let id = id.to_string();
            let field = field.to_string();
            let value = value.clone();
            // Split the helper's merged `false` for the error channel: a
            // missing artboard is MissingTarget; an existing artboard with a
            // field/value that did not apply is BadParamType. The existence
            // pre-check reads the same document the helper clones, so the
            // behavior (skip, journal nothing) is unchanged.
            if !model.document().artboards.iter().any(|a| a.id == id) {
                return Err(OpError::MissingTarget { id });
            }
            if !apply_set_artboard_field(model, &id, &field, &value) {
                return Err(OpError::BadParamType { name: "value" });
            }
            targets = vec![id];
        }
        "set_artboard_options_field" => {
            let Some(field) = str_field(op, "field") else {
                return Err(req_err(op, "field"));
            };
            let Some(value) = op.get("value") else {
                return Err(OpError::MissingParam { name: "value" });
            };
            let field = field.to_string();
            let value = value.clone();
            if !apply_set_artboard_options_field(model, &field, &value) {
                // Non-bool value / unknown field (the helper merges both) —
                // BadParamType with `value` as the best-effort detail name.
                return Err(OpError::BadParamType { name: "value" });
            }
            // Document-global config ⇒ empty targets (the gate compares
            // documents, not metadata).
        }
        "delete_artboard_by_id" => {
            let Some(id) = str_field(op, "id") else {
                return Err(req_err(op, "id"));
            };
            let id = id.to_string();
            if !apply_delete_artboard_by_id(model, &id) {
                // No artboard with this id — the addressed target is missing.
                return Err(OpError::MissingTarget { id });
            }
            targets = vec![id];
        }
        "move_artboards_up" => {
            let ids = str_list_field(op, "ids");
            if !apply_move_artboards_up(model, &ids) {
                // Benign no-op: move-up-at-top (or ids that select nothing)
                // is Ok by the S3 taxonomy.
                return Ok(());
            }
            targets = ids;
        }
        "move_artboards_down" => {
            let ids = str_list_field(op, "ids");
            if !apply_move_artboards_down(model, &ids) {
                // Benign no-op (see move_artboards_up).
                return Ok(());
            }
            targets = ids;
        }
        // Artboard id-minting verbs (OP_LOG.md §9 Phase P3). VALUE-IN-OP: the id
        // was minted ONCE at production capture time and recorded as a LITERAL in
        // the op params (`id` for create, `new_id` for duplicate); this arm reads
        // it VERBATIM and NEVER mints / NEVER taps entropy / NEVER runs the
        // collision-retry, so replay is a pure deterministic function of the
        // journal. All other params (fields / name / offsets) are RESOLVED
        // literals too (replay has no eval context). targets carry the new id.
        "create_artboard" => {
            // A missing/empty id is a malformed payload — skip rather than mint
            // (this arm must NEVER mint). The harness + production always supply
            // the literal minted id. An absent id is MissingParam; a present
            // non-string / empty id is BadParamType (req_err splits them).
            let Some(id) = str_field(op, "id").filter(|s| !s.is_empty()) else {
                return Err(req_err(op, "id"));
            };
            let id = id.to_string();
            // `fields` is an optional RESOLVED override object; absent ⇒ defaults.
            let fields = op.get("fields").cloned().unwrap_or(serde_json::Value::Null);
            apply_create_artboard(model, &id, &fields);
            targets = vec![id];
        }
        "duplicate_artboard" => {
            // Both the source id and the (already-minted) new_id are required
            // literals; either missing ⇒ skip (never mint). A missing source
            // artboard is a no-op that journals nothing.
            let Some(source_id) = str_field(op, "id").filter(|s| !s.is_empty()) else {
                return Err(req_err(op, "id"));
            };
            let Some(new_id) = str_field(op, "new_id").filter(|s| !s.is_empty()) else {
                return Err(req_err(op, "new_id"));
            };
            let source_id = source_id.to_string();
            let new_id = new_id.to_string();
            // `name` is the RESOLVED next-artboard name (derived at production
            // time, NOT re-derived on replay); offsets default to 0.0 if absent.
            let name = str_field(op, "name").unwrap_or("").to_string();
            let ox = num_field(op, "offset_x");
            let oy = num_field(op, "offset_y");
            if !apply_duplicate_artboard(model, &source_id, &new_id, &name, ox, oy) {
                // No artboard with the source id — the addressed target is
                // missing.
                return Err(OpError::MissingTarget { id: source_id });
            }
            targets = vec![new_id];
        }
        // Unknown verb: a malformed/unsupported production payload is skipped
        // rather than panicking. (The harness corpus only carries known verbs,
        // so this never fires under test — the byte-gate would catch a typo.)
        _ => return Err(OpError::UnknownVerb { name: name.to_string() }),
    }
    // Capture the op into the open transaction so the journal replays to
    // the same document — the checkpoint_equivalence gate (OP_LOG.md §5-6).
    // `targets` (Fork 4) is populated above for the three replay-safe verbs;
    // empty for every other verb (the gate compares documents, not metadata,
    // so empty is fine there). record_op is a no-op when no transaction is open.
    model.record_op(crate::document::op_log::PrimitiveOp {
        op: name.to_string(),
        params: op.clone(),
        targets,
    });
    Ok(())
}

/// PASTE AND LAYER STRUCTURE — the cases the shared corpus CANNOT reach.
///
/// `test_fixtures/operations/paste_layers.json` is the primary gate for R2/R3
/// and it is cross-language. These probes exist for exactly two shapes that
/// family cannot express, and each says which:
///
/// 1. **LOCKED and HIDDEN target layers.** This used to read "the corpus is
///    structurally blind to the locked case, because the SVG codec does not
///    persist `locked` AT ALL". `jas:locked` (§13.1) retired that on
///    2026-07-28, the behaviour was RULED the same day (§15), and
///    `test_fixtures/operations/paste_locked_layers.json` is now the primary,
///    CROSS-LANGUAGE gate for it. These probes are demoted to a per-port second
///    opinion on the same rules, and they keep two things the corpus still
///    cannot express: a HIDDEN target seeded directly rather than through a
///    `hide_selection` op, and a locked target that is not reachable from any
///    fixture document.
/// 2. **A BARE-ELEMENT fragment** — the internal-clipboard payload shape
///    (`TabState.clipboard: Vec<Element>`, Rust-only per LAYER_STRUCTURE.md
///    §8.1). The `paste` op verb feeds `svg_to_document(...).layers`, which is
///    always layers, so the corpus only ever exercises the SVG shape. This is
///    the second half of "both the SVG path and the internal path must obey
///    R2/R3".
///
/// Every probe asserts VALUES (layer names, child counts, geometry), never
/// whole-struct equality — a field-list-free comparison is structurally blind
/// to geometry.
#[cfg(test)]
mod paste_layer_structure_tests {
    use super::*;
    use crate::document::document::Document;
    use crate::geometry::element::{
        Color, CommonProps, Element, Fill, LayerElem, RectElem, Visibility,
    };
    use std::rc::Rc;

    fn rect(x: f64, y: f64) -> Element {
        Element::Rect(RectElem {
            x,
            y,
            width: 10.0,
            height: 10.0,
            rx: 0.0,
            ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        })
    }

    fn layer(name: &str, children: Vec<Element>, common: CommonProps) -> Element {
        Element::Layer(LayerElem {
            children: children.into_iter().map(Rc::new).collect(),
            common: CommonProps {
                name: Some(name.to_string()),
                ..common
            },
            isolated_blending: false,
            knockout_group: false,
            color: None,
        })
    }

    /// Document: `Base` (one rect at origin, active) + a second layer the
    /// caller styles.
    fn doc_with(second: Element) -> Document {
        Document {
            layers: vec![
                layer("Base", vec![rect(0.0, 0.0)], CommonProps::default()),
                second,
            ],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        }
    }

    fn kids(doc: &Document, i: usize) -> Vec<(f64, f64)> {
        match &doc.layers[i] {
            Element::Layer(l) => l
                .children
                .iter()
                .map(|c| match &**c {
                    Element::Rect(r) => (r.x, r.y),
                    _ => (f64::NAN, f64::NAN),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn layer_names(doc: &Document) -> Vec<String> {
        doc.layers
            .iter()
            .map(|l| match l {
                Element::Layer(le) => le.name().to_string(),
                _ => "<not-a-layer>".into(),
            })
            .collect()
    }

    /// RULED 2026-07-28 (§15.2/§15.3): a LOCKED matching layer DIVERTS to a
    /// numerically suffixed sibling. The fragment named that layer, not the
    /// artist, so serving the artist's actual intent means creating "Sky 2"
    /// rather than declining.
    ///
    /// This probe used to assert the opposite — it pinned the pre-ruling
    /// "appends into a locked layer and leaves it locked", and said in as many
    /// words that a ruling to refuse or unlock would turn it red. It did, and
    /// this is that turn.
    ///
    /// The cross-language gate is
    /// `test_fixtures/operations/paste_locked_layers.json`; what this probe adds
    /// is that the LOCKED layer is left byte-untouched, which the golden shows
    /// but does not say.
    #[test]
    fn preserve_diverts_from_a_locked_matching_layer_to_a_numeric_sibling() {
        let doc = doc_with(layer(
            "Sky",
            vec![rect(5.0, 5.0)],
            CommonProps {
                locked: true,
                ..CommonProps::default()
            },
        ));
        let fragment = vec![layer("Sky", vec![rect(1.0, 2.0)], CommonProps::default())];
        let out = paste_fragment_into(&doc, &fragment, 24.0, true).expect("pasted");
        assert_eq!(
            layer_names(&out),
            vec!["Base", "Sky", "Sky 2"],
            "the locked 'Sky' must be diverted around, into a created 'Sky 2'"
        );
        assert_eq!(
            kids(&out, 1),
            vec![(5.0, 5.0)],
            "the LOCKED layer must be left exactly as it was"
        );
        assert_eq!(kids(&out, 2), vec![(25.0, 26.0)], "the sibling holds the paste");
        let still_locked = match &out.layers[1] {
            Element::Layer(l) => l.common.locked,
            _ => false,
        };
        assert!(still_locked, "the divert must not unlock anything");
        let sibling_locked = match &out.layers[2] {
            Element::Layer(l) => l.common.locked,
            _ => true,
        };
        assert!(!sibling_locked, "the created sibling must be open");
        assert_eq!(out.selection.len(), 1);
        assert_eq!(out.selection[0].path, vec![2, 0]);
    }

    /// The SUFFIX WALK stops at an EXISTING open sibling instead of minting a
    /// third layer — the reason `preserving_layer_target` is a walk. Not
    /// reachable as a divert from the corpus in this exact shape (there the
    /// existing "Sky 2" also carries artwork), and it is the vector a repeated
    /// paste would hit.
    #[test]
    fn preserve_diverts_into_an_existing_open_sibling_rather_than_minting_a_third() {
        let mut doc = doc_with(layer(
            "Sky",
            vec![rect(5.0, 5.0)],
            CommonProps {
                locked: true,
                ..CommonProps::default()
            },
        ));
        doc.layers
            .push(layer("Sky 2", vec![], CommonProps::default()));
        let fragment = vec![layer("Sky", vec![rect(1.0, 2.0)], CommonProps::default())];
        let out = paste_fragment_into(&doc, &fragment, 24.0, true).expect("pasted");
        assert_eq!(
            layer_names(&out),
            vec!["Base", "Sky", "Sky 2"],
            "no 'Sky 3' may be minted while 'Sky 2' is open"
        );
        assert_eq!(kids(&out, 2), vec![(25.0, 26.0)]);
        assert_eq!(out.selection[0].path, vec![2, 0]);
    }

    /// The walk KEEPS WALKING past a locked sibling: "Sky" and "Sky 2" both
    /// locked gives "Sky 3". Unreachable from the corpus, and it is the case
    /// that proves the walk is a loop rather than a single `+ 1`.
    #[test]
    fn preserve_walks_past_a_locked_sibling_to_the_next_free_suffix() {
        let locked = CommonProps {
            locked: true,
            ..CommonProps::default()
        };
        let mut doc = doc_with(layer("Sky", vec![rect(5.0, 5.0)], locked.clone()));
        doc.layers.push(layer("Sky 2", vec![], locked));
        let fragment = vec![layer("Sky", vec![rect(1.0, 2.0)], CommonProps::default())];
        let out = paste_fragment_into(&doc, &fragment, 0.0, true).expect("pasted");
        assert_eq!(layer_names(&out), vec!["Base", "Sky", "Sky 2", "Sky 3"]);
        assert_eq!(kids(&out, 3), vec![(1.0, 2.0)]);
    }

    /// HIDDEN IS NOT LOCKED — RULED 2026-07-28 (§15.3 item 2). An INVISIBLE
    /// matching layer is appended into and stays invisible, so the pasted
    /// artwork is immediately hidden. That is the point: hidden is a visibility
    /// state, not a protection, and diverting there would manufacture a layer
    /// to avoid a condition that protects nothing. Deliberately visible here
    /// because "the paste appeared to do nothing" is the user-facing shape of
    /// this answer, and the artist unhides.
    #[test]
    fn preserve_appends_into_a_hidden_matching_layer_and_leaves_it_hidden() {
        let doc = doc_with(layer(
            "Sky",
            vec![],
            CommonProps {
                visibility: Visibility::Invisible,
                ..CommonProps::default()
            },
        ));
        let fragment = vec![layer("Sky", vec![rect(1.0, 2.0)], CommonProps::default())];
        let out = paste_fragment_into(&doc, &fragment, 0.0, true).expect("pasted");
        assert_eq!(layer_names(&out), vec!["Base", "Sky"], "no layer created");
        assert_eq!(kids(&out, 1), vec![(1.0, 2.0)]);
        let hidden = match &out.layers[1] {
            Element::Layer(l) => l.common.visibility,
            _ => Visibility::Preview,
        };
        assert_eq!(
            hidden,
            Visibility::Invisible,
            "paste silently REVEALED the target layer"
        );
    }

    /// THE INTERNAL-CLIPBOARD SHAPE. `TabState.clipboard` is `Vec<Element>` —
    /// bare elements with nowhere to record a layer (LAYER_STRUCTURE.md §8.1),
    /// so the flattening is already total at COPY. Under R3 there is nothing to
    /// preserve, and the fragment must land in the ACTIVE layer exactly as under
    /// R2. Both commands over the same input, so the "no difference here" claim
    /// is pinned rather than described.
    #[test]
    fn a_bare_element_fragment_lands_in_the_active_layer_under_both_commands() {
        let doc = doc_with(layer("Sky", vec![], CommonProps::default()));
        let fragment = vec![rect(1.0, 2.0), rect(3.0, 4.0)];
        for preserve in [false, true] {
            let out = paste_fragment_into(&doc, &fragment, 24.0, preserve)
                .unwrap_or_else(|| panic!("nothing pasted (preserve={preserve})"));
            assert_eq!(
                layer_names(&out),
                vec!["Base", "Sky"],
                "preserve={preserve}: a bare element must never create a layer"
            );
            assert_eq!(
                kids(&out, 0),
                vec![(0.0, 0.0), (25.0, 26.0), (27.0, 28.0)],
                "preserve={preserve}: both bare elements belong in the active layer"
            );
            assert!(kids(&out, 1).is_empty(), "preserve={preserve}");
        }
    }

    /// R2, stated as its own probe over the shape the corpus also covers, so a
    /// reader of this module sees the ruling and not only its exceptions: a
    /// fragment layer whose name MATCHES a document layer still lands in the
    /// ACTIVE layer under plain Paste.
    #[test]
    fn plain_paste_ignores_a_matching_layer_name_entirely() {
        let doc = doc_with(layer("Sky", vec![], CommonProps::default()));
        let fragment = vec![layer("Sky", vec![rect(1.0, 2.0)], CommonProps::default())];
        let out = paste_fragment_into(&doc, &fragment, 24.0, false).expect("pasted");
        assert_eq!(
            kids(&out, 0),
            vec![(0.0, 0.0), (25.0, 26.0)],
            "plain Paste must land in the ACTIVE layer, name match or not"
        );
        assert!(
            kids(&out, 1).is_empty(),
            "plain Paste reached the name-matched layer — that is the branch R2 deletes"
        );
    }

    /// Degenerate inputs return `None` so the caller journals nothing and opens
    /// no transaction. An empty clipboard must not cost an undo step.
    #[test]
    fn nothing_to_paste_returns_none() {
        let doc = doc_with(layer("Sky", vec![], CommonProps::default()));
        assert!(
            paste_fragment_into(&doc, &[], 24.0, false).is_none(),
            "empty fragment"
        );
        // A fragment layer with no children contributes nothing.
        let empty_layer = vec![layer("Sky", vec![], CommonProps::default())];
        assert!(
            paste_fragment_into(&doc, &empty_layer, 24.0, true).is_none(),
            "an empty fragment layer must not create a layer either"
        );
        // A layerless document has nowhere to put anything.
        let no_layers = Document {
            layers: Vec::new(),
            ..Document::default()
        };
        assert!(
            paste_fragment_into(&no_layers, &[rect(0.0, 0.0)], 0.0, false).is_none(),
            "layerless document"
        );
    }

    /// Hardening, matching every other param read in this module: an
    /// out-of-range `selected_layer` clamps to the last layer instead of
    /// panicking on the index.
    #[test]
    fn an_out_of_range_selected_layer_clamps_rather_than_panicking() {
        let mut doc = doc_with(layer("Sky", vec![], CommonProps::default()));
        doc.selected_layer = 99;
        let out = paste_fragment_into(&doc, &[rect(1.0, 2.0)], 0.0, false).expect("pasted");
        assert_eq!(kids(&out, 1), vec![(1.0, 2.0)], "clamped to the last layer");
        assert_eq!(out.selection[0].path, vec![1, 0]);
    }

    // ── D4/D5 — the CLIPBOARD DISPATCH, the shapes the corpus cannot reach ──
    //
    // `test_fixtures/operations/paste_clipboard_text.json` is the primary,
    // cross-language gate: it pins text-becomes-Text, empty and unreadable
    // no-op, and SVG-still-routes-to-the-shared-body, in both ports over shared
    // goldens. These probes exist for the three shapes that family CANNOT
    // express, and each says which.

    /// **THE PRESERVATION LAW ON THE TEXT BRANCH.** A text paste does not speak
    /// to whether the target layer is hidden or to what its identity is, so it
    /// must not change either. Rust satisfies this by construction —
    /// `children_mut()` mutates the layer value in place — but a port that
    /// rebuilt the layer from a field list would drop exactly these fields, and
    /// that is the defect §9.5 had to repair on the SVG path. Swift's twin is
    /// `pasteOfPlainTextPreservesTheTargetLayersOwnFields`.
    ///
    /// **`locked` LEFT THIS VECTOR ON 2026-07-28, and it is not a weakening.**
    /// The target used to carry `locked: true` as well, and the assertion was
    /// that a paste INTO it preserved the flag. §15 rules that a locked ACTIVE
    /// layer refuses the paste outright, which preserves strictly more — the
    /// layer is not touched at all — and that refusal is gated
    /// cross-language by `paste_locked_layers.json`'s
    /// `paste_clipboard_text_into_a_locked_active_layer_refuses`. Keeping
    /// `locked` here would have made the vector assert the repealed behaviour.
    #[test]
    fn pasting_text_into_a_hidden_identified_layer_preserves_its_fields() {
        use crate::geometry::element::Visibility;
        let target = layer(
            "Sky",
            vec![rect(5.0, 5.0)],
            CommonProps {
                visibility: Visibility::Invisible,
                id: Some("lyr-sky".into()),
                ..CommonProps::default()
            },
        );
        let mut doc = doc_with(target);
        doc.selected_layer = 1;
        let out = paste_clipboard_text_into(&doc, Some("a note"), 24.0, false)
            .expect("a text payload pastes");
        let l = match &out.layers[1] {
            Element::Layer(l) => l.clone(),
            other => panic!("expected a Layer, got {other:?}"),
        };
        assert_eq!(l.children.len(), 2, "the text element was not appended");
        assert!(!l.common.locked, "nothing here should have locked the layer");
        assert_eq!(
            l.common.visibility,
            Visibility::Invisible,
            "the paste silently REVEALED the target layer"
        );
        assert_eq!(
            l.common.id.as_deref(),
            Some("lyr-sky"),
            "the paste DESTROYED the target layer's identity"
        );
        assert_eq!(l.name(), "Sky", "the paste dropped the target layer's name");
        // MANDATORY VALUE ASSERTION on the pasted element itself.
        match &*l.children[1] {
            Element::Text(t) => {
                assert_eq!(t.content(), "a note");
                assert_eq!((t.x, t.y), (24.0, 40.0), "text baseline is offset + 16");
            }
            other => panic!("expected a Text element, got {other:?}"),
        }
        assert_eq!(out.selection.len(), 1);
        assert_eq!(out.selection[0].path, vec![1, 1]);
    }

    /// A LOCKED ACTIVE LAYER refuses a text paste, and the refusal is INHERITED
    /// — the target here is locked by an ancestor rather than by its own flag,
    /// which is the shape §13 ruled and which the corpus family cannot reach
    /// (its locked layers are all top-level and carry their own flag).
    ///
    /// Not merely "no text appeared": the WHOLE document must come back
    /// unchanged, and `None` is what tells the caller not to open a transaction,
    /// so the refusal costs no undo step either.
    #[test]
    fn a_locked_active_layer_refuses_a_text_paste_entirely() {
        let doc = doc_with(layer(
            "Sky",
            vec![rect(5.0, 5.0)],
            CommonProps {
                locked: true,
                ..CommonProps::default()
            },
        ));
        let mut doc = doc;
        doc.selected_layer = 1;
        assert!(
            paste_clipboard_text_into(&doc, Some("a note"), 24.0, false).is_none(),
            "a locked active layer must refuse a text paste"
        );
        // …and preserve mode is not an escape hatch: text carries no layer
        // structure, so it has nothing to divert to.
        assert!(
            paste_clipboard_text_into(&doc, Some("a note"), 24.0, true).is_none(),
            "preserve mode must not smuggle text past the lock"
        );
    }

    /// A LAYERLESS document has nowhere to put a Text element. The corpus is
    /// always seeded from an SVG, which always yields at least one layer, so
    /// only a hand-built document reaches this. `None` means the caller opens no
    /// transaction — an impossible paste must not cost an undo step.
    #[test]
    fn pasting_text_into_a_layerless_document_returns_none() {
        let no_layers = Document {
            layers: Vec::new(),
            ..Document::default()
        };
        assert!(
            paste_clipboard_text_into(&no_layers, Some("hello"), 24.0, false).is_none(),
            "a layerless document has nowhere to paste text"
        );
    }

    /// Hardening, matching `paste_fragment_into`'s clamp: an out-of-range
    /// `selected_layer` lands the text in the LAST layer rather than panicking
    /// on the index. Unreachable from the corpus, which cannot author an
    /// out-of-range selected layer through `setup_svg`.
    #[test]
    fn pasting_text_with_an_out_of_range_selected_layer_clamps() {
        let mut doc = doc_with(layer("Sky", vec![], CommonProps::default()));
        doc.selected_layer = 99;
        let out = paste_clipboard_text_into(&doc, Some("x"), 0.0, false).expect("pasted");
        assert_eq!(out.selection[0].path, vec![1, 0], "clamped to the last layer");
        match &out.layers[1] {
            Element::Layer(l) => match &*l.children[0] {
                Element::Text(t) => assert_eq!((t.x, t.y), (0.0, 16.0)),
                other => panic!("expected a Text element, got {other:?}"),
            },
            other => panic!("expected a Layer, got {other:?}"),
        }
    }
}

/// THE PASTE STACK — `workspace/actions.yaml` §paste, "Repeated pastes stack
/// with cumulative offsets".
///
/// The shared corpus family `test_fixtures/operations/paste_stacking.json`
/// carries the geometry, in both ports, over one set of goldens. THIS module
/// carries only what that lane structurally cannot reach, and each test says
/// which:
///
/// 1. **UNDO AND REDO.** The operations runner applies a vector's `history`
///    AFTER every transaction, so no fixture can paste after an undo; an undo op
///    embedded inside a transaction would desync the `checkpoint_equivalence`
///    gate, which replays `journal[0..head]` and never replays history
///    navigation. So the rule that undo restores the run is pinned HERE and by
///    the Swift twin (`PasteStackingTests`) over identical vectors — twin
///    per-port probes, not a shared gate. Stated plainly because it is the one
///    decision in this wave that no cross-language byte watches.
/// 2. **THE PER-DOCUMENT LIFETIME.** A fixture builds one `Model`; two open
///    documents cannot be expressed.
/// 3. **THE ABORTED TRANSACTION.** No op sequence aborts.
///
/// Everything here drives `apply_paste_clipboard_text` — the PRODUCTION entry
/// point (`workspace::clipboard::clipboard_read_and_paste` and Swift's
/// `EditClipboard.pasteClipboard` both call it) — rather than the pure body, so
/// a run implemented only where the corpus can see it would leave these red.
#[cfg(test)]
mod paste_stacking_tests {
    use super::*;
    use crate::document::document::Document;
    use crate::geometry::element::{CommonProps, Element, LayerElem};

    /// A one-layer document with nothing in it: every x below is therefore the
    /// paste offset itself, with no source coordinate to subtract.
    fn model() -> Model {
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: Vec::new(),
                common: CommonProps {
                    name: Some("Base".to_string()),
                    ..CommonProps::default()
                },
                isolated_blending: false,
                knockout_group: false,
                color: None,
            })],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        Model::new(doc, None)
    }

    /// A clipboard payload holding one rect at the origin. `A` and `B` differ,
    /// so they are different payloads for the reset rule.
    const A: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\">\
                     <rect x=\"0\" y=\"0\" width=\"10\" height=\"10\" \
                     fill=\"rgb(0,0,255)\" stroke=\"none\"/></svg>";
    const B: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\">\
                     <rect x=\"0\" y=\"0\" width=\"20\" height=\"20\" \
                     fill=\"rgb(0,128,0)\" stroke=\"none\"/></svg>";

    /// x-coordinates of the active layer's children, in order — the whole
    /// observable of a paste run.
    fn xs(model: &Model) -> Vec<f64> {
        match &model.document().layers[0] {
            Element::Layer(l) => l
                .children
                .iter()
                .map(|c| match &**c {
                    Element::Rect(r) => r.x,
                    _ => f64::NAN,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn paste(model: &mut Model, payload: &str) -> bool {
        apply_paste_clipboard_text(model, Some(payload), 24.0, false)
    }

    /// The headline requirement, at the production entry point rather than in
    /// the corpus: three pastes of one payload land at 24, 48, 72. Duplicated
    /// on purpose — if this module's helpers are wrong, every other test here
    /// is measuring the wrong thing, and this is the one that says so.
    #[test]
    fn three_pastes_of_one_payload_stack_cumulatively() {
        let mut m = model();
        for _ in 0..3 {
            assert!(paste(&mut m, A));
        }
        assert_eq!(xs(&m), vec![24.0, 48.0, 72.0]);
    }

    /// UNDO RESTORES THE RUN. `begin_txn` (inside `edit_document`) captures the
    /// PRE-paste run and the advance happens after the write, so undoing the
    /// second paste puts the next one exactly where the undone one was: 48, not
    /// 72. Anything else leaves a HOLE in the run — a slot the artist can see is
    /// empty and cannot fill by pasting.
    ///
    /// This is the concrete reason the run is NOT app state. A counter that
    /// outlives the artwork it counts has the same defect the lock save-state
    /// table was ruled a design flaw for, on the same day.
    #[test]
    fn undo_restores_the_run_so_the_next_paste_fills_the_vacated_slot() {
        let mut m = model();
        assert!(paste(&mut m, A));
        assert!(paste(&mut m, A));
        assert_eq!(xs(&m), vec![24.0, 48.0]);
        m.undo();
        assert_eq!(xs(&m), vec![24.0], "undo removed the second paste");
        assert!(paste(&mut m, A));
        assert_eq!(
            xs(&m),
            vec![24.0, 48.0],
            "the paste after an undo must REPLACE the undone one at 48, \
             not skip to 72 and leave 48 empty"
        );
    }

    /// REDO is undo's mirror: it restores the run as it stood after the redone
    /// transaction, so a further paste continues at 72 rather than re-landing
    /// on 48.
    #[test]
    fn redo_restores_the_run_it_had_advanced() {
        let mut m = model();
        assert!(paste(&mut m, A));
        assert!(paste(&mut m, A));
        m.undo();
        m.redo();
        assert_eq!(xs(&m), vec![24.0, 48.0], "redo put the second paste back");
        assert!(paste(&mut m, A));
        assert_eq!(xs(&m), vec![24.0, 48.0, 72.0]);
    }

    /// An ABORTED transaction rolls the run back with the document it rolled
    /// back: the paste inside it never happened, so the next paste is still the
    /// second of the run.
    #[test]
    fn an_aborted_transaction_rolls_the_run_back() {
        let mut m = model();
        assert!(paste(&mut m, A));
        m.begin_txn();
        assert!(apply_paste_clipboard_text(&mut m, Some(A), 24.0, false));
        m.abort_txn();
        assert_eq!(xs(&m), vec![24.0], "abort removed the second paste");
        assert!(paste(&mut m, A));
        assert_eq!(xs(&m), vec![24.0, 48.0], "still the second of the run");
    }

    /// THE RUN IS PER-DOCUMENT. Pasting the same clipboard into a second open
    /// document starts at 24 there rather than continuing the first document's
    /// run — which falls out of living on the `Model`, one per tab, and is the
    /// reason it does not live in app state.
    #[test]
    fn the_run_is_per_document() {
        let mut a = model();
        let mut b = model();
        assert!(paste(&mut a, A));
        assert!(paste(&mut a, A));
        assert_eq!(xs(&a), vec![24.0, 48.0]);
        assert!(paste(&mut b, A));
        assert_eq!(xs(&b), vec![24.0], "a second document starts its own run");
    }

    /// The run is a SINGLE SLOT, and this is the corner that buys: a paste of B
    /// between two pastes of A loses A's count, so the third paste lands back on
    /// the first. BANKED, NOT RULED — the same limitation a fragment-keyed run
    /// would have, pinned here so the day a multi-slot run is ruled the byte
    /// moves.
    #[test]
    fn an_intervening_payload_loses_the_first_runs_count() {
        let mut m = model();
        assert!(paste(&mut m, A));
        assert!(paste(&mut m, B));
        assert!(paste(&mut m, A));
        assert_eq!(
            xs(&m),
            vec![24.0, 24.0, 24.0],
            "single-slot run: A's count did not survive B"
        );
    }
}

#[cfg(test)]
mod stroke_compensation_tests {
    use super::stroke_compensation;

    #[test]
    fn on_leaves_the_width_off_divides_and_a_zero_scale_compensates_nothing() {
        assert_eq!(stroke_compensation(1.5, 1.5, true), None);
        assert!((stroke_compensation(1.5, 1.5, false).unwrap() - 1.0 / 1.5).abs() < 1e-12);
        // A 0 % scale collapses the shape; 1/0 would write an infinite width.
        assert_eq!(stroke_compensation(0.0, 2.0, false), None);
        assert_eq!(stroke_compensation(2.0, 0.0, false), None);
    }
}

/// ROUTE 4 SLICE 5: the Scale dialog emits a Transformed WRAPPER (the helm's
/// 20:27 ruling) instead of baking the scale into a stored transform. These pin
/// `wrap_scale_over_paths`, the pure compose both preview and confirm run.
#[cfg(test)]
mod wrap_scale_tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{Color, CommonProps, Element, LayerElem, RectElem, Stroke, Transform};
    use crate::geometry::live::{LiveVariant, TransformedElem};
    use std::rc::Rc;

    fn rounded(id: &str) -> Element {
        Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 2.0, ry: 2.0, fill: None,
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            common: CommonProps { id: Some(id.into()), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        })
    }

    fn doc_of(children: Vec<Element>, selection: Vec<ElementSelection>) -> Document {
        Document {
            layers: vec![Element::Layer(LayerElem {
                children: children.into_iter().map(Rc::new).collect(),
                isolated_blending: false, knockout_group: false, common: CommonProps::default(),
                color: None,
            })],
            selection,
            ..Document::default()
        }
    }

    fn wrapper_at(doc: &Document, path: &[usize]) -> TransformedElem {
        match doc.get_element(&path.to_vec()) {
            Some(Element::Live(LiveVariant::Transformed(t))) => t.clone(),
            other => panic!("a wrapper at {path:?}: {other:?}"),
        }
    }

    /// A plain leaf is replaced by a wrapper around the UNTOUCHED element: the
    /// matrix is the scale, the flag is the dialog's, the stroke keeps its
    /// authored width under both flags (the wrapper draws it), and the
    /// selection now names the wrapper whole.
    #[test]
    fn a_scaled_leaf_becomes_a_wrapper_around_the_untouched_element() {
        for flag in [false, true] {
            let doc = doc_of(vec![rounded("r")], vec![ElementSelection::partial(vec![0, 0], [1usize])]);
            let s = Transform::scale(1.5, 1.5);
            let out = wrap_scale_over_paths(&doc, &[vec![0, 0]], &s, flag, None);
            let w = wrapper_at(&out, &[0, 0]);
            let mut expected_child = rounded("r");
            expected_child.common_mut().id = None;
            assert_eq!(*w.child, expected_child, "the child is the element, untouched except id lifted");
            assert_eq!((w.matrix, w.scale_strokes, w.common.transform, w.common.id.clone()), (s, flag, None, Some("r".to_string())));
            assert_eq!(out.selection, vec![ElementSelection::all(vec![0, 0])], "a partial entry becomes the whole wrapper");
        }
    }

    /// Scale Corners OFF keeps the DRAWN radius: the wrapper maps the radii by
    /// the matrix, so the child's radii are divided by |sx|, |sy| first.
    #[test]
    fn corners_off_divides_the_childs_radii() {
        let doc = doc_of(vec![rounded("r")], vec![ElementSelection::all(vec![0, 0])]);
        let out = wrap_scale_over_paths(&doc, &[vec![0, 0]], &Transform::scale(2.0, 4.0), false,
                                        corner_compensation(2.0, 4.0, false));
        let Element::Rect(r) = &*wrapper_at(&out, &[0, 0]).child else { panic!("a rect child") };
        assert_eq!((r.rx, r.ry), (1.0, 0.5));
    }

    /// An existing wrapper with the SAME flag whose own transform is at most a
    /// translation ABSORBS the scale (one wrapper, matrix S·W·M, no own
    /// transform); a different flag, or a non-translation own transform, wraps
    /// AGAIN. The test is the same for both flags (the re-price guard).
    #[test]
    fn a_wrapper_absorbs_a_matching_scale_and_otherwise_is_wrapped_again() {
        let m = Transform::scale(2.0, 3.0);
        let s = Transform::scale(1.5, 1.5);
        for flag in [false, true] {
            let mut w = TransformedElem::new(Rc::new(rounded("r")), m, flag);
            w.common.transform = Some(Transform::translate(5.0, 7.0));
            let doc = doc_of(vec![Element::Live(LiveVariant::Transformed(w))], vec![ElementSelection::all(vec![0, 0])]);
            let out = wrap_scale_over_paths(&doc, &[vec![0, 0]], &s, flag, None);
            let a = wrapper_at(&out, &[0, 0]);
            assert_eq!(*a.child, rounded("r"), "absorbed: still ONE wrapper, flag={flag}");
            assert_eq!(a.matrix, s.multiply(&Transform::translate(5.0, 7.0)).multiply(&m));
            assert_eq!(a.common.transform, None);
            let out = wrap_scale_over_paths(&doc, &[vec![0, 0]], &s, !flag, None);
            let outer = wrapper_at(&out, &[0, 0]);
            assert_eq!((outer.matrix, outer.scale_strokes), (s, !flag));
            assert!(matches!(&*outer.child, Element::Live(LiveVariant::Transformed(_))), "a different flag nests");
        }
        let mut rot = TransformedElem::new(Rc::new(rounded("r")), m, false);
        rot.common.transform = Some(Transform::rotate(30.0));
        let doc = doc_of(vec![Element::Live(LiveVariant::Transformed(rot))], vec![ElementSelection::all(vec![0, 0])]);
        let out = wrap_scale_over_paths(&doc, &[vec![0, 0]], &s, false, None);
        assert!(matches!(&*wrapper_at(&out, &[0, 0]).child, Element::Live(LiveVariant::Transformed(_))),
                "a rotated own transform is wrapped again");
    }
}

/// The clipboard COPY payload, outside the web build (Windows clipboard
/// parity, slice 1): the engine and the web app must write the same bytes.
#[cfg(test)]
mod clipboard_payload_tests {
    use super::*;
    use crate::document::document::{Document, ElementSelection};
    use crate::geometry::element::{Color, CommonProps, Element, Fill, LayerElem, RectElem};
    use std::rc::Rc;

    fn rect(x: f64) -> Element {
        Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        })
    }

    fn doc_with(selection: Vec<ElementSelection>) -> Document {
        Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![Rc::new(rect(0.0)), Rc::new(rect(50.0)), Rc::new(rect(100.0))],
                common: CommonProps { name: Some("L".to_string()), ..CommonProps::default() },
                isolated_blending: false, knockout_group: false,
                color: None,
            })],
            selected_layer: 0, selection, ..Document::default()
        }
    }

    /// The payload is a function of the SELECTION: two copies of one selection
    /// are byte-identical. The paste run is keyed to the payload ("the Nth
    /// paste of the same clipboard content", `actions.yaml` §paste), so a
    /// payload that minted a fresh artboard id per copy made a re-copy of the
    /// same selection a DIFFERENT clipboard and restarted the run at +24. It
    /// carries no artboard, as JasSwift's `copySelection` writes it (its
    /// temporary `Document(layers:)` has none).
    #[test]
    fn two_copies_of_one_selection_are_byte_identical() {
        let doc = doc_with(vec![ElementSelection::all(vec![0, 1])]);
        let a = selection_clipboard_svg(&doc).expect("a payload");
        let b = selection_clipboard_svg(&doc).expect("a payload");
        assert_eq!(a, b, "two copies of one selection differ");
        assert!(!a.contains("inkscape:page"), "the payload carries an artboard: {a}");
        assert!(a.contains("<rect"), "the control: the selected rect is there: {a}");
    }

    /// The payload is ONE unnamed layer holding the selected elements in
    /// SELECTION order (not document order), as the web app and JasSwift's
    /// `copySelection` write it. Selected: [0,2] then [0,0], so the payload's
    /// children are the rects at x 100 then x 0.
    #[test]
    fn the_copy_payload_is_one_layer_of_the_selection_in_selection_order() {
        let doc = doc_with(vec![ElementSelection::all(vec![0, 2]), ElementSelection::all(vec![0, 0])]);
        let svg = selection_clipboard_svg(&doc).expect("a selection copies");
        assert!(clipboard_text_is_svg(&svg), "the payload pastes as artwork: {svg}");
        let back = crate::geometry::svg::svg_to_document(&svg);
        assert_eq!(back.layers.len(), 1, "{svg}");
        let kids = back.layers[0].children().unwrap();
        assert_eq!(kids.len(), 2, "{svg}");
        let xs: Vec<f64> = kids.iter().map(|k| match &**k { Element::Rect(r) => r.x, other => panic!("{other:?}") }).collect();
        // 1e-3, not exact: the SVG round trip converts pt to px and back at the
        // writer's precision (100 comes back as 99.999975, the same factor as the
        // corpus's stroke width 0.999975). The ORDER is the claim here.
        assert!((xs[0] - 100.0).abs() < 1e-3 && xs[1].abs() < 1e-3, "selection order: {xs:?}");
        assert_eq!(back.layers[0].common().name, None, "the payload's layer is unnamed: {svg}");
    }

    #[test]
    fn an_empty_selection_copies_nothing() {
        assert_eq!(selection_clipboard_svg(&doc_with(vec![])), None);
    }

    /// A copy pasted in place stands on its original, whatever its layer and its
    /// group wear: the payload stands on the page, and the paste takes the layer out.
    #[test]
    fn a_copy_pasted_in_place_stands_on_its_original() {
        use crate::document::evaluated_bounds::element_box_on_page;
        use crate::document::id_index::DocResolver;
        use crate::document::model::Model;
        for (layer, group) in [("", ""), ("", "translate(30,0)"), ("translate(0,-100)", ""), ("scale(2)", "translate(30,0)")] {
            let mut doc = crate::geometry::svg::svg_to_document(&format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="400" height="400"><g inkscape:groupmode="layer" inkscape:label="L" transform="{layer}"><g transform="{group}"><rect x="10" y="120" width="20" height="20"/></g></g></svg>"#));
            let at = vec![0, 0, 0];
            doc.selection = vec![ElementSelection::all(at.clone())];
            let clip = selection_clipboard_svg(&doc).expect("a payload");
            let mut model = Model::new(doc, None);
            assert!(apply_paste(&mut model, &clip, 0.0, false));
            let doc = model.document();
            let here = DocResolver::new(doc);
            let page = |p: &Vec<usize>| element_box_on_page(doc, p, &here, Element::geometric_bounds).expect("a box");
            let (was, is) = (page(&at), page(&doc.selection[0].path));
            for (w, i) in [(was.0, is.0), (was.1, is.1), (was.2, is.2), (was.3, is.3)] {
                assert!((w - i).abs() < 1e-3, "layer {layer:?}, group {group:?}: {was:?} is pasted at {is:?}");
            }
        }
    }
}

#[cfg(test)]
mod scale_wrap_corpus_tests {
    use super::{apply_unpack_group_at, apply_wrap_in_layer, wrap_scale_over_paths};
    use crate::document::document::ElementPath;
    use crate::geometry::element::Transform;
    use crate::geometry::test_json::{document_to_test_json, test_json_to_document};
    use serde_json::Value;
    use std::path::Path;

    fn json_diff(got: &Value, expected: &Value, path: &str) -> Option<String> {
        match (got, expected) {
            (Value::Null, Value::Null) => None,
            (Value::Bool(a), Value::Bool(b)) if a == b => None,
            (Value::String(a), Value::String(b)) if a == b => None,
            (Value::Number(a), Value::Number(b)) => {
                let (Some(fa), Some(fb)) = (a.as_f64(), b.as_f64()) else {
                    return Some(format!("{path}: non-f64 number got={a}, expected={b}"));
                };
                if (fa - fb).abs() <= 1e-9 {
                    None
                } else {
                    Some(format!("{path}: got {fa}, expected {fb}"))
                }
            }
            (Value::Array(ga), Value::Array(ea)) => {
                if ga.len() != ea.len() {
                    return Some(format!(
                        "{path}: array length got {}, expected {}",
                        ga.len(),
                        ea.len()
                    ));
                }
                for (i, (gv, ev)) in ga.iter().zip(ea.iter()).enumerate() {
                    if let Some(d) = json_diff(gv, ev, &format!("{path}[{i}]")) {
                        return Some(d);
                    }
                }
                None
            }
            (Value::Object(gm), Value::Object(em)) => {
                let mut keys: Vec<&String> = gm.keys().chain(em.keys()).collect();
                keys.sort();
                keys.dedup();
                for k in keys {
                    match (gm.get(k), em.get(k)) {
                        (Some(gv), Some(ev)) => {
                            if let Some(d) = json_diff(gv, ev, &format!("{path}.{k}")) {
                                return Some(d);
                            }
                        }
                        (None, Some(_)) => return Some(format!("{path}: missing key `{k}`")),
                        (Some(_), None) => return Some(format!("{path}: unexpected key `{k}`")),
                        (None, None) => unreachable!(),
                    }
                }
                None
            }
            _ => Some(format!("{path}: got {got}, expected {expected}")),
        }
    }

    /// Shared Scale wrap parity corpus (`test_fixtures/algorithms/scale_wrap.json`,
    /// `wrap_scale_over_paths` vectors).
    /// Reference twin: `workspace_interpreter/tests/test_scale_wrap_corpus.py`.
    /// Swift twin: `JasSwift/Tests/Document/ScaleWrapCorpusTests.swift::scaleWrapCorpusMatchesInEveryVector`.
    #[test]
    fn scale_wrap_corpus_matches_in_every_vector() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test_fixtures")
            .join("algorithms/scale_wrap.json");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let corpus: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));
        let vectors = corpus["vectors"]
            .as_array()
            .expect("scale_wrap.json must carry a 'vectors' array");
        let wrap_vectors: Vec<&Value> = vectors
            .iter()
            .filter(|v| v["function"].as_str() == Some("wrap_scale_over_paths"))
            .collect();
        assert!(
            wrap_vectors.len() >= 13,
            "expected at least 13 wrap_scale_over_paths vectors, got {}",
            wrap_vectors.len()
        );

        let mut failures: Vec<String> = Vec::new();
        for vec in &wrap_vectors {
            let name = vec["name"].as_str().unwrap_or("<unnamed>");
            let doc_str = serde_json::to_string(&vec["document"])
                .unwrap_or_else(|e| panic!("{name}: failed to serialize document: {e}"));
            let doc = test_json_to_document(&doc_str);
            let paths: Vec<ElementPath> = vec["paths"]
                .as_array()
                .unwrap_or_else(|| panic!("{name}: missing 'paths' array"))
                .iter()
                .map(|p| {
                    p.as_array()
                        .unwrap_or_else(|| panic!("{name}: path entry is not an array"))
                        .iter()
                        .map(|idx| idx.as_u64().unwrap_or_else(|| panic!("{name}: index not u64")) as usize)
                        .collect()
                })
                .collect();
            let m = &vec["matrix"];
            let matrix = Transform {
                a: m["a"].as_f64().unwrap_or_else(|| panic!("{name}: matrix.a not f64")),
                b: m["b"].as_f64().unwrap_or_else(|| panic!("{name}: matrix.b not f64")),
                c: m["c"].as_f64().unwrap_or_else(|| panic!("{name}: matrix.c not f64")),
                d: m["d"].as_f64().unwrap_or_else(|| panic!("{name}: matrix.d not f64")),
                e: m["e"].as_f64().unwrap_or_else(|| panic!("{name}: matrix.e not f64")),
                f: m["f"].as_f64().unwrap_or_else(|| panic!("{name}: matrix.f not f64")),
            };
            let scale_strokes = vec["scale_strokes"]
                .as_bool()
                .unwrap_or_else(|| panic!("{name}: scale_strokes not bool"));
            let corners = match &vec["corners"] {
                Value::Null => None,
                Value::Array(arr) if arr.len() == 2 => Some((
                    arr[0].as_f64().unwrap_or_else(|| panic!("{name}: corners[0] not f64")),
                    arr[1].as_f64().unwrap_or_else(|| panic!("{name}: corners[1] not f64")),
                )),
                other => panic!("{name}: unexpected corners value: {other}"),
            };

            let out = wrap_scale_over_paths(&doc, &paths, &matrix, scale_strokes, corners);
            let emitted = document_to_test_json(&out);
            let got: Value = serde_json::from_str(&emitted)
                .unwrap_or_else(|e| panic!("{name}: emitted invalid test JSON: {e}\n{emitted}"));
            if let Some(diff) = json_diff(&got, &vec["expected"], "$") {
                failures.push(format!("{name}: {diff}"));
            }
        }

        assert!(
            failures.is_empty(),
            "{} of {} wrap_scale_over_paths vectors differ:\n{}",
            failures.len(),
            wrap_vectors.len(),
            failures.join("\n")
        );
    }

    #[test]
    fn wrap_in_layer_of_transformed_child_remaps_following_sibling_focus() {
        use crate::document::document::Document;
        use crate::document::model::{EditingTarget, Model};
        use crate::geometry::element::{CommonProps, Element, GroupElem, LayerElem, Mask, RectElem, Transform};
        use crate::geometry::live::{LiveVariant, TransformedElem};
        use std::rc::Rc;

        let mk_masked = |id: &str, x: f64| -> Element {
            let mc = Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 5.0, height: 5.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps::default(),
            });
            let mask = Some(Box::new(Mask {
                subtree: Box::new(Element::Group(GroupElem {
                    children: vec![Rc::new(mc)],
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            }));
            Element::Rect(RectElem {
                x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps { id: Some(id.into()), mask, ..Default::default() },
            })
        };

        let wrapped = Element::Live(LiveVariant::Transformed(TransformedElem {
            child: Rc::new(mk_masked("r0", 0.0)),
            matrix: Transform::scale(2.0, 2.0),
            scale_strokes: true,
            common: CommonProps::default(),
        }));
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![Rc::new(wrapped), Rc::new(mk_masked("r1", 20.0)), Rc::new(mk_masked("r2", 40.0))],
                common: CommonProps { name: Some("L1".into()), ..Default::default() },
                isolated_blending: false,
                knockout_group: false,
                color: None,
            })],
            ..Document::default()
        };
        let mut model = Model::new(doc, None);
        model.editing_target = EditingTarget::Mask(vec![0, 1]);
        model.begin_txn();
        let (changed, _) = super::apply_wrap_in_layer(&mut model, &[vec![0, 0, 0]], "L2", None);
        model.commit_txn();
        assert!(changed);
        assert_eq!(
            model.editing_target,
            EditingTarget::Mask(vec![0, 0]),
            "M2: wrapping Transformed child [0,0,0] deletes wrapper [0,0], so r1's mask must shift [0,1] -> [0,0]"
        );
        model.undo();
        assert_eq!(
            model.editing_target,
            EditingTarget::Mask(vec![0, 1]),
            "M2: undo must restore r1's mask to [0,1]"
        );
    }

    #[test]
    fn scaled_original_live_copy_corpus() {
        use crate::document::controller::Controller;
        use crate::document::dependency_index::{dependency_index, orphaned_references};
        use crate::document::document::Document;
        use crate::document::id_index::DocResolver;
        use crate::document::model::Model;
        use crate::document::op_apply::op_apply;
        use crate::geometry::element::{Element, for_each_part};
        use crate::geometry::live::{LiveVariant, VisitSet};
        use crate::geometry::svg::{document_to_svg, svg_to_document};

        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("test_fixtures")
            .join("algorithms/scaled_original_live_copy.json");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let corpus: serde_json::Value =
            serde_json::from_str(&text).expect("scaled_original_live_copy.json must parse");
        let cases = corpus["cases"]
            .as_array()
            .expect("scaled_original_live_copy.json must carry a 'cases' array");
        assert!(cases.len() >= 18);

        let parse_path = |v: &serde_json::Value| -> Vec<usize> {
            v.as_array()
                .expect("path array")
                .iter()
                .map(|n| n.as_u64().expect("path index") as usize)
                .collect()
        };

        let replay = |svg: &str, steps: &[serde_json::Value], unwrap_scales: bool| -> Result<Model, String> {
            let mut model = Model::new(svg_to_document(svg), None);
            for step in steps {
                match step["kind"].as_str().unwrap_or("") {
                    "op" => {
                        let mut op = step["op"].clone();
                        if unwrap_scales
                            && op.get("op").and_then(|v| v.as_str()) == Some("scale_transform")
                            && op.get("wrap").and_then(|v| v.as_bool()) == Some(true)
                            && let Some(obj) = op.as_object_mut()
                        {
                            obj.insert("wrap".to_string(), serde_json::Value::Bool(false));
                        }
                        model.begin_txn();
                        let _ = op_apply(&mut model, &op);
                        model.commit_txn();
                    }
                    "release_transform" => {
                        Controller::release_transform(&mut model);
                    }
                    "undo" => {
                        model.undo();
                    }
                    "make_symbol" => {
                        let p = parse_path(&step["path"]);
                        let master_id = step["master_id"].as_str().expect("master_id");
                        let ref_id = step["ref_id"].as_str().expect("ref_id");
                        Controller::make_symbol(&mut model, &p, master_id, ref_id);
                    }
                    "save_and_open" => {
                        let saved = document_to_svg(model.document());
                        model = Model::new(svg_to_document(&saved), None);
                    }
                    other => return Err(format!("unknown step kind {other:?}")),
                }
            }
            Ok(model)
        };

        let mut failures: Vec<String> = Vec::new();
        for tc in cases {
            let name = tc["name"].as_str().unwrap_or("<unnamed>");
            let svg = tc["svg"].as_str().expect("svg");
            let steps = tc["steps"].as_array().expect("steps");
            let checks = &tc["checks"];

            let model = match replay(svg, steps, false) {
                Ok(m) => m,
                Err(e) => {
                    failures.push(format!("{name}: {e}"));
                    continue;
                }
            };

            let doc = model.document();
            if let Some(wchk) = checks.get("wrapper_at").and_then(|v| v.as_object()) {
                let p = parse_path(&wchk["path"]);
                let elem = doc.get_element(&p);
                let want_transformed = wchk["is_transformed"].as_bool().unwrap_or(false);
                let is_transformed = matches!(elem, Some(Element::Live(LiveVariant::Transformed(_))));
                if is_transformed != want_transformed {
                    failures.push(format!("{name}: is_transformed={is_transformed} want {want_transformed}"));
                }
                let want_id = wchk.get("id").and_then(|v| v.as_str());
                let got_id = elem.and_then(|e| e.common().id.as_deref());
                if got_id != want_id {
                    failures.push(format!("{name}: elem.id={got_id:?} want {want_id:?}"));
                }
                if let Some(child_id_val) = wchk.get("child_id") {
                    if let Some(Element::Live(LiveVariant::Transformed(t))) = elem {
                        let want_cid = child_id_val.as_str();
                        let got_cid = t.child.common().id.as_deref();
                        if got_cid != want_cid {
                            failures.push(format!("{name}: child.id={got_cid:?} want {want_cid:?}"));
                        }
                    }
                }
            }

            if let Some(mchk) = checks.get("symbol_master").and_then(|v| v.as_object()) {
                let want_id = mchk["id"].as_str().expect("symbol_master.id");
                let matches: Vec<&Element> = doc
                    .symbols
                    .iter()
                    .filter(|m| m.common().id.as_deref() == Some(want_id))
                    .collect();
                if matches.len() != 1 {
                    failures.push(format!("{name}: symbol master {want_id:?} count={}", matches.len()));
                } else {
                    let m = matches[0];
                    let want_transformed = mchk["is_transformed"].as_bool().unwrap_or(false);
                    let is_transformed = matches!(m, Element::Live(LiveVariant::Transformed(_)));
                    if is_transformed != want_transformed {
                        failures.push(format!("{name}: symbol master is_transformed={is_transformed}"));
                    }
                    if let Some(child_id_val) = mchk.get("child_id") {
                        if let Element::Live(LiveVariant::Transformed(t)) = m {
                            let want_cid = child_id_val.as_str();
                            let got_cid = t.child.common().id.as_deref();
                            if got_cid != want_cid {
                                failures.push(format!(
                                    "{name}: symbol master child.id={got_cid:?} want {want_cid:?}"
                                ));
                            }
                        }
                    }
                }
            }

            let resolver = DocResolver::new(doc);
            for key in ["copy_bbox", "copy_bbox_2"] {
                if let Some(bchk) = checks.get(key).and_then(|v| v.as_object()) {
                    let p = parse_path(&bchk["path"]);
                    let want: Vec<f64> = bchk["bbox"]
                        .as_array()
                        .expect("bbox")
                        .iter()
                        .map(|n| n.as_f64().expect("bbox num"))
                        .collect();
                    if let Some(Element::Live(LiveVariant::Reference(copy))) = doc.get_element(&p) {
                        let rings = copy.evaluate_with(0.1, &resolver, &mut VisitSet::new());
                        let mut min_x = f64::INFINITY;
                        let mut min_y = f64::INFINITY;
                        let mut max_x = f64::NEG_INFINITY;
                        let mut max_y = f64::NEG_INFINITY;
                        for ring in &rings {
                            for &(x, y) in ring {
                                min_x = min_x.min(x);
                                min_y = min_y.min(y);
                                max_x = max_x.max(x);
                                max_y = max_y.max(y);
                            }
                        }
                        if min_x.is_finite() {
                            let got = [min_x, min_y, max_x, max_y];
                            if got.iter().zip(want.iter()).any(|(a, b)| (a - b).abs() > 1e-3) {
                                failures.push(format!("{name}: {key} got={got:?} want={want:?}"));
                            }
                        } else {
                            failures.push(format!("{name}: {key} evaluated empty, want={want:?}"));
                        }
                    } else {
                        failures.push(format!("{name}: {key} target is not ReferenceElem"));
                    }
                }
            }

            let idx = dependency_index(doc);
            if let Some(want_dangling) = checks.get("dangling").and_then(|v| v.as_array()) {
                let want: Vec<String> = want_dangling
                    .iter()
                    .map(|s| s.as_str().expect("dangling str").to_string())
                    .collect();
                if idx.dangling != want {
                    failures.push(format!("{name}: dangling={:?} want {want:?}", idx.dangling));
                }
            }
            if let Some(want_topo) = checks.get("topo_order").and_then(|v| v.as_array()) {
                let want: Vec<String> = want_topo
                    .iter()
                    .map(|s| s.as_str().expect("topo str").to_string())
                    .collect();
                if idx.topo_order != want {
                    failures.push(format!("{name}: topo_order={:?} want {want:?}", idx.topo_order));
                }
            }
            if let Some(want_cycles) = checks.get("cycles").and_then(|v| v.as_array()) {
                let want: Vec<String> = want_cycles
                    .iter()
                    .map(|s| s.as_str().expect("cycle str").to_string())
                    .collect();
                if idx.cycles != want {
                    failures.push(format!("{name}: cycles={:?} want {want:?}", idx.cycles));
                }
            }
            if let Some(find_ids) = checks.get("find_by_id").and_then(|v| v.as_array()) {
                for fid in find_ids {
                    let id = fid.as_str().expect("find_by_id str");
                    if crate::document::controller::find_element_by_id(doc, id).is_none() {
                        failures.push(format!("{name}: find_element_by_id({id:?}) returned None"));
                    }
                }
            }
            if let Some(rdeps) = checks.get("rdeps").and_then(|v| v.as_object()) {
                for (target, want_val) in rdeps {
                    let want: Vec<String> = want_val
                        .as_array()
                        .expect("rdeps array")
                        .iter()
                        .map(|s| s.as_str().expect("rdep str").to_string())
                        .collect();
                    let got = idx.rdeps.get(target).cloned().unwrap_or_default();
                    if got != want {
                        failures.push(format!("{name}: rdeps[{target:?}]={got:?} want {want:?}"));
                    }
                }
            }
            if let Some(orphaned) = checks.get("orphaned").and_then(|v| v.as_array()) {
                for ochk in orphaned {
                    let del_paths: Vec<Vec<usize>> = ochk["delete"]
                        .as_array()
                        .expect("delete")
                        .iter()
                        .map(parse_path)
                        .collect();
                    let want: Vec<String> = ochk["expected"]
                        .as_array()
                        .expect("expected")
                        .iter()
                        .map(|s| s.as_str().expect("expected str").to_string())
                        .collect();
                    let got = orphaned_references(doc, &del_paths);
                    if got != want {
                        failures.push(format!("{name}: orphaned({del_paths:?})={got:?} want {want:?}"));
                    }
                }
            }
            if let Some(want_id) = checks.get("svg_wrapper_has_id").and_then(|v| v.as_str()) {
                let saved = document_to_svg(doc);
                let token = format!("id=\"{want_id}\"");
                let count = saved.matches(&token).count();
                let on_wrapper = saved
                    .lines()
                    .any(|l| l.contains("data-jas-live=\"transformed\"") && l.contains(&token));
                if count != 1 || !on_wrapper {
                    failures.push(format!("{name}: saved SVG count({token})={count} on_wrapper={on_wrapper}"));
                }
            }
            if checks
                .get("doc_bounds_matches_unwrapped")
                .and_then(|v| v.as_bool())
                == Some(true)
            {
                match replay(svg, steps, true) {
                    Ok(unwrapped_model) => {
                        let got_b = Document::bounds(doc);
                        let ref_b = Document::bounds(unwrapped_model.document());
                        if got_b.2 <= 0.0 || got_b.3 <= 0.0 {
                            failures.push(format!(
                                "{name}: doc bounds={got_b:?} is empty (unwrapped={ref_b:?})"
                            ));
                        } else if (got_b.0 - ref_b.0).abs() > 1e-3
                            || (got_b.1 - ref_b.1).abs() > 1e-3
                            || (got_b.2 - ref_b.2).abs() > 1e-3
                            || (got_b.3 - ref_b.3).abs() > 1e-3
                        {
                            failures.push(format!(
                                "{name}: doc bounds={got_b:?} != unwrapped={ref_b:?}"
                            ));
                        }
                    }
                    Err(e) => failures.push(format!("{name}: unwrapped replay error {e}")),
                }
            }
            if checks.get("unique_ids").and_then(|v| v.as_bool()) == Some(true) {
                let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
                let mut dups: Vec<String> = Vec::new();
                let mut visit = |e: &Element| {
                    if let Some(id) = e.common().id.as_deref()
                        && !id.is_empty()
                        && !seen.insert(id.to_string())
                    {
                        dups.push(id.to_string());
                    }
                };
                for layer in &doc.layers {
                    for_each_part(layer, &mut visit);
                }
                for sym in &doc.symbols {
                    for_each_part(sym, &mut visit);
                }
                if !dups.is_empty() {
                    dups.sort();
                    dups.dedup();
                    failures.push(format!("{name}: duplicate ids={dups:?}"));
                }
            }
        }

        assert!(
            failures.is_empty(),
            "{} failures across {} cases:\n{}",
            failures.len(),
            cases.len(),
            failures.join("\n")
        );
    }

    #[test]
    fn wrap_nested_paths_corpus() {
        use crate::document::model::Model;
        use crate::document::op_apply::op_apply;
        use crate::geometry::element::for_each_part;
        use crate::geometry::svg::svg_to_document;

        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/wrap_nested_paths.json"));
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        let svg = data["svg"].as_str().unwrap();
        for tc in data["cases"].as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let mut model = Model::new(svg_to_document(svg), None);
            model.begin_txn();
            op_apply(&mut model, &tc["op"]).unwrap_or_else(|e| panic!("{name}: op_apply failed: {e:?}"));
            model.commit_txn();
            let doc = model.document();
            let want_layers = tc["expect_layer_count"].as_u64().unwrap() as usize;
            assert_eq!(doc.layers.len(), want_layers, "{name}: layer count");
            let cpath: Vec<usize> = tc["expect_new_container_path"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as usize)
                .collect();
            let container = doc
                .get_element(&cpath)
                .unwrap_or_else(|| panic!("{name}: container at {cpath:?} missing"));
            let got_ids: Vec<String> = container
                .children()
                .unwrap()
                .iter()
                .filter_map(|c| c.common().id.clone())
                .collect();
            let want_ids: Vec<String> = tc["expect_child_ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            assert_eq!(got_ids, want_ids, "{name}: container child ids");
            let mut p_count = 0usize;
            for layer in &doc.layers {
                for_each_part(layer, &mut |e| {
                    if e.common().id.as_deref() == Some("p") {
                        p_count += 1;
                    }
                });
            }
            let want_p = tc["expect_total_p_count"].as_u64().unwrap() as usize;
            assert_eq!(p_count, want_p, "{name}: total count of id='p'");
        }
    }

    #[test]
    fn wrapped_child_ops_corpus() {
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::Model;
        use crate::document::op_apply::op_apply;
        use crate::geometry::element::{CommonProps, Element, GroupElem, LayerElem, RectElem, Transform};
        use crate::geometry::live::{LiveVariant, TransformedElem};
        use std::rc::Rc;

        fn rect(x: f64, id: &str) -> Element {
            Element::Rect(RectElem {
                x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps { id: Some(id.to_string()), ..Default::default() },
            })
        }

        fn leaves(doc: &Document) -> Vec<(Option<String>, f64, f64)> {
            fn walk(e: &Element, mut m: Transform, out: &mut Vec<(Option<String>, f64, f64)>) {
                if let Some(t) = e.transform() {
                    m = m.multiply(t);
                }
                match e {
                    Element::Live(LiveVariant::Transformed(t)) => {
                        walk(&t.child, m.multiply(&t.matrix), out);
                    }
                    Element::Group(g) => {
                        for c in &g.children { walk(c, m, out); }
                    }
                    Element::Layer(l) => {
                        for c in &l.children { walk(c, m, out); }
                    }
                    Element::Rect(r) => {
                        let px = ((m.a * r.x + m.c * r.y + m.e) * 1000.0).round() / 1000.0;
                        let pw = ((m.a * r.width) * 1000.0).round() / 1000.0;
                        out.push((r.common.id.clone(), px, pw));
                    }
                    _ => {}
                }
            }
            let mut out = Vec::new();
            for l in &doc.layers {
                walk(l, Transform::IDENTITY, &mut out);
            }
            out
        }

        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/wrapped_child_ops.json"));
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        for tc in data["cases"].as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let child = if tc["subject"].as_str().unwrap() == "rect" {
                rect(10.0, "in")
            } else {
                Element::Group(GroupElem {
                    children: vec![Rc::new(rect(10.0, "a")), Rc::new(rect(30.0, "b"))],
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })
            };
            let w = Element::Live(LiveVariant::Transformed(TransformedElem {
                child: Rc::new(child),
                matrix: Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 0.0, f: 0.0 },
                scale_strokes: true,
                common: CommonProps::default(),
            }));
            let sel: Vec<ElementSelection> = tc["initial_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    ElementSelection::all(
                        p.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect(),
                    )
                })
                .collect();
            let doc = Document {
                layers: vec![Element::Layer(LayerElem {
                    children: vec![Rc::new(rect(500.0, "before")), Rc::new(w), Rc::new(rect(900.0, "after"))],
                    common: CommonProps { name: Some("L".into()), ..Default::default() },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None,
                })],
                selected_layer: 0,
                selection: sel,
                ..Document::default()
            };
            let before_leaves = leaves(&doc);
            let mut before_sel: Vec<Vec<usize>> = doc.selection.iter().map(|es| es.path.clone()).collect();
            before_sel.sort();

            let mut model = Model::new(doc, None);
            model.begin_txn();
            op_apply(&mut model, &tc["op"]).unwrap_or_else(|e| panic!("{name}: op_apply failed: {e:?}"));
            model.commit_txn();

            let got_leaves = leaves(model.document());
            let want_leaves: Vec<(Option<String>, f64, f64)> = tc["expect_leaves"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    let a = row.as_array().unwrap();
                    (a[0].as_str().map(|s| s.to_string()), a[1].as_f64().unwrap(), a[2].as_f64().unwrap())
                })
                .collect();
            assert_eq!(got_leaves, want_leaves, "{name}: leaves");

            let mut got_sel: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
            got_sel.sort();
            let mut want_sel: Vec<Vec<usize>> = tc["expect_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect())
                .collect();
            want_sel.sort();
            assert_eq!(got_sel, want_sel, "{name}: selection");
            for p in &got_sel {
                assert!(model.document().get_element(p).is_some(), "{name}: dangling selection {p:?}");
            }

            if model.can_undo() {
                model.undo();
                assert_eq!(leaves(model.document()), before_leaves, "{name}: undo leaves");
                let mut undone_sel: Vec<Vec<usize>> =
                    model.document().selection.iter().map(|es| es.path.clone()).collect();
                undone_sel.sort();
                assert_eq!(undone_sel, before_sel, "{name}: undo selection");
            }
        }
    }

    #[test]
    fn wrapped_group_unpack_focus_and_selection_remap() {
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::{EditingTarget, Model};
        use crate::document::op_apply::op_apply;
        use crate::geometry::element::{
            CommonProps, Element, GroupElem, LayerElem, Mask, RectElem, Transform,
        };
        use crate::geometry::live::{LiveVariant, TransformedElem};
        use std::rc::Rc;

        fn mk_mask(mid: &str) -> Box<Mask> {
            let mc = Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 5.0, height: 5.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps { id: Some(mid.to_string()), ..Default::default() },
            });
            Box::new(Mask {
                subtree: Box::new(Element::Group(GroupElem {
                    children: vec![Rc::new(mc)],
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })),
                clip: true,
                invert: false,
                disabled: false,
                linked: true,
                unlink_transform: None,
            })
        }

        fn mk_rect(x: f64, id: &str, mask: Option<Box<Mask>>) -> Element {
            Element::Rect(RectElem {
                x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps { id: Some(id.to_string()), mask, ..Default::default() },
            })
        }

        fn parse_path(v: &serde_json::Value) -> Vec<usize> {
            v.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect()
        }

        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/wrapped_child_ops.json"));
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        for tc in data["focus_cases"].as_array().unwrap() {
            let name = tc["name"].as_str().unwrap();
            let a = mk_rect(10.0, "a", Some(mk_mask("ma")));
            let b = mk_rect(30.0, "b", None);
            let g = Element::Group(GroupElem {
                children: vec![Rc::new(a), Rc::new(b)],
                common: CommonProps { id: Some("g".into()), mask: Some(mk_mask("mg")), ..Default::default() },
                isolated_blending: false,
                knockout_group: false,
            });
            let w = Element::Live(LiveVariant::Transformed(TransformedElem {
                child: Rc::new(g),
                matrix: Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 0.0, f: 0.0 },
                scale_strokes: true,
                common: CommonProps { id: Some("w".into()), ..Default::default() },
            }));
            let before = mk_rect(500.0, "before", None);
            let after = mk_rect(900.0, "after", Some(mk_mask("maf")));
            let sel: Vec<ElementSelection> = tc["initial_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| ElementSelection::all(parse_path(p)))
                .collect();
            let doc = Document {
                layers: vec![Element::Layer(LayerElem {
                    children: vec![Rc::new(before), Rc::new(w), Rc::new(after)],
                    common: CommonProps { name: Some("L".into()), ..Default::default() },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None,
                })],
                selected_layer: 0,
                selection: sel,
                ..Document::default()
            };
            let mut model = Model::new(doc, None);
            let init_focus = parse_path(&tc["initial_mask_focus"]);
            model.editing_target = EditingTarget::Mask(init_focus.clone());
            model.mask_isolation_path = Some(init_focus);

            model.begin_txn();
            op_apply(&mut model, &tc["op"]).unwrap_or_else(|e| panic!("{name}: op_apply failed: {e:?}"));
            model.commit_txn();

            let mut got_sel: Vec<Vec<usize>> =
                model.document().selection.iter().map(|es| es.path.clone()).collect();
            got_sel.sort();
            let mut want_sel: Vec<Vec<usize>> = tc["expect_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(parse_path)
                .collect();
            want_sel.sort();
            assert_eq!(got_sel, want_sel, "{name}: selection");

            let want_focus = if tc["expect_mask_focus"].is_null() {
                None
            } else {
                Some(parse_path(&tc["expect_mask_focus"]))
            };
            let want_et = match &want_focus {
                Some(p) => EditingTarget::Mask(p.clone()),
                None => EditingTarget::Content,
            };
            assert_eq!(model.editing_target, want_et, "{name}: editing_target");
            assert_eq!(model.mask_isolation_path, want_focus, "{name}: mask_isolation_path");

            assert!(model.can_undo(), "{name}: expected undoable");
            model.undo();
            let mut undo_sel: Vec<Vec<usize>> =
                model.document().selection.iter().map(|es| es.path.clone()).collect();
            undo_sel.sort();
            let mut want_undo_sel: Vec<Vec<usize>> = tc["expect_undo_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(parse_path)
                .collect();
            want_undo_sel.sort();
            assert_eq!(undo_sel, want_undo_sel, "{name}: undo selection");

            let want_undo_focus = if tc["expect_undo_mask_focus"].is_null() {
                None
            } else {
                Some(parse_path(&tc["expect_undo_mask_focus"]))
            };
            let want_undo_et = match &want_undo_focus {
                Some(p) => EditingTarget::Mask(p.clone()),
                None => EditingTarget::Content,
            };
            assert_eq!(model.editing_target, want_undo_et, "{name}: undo editing_target");
            assert_eq!(model.mask_isolation_path, want_undo_focus, "{name}: undo mask_isolation_path");

            if want_focus.is_some() {
                model.redo();
                assert_eq!(model.editing_target, want_et, "{name}: redo editing_target");
                assert_eq!(model.mask_isolation_path, want_focus, "{name}: redo mask_isolation_path");
            }
        }
    }

    #[test]
    fn settle_names_held_respects_mask_ids() {
        use crate::document::document::Document;
        use crate::document::op_apply::settle_names;
        use crate::geometry::element::{CommonProps, Element, LayerElem, Mask, RectElem};
        use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem};
        use std::rc::Rc;

        let mask_rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
            common: CommonProps { id: Some("mheld".into()), ..Default::default() },
        });
        let holder = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 20.0, height: 20.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
            common: CommonProps {
                id: Some("holder".into()),
                mask: Some(Box::new(Mask {
                    subtree: Box::new(mask_rect.clone()),
                    clip: true, invert: false, disabled: false, linked: true,
                    unlink_transform: None,
                })),
                ..Default::default()
            },
        });
        let live_ref = Element::Live(LiveVariant::Reference(ReferenceElem {
            target: ElementRef("mheld".into()),
            transform: None,
            fill: None,
            stroke: None,
            common: CommonProps { id: Some("u_held".into()), ..Default::default() },
        }));
        let drawing = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![Rc::new(holder), Rc::new(live_ref)],
                isolated_blending: false,
                knockout_group: false,
                color: None,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
            })],
            symbols: vec![mask_rect],
            ..Document::default()
        };
        let empty = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![],
                isolated_blending: false,
                knockout_group: false,
                color: None,
                common: CommonProps { name: Some("L".into()), ..Default::default() },
            })],
            ..Document::default()
        };
        let (_, originals) = settle_names(&empty, drawing);
        assert!(originals.is_empty(), "held mask id pulled symbol: {originals:?}");
    }

    #[test]
    fn row901_paste_and_insert_corpus() {
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::Model;
        use crate::document::op_apply::{apply_insert_element_at, paste_clipboard_text_into};
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem, Transform};
        use crate::geometry::live::LiveVariant;

        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/row901_paste_and_insert.json"));
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        let payload = data["a_copy_and_original_payload_svg"].as_str().unwrap();
        let dx_copy = data["a_expected_copy_offset_pt"][0].as_f64().unwrap();
        let dy_copy = data["a_expected_copy_offset_pt"][1].as_f64().unwrap();
        let want_copy_page = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: dx_copy, f: dy_copy };
        let plain_text = data["b_plain_text"].as_str().unwrap();
        let offset = data["b_offset"].as_f64().unwrap();

        let approx_tf = |a: &Transform, b: &Transform| {
            (a.a - b.a).abs() <= 1e-6
                && (a.b - b.b).abs() <= 1e-6
                && (a.c - b.c).abs() <= 1e-6
                && (a.d - b.d).abs() <= 1e-6
                && (a.e - b.e).abs() <= 1e-6
                && (a.f - b.f).abs() <= 1e-6
        };
        let layer_doc = |tf: Option<Transform>| Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![],
                isolated_blending: false,
                knockout_group: false,
                color: None,
                common: CommonProps {
                    name: Some("L".into()),
                    transform: tf,
                    ..Default::default()
                },
            })],
            ..Document::default()
        };

        // (a) Live copy pasted WITH its original into transformed layers.
        for entry in data["layer_transforms"].as_array().unwrap() {
            let name = entry["name"].as_str().unwrap();
            let m = entry["matrix"].as_array().unwrap();
            let ltf = Transform {
                a: m[0].as_f64().unwrap(),
                b: m[1].as_f64().unwrap(),
                c: m[2].as_f64().unwrap(),
                d: m[3].as_f64().unwrap(),
                e: m[4].as_f64().unwrap(),
                f: m[5].as_f64().unwrap(),
            };
            let pasted = paste_clipboard_text_into(&layer_doc(Some(ltf)), Some(payload), offset, false)
                .unwrap_or_else(|| panic!("901(a) {name}: paste returned None"));
            let kids = pasted.layers[0].children().unwrap();
            assert_eq!(kids.len(), 2, "901(a) {name}: expected 2 children");
            assert!(
                matches!(kids[0].as_ref(), Element::Rect(r) if r.common.id.as_deref() == Some("orig")),
                "901(a) {name}: expected Rect orig",
            );
            let copy_ref = match kids[1].as_ref() {
                Element::Live(LiveVariant::Reference(r)) => r,
                other => panic!("901(a) {name}: copy must stay ReferenceElem, got {other:?}"),
            };
            assert_eq!(copy_ref.target.0, "orig", "901(a) {name}: copy target");
            let t_orig = kids[0].transform().copied().unwrap_or(Transform::IDENTITY);
            let t_copy = copy_ref.common.transform.unwrap_or(Transform::IDENTITY);
            let i_copy = copy_ref.transform.unwrap_or(Transform::IDENTITY);
            let orig_page = ltf.multiply(&t_orig);
            let copy_page = ltf.multiply(&t_copy).multiply(&i_copy).multiply(&t_orig);
            assert!(approx_tf(&orig_page, &Transform::IDENTITY), "901(a) {name}: orig_page={orig_page:?}");
            assert!(approx_tf(&copy_page, &want_copy_page), "901(a) {name}: copy_page={copy_page:?}");
        }

        // (b) Plain text pasted into plain layer (control) vs transformed layers.
        let p_plain = paste_clipboard_text_into(&layer_doc(None), Some(plain_text), offset, false).unwrap();
        let t_plain = p_plain.layers[0].children().unwrap()[0].as_ref();
        assert!(matches!(t_plain, Element::Text(_)) && t_plain.transform().is_none());

        for entry in data["layer_transforms"].as_array().unwrap() {
            let name = entry["name"].as_str().unwrap();
            let m = entry["matrix"].as_array().unwrap();
            let ltf = Transform {
                a: m[0].as_f64().unwrap(),
                b: m[1].as_f64().unwrap(),
                c: m[2].as_f64().unwrap(),
                d: m[3].as_f64().unwrap(),
                e: m[4].as_f64().unwrap(),
                f: m[5].as_f64().unwrap(),
            };
            let pasted = paste_clipboard_text_into(&layer_doc(Some(ltf)), Some(plain_text), offset, false)
                .unwrap_or_else(|| panic!("901(b) {name}: paste returned None"));
            let elem = pasted.layers[0].children().unwrap()[0].as_ref();
            assert!(matches!(elem, Element::Text(_)), "901(b) {name}: expected Text");
            let t_elem = elem
                .transform()
                .copied()
                .unwrap_or_else(|| panic!("901(b) {name}: plain text in transformed layer has None transform"));
            let page_tf = ltf.multiply(&t_elem);
            assert!(approx_tf(&page_tf, &Transform::IDENTITY), "901(b) {name}: page_tf={page_tf:?}");
        }

        // (d) apply_insert_element_at into a scale wrapper leaves selection and wrapper untouched;
        // control: inserting into a normal Group shifts selection [0,0,0] -> [0,0,1].
        let extra = Element::Rect(RectElem {
            x: 5.0, y: 5.0, width: 5.0, height: 5.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
            common: CommonProps { id: Some("extra".into()), ..Default::default() },
        });
        let mut w_doc = crate::geometry::svg::svg_to_document(data["d_insert_into_wrapper_svg"].as_str().unwrap());
        w_doc.selection = vec![ElementSelection::all(vec![0, 0, 0])];
        let mut w_model = Model::new(w_doc, None);
        apply_insert_element_at(&mut w_model, &vec![0, 0], 0, extra.clone());
        let w_sel: Vec<Vec<usize>> = w_model.document().selection.iter().map(|s| s.path.clone()).collect();
        assert_eq!(w_sel, vec![vec![0, 0, 0]], "901(d) wrapper selection shifted");
        let w_child_id = match w_model.document().layers[0].children().unwrap()[0].as_ref() {
            Element::Live(LiveVariant::Transformed(t)) => t.child.common().id.as_deref(),
            other => panic!("901(d) expected TransformedElem, got {other:?}"),
        };
        assert_eq!(w_child_id, Some("inner"));

        let mut g_doc = crate::geometry::svg::svg_to_document(data["d_insert_into_group_svg"].as_str().unwrap());
        g_doc.selection = vec![ElementSelection::all(vec![0, 0, 0])];
        let mut g_model = Model::new(g_doc, None);
        apply_insert_element_at(&mut g_model, &vec![0, 0], 0, extra);
        let g_sel: Vec<Vec<usize>> = g_model.document().selection.iter().map(|s| s.path.clone()).collect();
        assert_eq!(g_sel, vec![vec![0, 0, 1]], "901(d) group control selection");
        assert_eq!(
            g_model.document().layers[0].children().unwrap()[0].children().unwrap()[0].common().id.as_deref(),
            Some("extra"),
        );
    }

    #[test]
    fn o424_four_acts_preserve_scale_strokes_off_mask_focus_and_dup_id() {
        use crate::document::controller::Controller;
        use crate::document::document::{Document, ElementSelection};
        use crate::document::model::{EditingTarget, Model};
        use crate::geometry::element::{
            Color, CommonProps, Element, GroupElem, LayerElem, Mask, RectElem, Stroke, Transform,
        };
        use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem, TransformedElem};
        use std::rc::Rc;

        fn drawn_stroke_and_ctm(doc: &Document, target_id: &str) -> (f64, Transform) {
            fn walk<'a>(
                el: &'a Element,
                anc: &[(Transform, bool)],
                target_id: &str,
                out: &mut Vec<(&'a Element, Vec<(Transform, bool)>)>,
            ) {
                if el.common().id.as_deref() == Some(target_id) {
                    out.push((el, anc.to_vec()));
                }
                let mut nxt = anc.to_vec();
                if let Some(tf) = el.transform() {
                    nxt.push((*tf, true));
                }
                match el {
                    Element::Live(LiveVariant::Transformed(t)) => {
                        nxt.push((t.matrix, t.scale_strokes));
                        walk(&t.child, &nxt, target_id, out);
                    }
                    Element::Group(g) => {
                        for c in &g.children {
                            walk(c, &nxt, target_id, out);
                        }
                    }
                    Element::Layer(l) => {
                        for c in &l.children {
                            walk(c, &nxt, target_id, out);
                        }
                    }
                    _ => {}
                }
            }
            let mut hits = Vec::new();
            for lay in &doc.layers {
                walk(lay, &[], target_id, &mut hits);
            }
            assert_eq!(hits.len(), 1, "{target_id}: found {}", hits.len());
            let (el, mut steps) = hits.pop().unwrap();
            if let Some(tf) = el.transform() {
                steps.push((*tf, true));
            }
            let mut ctm = Transform::IDENTITY;
            let mut s_scale = 1.0_f64;
            for (t, sc) in steps {
                ctm = ctm.multiply(&t);
                if sc {
                    let s = t.a.abs().max(t.b.abs()).max(t.c.abs()).max(t.d.abs());
                    if s == 0.0 {
                        s_scale = 0.0;
                    } else {
                        let (a, b, c, d) = (t.a / s, t.b / s, t.c / s, t.d / s);
                        s_scale *= s * (a * d - b * c).abs().sqrt();
                    }
                }
            }
            let sw = el.stroke().map_or(0.0, |st| st.width * s_scale);
            (sw, ctm)
        }

        let approx = |a: &Transform, b: &Transform| -> bool {
            [(a.a, b.a), (a.b, b.b), (a.c, b.c), (a.d, b.d), (a.e, b.e), (a.f, b.f)]
                .iter()
                .all(|&(x, y)| (x - y).abs() <= 1e-5 * 1.0_f64.max(x.abs()).max(y.abs()))
        };

        let mk_rect = |id: &str, x: f64, mask: Option<Box<Mask>>| -> Element {
            Element::Rect(RectElem {
                x, y: 10.0, width: 20.0, height: 20.0, rx: 0.0, ry: 0.0,
                fill: None,
                stroke: Some(Stroke::new(Color::BLACK, 2.0)),
                fill_gradient: None,
                stroke_gradient: None,
                common: CommonProps { id: Some(id.into()), mask, ..Default::default() },
            })
        };
        let mk_mask = || -> Option<Box<Mask>> {
            Some(Box::new(Mask {
                subtree: Box::new(Element::Group(GroupElem {
                    children: vec![Rc::new(mk_rect("mc", 0.0, None))],
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            }))
        };

        // 1. All 4 acts on scale2 OFF > Group + M2 mask focus + undo
        for act in ["group_selection", "wrap_in_layer", "unpack_group_at", "ungroup_selection"] {
            let grp = Element::Group(GroupElem {
                children: vec![Rc::new(mk_rect("a", 0.0, None)), Rc::new(mk_rect("b", 30.0, mk_mask()))],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
            });
            let w = Element::Live(LiveVariant::Transformed(TransformedElem::new(
                Rc::new(grp), Transform::scale(2.0, 2.0), false,
            )));
            let doc = Document {
                layers: vec![Element::Layer(LayerElem {
                    children: vec![Rc::new(w), Rc::new(mk_rect("after", 80.0, None))],
                    common: CommonProps { name: Some("L1".into()), ..Default::default() },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None,
                })],
                ..Document::default()
            };
            let mut m = Model::new(doc, None);
            let orig_focus = vec![0, 0, 0, 1];
            m.editing_target = EditingTarget::Mask(orig_focus.clone());
            m.mask_isolation_path = Some(orig_focus.clone());
            m.begin_txn();
            match act {
                "group_selection" => {
                    Controller::set_selection(&mut m, vec![ElementSelection::all(orig_focus.clone()), ElementSelection::all(vec![0, 1])]);
                    Controller::group_selection(&mut m);
                }
                "wrap_in_layer" => {
                    apply_wrap_in_layer(&mut m, &[orig_focus.clone()], "L2", None);
                }
                "unpack_group_at" => {
                    apply_unpack_group_at(&mut m, &vec![0, 0, 0]);
                }
                _ => {
                    Controller::set_selection(&mut m, vec![ElementSelection::all(vec![0, 0, 0])]);
                    Controller::ungroup_selection(&mut m);
                }
            }
            m.commit_txn();
            let (sw_b, ctm_b) = drawn_stroke_and_ctm(m.document(), "b");
            assert!((sw_b - 2.0).abs() <= 1e-6, "{act}: drawn stroke {sw_b} != 2.0");
            assert!(approx(&ctm_b, &Transform::scale(2.0, 2.0)), "{act}: ctm {ctm_b:?}");
            let EditingTarget::Mask(ref fp) = m.editing_target else {
                panic!("{act}: mask focus lost");
            };
            assert_eq!(m.mask_isolation_path.as_ref(), Some(fp), "{act}: mask_isolation_path mismatch");
            let focused = m.document().get_element(fp).expect("focused element");
            assert_eq!(focused.common().id.as_deref(), Some("b"));
            assert!(focused.common().mask.is_some());
            m.undo();
            assert_eq!(m.editing_target, EditingTarget::Mask(orig_focus.clone()));
            assert_eq!(m.mask_isolation_path, Some(orig_focus));
        }

        // 2. Nested OFF-in-ON, ON-in-OFF, L1 (k==0), L2 (small), L3 (huge)
        let nested_cases = [
            ("off_in_on", Transform::scale(3.0, 3.0), true, Transform::scale(2.0, 2.0), false),
            ("on_in_off", Transform::scale(2.0, 2.0), false, Transform::scale(3.0, 3.0), true),
            ("l1_rank1_on_in_off", Transform::scale(2.0, 2.0), false, Transform::scale(2.0, 0.0), true),
            ("l2_small_on_in_off", Transform::scale(2.0, 2.0), false, Transform::scale(1e-5, 1e-5), true),
            ("l3_huge_on_in_off", Transform::scale(2.0, 2.0), false, Transform::scale(1e200, 1e200), true),
        ];
        for (label, om, oon, im, ion) in nested_cases {
            let grp = Element::Group(GroupElem {
                children: vec![Rc::new(mk_rect("r1", 10.0, None)), Rc::new(mk_rect("r2", 40.0, None))],
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
            });
            let inner = Element::Live(LiveVariant::Transformed(TransformedElem::new(Rc::new(grp), im, ion)));
            let outer = Element::Live(LiveVariant::Transformed(TransformedElem::new(Rc::new(inner), om, oon)));
            let doc = Document {
                layers: vec![Element::Layer(LayerElem {
                    children: vec![Rc::new(outer)],
                    common: CommonProps { name: Some("L1".into()), ..Default::default() },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None,
                })],
                ..Document::default()
            };
            let (sw0, ctm0) = drawn_stroke_and_ctm(&doc, "r1");
            let mut m = Model::new(doc, None);
            m.begin_txn();
            apply_unpack_group_at(&mut m, &vec![0, 0, 0, 0]);
            m.commit_txn();
            let (sw1, ctm1) = drawn_stroke_and_ctm(m.document(), "r1");
            assert!((sw1 - sw0).abs() <= 1e-5 * 1.0_f64.max(sw0.abs()), "{label}: stroke {sw1} != {sw0}");
            assert!(approx(&ctm1, &ctm0), "{label}: ctm {ctm1:?} != {ctm0:?}");
        }

        // 3. M1: Duplicate-ID <use> (non-OFF, OFF with k=2, and pure OFF with k=1)
        let turn = Transform::rotate(30.0);
        for (mode, want_u) in [
            ("non_off", Transform::scale(0.5, 0.5)),
            ("off_k2", Transform::scale(0.5, 0.5)),
            ("off_k1", Transform::IDENTITY),
        ] {
            let g_inner = Element::Group(GroupElem {
                children: vec![Rc::new(mk_rect("dup", 5.0, None))],
                common: CommonProps { transform: Some(turn), ..Default::default() },
                isolated_blending: false,
                knockout_group: false,
            });
            let lay_mid = Element::Layer(LayerElem {
                children: vec![Rc::new(g_inner)],
                common: CommonProps { id: Some("dup".into()), name: Some("Mid".into()), ..Default::default() },
                isolated_blending: false,
                knockout_group: false,
                color: None,
            });
            let g_outer = Element::Group(GroupElem {
                children: vec![Rc::new(lay_mid)],
                common: CommonProps {
                    transform: if mode == "off_k1" { None } else { Some(Transform::scale(2.0, 2.0)) },
                    ..Default::default()
                },
                isolated_blending: false,
                knockout_group: false,
            });
            let top_child = if mode == "non_off" {
                g_outer
            } else {
                Element::Live(LiveVariant::Transformed(TransformedElem::new(
                    Rc::new(g_outer), Transform::scale(3.0, 3.0), false,
                )))
            };
            let use_el = Element::Live(LiveVariant::Reference(ReferenceElem::new(
                ElementRef("dup".into()),
                CommonProps { id: Some("u1".into()), ..Default::default() },
            )));
            let g_outer_p = if mode == "non_off" { vec![0, 0] } else { vec![0, 0, 0] };
            let g_inner_p = if mode == "non_off" { vec![0, 0, 0, 0] } else { vec![0, 0, 0, 0, 0] };
            let doc = Document {
                layers: vec![Element::Layer(LayerElem {
                    children: vec![Rc::new(top_child), Rc::new(use_el)],
                    common: CommonProps { name: Some("L1".into()), ..Default::default() },
                    isolated_blending: false,
                    knockout_group: false,
                    color: None,
                })],
                selection: vec![ElementSelection::all(g_outer_p), ElementSelection::all(g_inner_p)],
                ..Document::default()
            };
            let mut m = Model::new(doc, None);
            m.begin_txn();
            Controller::ungroup_selection(&mut m);
            m.commit_txn();
            let u1 = m.document().layers[0].children().unwrap().last().unwrap().as_ref();
            assert_eq!(u1.common().id.as_deref(), Some("u1"));
            let got_u = u1.transform().copied().unwrap_or(Transform::IDENTITY);
            assert!(approx(&got_u, &want_u), "M1 {mode}: u1.transform={got_u:?}, want={want_u:?}");
        }
    }
}
