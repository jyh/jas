//! The ONE expansion of a `foreach` node into its rows (W2b-16, the block's S8:
//! plan rows and behavior rows must expand from one scope).
//!
//! The plan's layout (`panel_layout`), its bound values (`bind_values`) and the
//! engine's path resolver (`panel_behavior`) all call [`row_scopes`], so a path
//! `[..., i]` names the same row, bound to the same item, in all three.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use super::expr::eval;
use super::expr_types::Value as EVal;

/// The per-row scopes a `foreach` node expands to, in order. Row `i` is `ctx`
/// with the node's `as` variable (default `item`) bound to item `i` of
/// `eval(foreach.source, ctx)`: an object item as it is, any other item as
/// `{"_value": item}`, and either one with `_index: i`. `None` when the node is
/// not a foreach (no `foreach` object, or no `do` template). A source that does
/// not evaluate to a list has no rows.
///
/// A row holds a copy of all of `ctx`, so that an event on it can run any
/// action. In a scope made by [`for_a_plan`] it holds what its template names.
pub fn row_scopes(node: &Value, ctx: &Value) -> Option<Vec<Value>> {
    let (items, var) = source_items(node, ctx)?;
    let whole = ctx.as_object().cloned().unwrap_or_default();
    let base = if whole.contains_key(FOR_A_PLAN) { named_by(&node["do"], whole) } else {
        #[cfg(test)]
        WHOLE_ROWS.with(|n| n.set(n.get() + items.len()));
        whole
    };
    Some(items.into_iter().enumerate().map(|(i, item)| bind_row(base.clone(), var, i, item)).collect())
}

#[cfg(test)]
thread_local! {
    /// How many rows this thread has given a copy of the whole scope, in lists.
    pub(crate) static WHOLE_ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The scope of the first row whose item answers `is` (its index, its item),
/// without making the others: the row that [`row_scopes`] has at that index.
/// `None` when the node is not a foreach, `Some(None)` when no row answers.
pub fn row_scope_where(node: &Value, ctx: &Value, is: impl Fn(usize, &Value) -> bool) -> Option<Option<Value>> {
    let (items, var) = source_items(node, ctx)?;
    let found = items.into_iter().enumerate().find(|(i, item)| is(*i, item));
    Some(found.map(|(i, item)| bind_row(ctx.as_object().cloned().unwrap_or_default(), var, i, item)))
}

/// What a `foreach` node repeats over, and the name each item is bound to.
fn source_items<'a>(node: &'a Value, ctx: &Value) -> Option<(Vec<Value>, &'a str)> {
    let spec = node.get("foreach").filter(|v| v.is_object())?;
    node.get("do").filter(|v| !v.is_null())?;
    let src = spec.get("source").and_then(|v| v.as_str()).unwrap_or("");
    let var = spec.get("as").and_then(|v| v.as_str()).unwrap_or("item");
    let items = match eval(src, ctx) { EVal::List(v) => v, _ => vec![] };
    Some((if node["type"] == "tree_view" && ctx.get(TREES_AS_SEEN).is_some() { rows_of_a_tree(node, items, ctx) } else { items }, var))
}

/// The scope key under which a `tree_view` has the rows that a person sees, and
/// not all that its source lists. An engine whose shell draws the plan sets it;
/// the web and the Mac app draw their trees themselves, and the corpora that all
/// three read have the whole list.
pub(crate) const TREES_AS_SEEN: &str = "_trees_as_seen";

/// The rows of a `tree_view` as its binds `type_filter`, `isolation_root` and
/// `search_query` leave them ([`super::document_views::tree_rows_drawn`]).
fn rows_of_a_tree(node: &Value, rows: Vec<Value>, ctx: &Value) -> Vec<Value> {
    let bound = |key: &str| node["bind"][key].as_str().map_or(EVal::Null, |e| eval(e, ctx));
    let query = match bound("search_query") { EVal::Str(s) => s, _ => String::new() };
    let checked = match bound("type_filter") {
        EVal::List(l) => l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect(),
        _ => HashSet::new(),
    };
    let alone = match bound("isolation_root") {
        EVal::Path(p) => Some(p),
        EVal::List(l) => l.iter().map(|i| i.as_u64().map(|i| i as usize)).collect(),
        _ => None,
    };
    super::document_views::tree_rows_drawn(rows, &query, &checked, alone.as_deref())
}

/// `base` with `item`, the `i`-th, bound to `var`.
fn bind_row(mut base: Map<String, Value>, var: &str, i: usize, item: Value) -> Value {
    let mut data = match item {
        Value::Object(m) => m,
        other => {
            let mut m = Map::new();
            m.insert("_value".to_string(), other);
            m
        }
    };
    data.insert("_index".to_string(), json!(i));
    base.insert(var.to_string(), Value::Object(data));
    // Ruling 1054: the row's OWN loop variable, innermost wins, so a
    // foreach widget's id template may resolve from it and nothing else.
    base.insert(ROW_AS.to_string(), json!(var));
    Value::Object(base)
}

/// The scope key that says what is read in this scope is drawn and not acted
/// on ([`for_a_plan`]).
const FOR_A_PLAN: &str = "_for_a_plan";

/// `ctx` for what is only drawn, a panel's plan and its bound values: each row
/// of a list holds what its template names, and not a copy of the whole scope.
/// The scope of the Layers panel holds a row for every element of the drawing,
/// so the plan of 400 shapes took 1 GB and 2.8 s and one of 2,000 took 20 GB,
/// and as much again at every click (row 580). A press is sent by its path, and
/// its actions run in the whole scope ([`row_scope_where`]).
pub fn for_a_plan(ctx: &Value) -> Value {
    let mut out = ctx.clone();
    if let Some(m) = out.as_object_mut() {
        m.insert(FOR_A_PLAN.to_string(), Value::Bool(true));
    }
    out
}

/// The scope's namespaces whose keys a template reaches by name. `dialog` is
/// not one: the plan reads `dialog.radio_channel` for a colour field that does
/// not say so.
const NAMED_NAMESPACES: &[&str] = &["active_document", "data", "panel", "state", "theme", "workspace"];

/// `scope` without the keys of [`NAMED_NAMESPACES`] that `template` does not
/// name. A `description` is prose, which nothing evaluates. Whole for a
/// template with `items`: the check on a menu's item reads what its ACTION
/// names (`widget_commit::action_in_force`).
fn named_by(template: &Value, mut scope: Map<String, Value>) -> Map<String, Value> {
    /// The strings under `v`; false when it has `items`.
    fn strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) -> bool {
        match v {
            Value::String(s) => out.push(s),
            Value::Array(a) => return a.iter().all(|x| strings(x, out)),
            Value::Object(m) => return m.iter().all(|(k, x)| k == "description" || (k != "items" && strings(x, out))),
            _ => {}
        }
        true
    }
    let mut texts = vec![];
    if strings(template, &mut texts) {
        let names = super::named_scope::Names::of(texts);
        for ns in NAMED_NAMESPACES {
            if let Some(Value::Object(m)) = scope.get_mut(*ns) {
                m.retain(|k, _| names.key(ns, k));
            }
        }
    }
    scope
}

/// The scope key naming a row's OWN loop variable, innermost wins (ruling 1054).
/// [`row_scopes`] writes it; [`row_id`] reads it.
pub const ROW_AS: &str = "_row_as";

/// Ruling 1054 (D12's withholding half, narrowed): a foreach widget's id
/// template resolves per row when EVERY `{{...}}` in it is a plain path from
/// the row's own loop variable ([`ROW_AS`], innermost) to a non-empty string or
/// a number. Anything else (state, an outer loop's variable, a missing key, an
/// expression) is None, and the id stays withheld and named. The ONE resolver:
/// the engine's plan (`panel_plan`) and the web's native canvas tab strip call
/// it, and the Swift twin (`rowId`, RowId.swift) ports it arm for arm (row 302).
pub fn row_id(template: &str, ctx: &Value) -> Option<String> {
    let var = ctx.get(ROW_AS)?.as_str()?;
    let row = ctx.get(var)?;
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let j = rest[i..].find("}}")?;
        let expr = rest[i + 2..i + j].trim();
        let mut parts = expr.split('.');
        if parts.next()? != var {
            return None;
        }
        let mut v = row;
        let mut depth = 0;
        for p in parts {
            if p.is_empty() || !p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            v = v.get(p)?;
            depth += 1;
        }
        if depth == 0 {
            return None;
        }
        match v {
            Value::String(s) if !s.is_empty() => out.push_str(s),
            Value::Number(n) => out.push_str(&n.to_string()),
            _ => return None,
        }
        rest = &rest[i + j + 2..];
    }
    out.push_str(rest);
    Some(out)
}

/// Row 316 (309d): the accessible label a shell gives an element, from its
/// `summary` (SCHEMA.md: "a shell's accessible name"). A literal summary is
/// itself; a templated one resolves by [`row_id`], the plan's rule (only the
/// row's own variable, a plain path, a non-empty value), or is withheld; an
/// absent, empty or non-string summary is no label. Never a raw template.
pub fn ax_label(node: &Value, ctx: &Value) -> Option<String> {
    let summary = node.get("summary")?.as_str()?;
    if summary.is_empty() {
        return None;
    }
    if !summary.contains("{{") {
        return Some(summary.to_string());
    }
    row_id(summary, ctx)
}

/// Row 318: which leaf kinds take their spec `summary` as their accessible
/// name, the shared fixture `workspace/tests/leaf_name_kinds.yaml` (row 321)
/// as a table, pinned to it by `the_leaf_name_table_equals_the_spec_fixture`
/// (the Windows twin is `PanelWire.LeafNameKinds`, pinned by its C# arm).
/// A kind with no visible label of its own (an input, a select, a slider, a
/// swatch, a preview, a bar, a group, an icon button) takes it; a kind that
/// names itself (its text, its label) or is decoration does not.
pub const LEAF_NAME_KINDS: &[(&str, bool)] = &[
    ("number_input", true), ("length_input", true), ("text_input", true), ("select", true),
    ("icon_select", true), ("combo_box", true), ("dropdown", true), ("slider", true),
    ("color_swatch", true), ("placeholder", true), ("element_preview", false), ("brush_preview", true), ("page_preview", true),
    ("color_bar", true), ("color_hue_bar", true), ("color_gradient", true), ("gradient_slider", true),
    ("gradient_tile", true), ("text", false), ("button", false), ("icon_button", true),
    ("toggle", true), ("checkbox", true), ("radio", true), ("radio_group", true),
    ("icon_button_group", true), ("reference_point_widget", true), ("icon", false),
    ("separator", false), ("spacer", false),
];

/// Row 332: the leaf kinds drawn only for the eye, the shared fixture's
/// `decoration` column (`workspace/tests/leaf_name_kinds.yaml`), pinned to it
/// by `the_leaf_name_table_equals_the_spec_fixture` (Swift `decorationKinds`,
/// Windows `PanelWire.DecorationKinds`). A decoration kind takes no summary and
/// is hidden from a screen reader: the control beside it carries the name.
/// Row 338: `element_preview` is drawn only as the Layers row's thumbnail,
/// beside the name text that names the row.
pub const DECORATION_KINDS: &[&str] = &["element_preview", "icon", "separator", "spacer"];

/// Row 318: the kinds whose visible `label`, when they have one, is their
/// name, so a summary names only a label-less one (Windows `LabelledKinds`).
pub const LABELLED_KINDS: &[&str] = &["toggle", "checkbox", "radio"];

/// Row 318: the accessible name a web or Mac shell gives a LEAF: its summary
/// ([`ax_label`], so a template resolves by the row rule or is withheld) when
/// its kind takes one (`LEAF_NAME_KINDS`), except a labelled kind that shows a
/// non-empty `label`. None for any other leaf, and for an unknown kind. The
/// Windows twin is `PanelWire.LeafName`.
pub fn leaf_ax_label(node: &Value, ctx: &Value) -> Option<String> {
    let kind = node.get("type")?.as_str()?;
    if !LEAF_NAME_KINDS.iter().any(|(k, takes)| *k == kind && *takes) {
        return None;
    }
    let labelled = node.get("label").and_then(Value::as_str).is_some_and(|l| !l.is_empty());
    if labelled && LABELLED_KINDS.contains(&kind) {
        return None;
    }
    ax_label(node, ctx)
}

/// Row 318: the accessible name of one option of a group leaf (a
/// `radio_group`'s or `icon_button_group`'s option, a reference point's cell):
/// its own label, or the group's label when that is empty. A one-option group
/// IS its control (the Color Picker's channel radios), so an empty label must
/// not leave the only pressable element unnamed. The Windows twin is
/// `PanelWire.OptionName` (row 317c).
pub fn option_ax_name(label: &str, group_label: Option<&str>) -> Option<String> {
    if !label.is_empty() {
        return Some(label.to_string());
    }
    group_label.filter(|g| !g.is_empty()).map(str::to_string)
}

/// Ruling 1054 condition 3: given every id one plan carries, each paired with
/// whether that carrier RESOLVED it, the ids to withhold from EVERY carrier:
/// a non-empty id carried more than once when at least one carrier resolved
/// it. Two static carriers of one id, with no resolution among them, are not
/// this rule's subject and keep their ids. One rule for the engine's plan and
/// the native strips (row 302).
pub fn duplicate_resolved_ids<'a>(carried: impl IntoIterator<Item = (&'a str, bool)>) -> HashSet<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    let mut resolved: HashSet<&str> = HashSet::new();
    for (id, was_resolved) in carried {
        if id.is_empty() {
            continue;
        }
        *count.entry(id).or_default() += 1;
        if was_resolved {
            resolved.insert(id);
        }
    }
    resolved.into_iter().filter(|id| count[id] > 1).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_binds_its_item_and_index_under_the_declared_name() {
        let node = json!({"foreach": {"source": "things", "as": "t"}, "do": {"type": "text"}});
        let ctx = json!({"things": [{"n": "a"}, 7], "keep": 1});
        let rows = row_scopes(&node, &ctx).expect("a foreach");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["t"], json!({"n": "a", "_index": 0}));
        assert_eq!(rows[1]["t"], json!({"_value": 7, "_index": 1}), "a non-object item");
        assert_eq!(rows[1]["keep"], 1, "the outer scope is kept");
    }

    /// Row 580: a row of a plan holds what its template names; any other row
    /// holds all of the scope.
    #[test]
    fn a_row_of_a_plan_holds_what_its_template_names() {
        let scope = json!({
            "active_document": {"tree": [1, 2], "count": 2}, "panel": {"open": [7], "mode": "a"},
            "data": {"libs": {"x": {"k": 1}}}, "state": {"tool": "pen"}, "brush": {"name": "outer"}, "flag": true,
        });
        let row = |template: Value| {
            let node = json!({"foreach": {"source": "active_document.tree", "as": "n"}, "do": template});
            let whole = row_scopes(&node, &scope).unwrap().remove(1);
            let mut want = scope.clone();
            want["n"] = json!({"_value": 2, "_index": 1});
            want[ROW_AS] = json!("n");
            assert_eq!(whole, want, "a row that is not for a plan holds all of it");
            let mut r = row_scopes(&node, &for_a_plan(&scope)).unwrap().remove(1);
            assert_eq!((&r["n"], &r[ROW_AS], &r["brush"], &r["flag"]), (&want["n"], &want[ROW_AS], &want["brush"], &want["flag"]));
            for k in ["n", ROW_AS, "brush", "flag", FOR_A_PLAN] {
                r.as_object_mut().unwrap().remove(k);
            }
            r
        };
        let none = json!({"active_document": {}, "panel": {}, "data": {}, "state": {}});
        let with = |ns: &str, v: Value| { let mut w = none.clone(); w[ns] = v; w };
        assert_eq!(row(json!({"type": "text", "content": "{{n._value}}"})), none, "only its own item");
        assert_eq!(row(json!({"bind": {"visible": "panel.mode == 'a'"}})), with("panel", json!({"mode": "a"})));
        assert_eq!(row(json!({"bind": {"visible": "panel == null"}})), with("panel", scope["panel"].clone()), "the namespace itself");
        assert_eq!(row(json!({"bind": {"visible": "panel['mode']"}})), with("panel", scope["panel"].clone()), "by an index");
        assert_eq!(row(json!({"children": [{"foreach": {"source": "data.libs[n].k", "as": "m"}, "do": {}}]})),
                   with("data", scope["data"].clone()), "what a list inside the row repeats over");
        // `selected_in`'s scope clause reads `panel.<scope>` from the bare word.
        assert_eq!(row(json!({"behavior": [{"effects": [{"select": {"scope": "mode"}}]}]})), with("panel", json!({"mode": "a"})));
        assert_eq!(row(json!({"description": "the panel, its tree and its open libs"})), none, "prose names nothing");
        assert_eq!(row(json!({"content": "{{element_at(path(0)).name}}"})),
                   with("active_document", scope["active_document"].clone()), "element_at reads the layers unnamed");
        let mut all = scope.clone();
        for k in ["brush", "flag"] {
            all.as_object_mut().unwrap().remove(k);
        }
        assert_eq!(row(json!({"items": [{"action": "set_mode"}]})), all, "an item's check reads what its action names");
    }

    /// One row's scope is the row the whole list has there.
    #[test]
    fn one_rows_scope_is_the_one_the_list_has() {
        let node = json!({"foreach": {"source": "things", "as": "t"}, "do": {"type": "text"}});
        let ctx = json!({"things": [{"n": "a"}, 7, {"n": "a"}], "keep": 1});
        let rows = row_scopes(&node, &ctx).unwrap();
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row_scope_where(&node, &ctx, |k, _| k == i).unwrap().as_ref(), Some(row));
        }
        assert_eq!(row_scope_where(&node, &ctx, |_, t| t["n"] == "a").unwrap().as_ref(), Some(&rows[0]), "the first that answers");
        assert_eq!(row_scope_where(&node, &ctx, |k, _| k == 3), Some(None), "past the end");
        assert_eq!(row_scope_where(&json!({"do": {}}), &ctx, |_, _| true), None, "not a foreach");
    }

    #[test]
    fn a_node_without_both_halves_is_not_a_foreach_and_a_non_list_has_no_rows() {
        assert!(row_scopes(&json!({"do": {}}), &json!({})).is_none());
        assert!(row_scopes(&json!({"foreach": {"source": "x"}}), &json!({})).is_none());
        let node = json!({"foreach": {"source": "x"}, "do": {"type": "text"}});
        assert_eq!(row_scopes(&node, &json!({"x": 3})), Some(vec![]));
        let rows = row_scopes(&node, &json!({"x": [1]})).unwrap();
        assert_eq!(rows[0]["item"]["_value"], 1, "the default name is `item`");
    }

    /// Row 318: the leaf-name table equals the spec fixture
    /// (`workspace/tests/leaf_name_kinds.yaml`, row 321), kind for kind and
    /// `takes_summary` for `takes_summary`, as the Windows table is pinned by
    /// the C# arm; and (row 332) `DECORATION_KINDS` equals its `decoration`
    /// column. The fixture is one row per line (its header says so), so a
    /// row line that does not parse is refused by name, and the floor keeps an
    /// unread file from agreeing with an empty table.
    #[test]
    fn the_leaf_name_table_equals_the_spec_fixture() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../workspace/tests/leaf_name_kinds.yaml");
        let text = std::fs::read_to_string(path).expect("the fixture");
        let mut fixture: Vec<(String, bool)> = Vec::new();
        let mut decoration: Vec<String> = Vec::new();
        let mut unparsed: Vec<String> = Vec::new();
        for line in text.lines().filter(|l| l.trim_start().starts_with("- {")) {
            let field = |key: &str| line.split(&format!("{key}: ")).nth(1)
                .map(|rest| rest.split([',', ' ', '}']).next().unwrap_or("").to_string());
            let takes = match field("takes_summary").as_deref() {
                Some("true") => Some(true),
                Some("false") => Some(false),
                _ => None,
            };
            // Row 332: `decoration` is on every row, never a default by omission.
            let deco = match field("decoration").as_deref() {
                Some("true") => Some(true),
                Some("false") => Some(false),
                _ => None,
            };
            match (field("kind"), takes, deco) {
                (Some(k), Some(t), Some(d)) if !k.is_empty() => {
                    if d {
                        decoration.push(k.clone());
                    }
                    fixture.push((k, t));
                }
                _ => unparsed.push(line.trim().to_string()),
            }
        }
        assert!(unparsed.is_empty(), "unparsed fixture rows: {unparsed:?}");
        assert!(fixture.len() >= 25, "read {} fixture row(s)", fixture.len());
        let mut table: Vec<(String, bool)> = LEAF_NAME_KINDS.iter().map(|(k, t)| (k.to_string(), *t)).collect();
        fixture.sort();
        table.sort();
        assert_eq!(table, fixture, "LEAF_NAME_KINDS against leaf_name_kinds.yaml");
        assert!(!decoration.is_empty(), "the fixture marks no decoration kind");
        let mut deco_table: Vec<String> = DECORATION_KINDS.iter().map(|k| k.to_string()).collect();
        decoration.sort();
        deco_table.sort();
        assert_eq!(deco_table, decoration, "DECORATION_KINDS against leaf_name_kinds.yaml's `decoration` column");
    }

    /// Row 318: a leaf is named by its summary when its kind takes one
    /// (`LEAF_NAME_KINDS`); a checkbox, toggle or radio only when it has no
    /// visible label; a kind that names itself, or decoration, never. The
    /// Windows twin is `PanelWire.LeafName` (rows 317a and 317c).
    #[test]
    fn leaf_ax_label_follows_the_leaf_name_rule() {
        let scope = json!({});
        let name = |el: Value| leaf_ax_label(&el, &scope);
        assert_eq!(name(json!({"type": "number_input", "summary": "Font size"})).as_deref(), Some("Font size"));
        assert_eq!(name(json!({"type": "slider", "summary": "Opacity"})).as_deref(), Some("Opacity"));
        assert_eq!(name(json!({"type": "icon_button", "summary": "Delete"})).as_deref(), Some("Delete"),
                   "row 318: an icon button's face is a picture");
        assert_eq!(name(json!({"type": "checkbox", "summary": "Print Process Cyan"})).as_deref(),
                   Some("Print Process Cyan"), "a label-less checkbox");
        assert_eq!(name(json!({"type": "checkbox", "summary": "Print Process Cyan", "label": "Process Cyan"})), None,
                   "a labelled checkbox is named by its label");
        assert_eq!(name(json!({"type": "toggle", "summary": "Bold", "label": ""})).as_deref(), Some("Bold"),
                   "an empty label is no label");
        assert_eq!(name(json!({"type": "text", "summary": "Rule"})), None, "its own text is its name");
        assert_eq!(name(json!({"type": "button", "summary": "Add"})), None, "its label is its name");
        assert_eq!(name(json!({"type": "separator", "summary": "Rule"})), None, "decoration");
        assert_eq!(name(json!({"type": "number_input"})), None, "no summary");
        assert_eq!(name(json!({"type": "warp_drive", "summary": "x"})), None, "an unknown kind takes nothing");
    }

    /// Row 318: an option is named by its label, or by its group's label when
    /// its own is empty (Windows `OptionName`'s arm reads the same four).
    #[test]
    fn option_ax_name_is_the_label_or_the_groups() {
        assert_eq!(option_ax_name("", Some("Show Hue on the color bar")).as_deref(), Some("Show Hue on the color bar"));
        assert_eq!(option_ax_name("Left", Some("Align")).as_deref(), Some("Left"));
        assert_eq!(option_ax_name("Left", None).as_deref(), Some("Left"));
        assert_eq!(option_ax_name("", None), None);
        assert_eq!(option_ax_name("", Some("")), None, "an empty group label is no name");
    }

    /// Row 316 (309d): the accessible label a shell gives an element is its
    /// `summary`: a literal is itself, a templated one resolves by `row_id`
    /// (the plan's rule) or is withheld, never a raw template; no summary, or
    /// an empty one, is no label. The Swift twin is `RowIdTests.swift`.
    #[test]
    fn ax_label_is_the_summary_resolved_by_the_row_rule() {
        let row = scope("node", json!({"name_or_type": "Rectangle", "name": ""}));
        let label = |summary: Value| ax_label(&json!({"type": "container", "summary": summary}), &row);
        assert_eq!(label(json!("Element hierarchy")).as_deref(), Some("Element hierarchy"), "a literal is itself");
        assert_eq!(label(json!("Select {{node.name_or_type}}")).as_deref(), Some("Select Rectangle"), "the row's own");
        assert_eq!(label(json!("{{g.k}}")), None, "an outer loop's variable is withheld");
        assert_eq!(label(json!("{{node.name}}")), None, "an empty value is withheld");
        assert_eq!(label(json!("")), None, "an empty summary is no label");
        assert_eq!(label(json!(3)), None, "a non-string is no label");
        assert_eq!(ax_label(&json!({"type": "container"}), &row), None, "no summary, no label");
    }

    /// Row 302 / ruling 1054: `row_id` is the ONE resolver of a foreach
    /// widget's id template (the engine plan, the web and the Mac call it or
    /// port it). Each row of this table is one law; the Swift twin is
    /// `RowIdTests.swift`, row for row.
    fn scope(var: &str, row: Value) -> Value {
        json!({"state": {"q": "z"}, "g": {"k": "G"}, var: row, ROW_AS: var})
    }

    #[test]
    fn row_id_resolves_only_plain_paths_from_the_rows_own_variable() {
        let row = json!({"k": "a", "n": 0, "f": 1.5, "e": "", "b": true, "o": {"p": "deep"}, "_index": 3});
        let s = scope("it", row);
        let cases: &[(&str, Option<&str>)] = &[
            ("b_{{it.k}}_{{it.n}}", Some("b_a_0")),   // a string and an integer
            ("x{{ it.k }}", Some("xa")),              // spaces inside the braces
            ("{{it.o.p}}", Some("deep")),             // a nested plain path
            ("t_{{it._index}}", Some("t_3")),         // the row's own index
            ("f_{{it.f}}", Some("f_1.5")),            // a float prints as serde prints it
            ("s_{{state.q}}", None),                  // state is not the row's variable
            ("o_{{g.k}}", None),                      // nor is an outer loop's
            ("m_{{it.nope}}", None),                  // a missing key
            ("e_{{it.e}}", None),                     // an empty string
            ("b_{{it.b}}", None),                     // a boolean
            ("o_{{it.o}}", None),                     // an object
            ("v_{{it}}", None),                       // the variable itself (depth 0)
            ("p_{{it.k|x}}", None),                   // anything but a plain path
            ("p_{{it.k + 1}}", None),
            ("u_{{it.k", None),                       // an unclosed brace
        ];
        for (t, want) in cases {
            assert_eq!(row_id(t, &s).as_deref(), *want, "template {t:?}");
        }
        assert_eq!(row_id("b_{{it.k}}", &json!({"it": {"k": "a"}})), None, "no row variable recorded, no resolution");
    }

    #[test]
    fn row_scopes_record_the_innermost_variable_for_row_id() {
        let node = json!({"foreach": {"source": "gs", "as": "g"}, "do": {"type": "text"}});
        let outer = row_scopes(&node, &json!({"gs": [{"k": "G"}]})).unwrap().remove(0);
        let inner_node = json!({"foreach": {"source": "g.items", "as": "it"}, "do": {"type": "text"}});
        let mut ctx = outer.clone();
        ctx["g"]["items"] = json!([{"k": "a"}]);
        let inner = row_scopes(&inner_node, &ctx).unwrap().remove(0);
        assert_eq!(row_id("{{g.k}}", &outer).as_deref(), Some("G"), "in the outer row, g is the row's own");
        assert_eq!(row_id("{{g.k}}", &inner), None, "in the inner row, g is an outer loop");
        assert_eq!(row_id("{{it.k}}", &inner).as_deref(), Some("a"));
    }

    /// Ruling 1054 condition 3, the rule's population: an id carried more than
    /// once is withheld from every carrier when at least one carrier RESOLVED
    /// it. Two STATIC carriers of one id are not this rule's, and the shipped
    /// plans carry many: a static id in a foreach template repeats once per row
    /// (Artboards' `ap_number`), so withholding them would strip real ids.
    #[test]
    fn duplicate_resolved_ids_names_only_collisions_a_resolution_took_part_in() {
        let got = duplicate_resolved_ids([
            ("d_x", false), ("d_x", true),   // static and resolved
            ("d_y", true), ("d_y", true),    // two rows
            ("s", false), ("s", false),      // two statics: not this rule's
            ("u", true),                     // resolved once
            ("", true), ("", true),          // a withheld id is no id
        ]);
        let mut got: Vec<String> = got.into_iter().collect();
        got.sort();
        assert_eq!(got, ["d_x", "d_y"]);
    }
}
