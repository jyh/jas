//! The panel PLAN a native shell materializes: the layout pass's rects joined,
//! in the engine, with the bind pass's resolved values (wave 2, A5).
//!
//! # Why the join is here and not in the shell
//!
//! The shell evaluates nothing (the wave-1 law). It needs, per widget, WHERE to
//! put a native control and WHAT that control displays. The first comes from
//! `panel_layout::render_plan`, the second from `bind_values`. Joining them
//! across the boundary would make the shell hold two walks' worth of rows and a
//! join rule. Here it is one call, and nothing interpretable leaves the engine:
//! no node, no expression, no behavior, no scope.
//!
//! # The join key is the PATH, never the id
//!
//! A foreach template repeats its ids by construction, so an id names a
//! template, not a widget. The two walks share one path scheme (root `[]`,
//! declared child `[i]`, foreach expansion `[..., i]`), and that agreement was
//! MEASURED on the whole compiled workspace before this join was written (the
//! stop-2 test below).
//!
//! # Output
//!
//! ```text
//! {"height": h,
//!  "chrome":     [entry...],  layout-only containers with a border/background
//!  "leaves":     [entry...],  one per renderable widget, render_plan's order
//!  "containers": [entry...],  layout-only containers render_plan omits, that
//!                             carry at least one bound value
//!  "unjoined":   [{"path": [...], "key": "..."}...],
//!  "hidden":     [[...], ...],  paths of nodes whose dynamic visibility resolved
//!                             false: not placed, and their rows not unjoined
//!  "withheld":   [{"path": [...], "key": "..."}...],  a value that resolved to a
//!                             template, a templated display string or id:
//!                             named, never sent raw
//!  "icons":      {"<name>": {"viewbox": "...", "svg": "..."}, ...},
//!  "icons_missing": ["<name>", ...],
//!  "repeats":    [{"path": [...], "id": "..."|null, "rows": n, "elements": bool}...]}
//!                             each `foreach` the plan expands: iteration k's
//!                             widgets sit under path + [k] (see [`repeats_of`]).
//!                             ABSENT when the panel expands none, so such a plan's
//!                             bytes are unchanged by the key's arrival.
//! entry = {"path": [...], "rect": {x,y,w,h}, "type": "...", "id": "...",
//!          "values": {"<bind_values key>": "<resolved value>", ...},
//!          "static": {"<STATIC_KEYS key>": "<the node's literal>", ...},
//!          "flags": {"<FLAG_KEYS key>": <the node's literal bool>, ...},
//!          "numbers": {"<NUMBER_KEYS key>": <the node's literal number>, ...},
//!                             with `font_size`, its `style`'s, the size of its words
//!          "events": ["<event>", ...],  the events the node ANSWERS (see [`events_of`])
//!          "display": {"<bind key>": "<the core-formatted display string>", ...},
//!          "options": null | [{"kind": "option", "value", "label", "selected"[, "glyph"]}
//!                             | {"kind": "separator"}, ...],
//!          "parts": {"icon": {x,y,w,h}[, "label": {x,y,w,h}]},  only on a labelled
//!                             `icon_button` (see [`parts_of`])
//!          "parts": {"header": {x,y,w,h}},  only on a `disclosure`: the bar that
//!                             holds its triangle and label, and takes its press
//!          "selected": <bool>}  only on a node that declares `bind.selected_in`:
//!                             its membership, by the web's law
//!                             (`interpreter::tile_selection`)
//! ```
//!
//! `options` is the node's declared list with its dividers told apart from its
//! values (W-b, see [`options_of`]); `null` when the node declares none.
//!
//! # What a person reads (W2-5a)
//!
//! `values` holds only what `bind_values` resolves, and that pass emits no row
//! for a LITERAL string. So until W2-5a a `text` leaf reached the shell with
//! no text and an `icon_button` with no icon and no tooltip. `static` carries
//! each entry's allow-listed literal display strings ([`STATIC_KEYS`]); a
//! templated one other than `content`/`label` is named in `withheld`. `icons`
//! carries, for every icon an entry names (a static `icon`, an `icon` node's
//! `name`, a resolved `bind.icon`), the workspace's own `viewbox` and `svg`,
//! and `icons_missing` names each one the workspace does not define. The
//! precedent is `jas_menu_structure`, which carries the menubar's static
//! labels. ⚠️ A `bind.icon` that a later tick moves to a name outside this map
//! is not sent by the tick: the shell falls back to text for it.
//!
//! `containers` exists because the measurement found bound rows on nodes that
//! draw nothing: a container's dynamic `visible` and a disclosure's header.
//! Dropping them would show a hidden group, or a header with no label, and
//! report success. `unjoined` names any bound row whose node the layout pass
//! never placed (a static `visible: false`, today). It is empty on every panel
//! in the workspace. It is reported rather than dropped, so a new panel that
//! breaks the join says so.
//!
//! A value is the row's canonical STRING. The row's value `type` is not carried.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::interpreter::bind_values::bind_values_in;
use crate::interpreter::length;
use crate::interpreter::panel_layout::{render_plan_with_omitted, RenderLeaf};

fn path_of(v: &Value) -> Vec<i64> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

/// The node keys whose LITERAL string a shell may display (W2-5a).
///
/// ⛔ AN ALLOW-LIST, NEVER "every string key". A node also carries expression
/// strings (`enabled_when`, `disabled`, a `style` value) and prose
/// (`description`), and a shell that received those would be handed something
/// to evaluate or would show a paragraph where a label belongs. Measured on the
/// compiled workspace (W2-5a): the first seven are the display strings panel
/// widgets carry. `orientation` joined 2026-10-15: a separator's declared
/// direction, which a shell otherwise guessed from its rect's shape. `preview`
/// joined 2026-12-22 (row 664): what an Opacity preview tile shows, `content`
/// or `mask`.
pub const STATIC_KEYS: [&str; 9] = [
    "content", "label", "summary", "icon", "name", "unit",
    "placeholder", "orientation", "preview",
];

/// The node keys whose LITERAL bool a shell may act on (W2b-9 prerequisite).
///
/// ⛔ AN ALLOW-LIST, NEVER "every bool key", for the same reason [`STATIC_KEYS`]
/// is one — and here the reason is MEASURED rather than argued by analogy.
/// Across the compiled workspace there are **114** distinct boolean keys:
/// `default` (218) and `global` (216) on state declarations, every `dialog.*`,
/// every `boolean_*` / `align_*` / `distribute_*` ACTION name, and DERIVED
/// FACTS (`can_undo`, `has_selection`, …). A shell handed those would be
/// holding state, actions and facts it has no business interpreting.
///
/// Measured on the population this module actually walks — the panel CONTENT
/// trees, which do not contain the `state:` block — **583 typed nodes carry
/// exactly TWO distinct boolean attributes**: `nullable` (5, all on
/// `length_input`) and `hollow` (2, on `color_swatch`).
///
/// ⚠️ `nullable` occurs **37** times in the compiled workspace and only those
/// 5 are widget attributes; the other 32 are `state:`-schema declarations this
/// module never sees. A list built from the raw count would be 7× over and
/// would cross schema into the shell.
pub const FLAG_KEYS: [&str; 2] = ["hollow", "nullable"];

/// The node keys whose LITERAL number a shell may act on (fork A, 2026-10-13):
/// a slider's track. The ENGINE parses, clamps and snaps every commit
/// (`widget_commit::parse_commit`), so the shell never enforces these; it only
/// draws a range a person can drag.
///
/// Measured on the compiled workspace's panel CONTENT trees, the population
/// this module walks: **112** occurrences, every one a literal number, on five
/// kinds (`slider` min/max/step 14 each, `number_input` min/max 30 and step 4,
/// `length_input` min 8 and max 2, `combo_box` min 6 and max 4). Carried for
/// any kind that declares them, as [`FLAG_KEYS`] are.
pub const NUMBER_KEYS: [&str; 3] = ["max", "min", "step"];

/// The number of a node's `style` that a shell draws by: the size of its words
/// (row 656). The panels' labels declare 9 to 12 points, and the plan's places
/// are made for them; drawn all at 12, "Arrowheads" and "Align Stroke" were cut
/// on Windows. Carried as `numbers.font_size`, by any kind that declares it.
pub const STYLE_NUMBER_KEY: &str = "font_size";

/// A node's allow-listed LITERAL display strings, plus the allow-listed keys it
/// carries as a TEMPLATE that the plan does not resolve.
///
/// A `{{`-bearing `content`/`label` is not withheld: `bind_values` resolves
/// those two and the value is in the entry's `values`. Any other templated
/// display string (a `summary`, measured on three widgets) is withheld and
/// named, so a shell shows its fallback knowingly rather than a raw template.
/// [`entry`] then resolves a templated `summary` by the id's row rule (row 309a).
fn static_of(node: &Value) -> (Map<String, Value>, Vec<&'static str>) {
    let mut out = Map::new();
    let mut withheld = vec![];
    for key in STATIC_KEYS {
        let Some(s) = node.get(key).and_then(Value::as_str) else { continue };
        if !s.contains("{{") {
            out.insert(key.to_string(), Value::String(s.to_string()));
        } else if !matches!(key, "content" | "label") {
            withheld.push(key);
        }
    }
    (out, withheld)
}

/// A node's allow-listed LITERAL booleans. The mirror of [`static_of`], and
/// simpler than it: a bool cannot be a `{{`-template, so nothing is withheld.
fn flags_of(node: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for key in FLAG_KEYS {
        if let Some(b) = node.get(key).and_then(Value::as_bool) {
            out.insert(key.to_string(), Value::Bool(b));
        }
    }
    out
}

/// The events a node ANSWERS, so a shell knows which leaves to route a press
/// on without knowing their kind (flask STATUS § 315: WinUI built a `text`
/// leaf with no pointer handler, so an Artboards row could not be selected):
/// the `event` of each `behavior` entry, in declared order and once each, and
/// `click` when the node carries a node-level `action` (WIDGET_EVENTS.md,
/// "Clicking a button"). `[]` for a node that answers nothing.
fn events_of(node: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut add = |ev: &str| {
        if !out.iter().any(|v| v == ev) {
            out.push(Value::String(ev.to_string()));
        }
    };
    for b in node.get("behavior").and_then(Value::as_array).into_iter().flatten() {
        // `click_and_wait` is another name of `double_click`, in every app.
        let ev = b.get("event").and_then(Value::as_str).unwrap_or("click");
        add(if ev == "click_and_wait" { "double_click" } else { ev });
    }
    if node.get("action").and_then(Value::as_str).is_some() {
        add("click");
    }
    // A toolbar TOOL SLOT answers `double_click` (the active tool's options,
    // `interpreter::tool_options`), which the engine runs without a declared
    // behavior, so the shell learns it here.
    if crate::interpreter::tool_options::is_toolbar_tool_slot(node) {
        add("double_click");
    }
    out
}

/// A node's allow-listed LITERAL numbers. The mirror of [`flags_of`]: a number
/// cannot be a `{{`-template, so nothing is withheld.
fn numbers_of(node: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for key in NUMBER_KEYS {
        if let Some(n) = node.get(key).filter(|v| v.is_number()) {
            out.insert(key.to_string(), n.clone());
        }
    }
    if let Some(n) = node.get("style").and_then(|s| s.get(STYLE_NUMBER_KEY)).filter(|v| v.is_number()) {
        out.insert(STYLE_NUMBER_KEY.to_string(), n.clone());
    }
    out
}

/// A value the SHELL MUST NOT COMPUTE, computed here (W2b-9).
///
/// `values` carries what `bind_values` resolved, and that pass says of itself
/// that it "adds no new number-formatting" — so a `length_input` bound to 12 pt
/// reaches a shell as `"12"`. Every port DISPLAYS `"12 pt"`, because each one
/// formats at its view layer: Rust `renderer.rs::render_length_input`, Swift
/// `YamlPanelBodyView`, the reference's `format_length`.
///
/// ⛔ ALL THREE OF THOSE VIEWS SIT INSIDE THE INTERPRETER. The native shell is
/// the first view this project has that does not, so it is the first one that
/// cannot follow the precedent every port sets — it can neither evaluate nor
/// convert. This map is how the core hands it the answer instead.
///
/// ⛔ AND THE SUFFIX SHORTCUT IS WRONG, NOT MERELY IMPURE. The stored value is
/// in PT and the display unit is a CONVERSION: 72 pt is `1 in`, not `72 in`.
/// All 12 `length_input`s in the workspace declare `unit: pt` today, so a shell
/// that appended its `unit` would agree with every one of them and be wrong by
/// the conversion factor on the first widget that does not — a defect no
/// shipped input can witness. `a_non_pt_unit_is_converted_by_the_core...` is
/// the arm that does.
///
/// A `brush_preview` is the same case with no bind at all: every port draws it
/// from the enclosing tile's `brush` loop variable at its view layer, which the
/// shell does not have. So the core sends the drawing:
/// `preview.svg` ([`crate::brush_preview::preview_svg`], painted in
/// `currentColor`) and `preview.viewbox`, the pair a shell already draws an
/// icon from. A brush type with no preview sends neither, and the tile stays an
/// empty box, as it does in the web port.
///
/// A `color_bar` is the same case again: every port paints the bar at its view
/// layer, and the shell has no colour mapping. So the core sends the picture,
/// `picture` ([`crate::color_bar_picture::data_uri`], a BMP data URI whose
/// every pixel is the pick's own `color_bar_rgb`), and the shell scales it to
/// the leaf's rect (STATUS-flask §249).
///
/// The Color Picker's `color_hue_bar` and `color_gradient` are the same case
/// (finding 13, step 2a): `picture` is the engine's own, each pixel the pick
/// there ([`crate::color_picker_picture`]); the strip's is static, the field's
/// is drawn at the leaf's `bind.hue` (no picture when that is not a number). Only in H mode (`dialog.radio_channel`,
/// read as the web reads it, absent meaning h): in another mode the two widgets
/// mean other channels, and no picture a pick would contradict is sent
/// (STATUS-flask §691, Q2 (b)).
///
/// Empty for every other kind: a shell reads `display` first and must never
/// find a stale or invented string shadowing a resolved value.
fn display_of(node: &Value, values: &Map<String, Value>, ctx: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    // The workspace's own logo (`app.brand.logo_small_svg`, inlined by the
    // compiler): a shell draws `brand_logo` from this, never from an asset of
    // its own.
    if node.get("type").and_then(Value::as_str) == Some("brand_logo") {
        if let Some(svg) = crate::interpreter::workspace::Workspace::load()
            .and_then(|ws| ws.data()["app"]["brand"]["logo_small_svg"].as_str().map(str::to_string))
            .filter(|s| !s.is_empty())
        {
            out.insert("logo.svg".to_string(), Value::String(svg));
        }
    }
    if node.get("type").and_then(Value::as_str) == Some("brush_preview") {
        let brush = ctx.get("brush").unwrap_or(&Value::Null);
        if let Some(svg) = crate::brush_preview::preview_svg(brush) {
            out.insert("preview.svg".to_string(), Value::String(svg));
            out.insert("preview.viewbox".to_string(),
                       Value::String(crate::brush_preview::VIEWBOX.to_string()));
        }
        return out;
    }
    // The edge and the ground that a box declares for itself, with the colours of
    // the appearance; a bound one is in `values`.
    if node["children"].is_array() {
        for key in ["border", "background"] {
            let Some(said) = node["style"][key].as_str() else { continue };
            let said = crate::interpreter::expr::eval_text(said, ctx);
            if !said.contains("{{") && !said.is_empty() { out.insert(key.to_string(), Value::String(said)); }
        }
        return out;
    }
    // The colour that a text declares: a name that is only a type is paler, a
    // warning is red. Without one the shell's own ink draws it.
    if node["type"] == "text" {
        if let Some(c) = node["style"]["color"].as_str() {
            let c = crate::interpreter::expr::eval_text(c, ctx);
            if c.starts_with('#') { out.insert("color".to_string(), Value::String(c)); }
        }
    }
    // A swatch's face: its colour, `none` (white with a red diagonal) or `empty`
    // (a slot with nothing in it); a bound value of "" says neither. And whether
    // it is a ring around nothing (the stroke's).
    if node["type"] == "color_swatch" {
        let (color, none) = crate::interpreter::tile_selection::swatch_color_bind(node, ctx);
        let face = if none { "none".to_string() } else if color.is_empty() { "empty".to_string() }
            // A word that is no colour paints nothing, and is said as it stands.
            else {
                match color.strip_prefix('#') {
                    Some(word) if !word.bytes().all(|b| b.is_ascii_hexdigit()) => word.to_string(),
                    _ => color,
                }
            };
        out.insert("face".to_string(), Value::String(face));
        let hollow = match node["bind"]["hollow"].as_str() {
            Some(e) => crate::interpreter::expr::eval(e, ctx).to_bool(),
            None => node["hollow"] == true,
        };
        if hollow { out.insert("hollow".to_string(), Value::String("true".to_string())); }
        return out;
    }
    // A button that stands for several tools has a small triangle in its corner.
    if node["type"] == "icon_button" {
        if !node["alternates"].is_null() { out.insert("corner".to_string(), Value::String("true".to_string())); }
        return out;
    }
    // Null is neither on nor off: what the box tells of differs, and it shows a
    // dash. One with a picture is off then (WIDGET_EVENTS.md).
    if matches!(node["type"].as_str(), Some("toggle" | "checkbox")) && node["icon"].is_null() {
        let bind = crate::interpreter::tile_selection::toggle_bind(node);
        if !bind.is_empty() && matches!(crate::interpreter::expr::eval(bind, ctx), crate::interpreter::expr_types::Value::Null) {
            out.insert("differs".to_string(), Value::String("true".to_string()));
        }
        return out;
    }
    if node.get("type").and_then(Value::as_str) == Some("color_bar") {
        out.insert("picture".to_string(), Value::String(crate::color_bar_picture::data_uri()));
        return out;
    }
    let kind = node.get("type").and_then(Value::as_str);
    if matches!(kind, Some("color_hue_bar" | "color_gradient")) {
        if let Some((picture, mark)) = crate::color_picker_picture::shown(node, ctx) {
            out.insert("picture".to_string(), Value::String(picture));
            if let Some(mark) = mark { out.insert("mark".to_string(), Value::String(mark)); }
        }
        return out;
    }
    // WIDGET_EVENTS.md §Showing a number (row 183): a `number_input` shows its
    // number through `fmt_num` (at most four decimals, trailing zeros gone),
    // as the web and the Mac do; the stored value is not rounded. Before this
    // the canonical text carried float noise (`15.999975000000001`).
    if node.get("type").and_then(Value::as_str) == Some("number_input") {
        if let Some(n) = values.get("bind.value").and_then(Value::as_str)
            .and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite())
        {
            out.insert("bind.value".to_string(),
                       Value::String(crate::interpreter::character_host::fmt_num(n)));
        }
        return out;
    }
    // A combo box's value is its text; only an automatic one is shown otherwise.
    if node.get("type").and_then(Value::as_str) == Some("combo_box") {
        if let Some(text) = values.get("bind.value").and_then(Value::as_str) {
            let shown = crate::interpreter::widget_commit::automatic_text(node, text.to_string(), ctx);
            if shown != text { out.insert("bind.value".to_string(), Value::String(shown)); }
        }
        return out;
    }
    if node.get("type").and_then(Value::as_str) != Some("length_input") {
        return out;
    }
    let unit = node.get("unit").and_then(Value::as_str).unwrap_or("pt");
    let precision =
        node.get("precision").and_then(Value::as_u64).map(|p| p as usize).unwrap_or(2);
    // The web port takes a `Number` and treats everything else — including
    // `Null` and an absent bind — as `None`. Parsing the canonical string
    // back is the same partition reached from the other side: `bind_values`
    // renders a number as a number and a null as the empty string.
    let pt = values
        .get("bind.value")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok());
    let shown = crate::interpreter::widget_commit::automatic_text(node, length::format(pt, unit, precision), ctx);
    out.insert("bind.value".to_string(), Value::String(shown));
    out
}

/// A node's declared `options`, as a shell may draw them (W-b), or `null`
/// when the node declares no list.
///
/// ⛔ `options` IS A RENDERING SCRIPT, NOT A VALUE LIST. It interleaves what a
/// person can pick with how the menu is grouped: `op_mode` puts five bare
/// `separator` strings among its sixteen values. A shell handed the raw list
/// would offer "separator" as a blend mode, and nothing in the shell can tell
/// a divider from a value without a jas-specific rule. So each row says which
/// it is, by `kind`, as `jas_menu_structure` already does for the menubar:
///
/// ```text
/// {"kind": "option", "value": "<the text to commit>", "label": "...",
///  "selected": <bool>[, "glyph": "..."]}
/// {"kind": "separator"}
/// ```
///
/// `value` is `widget_commit::option_text`, the text the engine's commit parse
/// matches, so what a shell sends back is accepted by construction. `label` is
/// the option's own, else its value text, as the web port shows it. `selected`
/// is the core's answer to "which row is the bound value": the value and the
/// bound row are compared as `bind_values` renders both, so a store holding
/// `100` or `100.0` selects the same row. At most one row is selected, the
/// first match, as the commit parse picks the first match. A bound value no row
/// carries selects NOTHING: a free `combo_box` entry, or a dialog's
/// display-only "Custom", is not shown as the first row.
///
/// ⚠️ An UNRESOLVED bind renders as `""`, so it selects an option whose value
/// is `""` (`pg_bullets`' "None", `ch_language`'s "(none)"). The web port does
/// the same (`render_select` shows any non-string as `""`), and it is the
/// reading those rows were written for.
///
/// An item the engine could never accept back (no `value`, or a list or map
/// value), or one carrying a template, is withheld as `options[<i>]` and not
/// sent: a row a shell can show but never commit is a degenerate control.
///
/// ⚠️ Not carried: an option's `status` (`pending_stylus`, 18 rows in the
/// brush dialogs). No port acts on it today.
fn options_of(
    node: &Value,
    values: &Map<String, Value>,
    ctx: &Value,
    path: &[i64],
    withheld: &mut Vec<Value>,
) -> Value {
    use crate::interpreter::expr_types::Value as EVal;
    use crate::interpreter::widget_commit::{option_item, option_text, OPTION_KINDS};

    // The reference-point widget's options are its KIND's nine anchors
    // (WIDGET_EVENTS.md, Parsing), row by row; no YAML declares them. Each is
    // labelled by its human label (row 328), the Windows cell's Name.
    if node.get("type").and_then(Value::as_str) == Some("reference_point_widget") {
        use crate::interpreter::widget_commit::{REFERENCE_POINT_ANCHORS, REFERENCE_POINT_ANCHOR_LABELS};
        let bound = values.get("bind.value").and_then(Value::as_str);
        return Value::Array(REFERENCE_POINT_ANCHORS.iter().zip(REFERENCE_POINT_ANCHOR_LABELS)
            .map(|(a, label)| json!({"kind": "option", "value": a, "label": label, "selected": bound == Some(*a)}))
            .collect());
    }
    let Some(list) = node.get("options").and_then(Value::as_array) else { return Value::Null };
    if node.get("type").and_then(Value::as_str).is_some_and(|t| OPTION_KINDS.contains(&t)) {
        return choice_rows(node, list, ctx, path, withheld);
    }
    let bound = values.get("bind.value").and_then(Value::as_str);
    let mut picked = false;
    let mut rows = vec![];
    for (i, item) in list.iter().enumerate() {
        // The divider rule and the item reading are `widget_commit`'s, the
        // same reader the commit parse and every port's view use.
        let Some(read) = option_item(item) else {
            rows.push(json!({"kind": "separator"}));
            continue;
        };
        // A list or map value is withheld here although the schema allows it:
        // its text is not a string a shell could show or send back sensibly.
        let Some((value, label, glyph)) = read.filter(|(v, _, _)| !v.is_array() && !v.is_object())
        else {
            withheld.push(json!({"path": path, "key": format!("options[{i}]")}));
            continue;
        };
        let text = option_text(value).unwrap_or_default();
        if [Some(text.as_str()), Some(label.as_str()), glyph].iter().flatten().any(|s| s.contains("{{")) {
            withheld.push(json!({"path": path, "key": format!("options[{i}]")}));
            continue;
        }
        let selected = !picked && bound == Some(EVal::from_json(value).to_string_coerce().as_str());
        picked |= selected;
        let mut row = json!({"kind": "option", "value": text, "label": label, "selected": selected});
        if let Some(g) = glyph {
            row["glyph"] = Value::String(g.to_string());
        }
        // Shown grey, and no commit takes it (SCHEMA.md, `options`).
        if item.get("disabled") == Some(&Value::Bool(true)) {
            row["disabled"] = Value::Bool(true);
        }
        // An option may name an icon (the orientation group); the plan's
        // `icons` map carries it (`icon_names`).
        if let Some(icon) = item.get("icon").and_then(Value::as_str).filter(|n| !n.contains("{{")) {
            row["icon"] = Value::String(icon.to_string());
        }
        rows.push(row);
    }
    Value::Array(rows)
}

/// The option kind's rows (WIDGET_EVENTS.md, "Picking a radio option"):
/// `{"kind": "option", "value": <id>, "label": <its own label, possibly
/// empty>, "selected": <bool>}`, one per declared option, in order. `value` is
/// the `id` a pick sends back. The group's bind is a BARE STRING, which
/// `bind_values` does not resolve, so it is evaluated here in the leaf's own
/// scope, and the selected row is the first whose id equals it as text
/// (`panel_behavior::option_text`: a channel held as 2.0 selects "2"). An
/// option with no string id, or a templated id or label, is withheld by index.
fn choice_rows(node: &Value, list: &[Value], ctx: &Value, path: &[i64],
               withheld: &mut Vec<Value>) -> Value {
    let bound = crate::interpreter::widget_commit::bound_target(node)
        .and_then(|e| crate::panel_behavior::option_text(&crate::interpreter::expr::eval(e, ctx)));
    let mut picked = false;
    let mut rows = vec![];
    for (i, o) in list.iter().enumerate() {
        let id = o.get("id").and_then(Value::as_str);
        let label = o.get("label").and_then(Value::as_str).unwrap_or("");
        let Some(id) = id.filter(|id| !id.contains("{{") && !label.contains("{{")) else {
            withheld.push(json!({"path": path, "key": format!("options[{i}]")}));
            continue;
        };
        let selected = !picked && bound.as_deref() == Some(id);
        picked |= selected;
        rows.push(json!({"kind": "option", "value": id, "label": label, "selected": selected}));
    }
    Value::Array(rows)
}

/// A dropdown's `items`, as rows a shell draws without reading the YAML
/// (§1.2 (a)), in declaration order:
///
/// ```text
/// {"kind": "action", "value": <the item's value>, "label": "...", "checked": <bool|null>}
/// {"kind": "toggle", "value": <the item's value>, "label": "...", "checked": <bool|null>}
/// {"kind": "separator"}
/// ```
///
/// `value` is the declared JSON value, the one a pick sends back
/// (WIDGET_EVENTS.md, "Picking a dropdown item"). `checked` is the core's
/// answer from the dropdown's `bind.checked_in` ("Showing an item's check"):
/// the item's value is an element of that list, compared as JSON, so `"1"` is
/// not `1`. When `checked_in` is absent or does not resolve to a list it is
/// `null`, never `false`. An action item's `checked` is whether its action is
/// already in force ([`crate::interpreter::widget_commit::action_in_force`]).
///
/// An item of any other type (no port draws one), one whose value is not a
/// string (a pick is matched by a string value, so it could never be sent
/// back), or one whose label or value carries a template, is withheld as
/// `items[<i>]` and not sent. A node with no
/// `items` list carries `null`.
fn items_of(node: &Value, ctx: &Value, path: &[i64], acts: &PanelActions, withheld: &mut Vec<Value>) -> Value {
    let Some(list) = node.get("items").and_then(Value::as_array) else { return Value::Null };
    let checked_in = node.get("bind").and_then(|b| b.get("checked_in")).and_then(Value::as_str)
        .map(|expr| crate::interpreter::effects::value_to_json(&crate::interpreter::expr::eval(expr, ctx)))
        .and_then(|v| v.as_array().cloned());
    let mut rows = vec![];
    for (i, item) in list.iter().enumerate() {
        if item.as_str() == Some("separator") {
            rows.push(json!({"kind": "separator"}));
            continue;
        }
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
        let value = item.get("value").cloned().unwrap_or(Value::Null);
        let label = item.get("label").and_then(Value::as_str).unwrap_or("");
        // The door matches a pick by a STRING value, so any other value could
        // never be sent back.
        let sendable = value.as_str().is_some_and(|v| !v.contains("{{"));
        if !matches!(kind, "action" | "toggle") || !sendable || label.contains("{{") {
            withheld.push(json!({"path": path, "key": format!("items[{i}]")}));
            continue;
        }
        let mut row = json!({"kind": kind, "value": value, "label": label});
        row["checked"] = if kind == "toggle" {
            checked_in.as_ref().map_or(Value::Null, |l| Value::Bool(l.contains(&value)))
        } else {
            crate::interpreter::widget_commit::action_in_force(item, acts.panel_id, acts.actions, ctx)
        };
        rows.push(row);
    }
    Value::Array(rows)
}

/// The panel a plan is built for and the workspace's actions, which an
/// action item's check reads.
struct PanelActions<'a> {
    panel_id: &'a str,
    actions: &'a Value,
}

/// The icon names an entry displays: its static `icon`, an `icon` node's
/// `name`, the resolved `bind.icon` row, and each option row's `icon`.
fn icon_names(entry: &Value, out: &mut Vec<String>) {
    let st = &entry["static"];
    let mut push = |v: &Value| {
        if let Some(n) = v.as_str().filter(|n| !n.is_empty()) {
            if !out.iter().any(|o| o == n) {
                out.push(n.to_string());
            }
        }
    };
    push(&st["icon"]);
    if entry["type"] == "icon" {
        push(&st["name"]);
    }
    push(&entry["values"]["bind.icon"]);
    for row in entry["options"].as_array().into_iter().flatten() {
        push(&row["icon"]);
    }
}

/// ROW 56 (STATUS-flask §692 (1), §700): the inner layout of an `icon_button`
/// that carries a `label` (the tool-alternates flyout rows), so a native shell
/// draws the icon, then the label, with no layout of its own. Plan
/// coordinates, the same space as the entry's `rect`. The icon is `size` ×
/// `size` (the inner height when there is no `size`) at the left padding,
/// centred vertically in the inner height; the label runs from the icon's right
/// edge + `gap` to the right padding, at the full inner height. Only for
/// `justify: start` or none (no YAML uses `center` or `end`, so a shell falls
/// back to icon-only rather than to a guess). A rect with no room for the
/// label (its width ≤ 0) plans the `icon` part alone. `None` otherwise.
/// The vertical centring is integer division, which truncates toward zero:
/// an odd spare pixel goes below the icon, and an icon taller than the inner
/// height (the flyouts' 28 in 20) overhangs it, by one more pixel at the
/// bottom when the difference is odd.
fn parts_of(node: &Value, x: i64, y: i64, w: i64, h: i64) -> Option<Value> {
    use crate::interpreter::panel_layout::{parse_padding, style_i};
    let kind = node.get("type").and_then(Value::as_str);
    if kind == Some("disclosure") {
        // Where the layout pass leaves room for it: the entry's rect holds the
        // body too, whose blank space takes no press.
        let (pt, pr, _pb, pl) = parse_padding(node.get("style").and_then(|s| s.get("padding")).unwrap_or(&Value::Null));
        let bar = crate::interpreter::panel_layout::DISCLOSURE_HEADER_H;
        return Some(json!({"header": {"x": x + pl, "y": y + pt, "w": (w - pl - pr).max(0), "h": bar}}));
    }
    if kind != Some("icon_button") {
        return None;
    }
    let labelled = node.get("label").and_then(Value::as_str).is_some_and(|l| !l.is_empty())
        || node.get("bind").and_then(|b| b.get("label")).is_some();
    let justify = node.get("style").and_then(|s| s.get("justify")).and_then(Value::as_str);
    if !labelled || !matches!(justify, None | Some("start")) {
        return None;
    }
    let (pt, pr, pb, pl) = parse_padding(node.get("style").and_then(|s| s.get("padding")).unwrap_or(&Value::Null));
    let gap = style_i(node, "gap").unwrap_or(0);
    let (ix, iy, ih) = (x + pl, y + pt, h - pt - pb);
    let size = style_i(node, "size").unwrap_or(ih);
    let mut parts = Map::new();
    parts.insert("icon".into(), json!({"x": ix, "y": iy + (ih - size) / 2, "w": size, "h": size}));
    let label_x = ix + size + gap;
    let label_w = x + w - pr - label_x;
    if label_w > 0 {
        parts.insert("label".into(), json!({"x": label_x, "y": iy, "w": label_w, "h": ih}));
    }
    Some(Value::Object(parts))
}

fn entry(item: &RenderLeaf, values: Map<String, Value>, acts: &PanelActions, withheld: &mut Vec<Value>,
         resolved: &mut HashSet<Vec<i64>>) -> Value {
    // A templated id resolves only from the row's own loop variable (ruling
    // 1054, `interpreter::foreach::row_id`); any other is not resolved by any port, so it is sent
    // empty and named, never raw. Either way a foreach widget is addressed by
    // its plan path, never by id (D12's addressing half, unchanged).
    let raw = item.node.get("id").and_then(Value::as_str).unwrap_or("");
    let resolved_id: String;
    let mut id = raw;
    if raw.contains("{{") {
        match crate::interpreter::foreach::row_id(raw, &item.ctx) {
            Some(s) => {
                resolved.insert(item.path.clone());
                resolved_id = s;
                id = &resolved_id;
            }
            None => {
                id = "";
                withheld.push(json!({"path": item.path, "key": "id"}));
            }
        }
    }
    let (mut st, held) = static_of(&item.node);
    for key in held {
        // Row 309a: a templated `summary` resolves by the id's rule (ruling
        // 1054: only the row's own loop variable), so a hit surface can carry
        // its row's name to a screen reader; anything else stays withheld.
        if key == "summary"
            && let Some(s) = item.node.get(key).and_then(Value::as_str)
                .and_then(|t| crate::interpreter::foreach::row_id(t, &item.ctx))
        {
            st.insert(key.to_string(), Value::String(s));
            continue;
        }
        withheld.push(json!({"path": item.path, "key": key}));
    }
    let display = display_of(&item.node, &values, &item.ctx);
    let options = options_of(&item.node, &values, &item.ctx, &item.path, withheld);
    let items = items_of(&item.node, &item.ctx, &item.path, acts, withheld);
    let parts = parts_of(&item.node, item.x, item.y, item.w, item.h);
    let mut e = json!({
        "path": item.path,
        "rect": {"x": item.x, "y": item.y, "w": item.w, "h": item.h},
        "type": item.node.get("type").and_then(Value::as_str).unwrap_or(""),
        "id": id,
        "values": values,
        "static": st,
        "flags": flags_of(&item.node),
        "numbers": numbers_of(&item.node),
        "events": events_of(&item.node),
        "display": display,
        "options": options,
        "items": items,
    });
    if let Some(parts) = parts {
        e["parts"] = parts;
    }
    // A tile's selection, resolved here because the shell cannot test the
    // list `bind.selected_in` carries (jas §927 item 1): the web's own law,
    // library scope and all (#990).
    if item.node.get("bind").and_then(|b| b.get("selected_in")).is_some() {
        e["selected"] = Value::Bool(crate::interpreter::tile_selection::selected_in(&item.node, &item.ctx));
    }
    e
}

/// Build a panel's plan in `ctx` (see the module docs for the shape).
///
/// Returns `(plan, rows)`: `rows` is the `bind_values` output the plan was
/// joined from, handed back so a caller that must also record it (the
/// engine's panel registry) does not walk the panel a second time.
pub fn panel_plan(
    panel_node: &Value,
    avail_w: i64,
    avail_h: i64,
    ctx: &Value,
    icon_defs: &Value,
    actions: &Value,
) -> (Value, Value) {
    // A row of a list holds what its template names, not the whole scope.
    plan_in(panel_node, avail_w, avail_h, &crate::interpreter::foreach::for_a_plan(ctx), icon_defs, actions)
}

/// [`panel_plan`] in `ctx` as it is.
fn plan_in(panel_node: &Value, avail_w: i64, avail_h: i64, ctx: &Value, icon_defs: &Value, actions: &Value)
    -> (Value, Value) {
    let panel_id = panel_node.get("id").and_then(Value::as_str).unwrap_or("");
    let acts = PanelActions { panel_id, actions };
    let canonical = canonical_tabs(panel_node, ctx);
    let panel_node = &canonical;
    let rows = bind_values_in(panel_node, ctx);
    // A node whose DYNAMIC visibility resolved false is laid out as the static
    // `visible: false` the layout pass already drops, so a hidden group takes
    // no room and its widgets are not placed (the shell evaluates nothing, so it
    // can only show what the plan places).
    let (laid_out, mut hidden) = laid_out_node(panel_node, &rows);
    let (plan, omitted) = render_plan_with_omitted(&laid_out, avail_w, avail_h, ctx);
    // A folded section's children are not placed either.
    hidden.extend(folded_children(plan.chrome.iter().chain(&omitted)));

    // A row whose RESOLVED value is itself a template (a binding that yields
    // `{{theme.colors.selection}}`) is withheld by path and key. Its entry is
    // still keyed, so the partition and the join do not move.
    let mut withheld: Vec<Value> = vec![];
    let mut by_path: HashMap<Vec<i64>, Map<String, Value>> = HashMap::new();
    for r in rows.as_array().into_iter().flatten() {
        let key = r["key"].as_str().unwrap_or("").to_string();
        let values = by_path.entry(path_of(&r["path"])).or_default();
        if r["value"].as_str().is_some_and(|v| v.contains("{{")) {
            withheld.push(json!({"path": r["path"], "key": key}));
        } else {
            values.insert(key, r["value"].clone());
        }
    }

    let mut resolved: HashSet<Vec<i64>> = HashSet::new();
    let chrome: Vec<Value> = plan
        .chrome
        .iter()
        .map(|it| entry(it, by_path.remove(&it.path).unwrap_or_default(), &acts, &mut withheld, &mut resolved))
        .collect();
    let leaves: Vec<Value> = plan
        .leaves
        .iter()
        .map(|it| entry(it, by_path.remove(&it.path).unwrap_or_default(), &acts, &mut withheld, &mut resolved))
        .collect();
    let containers: Vec<Value> = omitted
        .iter()
        .filter_map(|it| by_path.remove(&it.path).map(|v| entry(it, v, &acts, &mut withheld, &mut resolved)))
        .collect();
    // Ruling 1054 condition 3: no two entries carry the same RESOLVED id. A
    // resolved id that appears more than once (two rows, or a static id equal to
    // it) is withheld from every carrier and named, never sent twice.
    let (chrome, leaves, containers) = {
        let mut lists = [chrome, leaves, containers];
        let dup = crate::interpreter::foreach::duplicate_resolved_ids(lists.iter().flatten().map(|e| {
            (e["id"].as_str().unwrap_or(""), resolved.contains(&path_of(&e["path"])))
        }));
        for e in lists.iter_mut().flatten() {
            let Some(s) = e["id"].as_str().map(str::to_string) else { continue };
            if dup.contains(&s) {
                e["id"] = json!("");
                withheld.push(json!({"path": e["path"], "key": "id"}));
            }
        }
        let [c, l, k] = lists;
        (c, l, k)
    };
    // Whatever is left joined nothing, except the rows of a hidden node and its
    // descendants, which are not placed on purpose. Reported in row order.
    let hidden_at: HashSet<&[i64]> = hidden.iter().map(Vec::as_slice).collect();
    let is_hidden = |p: &[i64]| (0..=p.len()).any(|k| hidden_at.contains(&p[..k]));
    let unjoined: Vec<Value> = rows
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| by_path.contains_key(&path_of(&r["path"])) && !is_hidden(&path_of(&r["path"])))
        .map(|r| json!({"path": r["path"], "key": r["key"]}))
        .collect();

    // Every icon an entry names, in entry order: its workspace definition
    // verbatim (the two fields a shell draws from), or its name in
    // `icons_missing` when the workspace defines no such icon.
    let mut names: Vec<String> = vec![];
    for e in chrome.iter().chain(&leaves).chain(&containers) {
        icon_names(e, &mut names);
    }
    let mut icons = Map::new();
    let mut icons_missing: Vec<Value> = vec![];
    for n in names {
        match icon_defs.get(&n) {
            Some(def) => {
                icons.insert(n, json!({"viewbox": def["viewbox"], "svg": def["svg"]}));
            }
            None => icons_missing.push(Value::String(n)),
        }
    }

    let out = json!({
        "height": plan.height,
        "chrome": chrome,
        "leaves": leaves,
        "containers": containers,
        "unjoined": unjoined,
        "hidden": hidden,
        "withheld": withheld,
        "icons": icons,
        "icons_missing": icons_missing,
    });
    // Row 281: present ONLY when the panel expands a repeat, so a plan with none
    // keeps its bytes (and every Windows e2e baseline's `plan_sha` with them).
    let repeats = repeats_of(&laid_out, ctx, &hidden_at);
    let mut out = out;
    if !repeats.is_empty() {
        out["repeats"] = Value::Array(repeats);
    }
    (out, rows)
}

/// Row 281 (`at`, docs/TESTING.md section 6): every `foreach` repeat the plan
/// expands, in walk order, as `{path, id, rows, elements}`. `path` is the
/// repeat's own path, so iteration `k`'s widgets sit under `path + [k]` (the
/// plan's one path scheme); `rows` is its iteration count; `elements` is true
/// when its rows are document elements (they carry a `path`), which `row`
/// addresses and `at` must not. A hidden repeat (static `visible: false`, or a
/// dynamic visibility resolved false) places nothing and is not listed. A
/// repeat nested in an iteration is walked in that iteration's scope.
fn repeats_of(laid_out: &Value, ctx: &Value, hidden: &HashSet<&[i64]>) -> Vec<Value> {
    fn walk(node: &Value, scope: &Value, path: &mut Vec<i64>, hidden: &HashSet<&[i64]>, out: &mut Vec<Value>) {
        // A node under a hidden one is never reached: the walk is from the root.
        if node.get("visible") == Some(&Value::Bool(false)) || hidden.contains(path.as_slice()) {
            return;
        }
        if let Some(rows) = crate::interpreter::foreach::row_scopes(node, scope) {
            let var = node["foreach"].get("as").and_then(Value::as_str).unwrap_or("item");
            out.push(json!({
                "path": path.clone(),
                "id": node.get("id").cloned().unwrap_or(Value::Null),
                "rows": rows.len(),
                "elements": rows.iter().any(|r| r[var].get("path").is_some()),
            }));
            for (k, r) in rows.iter().enumerate() {
                path.push(k as i64);
                walk(&node["do"], r, path, hidden, out);
                path.pop();
            }
            return;
        }
        if let Some(Value::Array(children)) = node.get("children") {
            for (i, c) in children.iter().enumerate() {
                path.push(i as i64);
                walk(c, scope, path, hidden, out);
                path.pop();
            }
        }
    }
    let mut out = vec![];
    walk(laid_out.get("content").unwrap_or(laid_out), ctx, &mut vec![], hidden, &mut out);
    out
}

/// `spec` with every `tabs` node in the form the plan and the behavior door
/// can walk (flask §539: the Windows Print dialog showed no fields, because
/// both walk only `children` and a `tabs` node keeps its pages under `tabs`).
///
/// A `tabs` node becomes a column container whose `children` are
/// `[<strip>, <the ACTIVE page's content>]`. The strip is a `select` with the
/// tabs node's `id`, `bind` and `summary`, and one option per tab (`value` its id, `label`
/// its label), so a shell materialises it as it does any select and a change
/// on it writes the tab id through `bind.value` as a select writes. The active
/// page follows the web and Mac law: `bind.value` evaluated in `scope` when it
/// is a non-empty string, else the first tab. Only the active page is
/// present, as only it renders on the web and the Mac.
///
/// ⚠️ A widget's path therefore depends on the active tab: two pages put their
/// content at the same index. A path is consistent within one plan, the only
/// scope it is used in, because a shell re-reads the plan after every act and
/// the behavior door canonicalises with the same scope the plan did.
///
/// ⚠️ A `tabs` node inside a `foreach` template is canonicalised in `scope`,
/// not a row's scope. No dialog or panel has one.
pub(crate) fn canonical_tabs(spec: &Value, scope: &Value) -> Value {
    fn walk(node: &mut Value, scope: &Value) {
        if node.get("type").and_then(Value::as_str) == Some("tabs") {
            *node = canonical_tabs_node(node, scope);
        }
        for k in ["children", "do"] {
            match node.get_mut(k) {
                Some(Value::Array(items)) => items.iter_mut().for_each(|c| walk(c, scope)),
                Some(c @ Value::Object(_)) => walk(c, scope),
                _ => {}
            }
        }
    }
    let mut out = spec.clone();
    if let Some(content) = out.get_mut("content") {
        walk(content, scope);
    }
    out
}

/// One `tabs` node as [`canonical_tabs`] plans it.
fn canonical_tabs_node(node: &Value, scope: &Value) -> Value {
    use crate::interpreter::expr_types::Value as EVal;
    let pages: Vec<Value> = node.get("tabs").and_then(Value::as_array).cloned().unwrap_or_default();
    let id_of = |p: &Value| p.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    let first = pages.first().map(id_of).unwrap_or_default();
    let active = match node.get("bind").and_then(|b| b.get("value")).and_then(Value::as_str) {
        Some(expr) if !expr.is_empty() => match crate::interpreter::expr::eval(expr, scope) {
            EVal::Str(s) if !s.is_empty() => s,
            _ => first,
        },
        _ => first,
    };
    let mut strip = json!({
        "type": "select",
        "options": pages.iter().map(|p| json!({
            "value": id_of(p),
            "label": p.get("label").cloned().unwrap_or_else(|| json!("")),
        })).collect::<Vec<_>>(),
    });
    // Row 317b part ii: the strip takes the node's `summary` too. It is ONE
    // select leaf here, so that summary is the only name a screen reader can
    // give it (the web and the Mac name each page button by its label).
    for k in ["id", "bind", "summary"] {
        if let Some(v) = node.get(k) {
            strip[k] = v.clone();
        }
    }
    let page = pages.iter().find(|p| id_of(p) == active)
        .and_then(|p| p.get("content")).cloned()
        .unwrap_or_else(|| json!({"type": "container", "layout": "column", "children": []}));
    // The container keeps the node's own layout keys (style, visibility) and
    // drops what moved to the strip.
    let mut container = node.as_object().cloned().unwrap_or_default();
    for k in ["id", "bind", "summary", "tabs"] {
        container.remove(k);
    }
    container.insert("type".to_string(), json!("container"));
    container.insert("layout".to_string(), json!("column"));
    container.insert("children".to_string(), json!([strip, page]));
    Value::Object(container)
}

/// `panel_node` as the layout pass should see it in this scope: a clone in which
/// every node whose dynamic visibility (`bind.visible`, or a string `visible`)
/// RESOLVED false carries the literal `"visible": false` the layout pass already
/// drops, plus those nodes' paths. The colour panel's five mode groups are the
/// case (one is shown at a time); before this every group was placed, stacked,
/// in every mode.
///
/// The hidden set is read from `rows`, the bind values this plan sends, so the
/// layout and the values cannot disagree about what is hidden. Setting the
/// literal rather than removing the node keeps every child index, so a path
/// names the same node in the plan, the rows and the panel events.
///
/// A node inside a `foreach` item cannot be marked: its row's path counts the
/// expanded ITEM, which names no child of the template. The layout pass
/// evaluates its visibility in the item's scope and drops it itself (the
/// Layers rename field, the Artboards rename field), so its path is still
/// listed as hidden and its rows are not reported unjoined.
/// Whether a bind row's value is false under `to_bool` (expr_types.rs), the
/// truthiness the layout pass hides a node by. A row carries its canonical
/// `(type, value)` pair (`bind_values::canon_value`); one without a type is
/// read as the literal it is.
fn row_is_falsy(r: &Value) -> bool {
    let v = r["value"].as_str().unwrap_or("");
    match r["type"].as_str() {
        Some("null") => true,
        Some("bool") => v == "false",
        Some("number") => v.parse::<f64>().is_ok_and(|n| n == 0.0),
        Some("string") => v.is_empty(),
        Some("list") | Some("path") => v == "[]",
        Some(_) => false,
        None => v == "false",
    }
}

/// The paths of what a folded section holds, by the layout pass's own law.
fn folded_children<'a>(items: impl Iterator<Item = &'a RenderLeaf>) -> Vec<Vec<i64>> {
    items
        .filter(|it| crate::interpreter::panel_layout::folded(&it.node, &it.ctx))
        .flat_map(|it| {
            let n = it.node.get("children").and_then(Value::as_array).map_or(0, Vec::len) as i64;
            (0..n).map(|i| [it.path.as_slice(), &[i]].concat())
        })
        .collect()
}

pub(crate) fn laid_out_node(panel_node: &Value, rows: &Value) -> (Value, Vec<Vec<i64>>) {
    let mut node = panel_node.clone();
    let mut hidden: Vec<Vec<i64>> = vec![];
    for r in rows.as_array().into_iter().flatten() {
        let key = r["key"].as_str().unwrap_or("");
        if !(key == "bind.visible" || key == "visible") || !row_is_falsy(r) {
            continue;
        }
        let path = path_of(&r["path"]);
        let mut at = node.get_mut("content");
        for &i in &path {
            at = at.and_then(|n| n.get_mut("children")).and_then(|c| c.get_mut(i as usize));
        }
        if let Some(Value::Object(m)) = at {
            m.insert("visible".to_string(), Value::Bool(false));
        }
        hidden.push(path);
    }
    (node, hidden)
}

/// The panels a shell can offer (W2b-2): `[{"id": "<content id>", "keys":
/// <bool>, "summary": "<the panel's summary>"}...]`, one row per panel the
/// compiled workspace carries, sorted by content id.
///
/// `id` is what `jas_panel_plan` takes. `summary` is the panel's display
/// name, and it is `null` when the panel has none, or when it is a template
/// (the plan's rule for a templated display string: never sent raw). A shell
/// shows its own fallback for a `null`, knowingly. `keys` is whether the panel
/// binds keys of its own, so whether a round of Tab stops in it (row 746).
pub fn panel_list(panels: &Value) -> Value {
    let Some(map) = panels.as_object() else { return json!([]) };
    let mut ids: Vec<&String> = map.keys().collect();
    ids.sort_unstable();
    Value::Array(
        ids.into_iter()
            .map(|id| {
                let summary = map[id]
                    .get("summary")
                    .and_then(Value::as_str)
                    .filter(|s| !s.contains("{{"))
                    .map_or(Value::Null, |s| Value::String(s.to_string()));
                let keys = crate::workspace::resolve_key::panel_binds_keys(&map[id]);
                json!({"id": id, "keys": keys, "summary": summary})
            })
            .collect(),
    )
}

/// The dock of a named layout (`default_layouts.yaml`): `{"groups":[{"panels":
/// ["<content id>"...], "active": <index>}...]}` in the layout's order. The
/// layout names a panel by its short id (`color`); a shell plans it by its
/// content id (`color_panel_content`), so this answers content ids. `None` --
/// never a partial or repaired dock -- for a layout the bundle lacks, a layout
/// with no groups, a group that is not a non-empty list of names, an `active`
/// that is not an index into its group, or a docked panel the bundle does not
/// hold.
pub fn dock_layout(data: &Value, name: &str) -> Option<Value> {
    // The refusals (an empty group, an `active` outside its group, an undeclared
    // panel, no groups) are the shared reader's, so the web's default dock and a
    // shell's are read by ONE law (row 160). A shell is never handed a value to
    // clamp, and a dock with no groups is no dock.
    let groups = crate::workspace::layout_apply::spec_dock_groups(data, name)?;
    let out: Vec<Value> = groups.into_iter().map(|(ids, active)| json!({
        "panels": ids.into_iter().map(|s| format!("{s}_panel_content")).collect::<Vec<_>>(),
        "active": active,
    })).collect();
    Some(json!({"groups": out}))
}

/// The observables' oracles, shared by this module's tests and the ABI tests in
/// `ffi.rs`. Each returns `Err` naming what it found, so a negative control can
/// assert WHICH defect was reported, not merely that something was.
#[cfg(test)]
pub(crate) mod checks {
    use serde_json::Value;
    use std::collections::HashMap;

    use crate::interpreter::panel_layout::RenderPlan;

    /// What a plan is expected to carry in a scope: the panel as it is laid out
    /// there (a node whose dynamic visibility resolved false carries
    /// `visible: false`) and the rows that must be joined (every row except those
    /// at or under a hidden node). Every oracle below compares against these, so
    /// it reads the same panel the plan was built from. Pruning itself is checked
    /// independently, by widget id and height, in
    /// `a_dynamically_hidden_group_is_not_placed`.
    pub(crate) fn shown(spec: &Value, rows: &Value) -> (Value, Value) {
        let (node, hidden) = super::laid_out_node(spec, rows);
        let folded = folded(rows);
        let keep: Vec<Value> = rows
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                let p = super::path_of(&r["path"]);
                !hidden.iter().any(|h| p.starts_with(h)) && !in_a_fold(&p, &folded)
            })
            .cloned()
            .collect();
        (node, Value::Array(keep))
    }

    /// The folded sections, read from the bind rows and not from the layout
    /// pass, whose law is under test.
    pub(crate) fn folded(rows: &Value) -> Vec<Vec<i64>> {
        rows.as_array().into_iter().flatten()
            .filter(|r| r["key"] == "bind.collapsed" && r["value"] == "true")
            .map(|r| super::path_of(&r["path"]))
            .collect()
    }

    /// Whether `p` is inside a folded section. The section's own rows are not:
    /// its header is drawn.
    pub(crate) fn in_a_fold(p: &[i64], folded: &[Vec<i64>]) -> bool {
        folded.iter().any(|f| p.len() > f.len() && p.starts_with(f))
    }

    /// The three entry lists a plan carries, in the order they are checked.
    pub(crate) const LISTS: [&str; 3] = ["chrome", "leaves", "containers"];

    fn paths(list: &Value) -> Vec<String> {
        list.as_array()
            .map(|a| a.iter().map(|e| e["path"].to_string()).collect())
            .unwrap_or_default()
    }

    /// **Q1.** Every `(path, rect)` the plan carries equals `layout_panel`'s entry
    /// at that path, compared as serialized bytes; the plan's `height` is
    /// `render_plan`'s; and every `render_plan` leaf and chrome entry appears, in
    /// order. Returns the number of entries whose rect was compared.
    pub(crate) fn plan_matches_layout(
        plan: &Value,
        layout: &Value,
        rp: &RenderPlan,
    ) -> Result<usize, String> {
        let lay: HashMap<String, String> = layout
            .as_array()
            .ok_or("layout_panel returned no array")?
            .iter()
            .map(|e| (e["path"].to_string(), e["rect"].to_string()))
            .collect();
        let mut errs: Vec<String> = vec![];
        let mut compared = 0usize;
        for list in LISTS {
            let Some(entries) = plan[list].as_array() else {
                errs.push(format!("plan has no `{list}` array"));
                continue;
            };
            for e in entries {
                let p = e["path"].to_string();
                match lay.get(&p) {
                    None => errs.push(format!("{list} path {p} has no layout_panel entry")),
                    Some(r) if *r != e["rect"].to_string() => errs.push(format!(
                        "{list} path {p}: plan rect {} != layout_panel rect {r}",
                        e["rect"]
                    )),
                    Some(_) => compared += 1,
                }
            }
        }
        if plan["height"].as_i64() != Some(rp.height) {
            errs.push(format!("plan height {} != render_plan height {}", plan["height"], rp.height));
        }
        for (list, want) in [("leaves", &rp.leaves), ("chrome", &rp.chrome)] {
            let got = paths(&plan[list]);
            let exp: Vec<String> =
                want.iter().map(|l| serde_json::json!(l.path).to_string()).collect();
            if got != exp {
                for p in exp.iter().filter(|p| !got.contains(p)) {
                    errs.push(format!("render_plan {list} path {p} is missing from the plan"));
                }
                for p in got.iter().filter(|p| !exp.contains(p)) {
                    errs.push(format!("plan {list} path {p} is not a render_plan {list} path"));
                }
                if got.len() == exp.len() {
                    errs.push(format!("plan {list} order differs from render_plan's"));
                }
            }
        }
        if errs.is_empty() { Ok(compared) } else { Err(errs.join("; ")) }
    }

    /// The spec node a plan path names, walked from the panel's `content` by
    /// the path scheme alone (a declared child is `children[i]`; under a
    /// `foreach` every index names the `do` template). An independent route to
    /// the node, so a check reading it does not agree with the plan by
    /// construction.
    pub(crate) fn node_at<'a>(panel: &'a Value, path: &Value) -> Option<&'a Value> {
        let mut cur = panel.get("content")?;
        for i in path.as_array()? {
            let i = usize::try_from(i.as_i64()?).ok()?;
            cur = if cur.get("foreach").is_some_and(Value::is_object) {
                cur.get("do")?
            } else {
                cur.get("children")?.get(i)?
            };
        }
        Some(cur)
    }

    /// Keys a plan must never carry: the raw node, its behavior, its binding
    /// map, and the scope it would be evaluated in. Any of them would hand the
    /// shell something to interpret.
    pub(crate) const FORBIDDEN_KEYS: [&str; 4] = ["node", "behavior", "bind", "ctx"];

    /// **Q2.** The plan bytes contain no `{{` and no forbidden key at any depth.
    pub(crate) fn nothing_interpretable(bytes: &str) -> Result<(), String> {
        let mut errs: Vec<String> = vec![];
        if let Some(i) = bytes.find("{{") {
            errs.push(format!("unevaluated `{{{{` at byte {i}"));
        }
        let v: Value = serde_json::from_str(bytes).map_err(|e| format!("plan is not JSON: {e}"))?;
        fn walk(v: &Value, at: &str, errs: &mut Vec<String>) {
            match v {
                Value::Object(m) => {
                    for (k, c) in m {
                        if FORBIDDEN_KEYS.contains(&k.as_str()) {
                            errs.push(format!("forbidden key {k:?} at {at}"));
                        }
                        walk(c, &format!("{at}.{k}"), errs);
                    }
                }
                Value::Array(a) => {
                    for (i, c) in a.iter().enumerate() {
                        walk(c, &format!("{at}[{i}]"), errs);
                    }
                }
                _ => {}
            }
        }
        walk(&v, "$", &mut errs);
        if errs.is_empty() { Ok(()) } else { Err(errs.join("; ")) }
    }

    /// The plan's values flattened to `path|key -> value`, over all three lists,
    /// plus the number of values seen (a duplicate would make the two differ).
    pub(crate) fn plan_values(plan: &Value) -> (HashMap<String, String>, usize) {
        let mut out = HashMap::new();
        let mut n = 0usize;
        for list in LISTS {
            for e in plan[list].as_array().into_iter().flatten() {
                for (k, v) in e["values"].as_object().into_iter().flatten() {
                    n += 1;
                    out.insert(format!("{}|{k}", e["path"]), v.as_str().unwrap_or("<non-string>").to_string());
                }
            }
        }
        (out, n)
    }

    /// `bind_values` rows flattened the same way.
    pub(crate) fn row_values(rows: &Value) -> HashMap<String, String> {
        rows.as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                (
                    format!("{}|{}", r["path"], r["key"].as_str().unwrap_or("")),
                    r["value"].as_str().unwrap_or("<non-string>").to_string(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod hidden_set_tests {
    use serde_json::json;

    /// Row 176: the plan's hidden set reads a row's visibility by `to_bool`,
    /// the layout pass's own truthiness (`panel_layout::visible_children`).
    /// Until 2026-11-19 only the literal "false" hid a node, so a visible bind
    /// that evaluated NULL (a scope without its key) was laid out by neither
    /// pass and reported as a lost row (found by #1003's slider row).
    #[test]
    fn a_falsy_visible_row_of_any_type_hides_its_node() {
        let cases = [
            ("null", "", true), ("bool", "false", true), ("number", "0", true),
            ("string", "", true), ("list", "[]", true),
            ("bool", "true", false), ("number", "3", false), ("string", "x", false),
        ];
        let children: Vec<_> = cases.iter().map(|_| json!({"type": "container"})).collect();
        let panel = json!({"content": {"type": "container", "children": children}});
        let rows: Vec<_> = cases.iter().enumerate().map(|(i, (ty, v, _))|
            json!({"path": [i], "id": "", "key": "bind.visible", "type": ty, "value": v})).collect();
        let (_, hidden) = super::laid_out_node(&panel, &json!(rows));
        for (i, (ty, v, want)) in cases.iter().enumerate() {
            assert_eq!(hidden.contains(&vec![i as i64]), *want, "{ty} {v:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, BTreeSet};

    use super::checks;
    use super::panel_plan;
    use crate::interpreter::bind_values::bind_values;
    use crate::interpreter::panel_layout::{layout_panel, render_plan};
    use crate::interpreter::widget_tree::widget_tree;
    use crate::interpreter::workspace::Workspace;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures");

    /// The panel list, DERIVED from the compiled workspace the engine embeds.
    pub(crate) fn panel_ids(ws: &Workspace) -> Vec<String> {
        ws.panels()
            .as_object()
            .expect("the compiled workspace has a panels map")
            .keys()
            .cloned()
            .collect()
    }

    fn engine_scope() -> Value {
        crate::panel_scope::PanelState::default()
            .scope(&crate::document::document::Document::default())
    }

    /// Every scope the walks use: the engine's own (what the ABI uses) plus every
    /// `ctx` the three panel corpora carry, de-duplicated. The corpus scopes are
    /// what put rows under a `foreach`: the engine's slice leaves most foreach
    /// sources empty.
    fn scopes() -> Vec<(String, Value)> {
        let mut out = vec![("engine".to_string(), engine_scope())];
        let mut seen = BTreeSet::new();
        for f in ["panel_layout", "panel_widget_tree", "panel_bind_values"] {
            let raw = std::fs::read_to_string(format!("{FIXTURES}/algorithms/{f}.json"))
                .expect("panel corpus");
            let cases: Value = serde_json::from_str(&raw).expect("corpus JSON");
            for tc in cases.as_array().expect("array") {
                if let Some(ctx) = tc["args"].get("ctx") {
                    if seen.insert(ctx.to_string()) {
                        out.push((format!("{f}:{}", tc["name"].as_str().unwrap_or("?")), ctx.clone()));
                    }
                }
            }
        }
        out
    }

    const SIZES: [(i64, i64); 3] = [(228, 0), (228, 600), (0, 0)];

    /// The engine's scope with the Color panel's `mode` set: the panel the
    /// owner was looking at when he saw every colour model at once.
    fn colour_plan(mode: &str) -> Value {
        let ws = Workspace::load().expect("workspace");
        let spec = ws.panel("color_panel_content").expect("color panel");
        let mut ctx = engine_scope();
        ctx["panel"]["mode"] = json!(mode);
        panel_plan(spec, 228, 0, &ctx, &json!({}), &Value::Null).0
    }

    fn leaf_ids(plan: &Value) -> BTreeSet<String> {
        plan["leaves"].as_array().unwrap().iter()
            .filter_map(|e| e["id"].as_str().map(str::to_string))
            .collect()
    }

    /// Row 580: a plan whose rows hold what their template names is the plan
    /// whose rows hold the whole scope, to the byte, on every shipped panel.
    #[test]
    fn a_plan_is_the_same_whatever_else_its_rows_could_see() {
        let ws = Workspace::load().expect("workspace");
        let mut repeated: BTreeMap<String, u64> = BTreeMap::new();
        // No corpus has a concept to list.
        let mut concepts = engine_scope();
        concepts["data"] = json!({"concepts": [{"id": "gear", "name": "Gear"}, {"id": "star", "name": "Star"}]});
        concepts["panel"]["selected_concept"] = json!("star");
        let mut scopes = scopes();
        scopes.push(("concepts".to_string(), concepts));
        for pid in &panel_ids(&ws) {
            let spec = ws.panel(pid).unwrap();
            for (sname, ctx) in &scopes {
                let named = panel_plan(spec, 228, 0, ctx, ws.icons(), ws.actions());
                assert_eq!(named, super::plan_in(spec, 228, 0, ctx, ws.icons(), ws.actions()), "{pid} {sname}");
                for r in named.0["repeats"].as_array().into_iter().flatten() {
                    *repeated.entry(format!("{pid} {}", r["id"])).or_default() += r["rows"].as_u64().unwrap();
                }
            }
        }
        let empty: Vec<_> = repeated.iter().filter(|(_, n)| **n == 0).collect();
        assert!(repeated.len() >= 13 && empty.is_empty(), "a list with no row in any scope proves nothing: {repeated:?}");
    }

    /// What the engine does when a panel is open, its plan, the values it
    /// compares after every act, a press on a row and the row's menu, gives no
    /// list's rows the whole scope: a press makes the one row it needs.
    #[test]
    fn no_list_is_given_the_whole_scope_for_each_row() {
        let ws = Workspace::load().expect("workspace");
        let spec = ws.panel("layers_panel_content").unwrap();
        let rows: Vec<Value> = (0..30).map(|i| json!({"path": [0, i], "name": "a", "is_container": true, "type": "layer"})).collect();
        let mut ctx = engine_scope();
        ctx["active_document"]["element_tree"] = json!(rows);
        let whole = || crate::interpreter::foreach::WHOLE_ROWS.with(|n| n.get());
        let before = whole();
        let (plan, _) = panel_plan(spec, 228, 0, &ctx, ws.icons(), ws.actions());
        assert!(plan["repeats"].as_array().unwrap().iter().any(|r| r["rows"] == 30), "{}", plan["repeats"]);
        assert!(bind_values(spec, &ctx).as_array().unwrap().len() > 30);
        assert_eq!(crate::panel_behavior::context_menu_entries(spec, &[3, 7], &ctx).map(|m| m.len() > 2).ok(), Some(true));
        assert_eq!(whole() - before, 0);
    }

    /// A row of the Layers tree is as large in a drawing of 300 shapes as in
    /// one of 30: it holds no list of the other rows. It held them all, so a
    /// plan took the square of the drawing (row 580).
    #[test]
    fn a_layers_row_is_as_large_in_any_drawing() {
        let ws = Workspace::load().expect("workspace");
        let tree = crate::panel_behavior::widget_node(ws.panel("layers_panel_content").unwrap(), "lp_tree").unwrap();
        let row_of = |n: usize| {
            let paths: Vec<Value> = (0..n).map(|i| json!({"__path__": [0, i]})).collect();
            let rows: Vec<Value> = (0..n).map(|i| json!({"path": [0, i], "name": "a", "is_container": true})).collect();
            let mut ctx = engine_scope();
            ctx["active_document"]["element_tree"] = json!(rows);
            ctx["active_document"]["element_selection"] = json!(paths);
            ctx["panel"]["layers_panel_selection"] = json!(paths);
            ctx["panel"]["collapsed_paths"] = json!(paths);
            let rows = crate::interpreter::foreach::row_scopes(tree, &crate::interpreter::foreach::for_a_plan(&ctx)).unwrap();
            assert_eq!(rows.len(), n);
            rows[7].clone()
        };
        assert_eq!(row_of(30), row_of(300));
    }

    /// THE COLOUR PANEL SHOWS ONE MODEL AT A TIME (the owner's note, 10-11):
    /// each mode's slider group binds `visible` to `panel.mode`, and a shell
    /// that evaluates nothing can only show what the plan places. Before this,
    /// the plan placed all five groups, stacked, in every mode.
    #[test]
    fn a_dynamically_hidden_group_is_not_placed() {
        let hsb = colour_plan("hsb");
        let rgb = colour_plan("rgb");
        let (hsb_ids, rgb_ids) = (leaf_ids(&hsb), leaf_ids(&rgb));
        // Anti-vacuity: the ids this test names exist in the panel at all.
        for id in ["cp_h", "cp_r"] {
            assert!(hsb_ids.contains(id) || rgb_ids.contains(id), "no leaf {id}: {hsb_ids:?}");
        }
        assert!(hsb_ids.contains("cp_h") && !hsb_ids.contains("cp_r"), "{hsb_ids:?}");
        assert!(rgb_ids.contains("cp_r") && !rgb_ids.contains("cp_h"), "{rgb_ids:?}");
        // One group is laid out, so the two three-slider modes are the same height.
        assert_eq!(hsb["height"], rgb["height"], "hsb and rgb lay out one group each");
        // The four hidden groups are named, and none of their rows is unjoined.
        assert_eq!(hsb["hidden"].as_array().map(Vec::len), Some(4), "{}", hsb["hidden"]);
        assert_eq!(hsb["unjoined"], json!([]), "{}", hsb["unjoined"]);
    }

    /// Row 662: a section's header is a bar inside the section's own padding, and
    /// only a `disclosure` that says it is folded is.
    #[test]
    fn a_sections_header_stands_inside_its_padding() {
        let panel = |shut: bool| json!({"id": "p", "content": {"type": "container", "style": {"padding": 2}, "children": [
            {"type": "disclosure", "label": "{{n}}", "style": {"padding": "3 5"}, "bind": {"collapsed": "shut"},
             "children": [{"type": "text", "content": "{{n}}"}]}], "shut": shut}});
        for shut in [false, true] {
            let (plan, _) = panel_plan(&panel(shut), 100, 0, &json!({"n": "Reds", "shut": shut}), &json!({}), &json!({}));
            let s = &plan["containers"][0];
            assert_eq!(s["parts"]["header"], json!({"x": 7, "y": 5, "w": 86, "h": 24}), "{shut}");
            assert_eq!(s["values"], json!({"label": "Reds", "bind.collapsed": shut.to_string()}));
            assert_eq!(plan["leaves"].as_array().map(Vec::len), Some(usize::from(!shut)), "{shut}");
            assert_eq!(plan["hidden"], if shut { json!([[0, 0]]) } else { json!([]) });
            assert_eq!(plan["unjoined"], json!([]), "{shut}");
        }
        use crate::interpreter::panel_layout::folded;
        let said = |kind: &str, v: Value| folded(&json!({"type": kind, "bind": {"collapsed": v}}), &json!({"shut": true}));
        assert!(said("disclosure", json!("shut")) && said("disclosure", json!(true)));
        assert!(!said("disclosure", json!("open")) && !said("disclosure", json!(false)) && !said("disclosure", json!(1)));
        assert!(!said("container", json!("shut")) && !folded(&json!({"type": "disclosure"}), &json!({})));
    }

    /// The pruned plan is shorter than the stacked one: the layout compacts,
    /// rather than leaving the hidden groups' rows as gaps. The layout pass now
    /// drops a dynamically hidden node itself, so "stacked" is the panel with
    /// every dynamic `visible` removed: all five groups shown.
    #[test]
    fn a_hidden_group_leaves_no_gap() {
        fn strip_visible(v: &mut Value) {
            match v {
                Value::Object(m) => {
                    if m.get("visible").is_some_and(Value::is_string) {
                        m.remove("visible");
                    }
                    m.values_mut().for_each(strip_visible);
                }
                Value::Array(a) => a.iter_mut().for_each(strip_visible),
                _ => {}
            }
        }
        let ws = Workspace::load().expect("workspace");
        let mut all_shown = ws.panel("color_panel_content").expect("color panel").clone();
        strip_visible(&mut all_shown);
        let stacked = render_plan(&all_shown, 228, 0, &engine_scope()).height;
        let one = colour_plan("rgb")["height"].as_i64().unwrap();
        assert!(one < stacked, "one group ({one}) must be shorter than five stacked ({stacked})");
    }

    fn sorted_keys(v: Option<&Value>) -> Value {
        let mut k: Vec<String> = v
            .and_then(|x| x.as_object())
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        k.sort();
        json!(k)
    }

    /// ⛔ STOP 2, MEASURED BEFORE ANY JOIN WAS WRITTEN, AND KEPT AS A TEST.
    ///
    /// `bind_values` paths follow `widget_tree`'s walk; `render_plan` paths follow
    /// the layout pass's. A join by path is sound only if a path names THE SAME
    /// NODE, IN THE SAME SCOPE, in both. Two methods, both on the real workspace:
    ///
    /// 1. **Structure.** Every `render_plan` item's node has the `type`, `id` and
    ///    sorted `bind` keys that `widget_tree` records at that path.
    /// 2. **Value.** Every bind row whose path is a `render_plan` item is
    ///    REPRODUCED by re-evaluating that item's own node in that item's own
    ///    scope. A foreach row carries its per-item scope, so a path that named
    ///    the right template under the wrong item would fail here even though (1)
    ///    passed.
    ///
    /// Measured at the first run (16 panels x 16 scopes x 3 sizes): **0
    /// disagreements**; 14,034 rows reproduced, 306 of them under a foreach.
    /// **564 rows matched no `render_plan` item, and every one sits on a
    /// layout-only container that `render_plan` omits because it has no chrome:**
    /// a container's `bind.visible` (colour x5, concepts x4, opacity x1) and a
    /// disclosure's `label` + `bind.collapsed` (brushes, swatches, under a
    /// foreach). None was "not laid out". That is why the plan carries a
    /// `containers` list: without it those rows would be dropped silently.
    #[test]
    fn stop2_bind_paths_and_layout_paths_name_the_same_node() {
        let ws = Workspace::load().expect("workspace");
        let panels = panel_ids(&ws);
        let scopes = scopes();
        assert!(!panels.is_empty() && scopes.len() > 1, "vacuous walk");

        let mut disagreements: Vec<String> = vec![];
        let mut joined = 0usize;
        let mut joined_in_foreach = 0usize;
        let mut unmatched: BTreeMap<String, usize> = BTreeMap::new();
        let mut per_panel: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();

        for pid in &panels {
            let spec = ws.panel(pid).unwrap();
            for (sname, ctx) in &scopes {
                let wt: BTreeMap<String, Value> = widget_tree(spec, ctx)
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| (r["path"].to_string(), r.clone()))
                    .collect();
                let rows = bind_values(spec, ctx);
                // A node whose visibility resolved false is not laid out, by the
                // layout pass's own law; neither are its descendants.
                let (_, hidden) = super::laid_out_node(spec, &rows);
                let folded = checks::folded(&rows);
                let rows = rows.as_array().unwrap();
                for (w, h) in SIZES {
                    let plan = render_plan(spec, w, h, ctx);
                    let layout: BTreeSet<String> = layout_panel(spec, w, h, ctx)
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|r| r["path"].to_string())
                        .collect();
                    let mut items: BTreeMap<String, (&Value, &Value)> = BTreeMap::new();
                    for it in plan.leaves.iter().chain(plan.chrome.iter()) {
                        let key = json!(it.path).to_string();
                        if items.insert(key.clone(), (&it.node, &it.ctx)).is_some() {
                            disagreements.push(format!("{pid} {sname} {w}x{h}: duplicate plan path {key}"));
                        }
                        match wt.get(&key) {
                            None => disagreements.push(format!(
                                "{pid} {sname} {w}x{h}: plan path {key} is not in widget_tree"
                            )),
                            Some(rec) => {
                                let t = it.node.get("type").cloned().unwrap_or(json!(""));
                                let id = it.node.get("id").cloned().unwrap_or(json!(""));
                                if rec["type"] != t
                                    || rec["id"] != id
                                    || rec["bind"] != sorted_keys(it.node.get("bind"))
                                {
                                    disagreements.push(format!(
                                        "{pid} {sname} {w}x{h}: path {key} names {t}/{id} in the plan and {}/{} in widget_tree",
                                        rec["type"], rec["id"]
                                    ));
                                }
                            }
                        }
                    }
                    let entry = per_panel.entry(pid.clone()).or_default();
                    for row in rows {
                        let key = row["path"].to_string();
                        match items.get(&key) {
                            Some((node, item_ctx)) => {
                                let again = bind_values(&json!({"content": node}), item_ctx);
                                let hit = again.as_array().unwrap().iter().find(|r| {
                                    r["path"] == json!([]) && r["key"] == row["key"]
                                });
                                let ok = hit.is_some_and(|r| {
                                    r["id"] == row["id"] && r["type"] == row["type"] && r["value"] == row["value"]
                                });
                                if ok {
                                    joined += 1;
                                    entry.0 += 1;
                                    if *item_ctx != ctx {
                                        joined_in_foreach += 1;
                                        entry.1 += 1;
                                    }
                                } else {
                                    disagreements.push(format!(
                                        "{pid} {sname} {w}x{h}: row {row} is not reproduced by the plan item at {key}: {hit:?}"
                                    ));
                                }
                            }
                            None => {
                                entry.2 += 1;
                                let p = super::path_of(&row["path"]);
                                let cause = if layout.contains(&key) {
                                    "laid out, omitted from the plan"
                                } else if hidden.iter().any(|h| p.starts_with(h)) || checks::in_a_fold(&p, &folded) {
                                    "hidden, not laid out"
                                } else {
                                    "not laid out"
                                };
                                let t = wt.get(&key).map(|r| r["type"].to_string()).unwrap_or_default();
                                *unmatched
                                    .entry(format!("{cause} | {pid} {key} {t} {}", row["key"]))
                                    .or_default() += 1;
                            }
                        }
                    }
                }
            }
        }

        println!("STOP2 panels={} scopes={} sizes={}", panels.len(), scopes.len(), SIZES.len());
        for (p, (j, f, u)) in &per_panel {
            println!("STOP2 panel {p}: joined={j} joined_in_foreach={f} unmatched={u}");
        }
        for (k, n) in &unmatched {
            println!("STOP2 unmatched x{n}: {k}");
        }
        println!(
            "STOP2 joined={joined} joined_in_foreach={joined_in_foreach} unmatched={} disagreements={}",
            unmatched.values().sum::<usize>(),
            disagreements.len()
        );
        for d in disagreements.iter().take(40) {
            println!("STOP2 DISAGREE {d}");
        }
        assert!(joined > 0 && joined_in_foreach > 0, "vacuous: nothing joined under a foreach");
        assert!(disagreements.is_empty(), "{} disagreements", disagreements.len());
        assert!(
            unmatched.keys().all(|k| k.starts_with("laid out, omitted") || k.starts_with("hidden,")),
            "a bound row is on a node the layout pass never placed: {unmatched:?}"
        );
    }

    /// ⭐ NO BOUND ROW IS DROPPED, AND NONE IS COUNTED TWICE. On every panel, in
    /// every scope, at every size: the plan's values number exactly the bind
    /// rows, `unjoined` is empty, every entry's `type`/`id` is what
    /// `widget_tree` records at its path, and a `containers` entry is a
    /// layout-only node that `render_plan` omitted and that carries a value.
    #[test]
    fn every_bound_row_is_joined_exactly_once_on_every_panel() {
        let ws = Workspace::load().expect("workspace");
        let panels = panel_ids(&ws);
        let (mut rows_total, mut containers_total, mut walks) = (0usize, 0usize, 0usize);
        let mut withheld_total = 0usize;
        for pid in &panels {
            let spec = ws.panel(pid).unwrap();
            for (sname, ctx) in &scopes() {
                let rows = bind_values(spec, ctx);
                let wt: BTreeMap<String, Value> = widget_tree(spec, ctx)
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| (r["path"].to_string(), r.clone()))
                    .collect();
                for (w, h) in SIZES {
                    let (plan, joined_from) = panel_plan(spec, w, h, ctx, ws.icons(), ws.actions());
                    let at = format!("{pid} {sname} {w}x{h}");
                    assert_eq!(joined_from, rows, "{at}: the plan must be joined from bind_values' rows");
                    let (values, n) = checks::plan_values(&plan);
                    // A row whose value is a template is WITHHELD, not carried;
                    // a row of a hidden node is not placed; every other row is
                    // carried exactly once.
                    let (pruned, shown_rows) = checks::shown(spec, &rows);
                    let mut want = checks::row_values(&shown_rows);
                    let before = want.len();
                    want.retain(|_, v| !v.contains("{{"));
                    let held: BTreeSet<String> = plan["withheld"].as_array().unwrap().iter()
                        .map(|w| format!("{}|{}", w["path"], w["key"].as_str().unwrap_or("")))
                        .collect();
                    for r in rows.as_array().unwrap() {
                        if r["value"].as_str().is_some_and(|v| v.contains("{{")) {
                            let k = format!("{}|{}", r["path"], r["key"].as_str().unwrap_or(""));
                            assert!(held.contains(&k), "{at}: templated row {k} is not withheld");
                            withheld_total += 1;
                        }
                    }
                    assert_eq!(n, want.len(), "{at}: values carried != bind rows ({before} rows)");
                    assert_eq!(values, want, "{at}: joined values differ from bind_values");
                    assert_eq!(plan["unjoined"], json!([]), "{at}: a bound row joined nothing");
                    let rp = render_plan(&pruned, w, h, ctx);
                    let rp_paths: BTreeSet<String> = rp
                        .leaves
                        .iter()
                        .chain(rp.chrome.iter())
                        .map(|l| json!(l.path).to_string())
                        .collect();
                    for list in checks::LISTS {
                        for e in plan[list].as_array().unwrap() {
                            let p = e["path"].to_string();
                            let rec = &wt[&p];
                            assert_eq!(e["type"], rec["type"], "{at}: {list} {p} type");
                            if rec["id"].as_str().is_some_and(|i| i.contains("{{")) {
                                assert_eq!(e["id"], "", "{at}: {list} {p} templated id crossed");
                                assert!(held.contains(&format!("{p}|id")), "{at}: {p} id not withheld");
                                withheld_total += 1;
                            } else {
                                assert_eq!(e["id"], rec["id"], "{at}: {list} {p} id");
                            }
                            if list == "containers" {
                                containers_total += 1;
                                assert!(!rp_paths.contains(&p), "{at}: container {p} is also a render_plan item");
                                assert!(
                                    !e["values"].as_object().unwrap().is_empty()
                                        || held.iter().any(|h| h.starts_with(&format!("{p}|"))),
                                    "{at}: container {p} carries no value and withholds none"
                                );
                            }
                        }
                    }
                    rows_total += n;
                    walks += 1;
                }
            }
        }
        assert!(walks > 0 && rows_total > 0, "vacuous: walks={walks} rows={rows_total}");
        assert!(containers_total > 0, "vacuous: no container ever carried a value");
        // The real workspace carries both withheld shapes (brushes' templated
        // tile id, concepts' templated background), so the branches above ran.
        assert!(withheld_total > 0, "vacuous: nothing was withheld on the real workspace");
    }

    /// The declared node with `id` anywhere under `v` (the partition oracle's
    /// own read of the spec).
    fn spec_node_by_id<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
        if v.get("id").and_then(Value::as_str) == Some(id) {
            return Some(v);
        }
        match v {
            Value::Object(m) => m.values().find_map(|c| spec_node_by_id(c, id)),
            Value::Array(a) => a.iter().find_map(|c| spec_node_by_id(c, id)),
            _ => None,
        }
    }

    /// ⭐ THE PARTITION, AGAINST A PREDICATE THAT DOES NOT COME FROM `render_plan`.
    ///
    /// Q1 takes its leaf and chrome lists FROM `render_plan`, so a defect in
    /// `render_plan`'s own partition moves the oracle with the subject. Mutation
    /// found exactly that: sending every chrome container to the omitted list
    /// survived every other arm, because the oracle's chrome list emptied too.
    /// Here the partition is re-derived from `widget_tree`'s records (type,
    /// style keys, bind keys) over `layout_panel`'s paths: a layout-only type
    /// with a border/background is chrome; any other type is a leaf; a
    /// layout-only type without chrome is a container exactly when it has a
    /// bound row.
    #[test]
    fn the_plan_partition_follows_an_independent_predicate() {
        const LAYOUT_ONLY: [&str; 6] = ["container", "row", "col", "grid", "panel", "disclosure"];
        let has = |keys: &Value, k: &str| keys.as_array().is_some_and(|a| a.iter().any(|x| x == k));
        let ws = Workspace::load().expect("workspace");
        let (mut chrome_total, mut leaves_total, mut containers_total) = (0usize, 0usize, 0usize);
        for pid in &panel_ids(&ws) {
            let spec = ws.panel(pid).unwrap();
            for (sname, ctx) in &scopes() {
                let wt: BTreeMap<String, Value> = widget_tree(spec, ctx)
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| (r["path"].to_string(), r.clone()))
                    .collect();
                let all_rows = bind_values(spec, ctx);
                let (pruned, _) = checks::shown(spec, &all_rows);
                let bound: BTreeSet<String> = all_rows
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| r["path"].to_string())
                    .collect();
                for (w, h) in SIZES {
                    let at = format!("{pid} {sname} {w}x{h}");
                    let (mut chrome, mut leaves, mut containers) = (vec![], vec![], vec![]);
                    for e in layout_panel(&pruned, w, h, ctx).as_array().unwrap() {
                        let p = e["path"].to_string();
                        let rec = &wt[&p];
                        let t = rec["type"].as_str().unwrap_or("");
                        // A `tree_view` DECLARING `foreach` + `do` is laid out
                        // as its expansion (item 38), read from the spec by id,
                        // not from `render_plan`.
                        let expanded_tree = t == "tree_view"
                            && rec["id"].as_str().and_then(|id| spec_node_by_id(spec, id))
                                .is_some_and(|n| n.get("foreach").is_some_and(Value::is_object)
                                    && n.get("do").is_some_and(|d| !d.is_null()));
                        if !LAYOUT_ONLY.contains(&t) && !expanded_tree {
                            leaves.push(p);
                        } else if ["border", "background", "bg"].iter().any(|k| has(&rec["style"], k))
                            || has(&rec["bind"], "background")
                        {
                            chrome.push(p);
                        } else if bound.contains(&p) {
                            containers.push(p);
                        }
                    }
                    let (plan, _) = panel_plan(spec, w, h, ctx, ws.icons(), ws.actions());
                    let paths = |list: &str| -> Vec<String> {
                        plan[list].as_array().unwrap().iter().map(|e| e["path"].to_string()).collect()
                    };
                    assert_eq!(paths("chrome"), chrome, "{at}: chrome");
                    assert_eq!(paths("leaves"), leaves, "{at}: leaves");
                    assert_eq!(paths("containers"), containers, "{at}: containers");
                    chrome_total += chrome.len();
                    leaves_total += leaves.len();
                    containers_total += containers.len();
                }
            }
        }
        assert!(
            chrome_total > 0 && leaves_total > 0 && containers_total > 0,
            "vacuous partition: chrome={chrome_total} leaves={leaves_total} containers={containers_total}"
        );
    }

    /// Row 281 (`at`, flask STATUS-flask 1017): the plan names each `foreach`
    /// repeat it expanded, so a shell resolves `at: [k]` as the entries under
    /// `path + [k]` without inferring which path component is an iteration.
    /// The scheme is pinned by the plan's OWN leaves: each iteration's `name`
    /// leaf sits under exactly `repeat.path + [k]`. A repeat whose rows are
    /// document elements says so (`elements`), since `at` is refused there; a
    /// hidden repeat is not listed, as its rows are not placed.
    #[test]
    fn the_plan_names_each_repeat_it_expands_with_its_row_count() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "text", "id": "head", "content": "x"},
            {"type": "col", "id": "list", "foreach": {"source": "items", "as": "it"},
             "do": {"type": "row", "children": [{"type": "text", "id": "name", "content": "{{it.name}}"}]}},
            {"type": "col", "id": "tree", "foreach": {"source": "els", "as": "e"},
             "do": {"type": "text", "id": "el", "content": "{{e.name}}"}},
            {"type": "col", "id": "gone", "visible": false, "foreach": {"source": "items", "as": "g"},
             "do": {"type": "text", "id": "g", "content": "{{g.name}}"}},
            // Hidden in one row and not in the other, by the box round it.
            {"type": "col", "id": "outer", "foreach": {"source": "items", "as": "o"}, "do": {"type": "col", "children": [
                {"type": "col", "bind": {"visible": "o.name == 'b'"}, "children": [
                    {"type": "col", "id": "inner", "foreach": {"source": "els", "as": "q"}, "do": {"type": "text", "content": "{{q.name}}"}}]}]}},
        ]}});
        let ctx = json!({"items": [{"name": "a"}, {"name": "b"}],
                         "els": [{"name": "p", "path": [0]}, {"name": "q", "path": [1]}, {"name": "r", "path": [1, 0]}]});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        assert_eq!(plan["repeats"], json!([
            {"path": [1], "id": "list", "rows": 2, "elements": false},
            {"path": [2], "id": "tree", "rows": 3, "elements": true},
            {"path": [4], "id": "outer", "rows": 2, "elements": false},
            {"path": [4, 1, 0, 0], "id": "inner", "rows": 3, "elements": true},
        ]), "{plan}");
        let names: Vec<Value> = plan["leaves"].as_array().unwrap().iter()
            .filter(|l| l["id"] == "name").map(|l| l["path"].clone()).collect();
        assert_eq!(names.len(), 2, "two iterations, two name leaves: {plan}");
        for (k, p) in names.iter().enumerate() {
            let p: Vec<i64> = p.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
            assert!(p.starts_with(&[1, k as i64]), "iteration {k}'s leaf {p:?} sits under repeat [1] + [{k}]");
        }
        // A plan that expands no repeat carries no key, so its bytes are those
        // it had before row 281 (the Windows e2e baselines pin `plan_sha`).
        let flat = json!({"content": {"type": "col", "children": [{"type": "text", "id": "head", "content": "x"}]}});
        let (plain, _) = panel_plan(&flat, 228, 0, &ctx, &Value::Null, &Value::Null);
        assert!(plain.get("repeats").is_none(), "no repeat, no key: {plain}");
        let (empty, _) = panel_plan(&panel, 228, 0, &json!({"items": [], "els": []}), &Value::Null, &Value::Null);
        assert_eq!(empty["repeats"], json!([
            {"path": [1], "id": "list", "rows": 0, "elements": false},
            {"path": [2], "id": "tree", "rows": 0, "elements": false},
            {"path": [4], "id": "outer", "rows": 0, "elements": false},
        ]), "an expanded repeat with no rows is still named, with rows 0: {empty}");
    }

    /// Ruling 1054 (D12's withholding half narrowed): a foreach widget's id
    /// template whose every reference is the ROW'S OWN loop variable resolves
    /// per row, and is no longer withheld.
    #[test]
    fn a_row_id_template_resolves_from_the_rows_own_variable() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "col", "id": "list", "foreach": {"source": "items", "as": "it"},
             "do": {"type": "button", "id": "b_{{it.k}}_{{it.n}}", "label": "x"}},
        ]}});
        let ctx = json!({"items": [{"k": "a", "n": 0}, {"k": "b", "n": 1}]});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let ids: Vec<&Value> = plan["leaves"].as_array().unwrap().iter().filter(|l| l["type"] == "button").map(|l| &l["id"]).collect();
        assert_eq!(ids, [&json!("b_a_0"), &json!("b_b_1")], "{plan}");
        assert!(!plan["withheld"].as_array().unwrap().iter().any(|w| w["key"] == "id"), "a resolved id is not withheld: {plan}");
    }

    /// Row 309a (flask STATUS 1075): a templated `summary` resolves by the SAME
    /// rule as a templated id (ruling 1054, `foreach::row_id`), so a Brushes
    /// tile's `{{brush.name}}` reaches the shell as the brush's name, on a leaf
    /// and on a container (a hit surface) alike. Anything else is still
    /// withheld and named.
    #[test]
    fn a_row_summary_template_resolves_by_the_row_id_rule() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "col", "id": "outer", "foreach": {"source": "libs", "as": "lib"},
             "do": {"type": "col", "id": "inner", "foreach": {"source": "lib.brushes", "as": "brush"},
                    // The real tile's shape (brushes.yaml `bp_tile_…`): a container
                    // with a bind and a click, so the plan emits it as a hit surface.
                    "do": {"type": "container", "id": "tile", "summary": "{{brush.name}}",
                           "bind": {"selected_in": "panel.selected_brushes"},
                           "behavior": [{"event": "click", "action": "noop"}],
                           "children": [
                        {"type": "button", "id": "own", "label": "x", "summary": "Use {{brush.name}}"},
                        {"type": "button", "id": "out", "label": "x", "summary": "{{lib.name}}: {{brush.name}}"},
                        {"type": "button", "id": "miss", "label": "x", "summary": "{{brush.nope}}"},
                    ]}}},
        ]}});
        let ctx = json!({"libs": [{"name": "L", "brushes": [{"name": "Basic"}]}]});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let summaries: Vec<Value> = plan["leaves"].as_array().unwrap().iter()
            .filter(|l| l["type"] == "button").map(|l| l["static"]["summary"].clone()).collect();
        assert_eq!(summaries, [json!("Use Basic"), Value::Null, Value::Null],
                   "the row's own resolves; an outer loop and a missing key do not: {plan}");
        let tile = ["chrome", "containers", "leaves"].iter()
            .flat_map(|l| plan[*l].as_array().into_iter().flatten())
            .find(|c| c["type"] == "container" && c["id"] == "tile")
            .unwrap_or_else(|| panic!("the tile is a hit surface: {plan}"));
        assert_eq!(tile["static"]["summary"], json!("Basic"), "a hit surface carries its row's summary: {plan}");
        let held = plan["withheld"].as_array().unwrap().iter().filter(|w| w["key"] == "summary").count();
        assert_eq!(held, 2, "each unresolved summary is still named: {plan}");
    }

    /// Ruling 1054 condition 1: any OTHER reference (state, an outer loop's
    /// variable, a missing key) is still withheld and named, as before.
    #[test]
    fn a_row_id_template_reading_anything_else_is_withheld() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "col", "id": "outer", "foreach": {"source": "groups", "as": "g"},
             "do": {"type": "col", "id": "inner", "foreach": {"source": "g.items", "as": "it"},
                    "do": {"type": "row", "children": [
                        {"type": "button", "id": "s_{{state.q}}", "label": "x"},
                        {"type": "button", "id": "o_{{g.k}}_{{it.k}}", "label": "x"},
                        {"type": "button", "id": "m_{{it.nope}}", "label": "x"},
                        {"type": "button", "id": "ok_{{it.k}}", "label": "x"},
                    ]}}},
        ]}});
        let ctx = json!({"state": {"q": "z"}, "groups": [{"k": "G", "items": [{"k": "a"}]}]});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let ids: Vec<String> = plan["leaves"].as_array().unwrap().iter().filter(|l| l["type"] == "button")
            .map(|l| l["id"].as_str().unwrap_or("?").to_string()).collect();
        assert_eq!(ids, ["", "", "", "ok_a"], "state, an outer loop and a missing key are withheld; the row's own resolves: {plan}");
        let held = plan["withheld"].as_array().unwrap().iter().filter(|w| w["key"] == "id").count();
        assert_eq!(held, 3, "each withheld id is named: {plan}");
    }

    /// Ruling 1054 condition 3: no two entries in one plan carry the same
    /// resolved id. A duplicate (two rows templating the same string, or a static
    /// id equal to a resolved one) is withheld from BOTH and named.
    #[test]
    fn a_resolved_id_is_never_sent_twice() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "button", "id": "d_x", "label": "static"},
            {"type": "col", "id": "list", "foreach": {"source": "items", "as": "it"},
             "do": {"type": "button", "id": "d_{{it.k}}", "label": "x"}},
        ]}});
        let ctx = json!({"items": [{"k": "x"}, {"k": "y"}, {"k": "y"}]});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let ids: Vec<String> = plan["leaves"].as_array().unwrap().iter().filter(|l| l["type"] == "button")
            .map(|l| l["id"].as_str().unwrap_or("?").to_string()).collect();
        assert_eq!(ids, ["", "", "", ""], "d_x (static and resolved) and d_y (twice) are each withheld from every carrier: {plan}");
        let held = plan["withheld"].as_array().unwrap().iter().filter(|w| w["key"] == "id").count();
        assert_eq!(held, 4, "every withheld carrier is named: {plan}");
    }

    /// Ruling 1054 condition 3's POPULATION (row 302): the rule withholds a
    /// collision a RESOLVED id takes part in. Two STATIC carriers of one id,
    /// with no resolution among them, are not its subject, and keep their ids
    /// exactly as before the ruling. The shipped-panel arm
    /// `every_bound_row_is_joined_exactly_once_on_every_panel` also reds when
    /// this breaks (a foreach template's static `ap_number` repeats per row);
    /// this arm names the law on a synthetic panel.
    #[test]
    fn two_static_carriers_of_one_id_are_not_condition_3s() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "button", "id": "s_x", "label": "one"},
            {"type": "button", "id": "s_x", "label": "two"},
            {"type": "col", "id": "list", "foreach": {"source": "items", "as": "it"},
             "do": {"type": "button", "id": "r_{{it.k}}", "label": "x"}},
        ]}});
        let ctx = json!({"items": [{"k": "a"}]});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let ids: Vec<String> = plan["leaves"].as_array().unwrap().iter().filter(|l| l["type"] == "button")
            .map(|l| l["id"].as_str().unwrap_or("?").to_string()).collect();
        assert_eq!(ids, ["s_x", "s_x", "r_a"], "{plan}");
        assert!(!plan["withheld"].as_array().unwrap().iter().any(|w| w["key"] == "id"), "nothing withheld: {plan}");
    }

    /// A bound widget the layout pass never places (a static `visible: false`)
    /// is REPORTED in `unjoined` by path and key, never dropped. No panel in the
    /// workspace has one today (the stop-2 measurement), so this is synthetic.
    #[test]
    fn a_bound_row_with_no_laid_out_node_is_reported_unjoined() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "text", "id": "shown", "content": "{{panel.a}}"},
            {"type": "text", "id": "hidden", "visible": false, "bind": {"value": "panel.a"}},
        ]}});
        let ctx = json!({"panel": {"a": "x"}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        assert_eq!(
            plan["unjoined"],
            json!([{"path": [1], "key": "bind.value"}]),
            "{plan}"
        );
        // The control: the visible sibling IS joined, so the report is about
        // the hidden node rather than a join that joined nothing.
        assert_eq!(plan["leaves"][0]["values"], json!({"content": "x"}), "{plan}");
    }

    /// Q1's negative control: shift ONE leaf's path onto a neighbour that the
    /// layout pass also placed (so an existence-only check would pass) and the
    /// oracle must fail, naming that path.
    #[test]
    fn q1_oracle_fails_on_a_shifted_leaf_path_and_names_it() {
        let ws = Workspace::load().expect("workspace");
        let spec = ws.panel("align_panel_content").expect("align");
        let ctx = engine_scope();
        let (plan, _) = panel_plan(spec, 228, 0, &ctx, ws.icons(), ws.actions());
        let layout = layout_panel(spec, 228, 0, &ctx);
        let rp = render_plan(spec, 228, 0, &ctx);
        let n = checks::plan_matches_layout(&plan, &layout, &rp).expect("the unmutated plan passes");
        assert!(n > 0, "vacuous: no rect compared");

        let lay: BTreeMap<String, String> = layout
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["path"].to_string(), e["rect"].to_string()))
            .collect();
        let leaves = plan["leaves"].as_array().unwrap();
        let (k, shifted) = leaves
            .iter()
            .enumerate()
            .find_map(|(k, e)| {
                let mut p: Vec<i64> =
                    e["path"].as_array()?.iter().filter_map(Value::as_i64).collect();
                *p.last_mut()? += 1;
                let key = json!(p).to_string();
                (lay.get(&key).is_some_and(|r| *r != e["rect"].to_string())).then_some((k, p))
            })
            .expect("a leaf whose shifted path is laid out with a different rect");
        let mut bad = plan.clone();
        bad["leaves"][k]["path"] = json!(shifted);
        let err = checks::plan_matches_layout(&bad, &layout, &rp).expect_err("a shifted path must fail");
        assert!(err.contains(&json!(shifted).to_string()), "the failure must name {shifted:?}: {err}");
    }

    /// Q2's negative controls, one per forbidden thing, each planted alone into a
    /// copy of a real plan, so each clause is shown to fire by itself.
    #[test]
    fn q2_oracle_fails_on_each_planted_interpretable() {
        let ws = Workspace::load().expect("workspace");
        let spec = ws.panel("color_panel_content").expect("color");
        let (plan, _) = panel_plan(spec, 228, 0, &engine_scope(), ws.icons(), ws.actions());
        let clean = serde_json::to_string(&plan).unwrap();
        checks::nothing_interpretable(&clean).expect("the unmutated plan passes");
        assert!(plan["leaves"].as_array().is_some_and(|a| !a.is_empty()), "vacuous plan: {clean}");

        let raw_node = spec["content"].clone();
        for key in checks::FORBIDDEN_KEYS {
            let mut bad = plan.clone();
            bad["leaves"][0][key] = raw_node.clone();
            let err = checks::nothing_interpretable(&serde_json::to_string(&bad).unwrap())
                .expect_err("a planted key must fail");
            assert!(err.contains(&format!("{key:?}")), "must name {key:?}: {err}");
        }
        let mut bad = plan.clone();
        bad["leaves"][0]["values"]["planted"] = json!("{{panel.hex}}");
        let err = checks::nothing_interpretable(&serde_json::to_string(&bad).unwrap())
            .expect_err("a planted expression must fail");
        assert!(err.contains("`{{`"), "must name the braces: {err}");
    }

    /// **Q3, the pure half, on the S-C pin's own scope** (the one
    /// `cross_language_test::bind_values_separates_equal_length_hex_*` builds).
    /// At `664040` the plan's values ARE `bind_values`' rows; at `664141`
    /// exactly one value moves, and it is the row that pin names.
    #[test]
    fn q3_plan_values_at_the_sc_seed_equal_bind_values_and_move_in_the_pinned_row() {
        let ws = Workspace::load().expect("workspace");
        let spec = ws.panel("color_panel_content").expect("color");
        let ctx_of = |hex: &str| {
            json!({
                "state": {"fill_color": "#664040", "fill_on_top": true},
                "panel": {"mode": "hsb", "hex": hex},
            })
        };
        let (a, b) = (ctx_of("664040"), ctx_of("664141"));
        let (plan_a, _) = panel_plan(spec, 228, 600, &a, ws.icons(), ws.actions());
        let (plan_b, _) = panel_plan(spec, 228, 600, &b, ws.icons(), ws.actions());

        let (va, na) = checks::plan_values(&plan_a);
        let want = checks::row_values(&checks::shown(spec, &bind_values(spec, &a)).1);
        assert!(na > 0, "vacuous: no value joined");
        assert_eq!(na, want.len(), "every row joined exactly once");
        assert_eq!(va, want, "the plan's values are bind_values' rows");

        let (vb, _) = checks::plan_values(&plan_b);
        let moved: Vec<(&String, &String, Option<&String>)> = va
            .iter()
            .filter(|(k, v)| vb.get(*k) != Some(*v))
            .map(|(k, v)| (k, v, vb.get(k)))
            .collect();
        assert_eq!(moved.len(), 1, "exactly one value moves: {moved:?}");
        let (k, before, after) = moved[0];
        assert!(k.ends_with("|bind.value"), "{k}");
        assert_eq!((before.as_str(), after.map(String::as_str)), ("664040", Some("664141")));
        let path = k.split('|').next().unwrap();
        let entry = checks::LISTS
            .iter()
            .flat_map(|l| plan_a[*l].as_array().unwrap().iter())
            .find(|e| e["path"].to_string() == path)
            .expect("the moved value's entry");
        assert_eq!(entry["id"], "cp_hex", "the moved row is the pin's row");

        // The rects are blind to the equal-length change, as the pin says.
        for list in checks::LISTS {
            let rects = |p: &Value| -> Vec<String> {
                p[list].as_array().unwrap().iter().map(|e| e["rect"].to_string()).collect()
            };
            assert_eq!(rects(&plan_a), rects(&plan_b), "{list} rects moved");
        }
    }

    // -----------------------------------------------------------------------
    // W2-5a -- WHAT A PERSON READS. RED FIRST: written against a plan that
    // carried no display text at all (the dump that found it: 22 align leaves,
    // three `text` leaves with `values: {}`, no icon name and no summary on any
    // of the 17 buttons).
    // -----------------------------------------------------------------------

    /// Every node in a spec, depth-first, with its type (an independent walk:
    /// the counts below do not come from the plan).
    fn count_types(node: &Value, out: &mut BTreeMap<String, usize>) {
        if let Some(t) = node.get("type").and_then(Value::as_str) {
            *out.entry(t.to_string()).or_default() += 1;
        }
        for k in ["children", "do"] {
            match node.get(k) {
                Some(Value::Array(a)) => a.iter().for_each(|c| count_types(c, out)),
                Some(c @ Value::Object(_)) => count_types(c, out),
                _ => {}
            }
        }
    }

    /// ⭐ THE ALIGN PLAN CARRIES WHAT A PERSON READS. Every `text` leaf carries
    /// its literal `content`, every `icon_button` its `summary` and `icon`, and
    /// the plan carries each named icon's workspace definition verbatim.
    #[test]
    fn the_align_plan_carries_its_display_text_and_its_icons() {
        let ws = Workspace::load().expect("workspace");
        let spec = ws.panel("align_panel_content").expect("align");
        let (plan, _) = panel_plan(spec, 228, 0, &engine_scope(), ws.icons(), ws.actions());
        let leaves = plan["leaves"].as_array().expect("leaves");
        // The artifact's own first leaf, as the dump printed it.
        assert_eq!(leaves[0]["static"], json!({"content": "Align Objects:"}), "{}", leaves[0]);

        let mut want = BTreeMap::new();
        count_types(&spec["content"], &mut want);
        let (mut texts, mut buttons) = (0usize, 0usize);
        let mut named = BTreeSet::new();
        for e in leaves {
            let node = checks::node_at(spec, &e["path"]).expect("a plan path names a spec node");
            match e["type"].as_str() {
                Some("text") => {
                    texts += 1;
                    let c = node["content"].as_str().expect("a literal content");
                    assert!(!c.is_empty(), "{e}");
                    assert_eq!(e["static"], json!({"content": c}), "{e}");
                }
                Some("icon_button") => {
                    buttons += 1;
                    let name = node["icon"].as_str().expect("an icon name");
                    assert_eq!(
                        e["static"],
                        json!({"icon": name, "summary": node["summary"]}),
                        "{e}"
                    );
                    let def = &ws.icons()[name];
                    assert_eq!(
                        plan["icons"][name],
                        json!({"viewbox": def["viewbox"], "svg": def["svg"]}),
                        "{name}"
                    );
                    named.insert(name.to_string());
                }
                _ => {}
            }
        }
        assert!(texts > 0 && buttons > 0, "vacuous: texts={texts} buttons={buttons}");
        assert_eq!(Some(&texts), want.get("text"), "every text node is a leaf: {want:?}");
        assert_eq!(Some(&buttons), want.get("icon_button"), "every button is a leaf: {want:?}");
        let keys: BTreeSet<String> =
            plan["icons"].as_object().expect("icons map").keys().cloned().collect();
        assert_eq!(keys, named, "the map holds exactly the icons the plan names");
        assert_eq!(plan["icons_missing"], json!([]), "{plan}");
        assert_eq!(plan["withheld"], json!([]), "{plan}");
    }

    /// The allow-list, in both directions, on one synthetic node: every listed
    /// literal crosses, and an expression, a prose field, a style value and a
    /// templated string do not. A templated `summary` is WITHHELD by path and key
    /// (bind_values resolves only `content`/`label`); a templated `content` is a
    /// value, not static and not withheld.
    #[test]
    fn static_carries_only_allowlisted_literals_and_withholds_a_templated_one() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "icon_button", "id": "b", "icon": "zz_icon", "summary": "Hint {{panel.a}}",
             "description": "prose", "enabled_when": "panel.a", "disabled": "panel.a",
             "label": "Go", "unit": "pt", "placeholder": "type",
             "style": {"size": 20}},
            {"type": "text", "id": "t", "content": "{{panel.a}}"},
            {"type": "icon", "id": "i", "name": "zz_icon"},
        ]}});
        let icons = json!({"zz_icon": {"viewbox": "0 0 1 1", "svg": "<rect/>", "extra": "x"}});
        let ctx = json!({"panel": {"a": "x"}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &icons, &Value::Null);
        let l = &plan["leaves"];
        assert_eq!(
            l[0]["static"],
            json!({"icon": "zz_icon", "label": "Go", "unit": "pt", "placeholder": "type"}),
            "{plan}"
        );
        assert_eq!(l[1]["static"], json!({}), "{plan}");
        assert_eq!(l[1]["values"], json!({"content": "x"}), "{plan}");
        assert_eq!(l[2]["static"], json!({"name": "zz_icon"}), "{plan}");
        assert_eq!(plan["withheld"], json!([{"path": [0], "key": "summary"}]), "{plan}");
        assert_eq!(
            plan["icons"],
            json!({"zz_icon": {"viewbox": "0 0 1 1", "svg": "<rect/>"}}),
            "only the two fields a shell draws from"
        );
        checks::nothing_interpretable(&serde_json::to_string(&plan).unwrap())
            .expect("nothing interpretable crossed");
    }

    /// ⛔ A TEMPLATED `id` NEVER CROSSES RAW. Found by the every-scope arm below
    /// on the real workspace: under a corpus scope, brushes' foreach tiles
    /// (`bp_tile_{{lib.id}}_{{brush.slug}}`) put a raw template in the plan's
    /// `id`, which the engine-scope Q2 arm could not see (the engine's foreach
    /// sources are empty). No port resolves an id (the web renderer uses it
    /// raw), and a foreach widget is not addressable by id (D12), so the id is
    /// sent empty and named in `withheld`.
    #[test]
    fn a_templated_id_is_withheld_not_sent_raw() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "text", "id": "t_{{panel.a}}", "content": "hi"},
            {"type": "text", "id": "plain", "content": "hi"},
        ]}});
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({"panel": {"a": "x"}}), &Value::Null, &Value::Null);
        assert_eq!(plan["leaves"][0]["id"], "", "{plan}");
        assert_eq!(plan["withheld"], json!([{"path": [0], "key": "id"}]), "{plan}");
        // The control: a literal id crosses as itself.
        assert_eq!(plan["leaves"][1]["id"], "plain", "{plan}");
        checks::nothing_interpretable(&serde_json::to_string(&plan).unwrap())
            .expect("nothing interpretable crossed");
    }

    /// A box that frames a group says its edge in the appearance's own colour.
    #[test]
    fn a_box_says_the_edge_that_it_declares() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "container", "style": {"border": "1px solid {{theme.colors.border}}", "background": "#102030"},
             "children": [{"type": "text", "content": "x"}]},
            {"type": "container", "style": {"padding": 2}, "children": [{"type": "text", "content": "x"}]},
        ]}});
        let ctx = json!({"theme": {"colors": {"border": "#555555"}}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        assert_eq!(plan["chrome"][0]["display"], json!({"border": "1px solid #555555", "background": "#102030"}), "{plan}");
        // A colour that is not known here is not sent as its template.
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({}), &Value::Null, &Value::Null);
        assert!(!plan["chrome"][0]["display"].to_string().contains("{{"), "{plan}");
    }

    /// ⛔ A VALUE THAT RESOLVES TO A TEMPLATE NEVER CROSSES RAW EITHER. Found
    /// the same way: concepts' rows carry `bind.background` =
    /// `{{theme.colors.selection}}` under a corpus scope, a binding whose
    /// RESULT is a template the web renderer interpolates a second time. The
    /// plan withholds the value by path and key, and keeps the entry.
    #[test]
    fn a_value_that_resolves_to_a_template_is_withheld() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "container", "style": {"border": "1px"}, "bind": {"background": "panel.bg"},
             "children": [{"type": "text", "content": "x"}]},
            {"type": "text", "id": "v", "content": "x", "bind": {"value": "panel.plain"}},
        ]}});
        let ctx = json!({"panel": {"bg": "{{theme.colors.selection}}", "plain": "ok"}});
        let (plan, rows) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        assert!(rows.to_string().contains("{{theme"), "the fixture must reproduce the row: {rows}");
        assert_eq!(plan["chrome"][0]["path"], json!([0]), "{plan}");
        assert_eq!(plan["chrome"][0]["values"], json!({}), "{plan}");
        assert_eq!(plan["withheld"], json!([{"path": [0], "key": "bind.background"}]), "{plan}");
        // The control: a plain value on a sibling crosses.
        assert_eq!(plan["leaves"][1]["values"], json!({"bind.value": "ok"}), "{plan}");
        checks::nothing_interpretable(&serde_json::to_string(&plan).unwrap())
            .expect("nothing interpretable crossed");
    }

    /// Four shapes the real workspace does not carry today, each found by a
    /// surviving mutant (W2-5a round 2):
    /// * a value whose template is MID-string (M17: a `starts_with` test passed
    ///   every real row, because concepts' value begins with the braces);
    /// * a layout-only container whose ONLY bound row is withheld (M18: its
    ///   entry must stay listed, or the shell never learns the visibility it
    ///   cannot know);
    /// * a chrome entry that names an icon (M21: icons were collected from
    ///   leaves alone, and nothing noticed);
    /// * an empty icon name (M22: it would be listed as a missing icon named "").
    #[test]
    fn withheld_and_icons_hold_for_shapes_the_workspace_lacks_today() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "text", "id": "mid", "content": "x", "bind": {"value": "panel.mid"}},
            {"type": "container", "id": "veiled", "bind": {"visible": "panel.veil"},
             "children": [{"type": "text", "content": "inside"}]},
            {"type": "container", "id": "framed", "style": {"border": "1px"}, "icon": "zz_chrome",
             "children": [{"type": "text", "content": "framed"}]},
            {"type": "icon_button", "id": "blank", "icon": "", "summary": "s"},
        ]}});
        let icons = json!({"zz_chrome": {"viewbox": "0 0 1 1", "svg": "<c/>"}});
        let ctx = json!({"panel": {"mid": "pre {{theme.x}}", "veil": "{{theme.y}}"}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &icons, &Value::Null);
        assert_eq!(plan["leaves"][0]["values"], json!({}), "{plan}");
        let containers = plan["containers"].as_array().expect("containers");
        assert!(
            containers.iter().any(|c| c["path"] == json!([1]) && c["values"] == json!({})),
            "the veiled container must stay listed with its value withheld: {plan}"
        );
        let held: BTreeSet<String> = plan["withheld"].as_array().unwrap().iter()
            .map(|w| format!("{}|{}", w["path"], w["key"].as_str().unwrap()))
            .collect();
        assert!(held.contains("[0]|bind.value"), "mid-string template not withheld: {plan}");
        assert!(held.contains("[1]|bind.visible"), "container value not withheld: {plan}");
        assert_eq!(plan["chrome"][0]["static"], json!({"icon": "zz_chrome"}), "{plan}");
        assert_eq!(plan["icons"], json!({"zz_chrome": {"viewbox": "0 0 1 1", "svg": "<c/>"}}), "{plan}");
        // An EMPTY icon name names nothing (M22): not an icon, not a missing one.
        assert_eq!(plan["icons_missing"], json!([]), "{plan}");
        checks::nothing_interpretable(&serde_json::to_string(&plan).unwrap())
            .expect("nothing interpretable crossed");
    }

    /// An icon the workspace does not define is NAMED, never dropped; a bound
    /// icon is resolved from the row that names it; `name` is an icon only on
    /// an `icon` node.
    #[test]
    fn an_undefined_icon_is_named_missing_and_a_bound_icon_is_resolved() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "icon_button", "id": "gone", "icon": "zz_nowhere", "summary": "s"},
            {"type": "icon_button", "id": "gone_again", "icon": "zz_nowhere", "summary": "s"},
            {"type": "icon_button", "id": "bound", "icon": "zz_static", "summary": "s",
             "bind": {"icon": "panel.which"}},
            {"type": "text_input", "id": "n", "name": "zz_not_an_icon", "placeholder": "p"},
        ]}});
        let def = |v: &str| json!({"viewbox": v, "svg": "<g/>"});
        let icons = json!({"zz_static": def("0 0 1 1"), "zz_bound": def("0 0 2 2"),
                           "zz_not_an_icon": def("0 0 3 3")});
        let ctx = json!({"panel": {"which": "zz_bound"}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &icons, &Value::Null);
        // Named by two buttons, listed ONCE (mutation M11 survived without the
        // second button).
        assert_eq!(plan["icons_missing"], json!(["zz_nowhere"]), "{plan}");
        assert_eq!(
            plan["icons"],
            json!({"zz_static": def("0 0 1 1"), "zz_bound": def("0 0 2 2")}),
            "{plan}"
        );
        // The control: the bound row is what named `zz_bound`.
        assert_eq!(plan["leaves"][2]["values"]["bind.icon"], json!("zz_bound"), "{plan}");
    }

    /// ⭐ ON EVERY PANEL, IN EVERY SCOPE, AT EVERY SIZE: every static entry is
    /// an allow-listed key whose value is the spec node's own literal; every
    /// allow-listed literal on a placed node is carried (none dropped); every
    /// named icon is in `icons` or `icons_missing`, never both; and nothing
    /// interpretable crossed.
    #[test]
    fn static_and_icons_are_complete_and_exact_on_every_panel() {
        let ws = Workspace::load().expect("workspace");
        let defs = ws.icons().as_object().expect("icons map");
        let (mut carried, mut icons_seen) = (0usize, 0usize);
        let mut missing_seen = BTreeSet::new();
        // ⛔ ITS OWN counter, NOT `carried`: the existing floor is satisfied by the
        // STATIC keys alone, so folding flags into it would give the new
        // assertions no anti-vacuity floor at all — they could carry ZERO and
        // the arm would still read green.
        let mut flags_carried = 0usize;
        let mut numbers_carried = 0usize;
        let mut sizes_carried = 0usize;
        for pid in panel_ids(&ws) {
            let spec = ws.panel(&pid).unwrap();
            for (sname, ctx) in scopes() {
                for (w, h) in SIZES {
                    let at = format!("{pid} {sname} {w}x{h}");
                    let (plan, _) = panel_plan(spec, w, h, &ctx, ws.icons(), ws.actions());
                    checks::nothing_interpretable(&serde_json::to_string(&plan).unwrap())
                        .unwrap_or_else(|err| panic!("{at}: {err}"));
                    let mut named = BTreeSet::new();
                    for list in checks::LISTS {
                        for e in plan[list].as_array().unwrap() {
                            let node = checks::node_at(spec, &e["path"])
                                .unwrap_or_else(|| panic!("{at}: {} names no node", e["path"]));
                            let st = e["static"].as_object()
                                .unwrap_or_else(|| panic!("{at}: no static map on {e}"));
                            for (k, v) in st {
                                assert!(super::STATIC_KEYS.contains(&k.as_str()), "{at}: {k} crossed");
                                match node.get(k).and_then(Value::as_str) {
                                    // Row 309a: a templated summary crosses RESOLVED (the
                                    // id's row rule), so it is the template's literal parts
                                    // filled in, never the template, and no other key does.
                                    Some(t) if t.contains("{{") => {
                                        assert_eq!(k, "summary", "{at}: only a summary crosses resolved, not {k}");
                                        let s = v.as_str().unwrap_or("");
                                        assert!(!s.contains("{{") && crate::panel_behavior::template_matches(t, s),
                                                "{at}: {s:?} is not a resolution of {t:?}");
                                    }
                                    _ => assert_eq!(Some(v), node.get(k), "{at}: {k} is not the node's own"),
                                }
                                carried += 1;
                            }
                            for k in super::STATIC_KEYS {
                                if let Some(s) = node.get(k).and_then(Value::as_str) {
                                    if !s.contains("{{") {
                                        assert!(st.contains_key(k), "{at}: literal {k} dropped from {e}");
                                    }
                                }
                            }
                            // ⛔ THE SAME THREE ASSERTIONS FOR `flags`, because a
                            // second channel to the shell is a second hole unless
                            // it is guarded exactly as the first one is: nothing
                            // crosses that is not allow-listed, every value is the
                            // node's OWN, and nothing allow-listed is dropped.
                            let fl = e["flags"].as_object()
                                .unwrap_or_else(|| panic!("{at}: no flags map on {e}"));
                            for (k, v) in fl {
                                assert!(super::FLAG_KEYS.contains(&k.as_str()),
                                        "{at}: flag {k} crossed");
                                assert_eq!(Some(v), node.get(k),
                                           "{at}: flag {k} is not the node's own");
                                flags_carried += 1;
                            }
                            for k in super::FLAG_KEYS {
                                if node.get(k).and_then(Value::as_bool).is_some() {
                                    assert!(fl.contains_key(k),
                                            "{at}: literal flag {k} dropped from {e}");
                                }
                            }
                            // And the same three for `numbers` (fork A).
                            let nu = e["numbers"].as_object()
                                .unwrap_or_else(|| panic!("{at}: no numbers map on {e}"));
                            let size = node.get("style").and_then(|s| s.get("font_size")).filter(|v| v.is_number());
                            assert_eq!(nu.get("font_size"), size, "{at}: the size of its words, from {e}");
                            sizes_carried += usize::from(size.is_some());
                            for (k, v) in nu.iter().filter(|(k, _)| *k != "font_size") {
                                assert!(super::NUMBER_KEYS.contains(&k.as_str()),
                                        "{at}: number {k} crossed");
                                assert_eq!(Some(v), node.get(k),
                                           "{at}: number {k} is not the node's own");
                                numbers_carried += 1;
                            }
                            for k in super::NUMBER_KEYS {
                                if node.get(k).is_some_and(Value::is_number) {
                                    assert!(nu.contains_key(k),
                                            "{at}: literal number {k} dropped from {e}");
                                }
                            }
                            if let Some(n) = st.get("icon").and_then(Value::as_str) {
                                named.insert(n.to_string());
                            }
                            if e["type"] == "icon" {
                                if let Some(n) = st.get("name").and_then(Value::as_str) {
                                    named.insert(n.to_string());
                                }
                            }
                            if let Some(n) = e["values"]["bind.icon"].as_str() {
                                named.insert(n.to_string());
                            }
                        }
                    }
                    let icons = plan["icons"].as_object().unwrap();
                    let missing: BTreeSet<String> = plan["icons_missing"].as_array().unwrap()
                        .iter().map(|v| v.as_str().unwrap().to_string()).collect();
                    for n in &named {
                        match (icons.get(n), missing.contains(n)) {
                            (Some(d), false) => {
                                assert_eq!(d["svg"], defs[n]["svg"], "{at}: {n}");
                                assert_eq!(d["viewbox"], defs[n]["viewbox"], "{at}: {n}");
                                icons_seen += 1;
                            }
                            (None, true) => {
                                assert!(!defs.contains_key(n), "{at}: {n} is defined");
                                missing_seen.insert(n.clone());
                            }
                            other => panic!("{at}: {n} is {other:?}"),
                        }
                    }
                    assert_eq!(icons.len() + missing.len(), named.len(), "{at}: an unnamed icon crossed");
                }
            }
        }
        assert!(carried > 0 && icons_seen > 0, "vacuous: carried={carried} icons={icons_seen}");
        // ⛔ No panel names an icon the workspace does not define. A shell
        // keeps an undefined icon's `summary` as a text face in an icon-sized
        // button, so the person reads "Lin…" (flask §496: seven Gradient
        // buttons). The missing branch itself is witnessed by the synthetic
        // `zz_nowhere` arm above, so this real-workspace walk needs none.
        assert!(missing_seen.is_empty(), "panels name undefined icons: {missing_seen:?}");
        assert!(numbers_carried > 0,
            "vacuous: not one NUMBER_KEYS number was carried, so the number \
             assertions above never ran");
        assert!(sizes_carried >= 60, "only {sizes_carried} labels carried the size of their words");
        assert!(flags_carried > 0,
            "vacuous: not one FLAG_KEYS bool was carried, so the flag assertions \
             above never ran — the panels walked here have no `nullable`/`hollow` \
             node, or `flags_of` stopped emitting");
    }

    /// W2b-2: the list is sorted by content id, whatever order the map
    /// iterates in, and each row carries exactly `id`, `keys` and `summary`.
    ///
    /// ⚠️ A `serde_json::Map` built without `preserve_order` iterates sorted
    /// already, so the input order below may not reach the function. The
    /// explicit sort is what makes the order independent of that feature, and
    /// the mutant that drops it is recorded as surviving in this build if it
    /// does.
    #[test]
    fn panel_list_rows_are_sorted_by_id_with_the_literal_summary() {
        let panels = json!({
            "b_panel_content": {"summary": "Bee", "content": {}},
            "a_panel_content": {"summary": "Ay"},
            "c_panel_content": {"summary": "Sea"},
        });
        assert_eq!(
            super::panel_list(&panels),
            json!([
                {"id": "a_panel_content", "keys": false, "summary": "Ay"},
                {"id": "b_panel_content", "keys": false, "summary": "Bee"},
                {"id": "c_panel_content", "keys": false, "summary": "Sea"},
            ])
        );
    }

    /// Row 746: `keys` says whether the panel binds a key of its own, at its top
    /// (Artboards) or on an element (Layers' tree). An empty list binds none,
    /// and a widget that is only CALLED `keyboard` is no list of keys.
    #[test]
    fn panel_list_says_which_panels_bind_keys_of_their_own() {
        let row = json!([{"key": "F2", "action": "rename"}]);
        let panels = json!({
            "top_panel_content": {"summary": "T", "keyboard": row},
            "deep_panel_content": {"content": {"children": [{"type": "text"}, {"type": "tree_view", "keyboard": row}]}},
            "empty_panel_content": {"keyboard": []},
            "word_panel_content": {"content": {"id": "keyboard", "keyboard": "yes"}},
            "none_panel_content": {"content": {"children": [{"type": "text"}]}},
        });
        let got = super::panel_list(&panels);
        let keyed: Vec<&str> = got.as_array().expect("an array").iter()
            .filter(|r| r["keys"].as_bool().expect("a yes or a no"))
            .map(|r| r["id"].as_str().expect("a string id"))
            .collect();
        assert_eq!(keyed, ["deep_panel_content", "top_panel_content"], "{got}");
    }

    /// W2b-2: a summary the shell cannot show as written is `null`, never
    /// raw: a template (the plan's rule for a templated display string), a
    /// non-string, and an absent key. The row itself is still listed, since
    /// the panel still opens.
    #[test]
    fn panel_list_sends_null_for_a_summary_it_will_not_send_raw() {
        let panels = json!({
            "t_panel_content": {"summary": "Hi {{panel.name}}"},
            "n_panel_content": {"summary": 7},
            "x_panel_content": {},
            "ok_panel_content": {"summary": "Fine"},
        });
        let got = super::panel_list(&panels);
        let by_id: BTreeMap<String, Value> = got
            .as_array()
            .expect("an array")
            .iter()
            .map(|r| (r["id"].as_str().expect("a string id").to_string(), r["summary"].clone()))
            .collect();
        assert_eq!(by_id.len(), 4, "every panel is listed: {got}");
        assert_eq!(by_id["t_panel_content"], Value::Null, "{got}");
        assert_eq!(by_id["n_panel_content"], Value::Null, "{got}");
        assert_eq!(by_id["x_panel_content"], Value::Null, "{got}");
        // The control: the same function sends a literal summary as written, so
        // the three nulls above are the rule and not a function that sends none.
        assert_eq!(by_id["ok_panel_content"], json!("Fine"), "{got}");
        assert!(!got.to_string().contains("{{"), "a template crossed: {got}");
    }

    /// W2b-2: anything but a map of panels is an empty list, not a panic.
    #[test]
    fn panel_list_of_a_non_map_is_empty() {
        assert_eq!(super::panel_list(&Value::Null), json!([]));
        assert_eq!(super::panel_list(&json!(["a_panel_content"])), json!([]));
    }

    // ───────────────────────────────────────────────────────────────────
    // W2b-9: the `display` channel — a value the SHELL must not compute.
    //
    // Every port formats a length at its VIEW layer (Rust `renderer.rs`,
    // Swift `YamlPanelBodyView`, the reference's `format_length`), and all
    // three of those views sit INSIDE the interpreter. The WinUI shell is
    // the first view that does not, so it is the first one that cannot
    // format — and `bind_values` says of itself that it "adds no new
    // number-formatting". Without this channel the shell shows `12` where
    // every other port shows `12 pt`.
    // ───────────────────────────────────────────────────────────────────

    /// A scope that puts a REAL number under every `length_input` this test
    /// drives. The engine's default slice resolves every one of them to the
    /// empty string (no selection), so an oracle run against it compares
    /// `""` to `""` twelve times and passes having measured nothing.
    fn loaded_stroke_ctx() -> Value {
        json!({"panel": {"weight": 12.0, "dash_1": 4.5, "gap_1": 2.0}})
    }

    /// THE ORACLE, and its two sides are derived by DIFFERENT ROUTES.
    ///
    /// The plan computes its display from the CANONICAL STRING `bind_values`
    /// resolved; this arm computes the expectation the way the WEB PORT does
    /// (`renderer.rs:6116-6135`) — evaluate the node's own bind expression
    /// against the leaf's ctx, take a `Number` and nothing else, and hand it
    /// to `length::format`. Two derivations, one answer, so agreement is
    /// evidence rather than construction.
    #[test]
    fn the_plan_display_of_a_length_input_equals_the_web_ports_own_recipe() {
        use crate::interpreter::{expr, length, panel_layout::render_plan};

        let ws = Workspace::load().expect("workspace");
        let mut compared = 0usize;
        let mut non_empty = 0usize;
        for panel in panel_ids(&ws) {
            let spec = ws.panel(&panel).expect("a listed panel");
            for ctx in [loaded_stroke_ctx(), engine_scope()] {
                let (plan, _) = panel_plan(spec, 228, 0, &ctx, ws.icons(), ws.actions());
                let rp = render_plan(spec, 228, 0, &ctx);
                for (e, leaf) in plan["leaves"].as_array().expect("leaves").iter().zip(rp.leaves.iter()) {
                    if e["type"] != "length_input" {
                        continue;
                    }
                    let node = &leaf.node;
                    let unit = node.get("unit").and_then(Value::as_str).unwrap_or("pt");
                    let precision = node
                        .get("precision")
                        .and_then(Value::as_u64)
                        .map(|p| p as usize)
                        .unwrap_or(2);
                    let bind_expr =
                        node.get("bind").and_then(|b| b.get("value")).and_then(Value::as_str).unwrap_or("");
                    let pt = if bind_expr.is_empty() {
                        None
                    } else {
                        match expr::eval(bind_expr, &leaf.ctx) {
                            crate::interpreter::expr_types::Value::Number(n) => Some(n),
                            _ => None,
                        }
                    };
                    let want = length::format(pt, unit, precision);
                    let got = e["display"]["bind.value"].as_str().unwrap_or("<MISSING>");
                    assert_eq!(got, want, "{panel} {} display: {e}", e["id"]);
                    compared += 1;
                    if !want.is_empty() {
                        non_empty += 1;
                    }
                }
            }
        }
        // ⛔ TWO FLOORS, AND THE SECOND IS THE ONE THAT MATTERS. The first
        // proves the walk found length widgets at all; the second proves it
        // compared a REAL FORMATTED STRING and not twelve empty ones, which
        // is exactly what the unloaded engine scope hands back.
        assert!(compared >= 12, "vacuous: only {compared} length_input leaves compared");
        assert!(non_empty > 0, "vacuous: every compared display was empty ({compared} compared)");
    }

    /// The population the workspace CANNOT witness: all 12 shipped
    /// `length_input`s declare `unit: pt`, so every one of them agrees with a
    /// shell that merely appends its unit to the plan's number. A non-pt unit
    /// is where that shortcut is wrong by the conversion factor, and this is
    /// the only arm that can see it.
    #[test]
    fn a_non_pt_unit_is_converted_by_the_core_and_not_merely_suffixed() {
        use crate::interpreter::length;

        let panel = json!({"content": {"type": "col", "children": [
            {"type": "length_input", "id": "inches", "unit": "in", "bind": {"value": "panel.v"}},
        ]}});
        let ctx = json!({"panel": {"v": 72.0}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let got = plan["leaves"][0]["display"]["bind.value"].as_str().unwrap_or("<MISSING>");

        // Derived, never typed (idiom law 1): the expectation is the core's
        // own formatter, and the raw value beside it is what a suffixing
        // shell would have shown.
        assert_eq!(got, length::format(Some(72.0), "in", 2), "{plan}");
        let raw = plan["leaves"][0]["values"]["bind.value"].as_str().unwrap_or("");
        assert_ne!(
            got, format!("{raw} in"),
            "the conversion is the whole point: a suffixing shell would have agreed here"
        );
    }

    /// EVERY entry in ALL THREE arrays carries `display`, because a consumer
    /// reads it by name and a missing key is a THROW, not a fallback.
    ///
    /// It is uniform by construction today — `leaves`, `chrome` and
    /// `containers` are all built by the one `entry()` — and that is exactly
    /// the kind of fact that stops being true when someone adds a fourth
    /// array. The shell parses only `leaves` now; W2b-10/-11 draw the other
    /// two, so the consumer is coming.
    #[test]
    fn every_entry_in_every_array_carries_a_display_map() {
        let ws = Workspace::load().expect("workspace");
        let mut seen = 0usize;
        // ⛔ DISTINCT ARRAY KINDS, never a running count of non-empty arrays.
        // The first version of this floor counted the latter and a mutant
        // walking ONLY `leaves` SURVIVED it: with more than three panels,
        // `leaves` alone clears any such total. A floor phrased over the
        // wrong population is not a weak floor, it is no floor at all.
        let mut kinds_reached: BTreeSet<&str> = BTreeSet::new();
        for panel in panel_ids(&ws) {
            let spec = ws.panel(&panel).expect("a listed panel");
            let (plan, _) = panel_plan(spec, 228, 0, &engine_scope(), ws.icons(), ws.actions());
            for key in ["leaves", "chrome", "containers"] {
                let arr = plan[key].as_array().unwrap_or_else(|| panic!("{key} is an array: {plan}"));
                if !arr.is_empty() {
                    kinds_reached.insert(key);
                }
                for e in arr {
                    assert!(
                        e.get("display").map(Value::is_object).unwrap_or(false),
                        "{panel} {key} entry has no display map: {e}"
                    );
                    seen += 1;
                }
            }
        }
        // Two floors: entries were seen at all, and they came from more than
        // one array — a walk that only ever reached `leaves` would pass the
        // first floor while proving nothing about the other two.
        assert!(seen > 100, "vacuous: only {seen} entries checked");
        assert_eq!(
            kinds_reached.iter().copied().collect::<Vec<_>>(),
            vec!["chrome", "containers", "leaves"],
            "vacuous: the walk did not reach all three arrays"
        );
    }

    /// A `length_input` that declares NO `unit` falls back to pt, and the
    /// fallback must be the WEB PORT's (`renderer.rs:6110`, `unwrap_or("pt")`)
    /// — a different default here would put the two ports one conversion
    /// apart on a shape neither of them refuses.
    ///
    /// ⭐ THIS ARM EXISTS BECAUSE A MUTANT SURVIVED. Changing the fallback to
    /// `in` passed every other arm: all 12 shipped `length_input`s declare
    /// `unit: pt` and both synthetic arms declare one too, so nothing reached
    /// the `unwrap_or` at all. A default is load-bearing exactly where no
    /// input states it.
    #[test]
    fn a_length_input_with_no_unit_falls_back_to_pt_as_the_web_port_does() {
        use crate::interpreter::length;

        let panel = json!({"content": {"type": "col", "children": [
            {"type": "length_input", "id": "bare", "bind": {"value": "panel.v"}},
        ]}});
        let ctx = json!({"panel": {"v": 36.0}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let got = plan["leaves"][0]["display"]["bind.value"].as_str().unwrap_or("<MISSING>");
        assert_eq!(got, length::format(Some(36.0), "pt", 2), "{plan}");
        // The control: the node really does carry no unit, so the assertion
        // above exercised the fallback rather than a declared value.
        assert_eq!(plan["leaves"][0]["static"].get("unit"), None, "{plan}");
    }

    /// An unresolved length is EMPTY, never `0 pt`. The engine's own slice
    /// hands every length widget this case (no selection), so it is the one
    /// a person sees most often.
    #[test]
    fn an_unresolved_length_displays_empty_rather_than_zero() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "length_input", "id": "none", "unit": "pt", "bind": {"value": "panel.missing"}},
        ]}});
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({"panel": {}}), &Value::Null, &Value::Null);
        assert_eq!(plan["leaves"][0]["display"]["bind.value"], json!(""), "{plan}");
    }

    /// The channel does not leak: a kind whose value needs no core formatting
    /// carries an EMPTY display map, so a shell reading `display` first never
    /// shadows a value with a stale or invented one.
    ///
    /// ⚠️ This arm's subject was `number_input` until row 183 (WIDGET_EVENTS.md
    /// §Showing a number), which gave that kind a display rule; a `text_input`
    /// shows its text verbatim and is the kind that needs none.
    #[test]
    fn a_kind_that_needs_no_core_formatting_carries_an_empty_display_map() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "text_input", "id": "plain", "bind": {"value": "panel.v"}},
        ]}});
        let ctx = json!({"panel": {"v": "Layer 1.50"}});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        assert_eq!(plan["leaves"][0]["display"], json!({}), "{plan}");
        // The control: the same node DOES carry the resolved value, so the
        // empty display above is a scoping decision and not a dead walk.
        assert_eq!(plan["leaves"][0]["values"]["bind.value"], json!("Layer 1.50"), "{plan}");
    }

    /// A swatch without a colour was an empty square in a shell, whether the
    /// paint was none or the slot had nothing in it.
    #[test]
    fn a_swatch_says_whether_it_has_a_colour_or_none_or_nothing() {
        let swatch = |id: &str, color: &str, hollow: bool| json!({"type": "color_swatch", "id": id, "bind": {"color": color}, "hollow": hollow});
        let panel = json!({"content": {"type": "col", "children": [
            swatch("fill", "state.fill_color", false), swatch("stroke", "state.stroke_color", true),
            swatch("kept", "active_document.recent_colors.0", false), swatch("slot", "active_document.recent_colors.1", false),
            {"type": "color_swatch", "id": "top", "bind": {"color": "state.stroke_color", "hollow": "not state.fill_on_top"}},
            swatch("page", "page", false),
        ]}});
        let ctx = json!({"state": {"fill_color": null, "stroke_color": "#102030", "fill_on_top": true}, "active_document": {"recent_colors": ["ff0000"]}, "page": "transparent"});
        let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
        let shown: Vec<_> = plan["leaves"].as_array().unwrap().iter().map(|l| l["display"].clone()).collect();
        assert_eq!(shown, [json!({"face": "none"}), json!({"face": "#102030", "hollow": "true"}), json!({"face": "#ff0000"}),
                           json!({"face": "empty"}), json!({"face": "#102030"}), json!({"face": "transparent"})]);
    }

    #[test]
    fn a_box_says_when_what_it_tells_of_differs() {
        let toggle = |id: &str, kind: &str, bind: Value| json!({"type": kind, "id": id, "label": "x", "bind": bind});
        let mut picture = toggle("bold", "toggle", json!({"checked": "panel.differs"}));
        picture["icon"] = json!("bold");
        let panel = json!({"content": {"type": "col", "children": [
            toggle("a", "checkbox", json!({"checked": "panel.differs"})), toggle("b", "toggle", json!({"value": "panel.differs"})),
            toggle("c", "checkbox", json!({"checked": "panel.off"})), toggle("d", "checkbox", json!({"checked": "panel.on"})), picture,
        ]}});
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({"panel": {"differs": null, "off": false, "on": true}}), &Value::Null, &Value::Null);
        let shown: Vec<_> = plan["leaves"].as_array().unwrap().iter().map(|l| l["display"]["differs"].clone()).collect();
        assert_eq!(shown, [json!("true"), json!("true"), Value::Null, Value::Null, Value::Null]);
    }

    #[test]
    fn a_button_says_whether_it_stands_for_several_tools() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "icon_button", "id": "pen_slot", "icon": "pen", "alternates": {"items": [{"id": "pen"}, {"id": "anchor"}]}},
            {"type": "icon_button", "id": "swap", "icon": "swap_arrows"},
        ]}});
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({}), &Value::Null, &Value::Null);
        assert_eq!([&plan["leaves"][0]["display"], &plan["leaves"][1]["display"]], [&json!({"corner": "true"}), &json!({})]);
    }

    /// Row 656: a leaf's words have the size that its `style` gives them, when
    /// that is a number.
    #[test]
    fn a_leaf_carries_the_size_of_its_words() {
        for (style, want) in [
            (json!({"font_size": 10}), json!({"font_size": 10})),
            (json!({"font_size": 9.5, "width": 64}), json!({"font_size": 9.5})),
            (json!({"font_size": "{{panel.size}}"}), json!({})),
            (json!({}), json!({})),
        ] {
            assert_eq!(Value::Object(super::numbers_of(&json!({"type": "text", "style": style}))), want);
        }
        assert_eq!(Value::Object(super::numbers_of(&json!({"type": "slider", "min": 0, "font_size": 7}))), json!({"min": 0}));
    }

    /// Row 183: a `number_input` carries `display["bind.value"]`, the number by
    /// the shared rule (`fmt_num`: at most four decimals, trailing zeros gone),
    /// beside its canonical `values`, which stays unrounded.
    #[test]
    fn a_number_input_carries_its_shown_number_in_display() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "number_input", "id": "n", "bind": {"value": "panel.v"}},
        ]}});
        // No number, a blank field: a shell draws the display, else the value.
        let (blank, _) = panel_plan(&panel, 228, 0, &json!({"panel": {"v": null}}), &Value::Null, &Value::Null);
        let leaf = &blank["leaves"][0];
        assert_eq!(leaf["display"].get("bind.value").unwrap_or(&leaf["values"]["bind.value"]), "", "{blank}");
        for (v, shown) in [(12.0, "12"), (15.999975000000001, "16"), (14.399999999999999, "14.4")] {
            let ctx = json!({"panel": {"v": v}});
            let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
            assert_eq!(plan["leaves"][0]["display"]["bind.value"], json!(shown), "{v}: {plan}");
            assert_eq!(plan["leaves"][0]["values"]["bind.value"].as_str().and_then(|t| t.parse::<f64>().ok()),
                       Some(v), "{v}: the canonical value is not rounded");
        }
    }

    /// THE COLOUR BAR'S PICTURE RIDES ON THE PLAN (STATUS-flask §249). A
    /// `color_bar` leaf carries `display.picture`, the engine's own picture of
    /// the bar ([`crate::color_bar_picture::data_uri`]), so a shell draws the
    /// colour the engine's pick maps that point to and computes nothing. It is
    /// the ONLY display key the leaf carries.
    #[test]
    fn a_color_bar_leaf_carries_the_engines_picture_and_nothing_else() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "color_bar", "id": "bar"},
        ]}});
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({}), &Value::Null, &Value::Null);
        let want = crate::color_bar_picture::data_uri();
        assert!(want.starts_with("data:image/bmp;base64,"), "{want:.40}");
        assert_eq!(plan["leaves"][0]["type"], json!("color_bar"), "{plan}");
        assert_eq!(plan["leaves"][0]["display"], json!({"picture": want}));
    }

    /// The picture is the colour bar's alone: a sibling kind with no core
    /// formatting does not acquire one (the scope half of the arm above).
    #[test]
    fn no_other_kind_carries_a_picture() {
        let ws = Workspace::load().expect("workspace");
        let mut pictures = 0usize;
        let mut entries = 0usize;
        for panel in panel_ids(&ws) {
            let spec = ws.panel(&panel).expect("a listed panel");
            let (plan, _) = panel_plan(spec, 228, 0, &engine_scope(), ws.icons(), ws.actions());
            for key in ["leaves", "chrome", "containers"] {
                for e in plan[key].as_array().into_iter().flatten() {
                    entries += 1;
                    if e["display"].get("picture").is_some() {
                        assert_eq!(e["type"], json!("color_bar"), "{panel}: {}", e["path"]);
                        pictures += 1;
                    }
                }
            }
        }
        assert!(entries > 100, "vacuous: only {entries} entries");
        // The control: the shipped Color panel's bar is reached and carries it.
        assert_eq!(pictures, 1, "exactly one shipped color_bar, carrying its picture");
    }

    // ── The options channel (W-b) ─────────────────────────────────────

    /// Every entry the plan builds for `panel`, in all three arrays, paired
    /// with the node it was built from.
    fn entries_with_nodes(panel: &Value, ctx: &Value) -> Vec<(Value, Value)> {
        let (plan, _) = panel_plan(panel, 228, 0, ctx, &Value::Null, &Value::Null);
        let mut out = vec![];
        for list in checks::LISTS {
            for e in plan[list].as_array().into_iter().flatten() {
                let node = checks::node_at(panel, &e["path"]).cloned().unwrap_or(Value::Null);
                out.push((e.clone(), node));
            }
        }
        out
    }

    fn option_rows(e: &Value) -> Vec<&Value> {
        e["options"].as_array().into_iter().flatten().filter(|r| r["kind"] == "option").collect()
    }

    /// ⛔ THE TRAP THIS CHANNEL EXISTS TO CLOSE: `options` is a RENDERING
    /// SCRIPT. `op_mode` interleaves 16 values with bare `separator` strings,
    /// and a shell handed the list verbatim puts "separator" on the blend-mode
    /// menu, where picking it commits the string to `panel.blend_mode`.
    ///
    /// Both expectations are DERIVED from the node, by a route the channel does
    /// not use (a Python-style `isinstance` split of the raw list), never typed.
    /// The node's own description is the third witness: "grouped into six
    /// sections by separator" is SIX SECTIONS, so FIVE dividers.
    #[test]
    fn op_mode_carries_its_values_and_its_dividers_as_different_kinds() {
        let ws = Workspace::load().expect("workspace");
        let mut found = 0usize;
        for panel in panel_ids(&ws) {
            let spec = ws.panel(&panel).expect("a listed panel");
            for (e, node) in entries_with_nodes(spec, &engine_scope()) {
                if e["id"] != "op_mode" {
                    continue;
                }
                found += 1;
                let raw = node["options"].as_array().expect("op_mode declares options");
                let want_values = raw.iter().filter(|o| o.is_object()).count();
                let want_dividers = raw.iter().filter(|o| o.as_str() == Some("separator")).count();
                let rows = e["options"].as_array().unwrap_or_else(|| panic!("no options channel: {e}"));
                assert_eq!(option_rows(&e).len(), want_values, "{e}");
                assert_eq!(rows.iter().filter(|r| r["kind"] == "separator").count(), want_dividers, "{e}");
                assert_eq!(rows.len(), raw.len(), "a row per declared item, in order: {e}");
                assert!(
                    option_rows(&e).iter().all(|r| r["value"] != "separator"),
                    "a divider reached the shell as a value: {e}"
                );
                // The description's own count, read as SECTIONS.
                let desc = node["description"].as_str().unwrap_or("");
                assert!(desc.contains("six sections"), "the witness moved: {desc}");
                assert_eq!(want_dividers + 1, 6, "six sections take five dividers");
            }
        }
        assert!(found > 0, "vacuous: op_mode was not reached");
    }

    /// THE CONTRACT A SHELL RELIES ON: what it sends back is what the engine
    /// accepts. For EVERY option row on EVERY panel, `parse_commit` on the
    /// row's `value` returns the node's declared value (numbers compared as
    /// numbers, since a `combo_box` parses to a float).
    ///
    /// The oracle is `widget_commit::parse_commit`, the engine's own door, not
    /// anything in this module.
    #[test]
    fn every_option_value_round_trips_through_the_engines_commit_parse() {
        use crate::interpreter::widget_commit::parse_commit;

        let ws = Workspace::load().expect("workspace");
        let (mut compared, mut declared) = (0usize, 0usize);
        for panel in panel_ids(&ws) {
            let spec = ws.panel(&panel).expect("a listed panel");
            for (e, node) in entries_with_nodes(spec, &engine_scope()) {
                let Some(raw) = node.get("options").and_then(Value::as_array) else {
                    assert_eq!(e["options"], Value::Null, "no declared list, yet a channel: {e}");
                    continue;
                };
                let decl: Vec<&Value> = raw
                    .iter()
                    .filter(|o| o.as_str() != Some("separator"))
                    .map(|o| if o.is_object() { &o["value"] } else { o })
                    .collect();
                declared += decl.len();
                let rows = option_rows(&e);
                assert_eq!(rows.len(), decl.len(), "{panel} {}: {e}", e["id"]);
                for (r, want) in rows.iter().zip(decl) {
                    let text = r["value"].as_str().unwrap_or_else(|| panic!("value is a string: {r}"));
                    let got = parse_commit(&node, text)
                        .unwrap_or_else(|| panic!("{panel} {}: the engine REFUSES {text:?}", e["id"]));
                    let same = match (got.as_f64(), want.as_f64()) {
                        (Some(a), Some(b)) => a == b,
                        // Leading's Auto: the blank that clears a nullable length.
                        _ if node["type"] == "length_input" && want == "" => got.is_null(),
                        _ => &got == want,
                    };
                    assert!(same, "{panel} {}: {text:?} commits {got}, declared {want}", e["id"]);
                    compared += 1;
                }
            }
        }
        // The population is DERIVED from the workspace, and must be the whole
        // of it: a walk that skipped a list would pass the per-row check.
        assert_eq!(compared, declared, "every declared option was compared");
        assert!(compared > 100, "vacuous: only {compared} options compared");
    }

    /// §1.2 (a): a dropdown's `items` reach the shell as KINDS, as `options`
    /// do, so a shell can draw the menu without reading the YAML. A `toggle`
    /// item's `checked` is the core's answer from `bind.checked_in`
    /// (WIDGET_EVENTS.md, "Showing an item's check"): a JSON-value membership
    /// test, so `"1"` is not `1`. With no list to test against it is `null`,
    /// never `false`. An item a shell could not draw or send back (another
    /// type, a template, a value that is not a string) is withheld by name.
    #[test]
    fn a_dropdowns_items_carry_their_kind_and_the_cores_check() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "dropdown", "id": "dd", "bind": {"checked_in": "panel.on"},
             "items": [
                 {"label": "All", "value": "__all__", "type": "action", "action": "act_all"},
                 "separator",
                 {"label": "A", "value": "a", "type": "toggle"},
                 {"label": "B", "value": "b", "type": "toggle"},
                 {"label": "One", "value": 1, "type": "toggle"},
                 {"label": "One as text", "value": "1", "type": "toggle"},
                 {"label": "Someday", "value": "s", "type": "submenu"},
                 {"label": "{{x}}", "value": "t", "type": "toggle"},
                 {"label": "Tv", "value": "{{y}}", "type": "toggle"},
             ]},
            {"type": "select", "id": "sel", "bind": {"value": "panel.v"}, "options": ["x"]},
        ]}});
        let run = |ctx: Value| -> (Value, Value, Value) {
            let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &Value::Null);
            let entries: Vec<Value> = checks::LISTS.iter()
                .flat_map(|l| plan[*l].as_array().cloned().unwrap_or_default()).collect();
            let of = |id: &str| entries.iter().find(|e| e["id"] == id).cloned().unwrap_or(Value::Null);
            (of("dd")["items"].clone(), of("sel")["items"].clone(), plan["withheld"].clone())
        };
        let (items, sel_items, withheld) = run(json!({"panel": {"on": ["b", 1]}}));
        assert_eq!(items, json!([
            {"kind": "action", "value": "__all__", "label": "All", "checked": null},
            {"kind": "separator"},
            {"kind": "toggle", "value": "a", "label": "A", "checked": false},
            {"kind": "toggle", "value": "b", "label": "B", "checked": true},
            {"kind": "toggle", "value": "1", "label": "One as text", "checked": false},
        ]));
        assert_eq!(sel_items, Value::Null, "a node with no `items` carries none");
        let held: Vec<&Value> = withheld.as_array().unwrap().iter().filter(|w| w["path"] == json!([0])).collect();
        // `One`'s value is a number, which a pick can never send back (the
        // door matches a STRING value), so it is withheld with the others.
        assert_eq!(held, vec![&json!({"path": [0], "key": "items[4]"}), &json!({"path": [0], "key": "items[6]"}),
                              &json!({"path": [0], "key": "items[7]"}), &json!({"path": [0], "key": "items[8]"})]);

        // No list to test against: every check is UNKNOWN, not unchecked.
        for ctx in [json!({"panel": {}}), json!({"panel": {"on": "b"}})] {
            let (items, _, _) = run(ctx.clone());
            let checks: Vec<&Value> = items.as_array().unwrap().iter()
                .filter(|r| r["kind"] == "toggle").map(|r| &r["checked"]).collect();
            assert_eq!(checks, vec![&Value::Null; 3], "{ctx}");
        }
    }

    /// An ACTION item's `checked` answers "is this action already in force":
    /// would running it now change nothing (WIDGET_EVENTS.md, "Showing an
    /// item's check"). Known only for an action whose every effect is a
    /// `set_panel_state` naming this panel; the row is checked exactly when
    /// each value, evaluated now, equals the key's current value. Every other
    /// shape is UNKNOWN (`null`), never `false`.
    #[test]
    fn an_action_items_check_is_whether_running_it_would_change_nothing() {
        let actions = json!({
            "reset": {"effects": [{"set_panel_state": {"panel": "p", "key": "f", "value": "[]"}}]},
            "two": {"effects": [
                {"set_panel_state": {"panel": "p_panel_content", "key": "f", "value": "[]"}},
                {"set_panel_state": {"panel": "p", "key": "n", "value": "45"}}]},
            "mixed": {"effects": [
                {"set_panel_state": {"panel": "p", "key": "f", "value": "[]"}},
                {"log": "x"}]},
            "unnamed": {"effects": [{"set_panel_state": {"key": "f", "value": "[]"}}]},
            "elsewhere": {"effects": [{"set_panel_state": {"panel": "q", "key": "f", "value": "[]"}}]},
            "empty": {"effects": []},
        });
        let item = |a: &str| json!({"label": a, "value": a, "type": "action", "action": a});
        let panel = json!({"id": "p_panel_content", "content": {"type": "col", "children": [
            {"type": "dropdown", "id": "dd", "items": [
                item("reset"), item("two"), item("mixed"), item("unnamed"), item("elsewhere"),
                item("empty"), item("undefined"),
                {"label": "P", "value": "withparams", "type": "action", "action": "reset", "params": {"k": 1}},
            ]},
        ]}});
        let checks = |ctx: Value| -> Vec<Value> {
            let (plan, _) = panel_plan(&panel, 228, 0, &ctx, &Value::Null, &actions);
            let entries: Vec<Value> = checks::LISTS.iter()
                .flat_map(|l| plan[*l].as_array().cloned().unwrap_or_default()).collect();
            let dd = entries.iter().find(|e| e["id"] == "dd").cloned().unwrap_or(Value::Null);
            dd["items"].as_array().expect("items").iter().map(|r| {
                assert_eq!(r["kind"], "action", "{r}");
                r.get("checked").cloned().expect("an action row carries `checked`")
            }).collect()
        };
        let unknown = vec![Value::Null; 6];
        // In force: nothing to change. `n` is stored as a FLOAT, as a store
        // seeded from JSON may hold it, and still equals the evaluated `45`.
        let got = checks(json!({"panel": {"f": [], "n": 45.0}}));
        assert_eq!(got[..2], [json!(true), json!(true)]);
        assert_eq!(got[2..], unknown[..], "every other shape is unknown, even when in force");
        // One effect would change something: not in force.
        let got = checks(json!({"panel": {"f": ["a"], "n": 45}}));
        assert_eq!(got[..2], [json!(false), json!(false)]);
        assert_eq!(got[2..], unknown[..]);
        // `two` is in force only when EVERY effect is.
        let got = checks(json!({"panel": {"f": [], "n": 7}}));
        assert_eq!(got[..2], [json!(true), json!(false)]);
        // An absent key is null, and `[]` is not null.
        let got = checks(json!({"panel": {}}));
        assert_eq!(got[..2], [json!(false), json!(false)]);
    }

    /// The shipping case: the Layers type filter's "All" row is in force
    /// exactly when no type is checked, against the workspace's own action.
    #[test]
    fn the_layers_all_row_is_in_force_exactly_when_no_type_is_checked() {
        let ws = Workspace::load().expect("workspace");
        let spec = ws.panel("layers_panel_content").expect("layers");
        let all_row = |filter: Value| -> Value {
            let ctx = json!({"panel": {"type_filter": filter}});
            let (plan, _) = panel_plan(spec, 228, 0, &ctx, ws.icons(), ws.actions());
            let entries: Vec<Value> = checks::LISTS.iter()
                .flat_map(|l| plan[*l].as_array().cloned().unwrap_or_default()).collect();
            let rows: Vec<Value> = entries.iter()
                .filter_map(|e| e["items"].as_array().cloned()).flatten()
                .filter(|r| r["kind"] == "action").collect();
            assert_eq!(rows.len(), 1, "vacuous or ambiguous: {rows:?}");
            assert_eq!(rows[0]["label"], "All");
            rows[0]["checked"].clone()
        };
        assert_eq!(all_row(json!([])), json!(true));
        assert_eq!(all_row(json!(["circle"])), json!(false));
    }

    /// `selected` is the CORE's answer to "which row is the bound value", so
    /// the shell never compares strings. A store seeds a number as its
    /// producer stores it (Int or Float), and both must select the same row.
    #[test]
    fn exactly_the_row_matching_the_bound_value_is_selected() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "select", "id": "mode", "bind": {"value": "panel.mode"},
             "options": [{"value": "normal", "label": "Normal"}, "separator",
                         {"value": "darken", "label": "Darken"}, {"value": "multiply", "label": "Multiply"}]},
            {"type": "combo_box", "id": "scale", "bind": {"value": "panel.scale"},
             "options": [{"value": 50, "label": "50%"}, {"value": 100, "label": "100%"}]},
            {"type": "combo_box", "id": "angle", "bind": {"value": "panel.angle"}, "options": [-90, 0, 90]},
        ]}});
        let selected = |ctx: Value| -> Vec<(String, Vec<String>)> {
            entries_with_nodes(&panel, &ctx)
                .iter()
                .map(|(e, _)| {
                    let sel = option_rows(e)
                        .iter()
                        .filter(|r| r["selected"] == true)
                        .map(|r| r["value"].as_str().unwrap_or("").to_string())
                        .collect();
                    (e["id"].as_str().unwrap_or("").to_string(), sel)
                })
                .collect()
        };
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        for scale in [json!(100), json!(100.0)] {
            let got = selected(json!({"panel": {"mode": "multiply", "scale": scale, "angle": -90}}));
            assert_eq!(
                got,
                vec![("mode".into(), s(&["multiply"])), ("scale".into(), s(&["100"])), ("angle".into(), s(&["-90"]))],
                "scale seeded as {scale}"
            );
        }
        // A value no row carries selects NOTHING (a free combo entry, or the
        // dialogs' display-only "Custom"): never the first row by default.
        let got = selected(json!({"panel": {"mode": "overlay", "scale": 33, "angle": 45}}));
        assert!(got.iter().all(|(_, v)| v.is_empty()), "{got:?}");
        // Every option row carries the flag, false included, so a consumer
        // reading it by name never throws.
        for (e, _) in entries_with_nodes(&panel, &json!({"panel": {}})) {
            for r in option_rows(&e) {
                assert_eq!(r["selected"], false, "{r}");
            }
        }
    }

    /// The two shapes no shipped list has, so no workspace arm can see them.
    ///
    /// (1) An option DECLARED as a float with an integer value (`2.0`): its
    /// commit text is `"2.0"` and the bound value renders `"2"`. Selection
    /// compares the value as `bind_values` renders it, so the row is selected;
    /// a comparison against the commit text would select nothing here and agree
    /// with the correct one on every shipped option, all of them integers.
    /// (2) Two rows with one value: only the FIRST is selected, as the commit
    /// parse picks the first match.
    #[test]
    fn a_float_declared_option_selects_and_a_duplicate_selects_only_the_first() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "combo_box", "id": "f", "bind": {"value": "panel.f"}, "options": [1.0, 2.0]},
            {"type": "select", "id": "d", "bind": {"value": "panel.d"},
             "options": [{"value": "a", "label": "A"}, {"value": "a", "label": "A again"}]},
        ]}});
        let got: Vec<Vec<bool>> = entries_with_nodes(&panel, &json!({"panel": {"f": 2, "d": "a"}}))
            .iter()
            .map(|(e, _)| option_rows(e).iter().map(|r| r["selected"] == true).collect())
            .collect();
        assert_eq!(got, vec![vec![false, true], vec![true, false]]);
        // The control: the float's commit text really does differ from the
        // bound rendering, so (1) exercised the difference.
        let (e, _) = &entries_with_nodes(&panel, &json!({"panel": {}}))[0];
        assert_eq!(option_rows(e)[1]["value"], "2.0", "{e}");
    }

    /// Label, glyph and a bare value's fallback label, each as the web port
    /// shows it (`render_select_option`: `label`, else the value).
    #[test]
    fn an_option_carries_its_label_and_glyph_and_a_bare_value_labels_itself() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "icon_select", "id": "bul", "bind": {"value": "panel.b"},
             "options": [{"value": "", "glyph": "—", "label": "None"}, {"value": "disc", "glyph": "•", "label": "Disc"}]},
            {"type": "combo_box", "id": "ang", "bind": {"value": "panel.a"}, "options": [-45, 0]},
            {"type": "select", "id": "nolabel", "bind": {"value": "panel.n"}, "options": [{"value": "x"}]},
        ]}});
        let got: Vec<Value> = entries_with_nodes(&panel, &json!({"panel": {}}))
            .into_iter()
            .map(|(e, _)| e["options"].clone())
            .collect();
        assert_eq!(
            got,
            vec![
                // Unbound renders as "", so the "" row IS selected, as on the web
                // port (`render_select` shows a non-string as "").
                json!([{"kind": "option", "value": "", "label": "None", "glyph": "—", "selected": true},
                       {"kind": "option", "value": "disc", "label": "Disc", "glyph": "•", "selected": false}]),
                json!([{"kind": "option", "value": "-45", "label": "-45", "selected": false},
                       {"kind": "option", "value": "0", "label": "0", "selected": false}]),
                json!([{"kind": "option", "value": "x", "label": "x", "selected": false}]),
            ]
        );
    }

    /// A `reference_point_widget` plans its KIND's nine anchors as option rows,
    /// row by row, the bound one selected, so a shell draws a 3x3 grid from the
    /// rows and hard-codes no names (WIDGET_EVENTS.md, Parsing).
    #[test]
    fn a_reference_point_widget_plans_its_nine_anchors() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "reference_point_widget", "id": "rp", "bind": {"value": "panel.rp"}}]}});
        let rows = entries_with_nodes(&panel, &json!({"panel": {"rp": "center"}}))
            .into_iter().next().expect("a leaf").0["options"].clone();
        let rows = rows.as_array().expect("an options channel");
        let values: Vec<&str> = rows.iter().map(|r| r["value"].as_str().unwrap()).collect();
        assert_eq!(values, crate::interpreter::widget_commit::REFERENCE_POINT_ANCHORS.to_vec());
        // Row 328: each row is labelled by its anchor's HUMAN label (the
        // Windows cell's Name), never by its value.
        let labels: Vec<&str> = rows.iter().map(|r| r["label"].as_str().unwrap()).collect();
        assert_eq!(labels, crate::interpreter::widget_commit::REFERENCE_POINT_ANCHOR_LABELS.to_vec());
        assert!(labels.iter().zip(&values).all(|(l, v)| l != v), "no cell is labelled by its value");
        let selected: Vec<&str> = rows.iter().filter(|r| r["selected"] == true)
            .map(|r| r["value"].as_str().unwrap()).collect();
        assert_eq!(selected, ["center"]);
    }

    /// A separator's declared `orientation` reaches the shell (flask STATUS
    /// §279/§280: the WinUI rule followed the rect's shape, because the plan
    /// carried no orientation). The Color panel's `cp_swatch_rule` is a 1 px
    /// VERTICAL rule 16 high that the shape rule can read either way.
    #[test]
    fn a_separators_orientation_is_static() {
        let panel = json!({"content": {"type": "row", "children": [
            {"type": "separator", "orientation": "vertical", "style": {"height": 16}},
            {"type": "separator", "orientation": "horizontal"},
            {"type": "separator"}]}});
        let got: Vec<Value> = entries_with_nodes(&panel, &json!({}))
            .into_iter().map(|(e, _)| e["static"]["orientation"].clone()).collect();
        assert_eq!(got, vec![json!("vertical"), json!("horizontal"), Value::Null], "undeclared stays absent");
    }

    /// A `brand_logo` leaf carries the workspace's own logo, `app.brand`'s
    /// `logo_small_svg` (inlined by the compiler from `assets/brand/`), in its
    /// `display`, as a `brush_preview` carries its SVG. A shell draws it with no
    /// jas-specific asset of its own (flask STATUS §281, `# 293`).
    #[test]
    fn a_brand_logo_leaf_carries_the_workspaces_logo() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let want = ws.data()["app"]["brand"]["logo_small_svg"].as_str().unwrap_or("").to_string();
        assert!(want.contains("<svg"), "the control: the bundle carries the logo");
        let panel = json!({"content": {"type": "col", "children": [{"type": "brand_logo", "id": "logo"}]}});
        let e = entries_with_nodes(&panel, &json!({})).into_iter().next().expect("a leaf").0;
        assert_eq!(e["display"]["logo.svg"], json!(want), "{}", e["display"]);
    }

    /// An option may name an `icon` (Artboard Options' orientation group): its
    /// row carries the name, and the plan's `icons` map carries the icon, so a
    /// shell draws it as it draws any icon. The row's `value` is the commit
    /// text and its `selected` the bound value's, as for a `select`.
    #[test]
    fn an_options_icon_reaches_its_row_and_the_plans_icon_map() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "icon_button_group", "id": "o", "bind": {"value": "panel.o"},
             "options": [{"icon": "orientation_portrait", "value": "portrait"},
                         {"icon": "orientation_landscape", "value": "landscape"}]}]}});
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({"panel": {"o": "landscape"}}),
                                   ws.icons(), &Value::Null);
        let rows = entries_with_nodes(&panel, &json!({"panel": {"o": "landscape"}}))
            .into_iter().next().expect("a leaf").0["options"].clone();
        assert_eq!(rows, json!([
            {"kind": "option", "value": "portrait", "label": "portrait", "icon": "orientation_portrait", "selected": false},
            {"kind": "option", "value": "landscape", "label": "landscape", "icon": "orientation_landscape", "selected": true}]));
        for name in ["orientation_portrait", "orientation_landscape"] {
            assert!(plan["icons"].get(name).is_some(), "the plan carries {name}: {}", plan["icons"]);
        }
    }

    /// WIDGET_EVENTS.md, "Picking a radio option": a `radio_group`'s rows are
    /// its options by `id` (the text a pick sends back), labelled by their own
    /// label, possibly empty. The selected row is the one whose id equals the
    /// bound value as text, so a channel held as 2.0 selects "2". The bind is a
    /// BARE STRING here, which `bind_values` does not resolve, so the row's
    /// `selected` is the only place the shell reads the group's value.
    #[test]
    fn a_radio_group_plans_its_options_by_id_with_the_bound_one_selected() {
        let group = |bind: &str| json!({"type": "radio_group", "id": "g", "bind": bind,
            "options": [{"id": "h", "label": ""}, {"id": "2", "label": "Two"}]});
        let rows = |scope: Value| -> Value {
            let panel = json!({"content": {"type": "col", "children": [group("panel.ch")]}});
            entries_with_nodes(&panel, &scope).into_iter().next().expect("a leaf").0["options"].clone()
        };
        assert_eq!(rows(json!({"panel": {"ch": "h"}})), json!([
            {"kind": "option", "value": "h", "label": "", "selected": true},
            {"kind": "option", "value": "2", "label": "Two", "selected": false}]));
        let two = rows(json!({"panel": {"ch": 2.0}}));
        assert_eq!(two[0]["selected"], false, "{two}");
        assert_eq!(two[1]["selected"], true, "2.0 selects the id \"2\": {two}");
        let none = rows(json!({"panel": {"ch": "x"}}));
        assert!(none.as_array().unwrap().iter().all(|r| r["selected"] == false), "a value no id carries selects nothing: {none}");
    }

    /// An item the engine could never accept back, or that carries a template,
    /// is WITHHELD BY NAME and not sent: a row the shell could show but never
    /// commit is the degenerate control this channel exists to prevent.
    #[test]
    fn an_uncommittable_or_templated_option_is_withheld_by_index() {
        let panel = json!({"content": {"type": "col", "children": [
            {"type": "select", "id": "s", "bind": {"value": "panel.s"},
             "options": [{"label": "no value"}, {"value": "a", "label": "{{panel.x}}"},
                         {"value": {"nested": 1}, "label": "object"}, {"value": "ok", "label": "OK"}]},
        ]}});
        let (plan, _) = panel_plan(&panel, 228, 0, &json!({"panel": {}}), &Value::Null, &Value::Null);
        let e = &plan["leaves"][0];
        assert_eq!(option_rows(e).len(), 1, "{e}");
        assert_eq!(e["options"][0]["value"], "ok", "{e}");
        let keys: Vec<&str> = plan["withheld"].as_array().unwrap().iter().filter_map(|w| w["key"].as_str()).collect();
        assert_eq!(keys, vec!["options[0]", "options[1]", "options[2]"], "{plan}");
        assert!(checks::nothing_interpretable(&plan.to_string()).is_ok(), "{plan}");
    }

    /// ⛔ `lp_filter_button` is a `dropdown` with `items` and a `behavior`: a
    /// MENU BUTTON wearing a selector's kind name, and it declares no
    /// `options`. The channel is `null` for it, never an empty list — an
    /// empty list is the degenerate control one disguise further on.
    #[test]
    fn a_node_with_no_declared_options_carries_null_never_an_empty_list() {
        let ws = Workspace::load().expect("workspace");
        let mut reached = BTreeSet::new();
        for panel in panel_ids(&ws) {
            let spec = ws.panel(&panel).expect("a listed panel");
            for (e, node) in entries_with_nodes(spec, &engine_scope()) {
                assert!(e.get("options").is_some(), "{panel}: an entry lacks the key: {e}");
                if node.get("options").is_none() {
                    assert_eq!(e["options"], Value::Null, "{panel}: {e}");
                }
                if ["lp_filter_button", "grad_stop_location_combo"].contains(&e["id"].as_str().unwrap_or("")) {
                    assert_eq!(e["options"], Value::Null, "{e}");
                    reached.insert(e["id"].as_str().unwrap_or("").to_string());
                }
            }
        }
        assert_eq!(reached.len(), 2, "vacuous: reached {reached:?}");
    }


    /// #792's review (jas, LOW): a field whose `bind.hue` is absent, or does not
    /// evaluate to a number, carries NO picture, as off H mode, never a field
    /// drawn at hue 0 (red) that a broken bind would hide behind. The control:
    /// a numeric hue draws.
    #[test]
    fn a_field_with_no_numeric_hue_carries_no_picture() {
        use super::display_of;
        use serde_json::{json, Map, Value};
        let field = |bind: Value| json!({"type": "color_gradient", "bind": bind});
        let ctx = json!({"dialog": {"h": 240, "radio_channel": "h", "word": "blue"}});
        let empty = Map::new();
        let picture = |node: &Value| display_of(node, &empty, &ctx).get("picture").cloned();
        assert_eq!(picture(&field(json!({"hue": "dialog.h"}))),
                   Some(json!(crate::color_picker_picture::field_data_uri(240.0))), "CONTROL: a numeric hue draws");
        assert_eq!(picture(&field(json!({"saturation": "dialog.s"}))), None, "no bind.hue");
        assert_eq!(picture(&field(json!({"hue": "dialog.word"}))), None, "a hue that is text");
        assert_eq!(picture(&field(json!({"hue": "dialog.missing"}))), None, "a hue that resolves to nothing");
    }

    /// ROW 56 (STATUS-flask §692 (1), §700): a labelled `icon_button` carries
    /// `parts`, its icon and label rects in plan coordinates, so a shell draws
    /// icon then label with no layout of its own. The geometry: the icon
    /// `size` × `size` at the left padding, centred vertically in the inner
    /// height; the label from the icon's right edge + `gap` to the right
    /// padding, the full inner height. Asymmetric padding here, so a
    /// left/right swap cannot pass.
    #[test]
    fn a_labelled_icon_button_carries_its_icon_and_label_parts() {
        use super::parts_of;
        use serde_json::json;
        let row = json!({"type": "icon_button", "label": "Zoom",
                         "style": {"justify": "start", "gap": 8, "padding": "4 6 4 10", "size": 28}});
        // rect (100, 50) 200 × 36: inner (110, 54) 184 × 28.
        assert_eq!(parts_of(&row, 100, 50, 200, 36), Some(json!({
            "icon": {"x": 110, "y": 54, "w": 28, "h": 28},
            "label": {"x": 146, "y": 54, "w": 148, "h": 28}})));
        // A taller row centres the icon in the inner height.
        assert_eq!(parts_of(&row, 0, 0, 200, 48).unwrap()["icon"], json!({"x": 10, "y": 10, "w": 28, "h": 28}));
        // No `justify` is start.
        let mut plain = row.clone();
        plain["style"].as_object_mut().unwrap().remove("justify");
        assert_eq!(parts_of(&plain, 100, 50, 200, 36), parts_of(&row, 100, 50, 200, 36));
        // No `size`: the icon is the inner height square.
        let mut sizeless = row.clone();
        sizeless["style"].as_object_mut().unwrap().remove("size");
        assert_eq!(parts_of(&sizeless, 0, 0, 200, 40).unwrap()["icon"], json!({"x": 10, "y": 4, "w": 32, "h": 32}));
    }

    /// No parts: `center` or `end` (no YAML uses them, so a shell falls back
    /// to icon-only, never to a guess), no `label`, or not an `icon_button`.
    #[test]
    fn no_parts_off_start_without_a_label_or_on_another_kind() {
        use super::parts_of;
        use serde_json::json;
        for justify in ["center", "end"] {
            let row = json!({"type": "icon_button", "label": "Zoom", "style": {"justify": justify, "size": 28}});
            assert_eq!(parts_of(&row, 0, 0, 200, 36), None, "{justify}");
        }
        assert_eq!(parts_of(&json!({"type": "icon_button", "style": {"size": 28}}), 0, 0, 200, 36), None, "no label");
        assert_eq!(parts_of(&json!({"type": "icon_button", "label": "", "style": {}}), 0, 0, 200, 36), None, "an empty label");
        assert_eq!(parts_of(&json!({"type": "button", "label": "OK"}), 0, 0, 200, 36), None, "a button");
    }

    /// §700's addition: a rect too narrow for any label (padding + icon + gap
    /// fill it) plans the ICON part only, never a label of width ≤ 0.
    #[test]
    fn a_rect_with_no_room_for_the_label_plans_the_icon_only() {
        use super::parts_of;
        use serde_json::json;
        let row = json!({"type": "icon_button", "label": "Zoom",
                         "style": {"gap": 8, "padding": "4 6 4 10", "size": 28}});
        // 10 + 28 + 8 + 6 = 52: at width 52 the label is 0 wide, at 40 negative.
        for w in [52, 40] {
            let parts = parts_of(&row, 0, 0, w, 36).unwrap();
            assert!(parts.get("label").is_none(), "width {w}: {parts}");
            assert_eq!(parts["icon"], json!({"x": 10, "y": 4, "w": 28, "h": 28}), "width {w}");
        }
        assert_eq!(parts_of(&row, 0, 0, 53, 36).unwrap()["label"]["w"], json!(1), "one pixel of label");
    }
}

/// `dock_layout` refuses rather than repairs: an `active` index outside its
/// group, a layout with no groups, a group with no panels, or a panel the
/// bundle lacks is `None` -- a shell then never has a value to clamp into range.
#[cfg(test)]
mod dock_layout_tests {
    use super::dock_layout;
    use serde_json::json;

    fn bundle(groups: serde_json::Value) -> serde_json::Value {
        json!({
            "panels": {"color_panel_content": {}, "align_panel_content": {}},
            "default_layouts": {"L": {"dock": {"dock_main": {"groups": groups}}}}
        })
    }

    #[test]
    fn a_valid_dock_is_answered_in_content_ids() {
        let d = dock_layout(&bundle(json!([{"panels": ["color", "align"], "active": 1}])), "L").unwrap();
        assert_eq!(d, json!({"groups": [{"panels": ["color_panel_content", "align_panel_content"], "active": 1}]}));
    }

    #[test]
    fn an_active_index_outside_its_group_is_refused_not_clamped() {
        assert!(dock_layout(&bundle(json!([{"panels": ["color"], "active": 1}])), "L").is_none());
        assert!(dock_layout(&bundle(json!([{"panels": ["color"], "active": -1}])), "L").is_none());
    }

    #[test]
    fn an_empty_group_and_an_unknown_panel_are_refused() {
        assert!(dock_layout(&bundle(json!([{"panels": [], "active": 0}])), "L").is_none());
        assert!(dock_layout(&bundle(json!([{"panels": ["nope"], "active": 0}])), "L").is_none());
    }

    /// A dock with no groups is no dock: `{"groups":[]}` would hand a shell an
    /// empty column to draw and call it opened (#316's review, item 2).
    #[test]
    fn a_dock_with_no_groups_is_refused() {
        assert!(dock_layout(&bundle(json!([])), "L").is_none());
    }

    #[test]
    fn events_of_defaults_omitted_event_to_click() {
        let node = json!({"behavior": [{"do": [{"dispatch": "select"}]}]});
        assert_eq!(super::events_of(&node), vec![json!("click")]);
        let both = json!({"behavior": [{"do": []}, {"event": "click", "do": []}, {"event": "double_click", "do": []}]});
        assert_eq!(super::events_of(&both), vec![json!("click"), json!("double_click")]);
    }
}
