//! Schema table for workspace state fields.
//!
//! Mirrors the field definitions in `workspace/state.yaml` for the
//! schema-driven `set:` effect. Each field has a declared type, nullability
//! flag, and writable flag. The engine validates and coerces set: values
//! before dispatching to AppState setters.

use serde_json;

// ---------------------------------------------------------------------------
// Types

#[derive(Debug, Clone, PartialEq)]
pub enum FieldType {
    Bool,
    Number,
    String,
    Color,
    Enum(&'static [&'static str]),
    /// An enum declared in `workspace/state.yaml` with no arm below.
    DeclaredEnum(Vec<std::string::String>),
    List,
    Object,
}

#[derive(Debug, Clone)]
pub struct SchemaEntry {
    pub field_type: FieldType,
    pub nullable: bool,
    pub writable: bool,
}

impl SchemaEntry {
    const fn new(field_type: FieldType, nullable: bool, writable: bool) -> Self {
        Self { field_type, nullable, writable }
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub level: &'static str, // "warning" or "error"
    pub key: std::string::String,
    pub reason: &'static str,
}

impl Diagnostic {
    pub fn warning(key: impl Into<std::string::String>, reason: &'static str) -> Self {
        Self { level: "warning", key: key.into(), reason }
    }
    pub fn error(key: impl Into<std::string::String>, reason: &'static str) -> Self {
        Self { level: "error", key: key.into(), reason }
    }
}

// ---------------------------------------------------------------------------
// Schema — mirrors workspace/state.yaml

const ACTIVE_TOOL_VALUES: &[&str] = &[
    "selection", "partial_selection", "interior_selection", "magic_wand",
    "pen", "add_anchor", "delete_anchor", "anchor_point",
    "pencil", "paintbrush", "blob_brush", "path_eraser", "smooth",
    "type", "type_on_path",
    "line", "rect", "rounded_rect", "ellipse", "polygon", "star", "lasso",
    "scale", "rotate", "shear",
    "hand", "zoom", "artboard", "eyedropper", "gradient",
];

const STROKE_CAP_VALUES: &[&str] = &["butt", "round", "square"];
const STROKE_JOIN_VALUES: &[&str] = &["miter", "round", "bevel"];
const STROKE_ALIGN_VALUES: &[&str] = &["center", "inside", "outside"];
const STROKE_ARROWHEAD_VALUES: &[&str] = &[
    "none", "simple_arrow", "open_arrow", "closed_arrow", "stealth_arrow",
    "barbed_arrow", "half_arrow_upper", "half_arrow_lower",
    "circle", "open_circle", "square", "open_square",
    "diamond", "open_diamond", "slash",
];
const STROKE_ARROW_ALIGN_VALUES: &[&str] = &["tip_at_end", "center_at_end"];
const STROKE_PROFILE_VALUES: &[&str] = &[
    "uniform", "taper_both", "taper_start", "taper_end", "bulge", "pinch",
];
const GRADIENT_TYPE_VALUES: &[&str] = &["linear", "radial", "freeform"];
const GRADIENT_METHOD_VALUES: &[&str] = &["classic", "smooth", "points", "lines"];
const GRADIENT_STROKE_SUB_MODE_VALUES: &[&str] = &["within", "along", "across"];
const ALIGN_TO_VALUES: &[&str] = &["selection", "artboard", "key_object"];

/// Where a `set:` write of a state key lands on the web.
#[derive(Debug, Clone)]
pub enum SetKeyHome {
    /// A key with an arm below: its typed slot on `AppState`.
    Typed(SchemaEntry),
    /// A key `workspace/state.yaml` declares with no arm below (a tool's
    /// options, most of them): the ACTIVE TAB keeps it, since state.yaml calls
    /// these per document and the Mac keeps them in the document's model store.
    Declared(SchemaEntry),
    /// Not a key `workspace/state.yaml` declares: refused as `unknown_key`.
    Unknown,
}

/// The home of a `set:` write of `key`.
pub fn set_key_home(key: &str) -> SetKeyHome {
    if let Some(entry) = get_entry(key) {
        return SetKeyHome::Typed(entry);
    }
    let ws = crate::interpreter::workspace::Workspace::load();
    match ws.as_ref().and_then(|w| w.state_defs().get(key)) {
        Some(def) => SetKeyHome::Declared(declared_entry(def)),
        None => SetKeyHome::Unknown,
    }
}

/// A declared key's entry, from its `workspace/state.yaml` definition.
fn declared_entry(def: &serde_json::Value) -> SchemaEntry {
    let field_type = match def.get("type").and_then(|t| t.as_str()).unwrap_or("") {
        "bool" => FieldType::Bool,
        "number" => FieldType::Number,
        "color" => FieldType::Color,
        "enum" => FieldType::DeclaredEnum(def.get("values").and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default()),
        "list" => FieldType::List,
        "object" | "path" => FieldType::Object,
        _ => FieldType::String,
    };
    let nullable = def.get("nullable").and_then(|n| n.as_bool()).unwrap_or(false);
    let writable = def.get("writable").and_then(|w| w.as_bool()).unwrap_or(true);
    SchemaEntry { field_type, nullable, writable }
}

/// Look up the schema entry for a global `state:` field by name.
///
/// Returns `None` for keys not declared in `workspace/state.yaml` (unknown key).
pub fn get_entry(key: &str) -> Option<SchemaEntry> {
    use FieldType::*;
    match key {
        "active_tool" => Some(SchemaEntry::new(Enum(ACTIVE_TOOL_VALUES), false, true)),
        "fill_color" => Some(SchemaEntry::new(Color, true, true)),
        "stroke_color" => Some(SchemaEntry::new(Color, true, true)),
        "stroke_width" => Some(SchemaEntry::new(Number, false, true)),
        "stroke_cap" => Some(SchemaEntry::new(Enum(STROKE_CAP_VALUES), false, true)),
        "stroke_join" => Some(SchemaEntry::new(Enum(STROKE_JOIN_VALUES), false, true)),
        "stroke_miter_limit" => Some(SchemaEntry::new(Number, false, true)),
        "stroke_align" => Some(SchemaEntry::new(Enum(STROKE_ALIGN_VALUES), false, true)),
        "stroke_dashed" => Some(SchemaEntry::new(Bool, false, true)),
        "stroke_dash_1" => Some(SchemaEntry::new(Number, false, true)),
        "stroke_gap_1" => Some(SchemaEntry::new(Number, false, true)),
        "stroke_dash_2" => Some(SchemaEntry::new(Number, true, true)),
        "stroke_gap_2" => Some(SchemaEntry::new(Number, true, true)),
        "stroke_dash_3" => Some(SchemaEntry::new(Number, true, true)),
        "stroke_gap_3" => Some(SchemaEntry::new(Number, true, true)),
        "stroke_start_arrowhead" => Some(SchemaEntry::new(Enum(STROKE_ARROWHEAD_VALUES), false, true)),
        "stroke_end_arrowhead" => Some(SchemaEntry::new(Enum(STROKE_ARROWHEAD_VALUES), false, true)),
        "stroke_start_arrowhead_scale" => Some(SchemaEntry::new(Number, false, true)),
        "stroke_end_arrowhead_scale" => Some(SchemaEntry::new(Number, false, true)),
        "stroke_link_arrowhead_scale" => Some(SchemaEntry::new(Bool, false, true)),
        "stroke_arrow_align" => Some(SchemaEntry::new(Enum(STROKE_ARROW_ALIGN_VALUES), false, true)),
        "stroke_profile" => Some(SchemaEntry::new(Enum(STROKE_PROFILE_VALUES), false, true)),
        "stroke_profile_flipped" => Some(SchemaEntry::new(Bool, false, true)),
        "stroke_dash_align_anchors" => Some(SchemaEntry::new(Bool, false, true)),
        // Gradient panel state keys (Phase 5 follow-up).
        "gradient_type" => Some(SchemaEntry::new(Enum(GRADIENT_TYPE_VALUES), false, true)),
        "gradient_angle" => Some(SchemaEntry::new(Number, false, true)),
        "gradient_aspect_ratio" => Some(SchemaEntry::new(Number, false, true)),
        "gradient_method" => Some(SchemaEntry::new(Enum(GRADIENT_METHOD_VALUES), false, true)),
        "gradient_dither" => Some(SchemaEntry::new(Bool, false, true)),
        "gradient_stroke_sub_mode" => Some(SchemaEntry::new(Enum(GRADIENT_STROKE_SUB_MODE_VALUES), false, true)),
        // A whole gradient, as its JSON, from a library's tile (gradient_host::VALUE_KEY).
        "gradient_value" => Some(SchemaEntry::new(String, false, true)),
        // The stop keys (gradient_host::STOP_KEYS): the two combos and the trash.
        "gradient_stop_opacity" => Some(SchemaEntry::new(Number, false, true)),
        "gradient_stop_location" => Some(SchemaEntry::new(Number, false, true)),
        // The trash button's key; its value is not read.
        "gradient_stop_delete" => Some(SchemaEntry::new(Bool, false, true)),
        // The stop-colour key (gradient_host::STOP_KEYS, row 198).
        "gradient_stop_color" => Some(SchemaEntry::new(Color, false, true)),
        // The eyedropper button's one-shot pick (gradient_host::PICKING_KEY, row 198).
        "gradient_stop_picking" => Some(SchemaEntry::new(Bool, false, true)),
        // The Location combo with a midpoint selected (gradient_host::MIDPOINT_KEY).
        "gradient_midpoint_location" => Some(SchemaEntry::new(Number, false, true)),
        // The slider's finished gesture: the whole stops list (gradient_host::STOPS_KEY).
        "gradient_stops" => Some(SchemaEntry::new(List, false, true)),
        "fill_on_top" => Some(SchemaEntry::new(Bool, false, true)),
        "toolbar_visible" => Some(SchemaEntry::new(Bool, false, true)),
        "canvas_visible" => Some(SchemaEntry::new(Bool, false, true)),
        "dock_visible" => Some(SchemaEntry::new(Bool, false, true)),
        "canvas_maximized" => Some(SchemaEntry::new(Bool, false, true)),
        "dock_collapsed" => Some(SchemaEntry::new(Bool, false, true)),
        "active_tab" => Some(SchemaEntry::new(Number, false, true)),
        "tab_count" => Some(SchemaEntry::new(Number, false, true)),
        // Align panel state (workspace/state.yaml §Align panel state).
        "align_to" => Some(SchemaEntry::new(Enum(ALIGN_TO_VALUES), false, true)),
        // align_key_object_path is a `{"__path__": [...]}` marker or
        // null; Object covers the path-marker shape and nullable=true
        // accepts the null clear-out.
        "align_key_object_path" => Some(SchemaEntry::new(Object, true, true)),
        "align_distribute_spacing" => Some(SchemaEntry::new(Number, false, true)),
        "align_use_preview_bounds" => Some(SchemaEntry::new(Bool, false, true)),
        // Boolean panel state (workspace/state.yaml §Boolean panel state).
        // Mirrored on BooleanPanelState; written from the Boolean
        // Options dialog OK button.
        "boolean_precision" => Some(SchemaEntry::new(Number, false, true)),
        "boolean_remove_redundant_points" => Some(SchemaEntry::new(Bool, false, true)),
        "boolean_divide_remove_unpainted" => Some(SchemaEntry::new(Bool, false, true)),
        "boolean_apply_simplify_after_op" => Some(SchemaEntry::new(Bool, false, true)),
        "boolean_simplify_precision" => Some(SchemaEntry::new(Number, false, true)),
        "last_boolean_op" => crate::interpreter::workspace::Workspace::load()
            .and_then(|w| w.state_defs().get(key).map(declared_entry)),
        // Internal — writable: false
        "_drag_pane" => Some(SchemaEntry::new(String, true, false)),
        "_drag_offset_x" => Some(SchemaEntry::new(Number, false, false)),
        "_drag_offset_y" => Some(SchemaEntry::new(Number, false, false)),
        "_resize_pane" => Some(SchemaEntry::new(String, true, false)),
        "_resize_edge" => Some(SchemaEntry::new(String, true, false)),
        "_resize_start_x" => Some(SchemaEntry::new(Number, false, false)),
        "_resize_start_y" => Some(SchemaEntry::new(Number, false, false)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Coercion

/// Coerce a JSON value to match the schema entry's declared type.
///
/// Returns `Ok(coerced)` on success; `Err(reason)` on failure.
pub fn coerce_value(
    val: &serde_json::Value,
    entry: &SchemaEntry,
) -> Result<serde_json::Value, &'static str> {
    if val.is_null() {
        return if entry.nullable {
            Ok(serde_json::Value::Null)
        } else {
            Err("null_on_non_nullable")
        };
    }

    match &entry.field_type {
        FieldType::Bool => {
            if let Some(b) = val.as_bool() {
                return Ok(serde_json::json!(b));
            }
            if let Some(s) = val.as_str() {
                if s == "true" { return Ok(serde_json::json!(true)); }
                if s == "false" { return Ok(serde_json::json!(false)); }
            }
            Err("type_mismatch")
        }
        FieldType::Number => {
            // Reject JSON booleans (they'd otherwise pass as_f64 in serde_json)
            if val.is_boolean() { return Err("type_mismatch"); }
            if let Some(n) = val.as_f64() {
                return Ok(serde_json::json!(n));
            }
            // The reference's numeric-string grammar, not a bare
            // `parse::<f64>` — see `coerce_number_rejects_strings_the_reference_rejects`.
            if let Some(s) = val.as_str() {
                if let Some(n) = super::widget_commit::parse_numeric_string(s) {
                    return Ok(serde_json::json!(n));
                }
            }
            Err("type_mismatch")
        }
        FieldType::String => {
            if let Some(s) = val.as_str() {
                return Ok(serde_json::json!(s));
            }
            Err("type_mismatch")
        }
        FieldType::Color => {
            if let Some(s) = val.as_str() {
                if is_hex_color(s) {
                    return Ok(serde_json::json!(s));
                }
            }
            Err("type_mismatch")
        }
        FieldType::Enum(allowed) => {
            if let Some(s) = val.as_str() {
                if allowed.contains(&s) {
                    return Ok(serde_json::json!(s));
                }
            }
            Err("enum_value_not_in_values")
        }
        FieldType::DeclaredEnum(allowed) => {
            if let Some(s) = val.as_str() {
                if allowed.iter().any(|a| a == s) {
                    return Ok(serde_json::json!(s));
                }
            }
            Err("enum_value_not_in_values")
        }
        FieldType::List => {
            if val.is_array() {
                return Ok(val.clone());
            }
            Err("type_mismatch")
        }
        FieldType::Object => {
            if val.is_object() {
                return Ok(val.clone());
            }
            Err("type_mismatch")
        }
    }
}

fn is_hex_color(s: &str) -> bool {
    let s = s.strip_prefix('#').unwrap_or(s);
    s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit())
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {

    /// Every tool that the spec's `state.active_tool` names can be chosen here,
    /// and no other. The Gradient tool passed every suite and could not be
    /// chosen by its key or its button: this list did not have its name.
    #[test]
    fn the_tools_are_the_ones_the_spec_names() {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let mut want: Vec<&str> = ws.data()["state"]["active_tool"]["values"].as_array().unwrap()
            .iter().map(|v| v.as_str().unwrap()).collect();
        let mut have = super::ACTIVE_TOOL_VALUES.to_vec();
        want.sort_unstable();
        have.sort_unstable();
        assert_eq!(have, want);
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn every_declared_state_key_has_a_set_home() {
        let ws = crate::interpreter::workspace::Workspace::load()
            .expect("embedded workspace.json must load");
        let defs = ws.state_defs().as_object()
            .expect("workspace state definitions must be an object");
        assert!(
            defs.len() > 100,
            "expected > 100 declared state keys, got {}",
            defs.len(),
        );
        let mut unknown: Vec<&str> = defs
            .keys()
            .map(String::as_str)
            .filter(|k| matches!(set_key_home(k), SetKeyHome::Unknown))
            .collect();
        unknown.sort();
        assert!(
            unknown.is_empty(),
            "{} declared state.yaml keys answered SetKeyHome::Unknown: {:?}",
            unknown.len(),
            unknown,
        );
        assert!(matches!(set_key_home("no_such_state_key_r470"), SetKeyHome::Unknown));
    }

    // --- coerce_value: bool ---

    #[test]
    fn coerce_bool_from_json_bool() {
        let entry = get_entry("fill_on_top").unwrap();
        assert_eq!(coerce_value(&json!(false), &entry).unwrap(), json!(false));
        assert_eq!(coerce_value(&json!(true), &entry).unwrap(), json!(true));
    }

    #[test]
    fn coerce_bool_from_string() {
        let entry = get_entry("fill_on_top").unwrap();
        assert_eq!(coerce_value(&json!("true"), &entry).unwrap(), json!(true));
        assert_eq!(coerce_value(&json!("false"), &entry).unwrap(), json!(false));
    }

    #[test]
    fn coerce_bool_rejects_invalid() {
        let entry = get_entry("fill_on_top").unwrap();
        assert!(coerce_value(&json!("yes"), &entry).is_err());
        assert!(coerce_value(&json!(1), &entry).is_err());
    }

    // --- coerce_value: number ---

    #[test]
    fn coerce_number_from_json_number() {
        let entry = get_entry("stroke_width").unwrap();
        assert_eq!(coerce_value(&json!(3.5), &entry).unwrap(), json!(3.5));
    }

    #[test]
    fn coerce_number_from_string() {
        let entry = get_entry("stroke_width").unwrap();
        assert_eq!(coerce_value(&json!("2.5"), &entry).unwrap(), json!(2.5));
    }

    /// The strings a number-typed field REFUSES. The live reference accepts a
    /// string for `type: number` only if it matches `_NUMBER_STR_RE`
    /// (`^-?\d+(\.\d+)?$`, `workspace_interpreter/schema.py`); this port used a
    /// bare `str::parse::<f64>`, which is wider, so `set: {stroke_width: "1e10"}`
    /// wrote 1e10 here and raised `type_mismatch` in the reference and in
    /// JasSwift (whose `coerceValue` has always applied that grammar).
    /// `"inf"` and `"NaN"` were the sharp end: `parse` accepts both and
    /// `json!` stores a non-finite `f64` as `null`, so a NON-NULLABLE number
    /// field ended up holding JSON null.
    #[test]
    fn coerce_number_rejects_strings_the_reference_rejects() {
        let entry = get_entry("stroke_width").unwrap();
        for s in ["1e10", "+5", ".5", "12.", " 12 ", "inf", "NaN", "0x1p3", "1,5", "--5", ""] {
            assert_eq!(
                coerce_value(&json!(s), &entry).unwrap_err(),
                "type_mismatch",
                "coerce_value should reject {:?} for a number field",
                s,
            );
        }
    }

    /// The accepted forms, for the same reason: whole, fractional, signed.
    #[test]
    fn coerce_number_accepts_the_reference_grammar() {
        let entry = get_entry("stroke_width").unwrap();
        for (s, want) in [("12", 12.0), ("12.50", 12.5), ("-2.25", -2.25), ("0", 0.0)] {
            assert_eq!(coerce_value(&json!(s), &entry).unwrap(), json!(want), "{:?}", s);
        }
    }

    #[test]
    fn coerce_number_rejects_bool() {
        let entry = get_entry("stroke_width").unwrap();
        assert_eq!(coerce_value(&json!(true), &entry).unwrap_err(), "type_mismatch");
    }

    // --- coerce_value: color ---

    #[test]
    fn coerce_color_valid_hex() {
        let entry = get_entry("fill_color").unwrap();
        assert_eq!(coerce_value(&json!("#ff0000"), &entry).unwrap(), json!("#ff0000"));
    }

    #[test]
    fn coerce_color_null_nullable() {
        let entry = get_entry("fill_color").unwrap();
        assert_eq!(coerce_value(&serde_json::Value::Null, &entry).unwrap(), serde_json::Value::Null);
    }

    #[test]
    fn coerce_color_rejects_invalid_hex() {
        let entry = get_entry("fill_color").unwrap();
        assert!(coerce_value(&json!("red"), &entry).is_err());
        assert!(coerce_value(&json!("#gg0000"), &entry).is_err());
    }

    // --- coerce_value: enum ---

    #[test]
    fn coerce_enum_valid() {
        let entry = get_entry("stroke_cap").unwrap();
        assert_eq!(coerce_value(&json!("round"), &entry).unwrap(), json!("round"));
    }

    #[test]
    fn coerce_enum_invalid() {
        let entry = get_entry("stroke_cap").unwrap();
        assert_eq!(
            coerce_value(&json!("triangle"), &entry).unwrap_err(),
            "enum_value_not_in_values",
        );
    }

    // --- null on non-nullable ---

    #[test]
    fn null_on_non_nullable_is_error() {
        let entry = get_entry("stroke_width").unwrap();
        assert_eq!(
            coerce_value(&serde_json::Value::Null, &entry).unwrap_err(),
            "null_on_non_nullable",
        );
    }

    // --- writable flag ---

    #[test]
    fn drag_pane_is_not_writable() {
        let entry = get_entry("_drag_pane").unwrap();
        assert!(!entry.writable);
    }

    #[test]
    fn fill_color_is_writable() {
        let entry = get_entry("fill_color").unwrap();
        assert!(entry.writable);
    }

    #[test]
    fn every_declared_enum_key_validates_against_spec_values() {
        let ws = crate::interpreter::workspace::Workspace::load()
            .expect("embedded workspace.json must load");
        let defs = ws.state_defs().as_object()
            .expect("workspace state definitions must be an object");
        let mut enum_count = 0usize;
        for (key, def) in defs {
            if def.get("type").and_then(|t| t.as_str()) != Some("enum") {
                continue;
            }
            enum_count += 1;
            let entry = match set_key_home(key) {
                SetKeyHome::Typed(e) | SetKeyHome::Declared(e) => e,
                SetKeyHome::Unknown => panic!("declared enum key {key:?} returned SetKeyHome::Unknown"),
            };
            let values = def.get("values").and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("enum key {key:?} missing values"));
            for v in values {
                if let Some(s) = v.as_str() {
                    assert_eq!(
                        coerce_value(&json!(s), &entry),
                        Ok(json!(s)),
                        "enum key {key:?} should accept spec value {s:?}",
                    );
                }
            }
            assert_eq!(
                coerce_value(&json!("__not_a_spec_enum_value__"), &entry),
                Err("enum_value_not_in_values"),
                "enum key {key:?} must reject values outside its spec enum",
            );
            let nullable = def.get("nullable").and_then(|n| n.as_bool()).unwrap_or(false);
            if nullable {
                assert_eq!(
                    coerce_value(&serde_json::Value::Null, &entry),
                    Ok(serde_json::Value::Null),
                    "nullable enum key {key:?} should accept null",
                );
            } else {
                assert_eq!(
                    coerce_value(&serde_json::Value::Null, &entry),
                    Err("null_on_non_nullable"),
                    "non-nullable enum key {key:?} must reject null",
                );
            }
        }
        assert!(enum_count >= 13, "expected at least 13 spec enum keys, got {enum_count}");
    }

    /// A key is writable unless its declaration says it is not.
    #[test]
    fn a_declared_key_is_writable_unless_it_says_not() {
        let writable = |def: serde_json::Value| declared_entry(&def).writable;
        assert!(writable(json!({"type": "string"})) && writable(json!({"type": "string", "writable": true})));
        assert!(!writable(json!({"type": "string", "writable": false})));
    }

    // --- unknown key ---

    #[test]
    fn unknown_key_returns_none() {
        assert!(get_entry("nonexistent_field").is_none());
    }
}
