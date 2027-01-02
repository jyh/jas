//! The maker of random steps: selections, operations, menu items, tools.
//!
//! A step is JSON with a kind `k`:
//!
//! | `k` | what it is |
//! |---|---|
//! | `sel` | a selecting operation `op`, which makes no undo step |
//! | `ops` | the operations `ops`, all in one undo step |
//! | `act` | the action `action` of a menu or a panel; `rows` are the marked rows of the Layers panel |
//! | `tool` | the tool `tool` with pointer `events` |
//! | `copy`, `cut`, `undo`, `redo` | what they say |
//!
//! Operations are those of `op_apply` (OP_LOG.md). The names that begin with
//! `x_` are not: they stand for what the app calls directly, and `deed.rs`
//! calls the same.

use crate::make_drawing::Maker;
use serde_json::{Value, json};

type Path = Vec<usize>;

/// What the maker may know of the drawing as it stands.
#[derive(Default)]
pub struct Sight {
    pub paths: Vec<Path>,
    /// For each path what is there, in words between blanks: ` Rect  stroke  mask `.
    pub kinds: Vec<String>,
    pub ids: Vec<String>,
    pub masters: Vec<String>,
    pub artboards: Vec<String>,
    /// Points on elements, for the tools to press at.
    pub spots: Vec<(Path, f64, f64)>,
    /// There is something in the clipboard.
    pub clipboard: bool,
}

/// Menu items and buttons without parameters that work on the selection.
const PLAIN_ACTIONS: &[&str] = &[
    "group",
    "ungroup",
    "ungroup_all",
    "lock",
    "unlock_all",
    "hide_selection",
    "show_all",
    "delete_selection",
    "swap_fill_stroke",
    "reset_fill_stroke",
    "set_fill_none",
    "set_stroke_none",
    "set_fill_type_solid",
    "set_fill_type_gradient",
    "invert_active_color",
    "complement_active_color",
    "make_opacity_mask",
    "release_opacity_mask",
    "disable_opacity_mask",
    "unlink_opacity_mask",
    "swap_arrowheads",
    "outline_stroke",
    "align_left",
    "align_horizontal_center",
    "align_right",
    "align_top",
    "align_vertical_center",
    "align_bottom",
    "distribute_left",
    "distribute_horizontal_center",
    "distribute_vertical_spacing",
    "distribute_horizontal_spacing",
    "boolean_union",
    "boolean_subtract_front",
    "boolean_intersection",
    "boolean_exclude",
    "boolean_crop",
    "boolean_divide",
    "boolean_trim",
    "boolean_merge",
    "boolean_subtract_back",
    "boolean_union_compound",
    "boolean_subtract_front_compound",
    "make_compound_shape",
    "release_compound_shape",
    "release_transform",
    "expand_compound_shape",
    "new_symbol",
    "make_instance",
    "toggle_page_isolated_blending",
    "toggle_page_knockout_group",
    "new_artboard",
    "convert_to_artboards",
    "promote_to_concept",
    "remove_brush_from_selection",
    "toggle_all_caps",
    "toggle_small_caps",
    "toggle_superscript",
    "toggle_subscript",
    "toggle_no_break",
    "reset_character_panel",
    "toggle_hanging_punctuation",
    "toggle_dashed_line",
    "select_all",
    "toggle_all_layers_visibility",
    "toggle_all_layers_outline",
    "toggle_all_layers_lock",
    "new_layer",
    "flip_stroke_profile",
    "reset_stroke_profile",
    "reset_paragraph_panel",
];
/// Actions of the Layers panel on its marked rows.
const ROW_ACTIONS: &[&str] = &[
    "new_group",
    "delete_layer_selection",
    "duplicate_layer_selection",
    "collect_in_new_layer",
    "flatten_artwork",
    "new_layer",
];
const TOOLS: &[&str] = &[
    "selection",
    "selection",
    "interior_selection",
    "partial_selection",
    "lasso",
    "magic_wand",
    "rect",
    "rounded_rect",
    "ellipse",
    "line",
    "polygon",
    "star",
    "pencil",
    "paintbrush",
    "blob_brush",
    "pen",
    "path_eraser",
    "smooth",
    "add_anchor_point",
    "delete_anchor_point",
    "anchor_point",
    "scale",
    "rotate",
    "shear",
    "eyedropper",
    "artboard",
    "gradient",
];
pub const BOOLEANS: [&str; 9] =
    ["union", "subtract_front", "intersection", "exclude", "divide", "trim", "merge", "crop", "subtract_back"];
const COMPOUNDS: [&str; 4] = ["union", "subtract_front", "intersection", "exclude"];

/// Tools that work on what is selected.
fn needs_selection(tool: &str) -> bool {
    matches!(
        tool,
        "scale"
            | "rotate"
            | "shear"
            | "smooth"
            | "add_anchor_point"
            | "delete_anchor_point"
            | "anchor_point"
            | "eyedropper"
            | "gradient"
            | "path_eraser"
    )
}

fn step_of(op: Value) -> Value {
    json!({"k": "sel", "op": op})
}
fn at(event: &Value) -> (f64, f64) {
    (event["x"].as_f64().unwrap(), event["y"].as_f64().unwrap())
}
fn put_at(event: &mut Value, (x, y): (f64, f64)) {
    event["x"] = json!(x);
    event["y"] = json!(y);
}

/// Keeps a stroke as short as a hand can make it. The Blob Brush works a few
/// points at a time, and between two elements can lie a million of them.
fn within_reach(gesture: &mut Value) {
    const REACH: f64 = 2000.0;
    let events = gesture["events"].as_array_mut().unwrap();
    let (x, y) = at(&events[0]);
    for event in events {
        let p = at(event);
        put_at(event, (p.0.clamp(x - REACH, x + REACH), p.1.clamp(y - REACH, y + REACH)));
    }
}

impl Maker {
    // ---- places and names ---------------------------------------------------

    /// The path of an element; now and then one that leads nowhere.
    fn path_in(&mut self, paths: &[Path]) -> Value {
        if paths.is_empty() || self.random.chance(3) {
            return json!(self.random.of(&[vec![], vec![9], vec![0, 9], vec![0, 0, 9]]));
        }
        json!(self.random.of(paths))
    }
    fn paths_in(&mut self, paths: &[Path]) -> Value {
        let n = 1 + self.random.below(3);
        json!((0..n).map(|_| self.path_in(paths)).collect::<Vec<_>>())
    }
    fn some_id(&mut self, ids: &[String]) -> String {
        if ids.is_empty() { "nowhere".into() } else { self.random.of(ids).clone() }
    }
    fn id_with(&mut self, ending: &str) -> String {
        self.new_id() + ending
    }
    /// An element of one of these kinds.
    fn one_of_kind(&mut self, sight: &Sight, kinds: &[&str]) -> Option<Path> {
        let fits = |has: &String| kinds.iter().any(|k| has.contains(&format!(" {k} ")));
        let found: Vec<&Path> =
            sight.paths.iter().zip(&sight.kinds).filter(|(_, has)| fits(has)).map(|(p, _)| p).collect();
        if found.is_empty() { None } else { Some((*self.random.of(&found)).clone()) }
    }

    // ---- operations -----------------------------------------------------------

    fn selecting_op(&mut self, paths: &[Path], ids: &[String]) -> Value {
        match self.random.below(12) {
            0 | 1 => json!({"op": "select_all"}),
            2 | 3 => json!({
                "op": "select_rect", "x": self.number(), "y": self.number(), "width": self.length() * 2.0,
                "height": self.length() * 2.0, "extend": self.random.chance(25)
            }),
            4 | 5 => json!({"op": "select_element", "path": self.path_in(paths)}),
            6 | 7 => json!({"op": "select_path", "path": self.path_in(paths)}),
            8 | 9 => json!({"op": "add_to_selection", "path": self.path_in(paths)}),
            10 => {
                let n = 1 + self.random.below(2);
                let some: Vec<String> = (0..n)
                    .filter_map(|_| if ids.is_empty() { None } else { Some(self.random.of(ids).clone()) })
                    .collect();
                json!({"op": "select_by_ids", "ids": some})
            }
            _ if self.random.chance(50) => json!({"op": "set_target_layer", "path": self.path_in(paths)}),
            _ => json!({"op": "x_select_point", "path": self.path_in(paths), "index": self.random.below(4)}),
        }
    }

    /// A small element that holds nothing with an id, to be put in.
    fn small_element(&mut self) -> Value {
        let room = self.room;
        let ids = std::mem::take(&mut self.ids);
        self.room = 1;
        let element = self.element(3);
        self.room = room;
        self.ids = ids;
        element
    }

    fn artboard_op(&mut self, artboards: &[String], dx: f64) -> Value {
        let id = self.random.of(artboards).clone();
        match self.random.below(6) {
            0 => json!({"op": "create_artboard", "id": self.id_with("b")}),
            1 => json!({"op": "delete_artboard_by_id", "id": id}),
            2 => json!({
                "op": "duplicate_artboard", "id": id, "new_id": self.id_with("b"), "name": "Copy",
                "offset_x": 20.0, "offset_y": 20.0
            }),
            3 if self.random.below(3) == 0 => json!({
                "op": "move_artboards_to", "ids": [id, self.random.of(artboards)],
                "index": self.random.below(artboards.len() + 1)
            }),
            3 if self.random.below(2) == 0 => json!({
                "op": "rearrange_artboards", "columns": 1 + self.random.below(3), "spacing": 20.0,
                "layout": self.random.of(&["grid_by_row", "grid_by_column", "row", "column"]),
                "direction": self.random.of(&["ltr", "rtl"]), "artwork": self.random.chance(70)
            }),
            3 => json!({"op": self.random.of(&["move_artboards_up", "move_artboards_down"]), "ids": [id]}),
            4 => json!({"op": "set_artboard_field", "id": id, "field": "x", "value": dx}),
            _ => json!({"op": "set_artboard_field", "id": id, "field": "name", "value": "New"}),
        }
    }

    fn op(&mut self, paths: &[Path], ids: &[String], artboards: &[String]) -> Value {
        let (dx, dy) = (self.number(), self.number());
        match self.random.below(76) {
            0..=3 => json!({"op": "move_selection", "dx": dx, "dy": dy}),
            4 | 5 => json!({"op": "copy_selection", "dx": dx, "dy": dy}),
            6 => json!({"op": "delete_selection"}),
            7 => json!({"op": "lock_selection"}),
            8 => json!({"op": "hide_selection"}),
            9..=11 => json!({"op": "group_selection"}),
            12..=14 => json!({"op": "ungroup_selection"}),
            15 if self.random.chance(50) => crate::laws::outline::OP.clone(),
            15 => json!({"op": "simplify", "precision": self.random.of(&[0.5, 2.0])}),
            16 => json!({"op": "boolean_union"}),
            17 => json!({"op": "swap_selection_arrowheads"}),
            18 => json!({
                "op": "set_selection_fill",
                "color": self.random.of(&[json!(null), json!("#00ff00"), json!("336699")])
            }),
            19 => json!({
                "op": "set_attr_on_selection",
                "attr": self.random.of(&["stroke_brush", "stroke_brush_overrides"]),
                "value": self.random.of(&[json!("default_brushes/flat"), json!(""), json!(null)])
            }),
            20 | 21 => json!({
                "op": "edit_selection_color",
                "edit": self.random.of(&["swap", "swap", "invert", "complement", "grayscale", "fill_opacity"]),
                "fill_on_top": self.random.chance(50), "opacity": self.part()
            }),
            22 => json!({"op": "promote_to_gradient", "fill_on_top": self.random.chance(60)}),
            23 => json!({"op": "demote_to_solid", "fill_on_top": self.random.chance(60)}),
            24 | 25 => json!({
                "op": "scale_transform", "sx": self.random.of(&[2.0, 0.5, -1.0, 3.0]),
                "sy": self.random.of(&[2.0, 1.0, 0.25]), "rx": dx, "ry": dy,
                "scale_strokes": self.random.chance(50), "scale_corners": self.random.chance(50),
                "wrap": self.random.chance(60)
            }),
            26 => json!({"op": "rotate_transform", "angle": self.random.of(&[30.0, 90.0, 360.0]), "rx": dx, "ry": dy}),
            27 => json!({
                "op": "shear_transform", "angle": 20.0, "axis": self.random.of(&["horizontal", "vertical", "custom"]),
                "axis_angle": 30.0, "rx": dx, "ry": dy
            }),
            28 => json!({"op": "make_mask", "clip": self.random.chance(50), "invert": self.random.chance(50)}),
            29 => json!({"op": self.random.of(&["release_mask", "toggle_mask"])}),
            30 => json!({"op": self.random.of(&["toggle_mask_disabled", "toggle_mask_linked"])}),
            31 => json!({
                "op": self.random.of(&["set_mask_clip", "set_mask_invert"]), "clip": self.random.chance(50),
                "invert": self.random.chance(50)
            }),
            32 | 33 => json!({"op": "delete_at", "path": self.path_in(paths)}),
            34 => json!({
                "op": "insert_at", "parent_path": self.path_in(paths), "index": self.random.below(4),
                "element": self.small_element()
            }),
            35 => json!({"op": "insert_after", "path": self.path_in(paths), "element": self.small_element()}),
            36..=40 => json!({
                "op": "move_elements", "paths": self.paths_in(paths), "parent": self.path_in(paths),
                "index": self.random.below(3)
            }),
            41 | 42 => {
                let mut op = json!({"op": "wrap_in_group", "paths": self.paths_in(paths)});
                if self.random.chance(50) {
                    op["id"] = json!(self.id_with("g"));
                }
                op
            }
            43 => json!({
                "op": "wrap_in_layer", "paths": self.paths_in(paths), "name": self.random.of(&["Layer 9", ""])
            }),
            44 | 45 => json!({"op": "unpack_group_at", "path": self.path_in(paths)}),
            46 => json!({
                "op": "set_element_name", "path": self.path_in(paths), "name": self.random.of(&["", "new", " n "])
            }),
            47 => json!({
                "op": "set_element_visibility", "path": self.path_in(paths),
                "visibility": self.random.of(&["preview", "outline", "invisible", "none"])
            }),
            48 => json!({"op": "cycle_element_visibility", "path": self.path_in(paths)}),
            49 => json!({"op": "toggle_element_lock", "path": self.path_in(paths)}),
            50 => json!({"op": "assign_id", "path": self.path_in(paths), "id": self.id_with("n")}),
            51 => json!({"op": "move_by_ids", "ids": [self.some_id(ids)], "dx": dx, "dy": dy}),
            52 => json!({"op": "copy_by_ids", "from": [self.some_id(ids)], "dx": dx, "dy": dy}),
            53 => json!({"op": "show_all"}),
            54 => json!({"op": "unlock_all"}),
            55 => json!({"op": "ungroup_all"}),
            56 | 57 => json!({
                "op": "create_reference", "target_path": self.path_in(paths), "target_id": self.id_with("t"),
                "ref_id": self.id_with("r")
            }),
            58 | 59 => json!({
                "op": "make_symbol", "path": self.path_in(paths), "master_id": self.id_with("m"),
                "ref_id": self.id_with("r")
            }),
            60 => json!({"op": "place_instance", "master_id": self.some_id(ids), "ref_id": self.id_with("r")}),
            61 => json!({
                "op": "redefine", "master_id": self.some_id(ids), "path": self.path_in(paths),
                "ref_id": self.id_with("r")
            }),
            62 => json!({"op": "detach", "path": self.path_in(paths)}),
            63 => json!({"op": "delete_symbol", "master_id": self.some_id(ids)}),
            64 => json!({
                "op": "set_character_attribute", "path": self.path_in(paths),
                "attribute": self.random.of(&["font_weight", "font_size", "fill", "font_style"]),
                "value": self.random.of(&["bold", "20", "#ff0000", "none", "italic"]),
                "char_start": self.random.below(3), "char_end": self.random.below(6)
            }),
            65 => self.artboard_op(artboards, dx),
            66 => self.setting(),
            67 => json!({"op": "x_release_transform"}),
            68 | 69 => json!({"op": "x_make_compound", "operation": self.random.of(&COMPOUNDS)}),
            70 => json!({"op": self.random.of(&["x_release_compound", "x_expand_compound"])}),
            71 => json!({"op": "x_boolean", "operation": self.random.of(&BOOLEANS)}),
            72 => json!({"op": "x_set_stroke", "stroke": self.stroke()}),
            73 => json!({
                "op": self.random.of(&["x_set_fill_gradient", "x_set_stroke_gradient"]), "gradient": self.gradient()
            }),
            74 => json!({
                "op": "place_concept_instance", "concept_id": "star", "elem_id": self.id_with("c"),
                "params": {"points": 5, "outer": 50, "inner": 20}
            }),
            _ => json!({
                "op": "set_instance_transform", "path": self.path_in(paths),
                "transform": {"a": 1.0, "b": 0.0, "c": 0.0, "d": 2.0, "e": dx, "f": 0.0}
            }),
        }
    }

    // ---- menus and panels -------------------------------------------------------

    fn action(&mut self, paths: &[Path], artboards: &[String]) -> Value {
        match self.random.below(10) {
            0..=4 => json!({"k": "act", "action": self.random.of(PLAIN_ACTIONS), "params": {}}),
            5 | 6 => json!({
                "k": "act", "action": self.random.of(ROW_ACTIONS), "params": {}, "rows": self.paths_in(paths),
                "panel": "layers"
            }),
            7 => {
                let actions = [
                    "cycle_element_visibility",
                    "solo_element_visibility",
                    "toggle_element_lock",
                    "layers_panel_select",
                    "layers_element_select",
                ];
                json!({
                    "k": "act", "action": self.random.of(&actions), "params": {"path": self.path_in(paths)},
                    "panel": "layers"
                })
            }
            8 => self.dialog(paths, artboards),
            _ => json!({
                "k": "act", "action": "nudge_selection", "params": {"dx": self.random.of(&[1, -1, 10]), "dy": 0}
            }),
        }
    }

    /// The OK button of a dialog, or another action with parameters.
    fn dialog(&mut self, paths: &[Path], artboards: &[String]) -> Value {
        match self.random.below(7) {
            0 => json!({
                "k": "act", "action": "confirm_rename",
                "params": {"path": self.path_in(paths), "name": self.random.of(&["q", ""])}, "panel": "layers"
            }),
            1 => json!({"k": "act", "action": "scale_options_confirm", "params": {
                "uniform": false, "uniform_pct": 100, "horizontal_pct": 200, "vertical_pct": 50,
                "scale_strokes": self.random.chance(50), "scale_corners": self.random.chance(50), "preview": false,
                "copy": self.random.chance(50)
            }}),
            2 => json!({"k": "act", "action": "rotate_options_confirm", "params": {
                "angle": 30, "preview": false, "copy": self.random.chance(50)
            }}),
            3 => json!({"k": "act", "action": "shear_options_confirm", "params": {
                "angle": 20, "axis": "horizontal", "axis_angle": 0, "preview": false, "copy": self.random.chance(50)
            }}),
            4 => json!({"k": "act", "action": "apply_brush_to_selection", "params": {
                "library": "default_brushes", "brush_slug": "flat"
            }}),
            5 => json!({"k": "act", "action": "confirm_artboard_rename", "params": {
                "artboard_id": self.random.of(artboards), "new_name": "N"
            }}),
            _ => json!({"k": "act", "action": "layer_options_confirm", "params": {
                "layer_id": null, "color": null, "name": "L", "lock": self.random.chance(30),
                "show": self.random.chance(70), "preview": self.random.chance(70)
            }, "panel": "layers"}),
        }
    }

    // ---- tools --------------------------------------------------------------------

    /// A press, some moves and a release, wherever they fall.
    fn gesture(&mut self) -> Value {
        let tool = *self.random.of(TOOLS);
        let (x, y) = (self.number(), self.number());
        let (shift, alt) = (self.random.chance(15), self.random.chance(15));
        let click = self.random.below(4) == 0;
        // Alt and a click with one of these opens a dialog.
        let alt = alt && !(click && matches!(tool, "scale" | "rotate" | "shear"));
        let event = |kind: &str, x: f64, y: f64| json!({"kind": kind, "x": x, "y": y, "shift": shift, "alt": alt});
        let mut events = vec![event("press", x, y)];
        let (mut px, mut py) = (x, y);
        let moves = if click { 0 } else { 1 + self.random.below(3) };
        for _ in 0..moves {
            px += self.random.below(40) as f64 - 15.0;
            py += self.random.below(40) as f64 - 15.0;
            events.push(event("move", px, py));
        }
        events.push(event("release", px, py));
        if tool == "pen" {
            for i in 1..1 + self.random.below(3) {
                let place = if i == 2 { (x, y) } else { (px + 30.0 * i as f64, py + self.random.below(40) as f64) };
                for kind in ["press", "release"] {
                    events.push(json!({"kind": kind, "x": place.0, "y": place.1, "shift": false, "alt": alt}));
                }
            }
        }
        json!({"k": "tool", "tool": tool, "events": events})
    }

    /// A gesture that begins on an element, and with some tools on a selected one.
    fn aimed_gesture(&mut self, sight: &Sight) -> Vec<Value> {
        let mut gesture = self.gesture();
        let mut steps = vec![];
        let tool = gesture["tool"].as_str().unwrap_or("").to_string();
        if !sight.spots.is_empty() && self.random.chance(85) {
            let (path, x, y) = self.random.of(&sight.spots).clone();
            if self.random.chance(if needs_selection(&tool) { 90 } else { 40 }) {
                steps.push(step_of(json!({"op": "select_path", "path": path})));
            }
            let end = if self.random.chance(30) { Some(self.random.of(&sight.spots).clone()) } else { None };
            let events = gesture["events"].as_array_mut().unwrap();
            let (first, n) = (at(&events[0]), events.len());
            for (i, event) in events.iter_mut().enumerate() {
                let p = at(event);
                put_at(event, (p.0 - first.0 + x, p.1 - first.1 + y));
                if let Some((_, a, b)) = &end
                    && i + 2 >= n
                    && i > 0
                {
                    put_at(event, (*a, *b));
                }
            }
        }
        if tool == "blob_brush" {
            if self.random.chance(5) {
                self.lengthen_stroke(&mut gesture);
            }
            within_reach(&mut gesture);
        }
        steps.push(gesture);
        steps
    }

    // ---- what is likely to do something ---------------------------------------------

    /// Selects the kind of thing that the deed `name` can work on.
    fn aim(&mut self, name: &str, sight: &Sight, steps: &mut Vec<Value>) {
        if sight.paths.is_empty() || self.random.chance(12) {
            return;
        }
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        let kinds: &[&str] = if has(&["ungroup_sel"]) || name == "ungroup" {
            &["Group"]
        } else if has(&["release_comp", "expand"]) {
            &["compound_shape"]
        } else if has(&["release_transform"]) {
            &["transformed"]
        } else if has(&["arrow", "stroke_profile", "dashed", "outline_stroke"]) {
            &["stroke"]
        } else if has(&["simplify", "promote_to_concept"]) {
            &["Path", "Polygon"]
        } else if has(&["brush", "attr_on"]) {
            &["Path", "Line", "Polyline"]
        } else if has(&["release_mask", "toggle_mask", "set_mask", "release_op", "disable_op", "unlink_op"]) {
            &["mask"]
        } else if has(&["demote", "type_solid"]) {
            &["gradient"]
        } else if has(&["caps", "script", "punct", "paragraph"]) {
            &["Text"]
        } else {
            &[]
        };
        let one = if kinds.is_empty() { None } else { self.one_of_kind(sight, kinds) };
        let several = has(&["group", "bool", "compound", "align", "distribute"]) && one.is_none();
        let first = one.unwrap_or_else(|| self.random.of(&sight.paths).clone());
        let mut chosen = vec![first.clone()];
        if several || self.random.chance(20) {
            let beside =
                |p: &&Path| p.len() == first.len() && p[..p.len() - 1] == first[..first.len() - 1] && **p != first;
            let siblings: Vec<Path> = sight.paths.iter().filter(beside).cloned().collect();
            for _ in 0..1 + self.random.below(3) {
                let sibling = !siblings.is_empty() && self.random.chance(if several { 55 } else { 75 });
                let from = if sibling { &siblings } else { &sight.paths };
                chosen.push(self.random.of(from).clone());
            }
        }
        steps.push(step_of(json!({"op": "x_select_paths", "paths": chosen})));
    }

    /// The next deed, with the selection that it needs. In `actions` of a
    /// hundred cases it is one of a menu, a panel or a tool, else an operation.
    pub fn steps(&mut self, sight: &Sight, actions: usize) -> Vec<Value> {
        let nothing = [String::from("none")];
        let (paths, ids) = (&sight.paths[..], &sight.ids[..]);
        let artboards = if sight.artboards.is_empty() { &nothing[..] } else { &sight.artboards[..] };
        let mut steps = vec![];
        if self.random.chance(actions) {
            if !self.random.chance(65) {
                return self.aimed_gesture(sight);
            }
            let action = self.action(paths, artboards);
            if action["rows"].is_null() && action["params"]["path"].is_null() {
                let name = action["action"].as_str().unwrap_or("").to_string();
                self.aim(&name, sight, &mut steps);
            }
            steps.push(action);
            return steps;
        }
        match self.random.below(20) {
            0..=2 => {
                let mut op = self.selecting_op(paths, ids);
                if op["op"] == json!("select_rect") && !sight.spots.is_empty() && self.random.chance(70) {
                    let (_, x, y) = self.random.of(&sight.spots).clone();
                    let size = *self.random.of(&[4.0, 60.0, 3000.0]);
                    put_at(&mut op, (x - size / 2.0, y - size / 2.0));
                    op["width"] = json!(size);
                    op["height"] = json!(size);
                }
                steps.push(step_of(op));
            }
            3 => steps.push(json!({"k": "undo"})),
            4 => steps.push(json!({"k": "redo"})),
            5 => self.to_clipboard(sight, &mut steps),
            6 | 7 => {
                if !sight.clipboard {
                    self.to_clipboard(sight, &mut steps);
                }
                if self.random.chance(30) {
                    steps.push(step_of(json!({"op": "set_target_layer", "path": self.path_in(paths)})));
                }
                let paste = json!({
                    "op": "paste", "clip": true, "offset": *self.random.of(&[0.0, 24.0]),
                    "preserve_layers": self.random.chance(30)
                });
                steps.push(json!({"k": "ops", "ops": [paste]}));
            }
            _ => {
                let mut op = self.op(paths, ids, artboards);
                if self.random.chance(80) {
                    self.aim_op(&mut op, sight, &mut steps);
                }
                let mut ops = vec![op];
                if self.random.chance(20) {
                    for _ in 0..1 + self.random.below(2) {
                        let selects = self.random.chance(25);
                        ops.push(if selects { self.selecting_op(paths, ids) } else { self.op(paths, ids, artboards) });
                    }
                }
                steps.push(json!({"k": "ops", "ops": ops}));
            }
        }
        steps
    }

    fn to_clipboard(&mut self, sight: &Sight, steps: &mut Vec<Value>) {
        self.aim("copy", sight, steps);
        steps.push(json!({"k": *self.random.of(&["copy", "cut"])}));
    }

    /// Lets an operation name or find what it can work on.
    fn aim_op(&mut self, op: &mut Value, sight: &Sight, steps: &mut Vec<Value>) {
        let name = op["op"].as_str().unwrap_or("").to_string();
        let kind = match name.as_str() {
            "unpack_group_at" => "Group",
            "detach" | "set_instance_transform" => "reference",
            "set_character_attribute" => "Text",
            _ => "",
        };
        match name.as_str() {
            "move_elements" => {
                if let Some(p) = self.one_of_kind(sight, &["Group", "Layer"]) {
                    op["parent"] = json!(p);
                }
                if self.random.chance(50) {
                    op["index"] = json!(0);
                }
            }
            "insert_at" => {
                if let Some(p) = self.one_of_kind(sight, &["Group", "Layer"]) {
                    op["parent_path"] = json!(p);
                }
            }
            "delete_symbol" | "place_instance" | "redefine" if !sight.masters.is_empty() => {
                op["master_id"] = json!(self.random.of(&sight.masters));
            }
            _ => {}
        }
        if !kind.is_empty()
            && let Some(p) = self.one_of_kind(sight, &[kind])
        {
            op["path"] = json!(p);
        }
        if op["path"].is_null() && op["paths"].is_null() {
            self.aim(&name, sight, steps);
        }
    }
}
