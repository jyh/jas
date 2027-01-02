//! W2b-17 (fork F-J): the Symbols and Concepts panels' verbs, web-free.
//!
//! Until 2026-10-26 their YAML actions were `log` stubs and the verbs ran
//! here, through a `run` the web's `dispatch_action` and the engine's
//! `EngineHost` both called. Each now runs its YAML, and this module builds
//! the value-in-op ops those `doc.*` effects apply (minting ids where a verb
//! needs them): `doc.new_symbol` ([`run_new_symbol`]), `doc.place_instance`
//! ([`place_instance_ops`]), `doc.place_concept_instance`
//! ([`place_concept_instance_ops`]), `doc.set_concept_param`
//! ([`set_concept_param_ops`]), `doc.promote_to_concept`
//! ([`promote_to_concept_ops`]), `doc.apply_concept_operation`
//! ([`apply_concept_operation_ops`]) and `doc.delete_symbol`
//! ([`delete_symbol_ops`]), `doc.redefine_symbol` ([`redefine_symbol_ops`]),
//! `doc.duplicate_symbol` ([`run_duplicate_symbol`]) and
//! `doc.detach_instances` ([`detach_instances_ops`]). The panel selections are the YAML's to read and
//! write (`panel.selected_symbol`, `set_panel_state`).

use serde_json::{json, Map, Value};

use crate::document::artboard::{generate_element_id, mint_unique_ids};
use crate::document::document::{Document, ElementPath, SelectionKind};
use crate::document::model::Model;
use crate::document::op_apply::op_apply;
use crate::geometry::element::{Element, Transform};
use crate::geometry::live::LiveVariant;
use crate::interpreter::expr::eval;
use crate::interpreter::expr_types::Value as EVal;
use crate::interpreter::workspace::Workspace;

/// The one op the Symbols panel's Delete Symbol applies (`doc.delete_symbol`
/// in actions.yaml, SYMBOLS.md §7), or `None` unless `master` names a master
/// in the store: `delete_symbol` of that id. Its instances are left in place,
/// resolving to nothing. Whether to ask first is the YAML's
/// (`active_document.symbol_usage`). The reference's `delete_symbol_ops`.
pub fn delete_symbol_ops(doc: &crate::document::document::Document, master: &str) -> Option<Vec<Value>> {
    doc.symbols.iter().any(|e| e.common().id.as_deref() == Some(master))
        .then(|| vec![json!({"op": "delete_symbol", "master_id": master})])
}

/// The Symbols panel's Place Instance (`doc.place_instance` in actions.yaml,
/// SYMBOLS.md §7), as value-in-op ops: `place_instance` of `master` with a
/// freshly minted reference id, then the move by `offset` that keeps it off the
/// instance already there. Nothing into a locked active layer. The move is for
/// the reference alone: where the placing did not select it (it went into the
/// mask being edited) nothing is moved.
pub fn place_instance(model: &mut Model, master: &str, offset: f64) {
    if model.document().active_layer_locked() {
        return;
    }
    let mut existing = model.document().element_ids();
    let Some(ids) = mint_unique_ids(1, &mut existing, &mut || generate_element_id(None)) else { return };
    let _ = op_apply(model, &json!({"op": "place_instance", "master_id": master, "ref_id": ids[0]}));
    let doc = model.document();
    let placed = matches!(doc.selection.as_slice(), [es]
        if doc.get_element(&es.path).is_some_and(|e| e.common().id.as_ref() == Some(&ids[0])));
    if placed {
        let _ = op_apply(model, &json!({"op": "move_selection", "dx": offset, "dy": offset}));
    }
}

/// The one value-in-op op Make Symbol applies (`doc.new_symbol` in
/// actions.yaml, SYMBOLS.md §7), or `None` unless exactly ONE element is
/// wholly selected, or the mint fails: `make_symbol` of its path with a minted
/// master id and reference id. The reference's `new_symbol_ops`.
pub fn new_symbol_ops(doc: &crate::document::document::Document) -> Option<Vec<Value>> {
    let [es] = doc.selection.as_slice() else { return None };
    if es.kind != SelectionKind::All {
        return None;
    }
    let mut existing = doc.element_ids();
    let ids = mint_unique_ids(2, &mut existing, &mut || generate_element_id(None))?;
    Some(vec![json!({"op": "make_symbol", "path": es.path, "master_id": ids[0], "ref_id": ids[1]})])
}

/// The master a Make Symbol at `path` made, read AFTER the op: make_symbol
/// keeps an element's own id as the master key, so the minted id is not
/// always the master. The target of the reference now at `path`, else `None`.
/// The reference's `new_symbol_master`.
pub fn new_symbol_master(doc: &crate::document::document::Document, path: &[usize]) -> Option<String> {
    match doc.get_element(&path.to_vec()) {
        Some(Element::Live(LiveVariant::Reference(r))) => Some(r.target.0.clone()),
        _ => None,
    }
}

/// Run Make Symbol on `model` (`doc.new_symbol`): its op, then the master it
/// made, for an `as:` name (`None` when nothing ran). Both Rust runners call it.
pub fn run_new_symbol(model: &mut Model) -> Option<String> {
    let ops = new_symbol_ops(model.document())?;
    let path: Vec<usize> = ops[0]["path"].as_array()?.iter()
        .filter_map(|v| v.as_u64().map(|n| n as usize)).collect();
    for op in &ops {
        let _ = op_apply(model, op);
    }
    new_symbol_master(model.document(), &path)
}

/// The effects that give back a master's id, which exists only AFTER their op,
/// so both Rust runners run them through [`run_maker`] when an `as:` name
/// binds it.
pub const MAKERS: [&str; 2] = ["doc.new_symbol", "doc.duplicate_symbol"];

/// Run one of [`MAKERS`] on `model`: the id of the master it made, or `None`.
pub fn run_maker(verb: &str, spec: &Value, eval: &dyn Fn(&str) -> EVal, model: &mut Model) -> Option<String> {
    if verb == "doc.new_symbol" {
        return run_new_symbol(model);
    }
    let EVal::Str(master) = eval(spec.get("master").and_then(Value::as_str)?) else { return None };
    run_duplicate_symbol(model, &master)
}

/// What the Symbols panel calls the master at `index`: its name, or `Symbol`
/// and its place from 1.
pub fn symbol_label(index: usize, master: &Element) -> String {
    match master.common().name.as_deref() {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => format!("Symbol {}", index + 1),
    }
}

/// Duplicate Symbol (`doc.duplicate_symbol` in actions.yaml, PANELS.md): the
/// op `duplicate_symbol` of `master` with a minted id, named as the panel
/// shows the master with `copy` after it. The copy's id, or `None` (nothing
/// ran) when `master` names no master. The reference's `duplicate_symbol_ops`.
pub fn run_duplicate_symbol(model: &mut Model, master: &str) -> Option<String> {
    let doc = model.document();
    let at = doc.symbols.iter().position(|m| m.common().id.as_deref() == Some(master))?;
    let name = format!("{} copy", symbol_label(at, &doc.symbols[at]));
    let id = mint_unique_ids(1, &mut doc.element_ids(), &mut || generate_element_id(None))?.remove(0);
    let _ = op_apply(model, &json!({"op": "duplicate_symbol", "master_id": master, "new_id": id, "name": name}));
    Some(id)
}

/// The element Redefine Symbol takes: the one selected, whole and no layer.
fn redefining(doc: &Document) -> Option<(&ElementPath, &Element)> {
    let [es] = doc.selection.as_slice() else { return None };
    let elem = doc.get_element(&es.path).filter(|e| es.kind == SelectionKind::All && !matches!(e, Element::Layer(_)))?;
    Some((&es.path, elem))
}

/// `active_document.redefinable_symbols` (runtime_contexts.yaml): the masters
/// the selected element can become, those it shows neither whole nor in part.
/// The reference's `redefinable_symbols`.
pub fn redefinable_symbols(doc: &Document) -> Vec<String> {
    let Some((_, elem)) = redefining(doc).filter(|_| !doc.symbols.is_empty()) else { return vec![] };
    use crate::document::dependency_index::{ids_shown_by, ids_within};
    let shown = ids_shown_by(doc, elem);
    doc.symbols.iter().filter(|m| ids_within(m).is_disjoint(&shown)).filter_map(|m| m.common().id.clone()).collect()
}

/// How far the element at `path` moves on the page so that the middle of its
/// box, seen in its parent, lies on the middle of `master`'s. `None` where one
/// has no box, it lies there, or a transform flattens it, so that it cannot go
/// everywhere.
fn onto_master(doc: &Document, path: &ElementPath, elem: &Element, master: &Element) -> Option<(f64, f64)> {
    use crate::geometry::element::{box_in_parent, resolved_bounds_with};
    let resolver = crate::document::id_index::DocResolver::new(doc);
    let middle = |e: &Element| {
        let (x, y, w, h) = box_in_parent(e, resolved_bounds_with(e, &resolver, Element::geometric_bounds)?);
        Some((x + w / 2.0, y + h / 2.0))
    };
    let ((mx, my), (ex, ey)) = (middle(master)?, middle(elem)?);
    let frame = |own| crate::document::evaluated_bounds::accumulated_transform(doc, path, own).unwrap_or_default();
    let around = frame(false);
    frame(true).inverse()?;
    let (dx, dy) = (mx - ex, my - ey);
    let on_page = (around.a * dx + around.c * dy, around.b * dx + around.d * dy);
    (on_page != (0.0, 0.0) && on_page.0.is_finite() && on_page.1.is_finite()).then_some(on_page)
}

/// Redefine Symbol (`doc.redefine_symbol` in actions.yaml, LIVE.md), as
/// value-in-op ops: the master's name on the selected element, the move that
/// keeps the other instances where they are, `redefine` with the element's own
/// id for the instance (or a minted one), and the move back. Empty unless
/// `master` is one of [`redefinable_symbols`]. The reference's
/// `redefine_symbol_ops`.
pub fn redefine_symbol_ops(doc: &Document, master: &str) -> Vec<Value> {
    if !redefinable_symbols(doc).iter().any(|id| id == master) {
        return vec![];
    }
    let (Some((path, elem)), Some(old)) =
        (redefining(doc), doc.symbols.iter().find(|m| m.common().id.as_deref() == Some(master))) else { return vec![] };
    let Some(ref_id) = elem.common().id.clone().or_else(||
        mint_unique_ids(1, &mut doc.element_ids(), &mut || generate_element_id(None)).map(|mut ids| ids.remove(0)))
        else { return vec![] };
    let mut ops = vec![];
    if elem.common().name != old.common().name {
        ops.push(json!({"op": "set_element_name", "path": path, "name": old.common().name.as_deref().unwrap_or("")}));
    }
    let moved = onto_master(doc, path, elem, old);
    ops.extend(moved.map(|(dx, dy)| json!({"op": "move_selection", "dx": dx, "dy": dy})));
    ops.push(json!({"op": "redefine", "master_id": master, "path": path, "ref_id": ref_id}));
    ops.extend(moved.map(|(dx, dy)| json!({"op": "move_selection", "dx": -dx, "dy": -dy})));
    ops
}

/// The instances Detach Instance takes: the wholly selected references that
/// show something. Their number is `active_document.selected_instances`. The
/// reference's `selected_instances`.
pub fn selected_instances(doc: &Document) -> Vec<(&ElementPath, Option<&str>)> {
    let resolver = crate::document::id_index::DocResolver::new(doc);
    doc.selection.iter().filter(|es| es.kind == SelectionKind::All).filter_map(|es| match doc.get_element(&es.path) {
        Some(Element::Live(LiveVariant::Reference(r))) if r.drawn(&resolver).is_some() =>
            Some((&es.path, r.common.id.as_deref())),
        _ => None,
    }).collect()
}

/// Detach Instance (`doc.detach_instances` in actions.yaml, LIVE.md): `detach`
/// of each of [`selected_instances`], which then gets the instance's id again.
/// The reference's `detach_instances_ops`.
pub fn detach_instances_ops(doc: &Document) -> Vec<Value> {
    selected_instances(doc).into_iter().flat_map(|(path, id)| [
        Some(json!({"op": "detach", "path": path})),
        id.map(|id| json!({"op": "assign_id", "path": path, "id": id})),
    ]).flatten().collect()
}

/// A concept's declared default params (`params: [{name, default}]`) as a
/// params object. The reference's `document.controller.concept_default_params`.
pub fn concept_default_params(concept: &Value) -> Map<String, Value> {
    let mut defaults = Map::new();
    for p in concept.get("params").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(name), Some(def)) = (p.get("name").and_then(Value::as_str), p.get("default")) {
            defaults.insert(name.to_string(), def.clone());
        }
    }
    defaults
}

/// The one value-in-op op the Concepts panel's Place Instance applies
/// (`doc.place_concept_instance` in actions.yaml): `place_concept_instance` of
/// `concept_id` with its declared default params and a freshly minted id
/// (CONCEPTS.md §6), or `None` when the registry does not declare the concept
/// or the mint fails. The reference's `place_concept_instance_ops`.
pub fn place_concept_instance_ops(doc: &crate::document::document::Document, concept_id: &str) -> Option<Vec<Value>> {
    let concept = Workspace::load().and_then(|w| w.concept(concept_id).cloned())?;
    let mut existing = doc.element_ids();
    let ids = mint_unique_ids(1, &mut existing, &mut || generate_element_id(None))?;
    Some(vec![json!({
        "op": "place_concept_instance",
        "concept_id": concept_id,
        "params": Value::Object(concept_default_params(&concept)),
        "elem_id": ids[0],
    })])
}

/// A committed concept-param value as a finite number: a number, or a string
/// that is exactly a decimal number (`9`, `-2.5`, `1e3`; never `inf`, `NaN`
/// or a padded one); anything else `None`. The reference's
/// `concept_param_value`.
pub fn concept_param_value(value: &EVal) -> Option<f64> {
    let v = match value {
        EVal::Number(n) => *n,
        EVal::Str(s) if is_decimal(s) => s.parse::<f64>().ok()?,
        _ => return None,
    };
    v.is_finite().then_some(v)
}

/// `[+-]?(digits[.digits?] | .digits)([eE][+-]?digits)?`, the reference's
/// pattern.
fn is_decimal(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| { let st = *i; while *i < b.len() && b[*i].is_ascii_digit() { *i += 1; } *i - st };
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') { i += 1; }
    let int = digits(&mut i);
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' { i += 1; frac = digits(&mut i); }
    if int == 0 && frac == 0 { return false; }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') { i += 1; }
        if digits(&mut i) == 0 { return false; }
    }
    i == b.len()
}

/// The one value-in-op op a Concepts-panel parameter field's commit applies
/// (`doc.set_concept_param` in actions.yaml): `set_concept_param` of the one
/// selected generated instance (CONCEPTS.md §6.4), or `None` unless `value` is
/// a finite number ([`concept_param_value`]) and exactly one generated instance
/// is selected. The reference's `set_concept_param_ops`.
pub fn set_concept_param_ops(doc: &crate::document::document::Document, name: &str, value: &EVal) -> Option<Vec<Value>> {
    let value = concept_param_value(value)?;
    let [es] = doc.selection.as_slice() else { return None };
    let Some(Element::Live(LiveVariant::Generated(_))) = doc.get_element(&es.path) else { return None };
    Some(vec![json!({"op": "set_concept_param", "path": es.path, "name": name, "value": value})])
}

/// The one value-in-op op a Concepts-panel operation button applies
/// (`doc.apply_concept_operation` in actions.yaml, CONCEPTS.md §9), or `None`
/// unless exactly one generated instance is selected and its concept declares
/// the operation `op_id` whose `set:` expressions, evaluated over the
/// instance's CURRENT params (bound under `param`), give at least one number:
/// `apply_concept_operation` of its path with those numbers as `changes`. An
/// expression that is not a string or not a number is skipped, and so is a
/// number equal to the param's current value: an operation that changes
/// nothing builds no op (Remove Side at 3). The reference's
/// `apply_concept_operation_ops`.
pub fn apply_concept_operation_ops(doc: &crate::document::document::Document, op_id: &str) -> Option<Vec<Value>> {
    let [es] = doc.selection.as_slice() else { return None };
    let path = es.path.clone();
    let Some(Element::Live(LiveVariant::Generated(ge))) = doc.get_element(&path).cloned() else {
        return None;
    };
    let changes = Workspace::load().and_then(|w| w.concept(&ge.concept_id).cloned()).and_then(|c| {
        let operation = c.get("operations")?.as_array()?.iter()
            .find(|o| o.get("id").and_then(Value::as_str) == Some(op_id))?.clone();
        let set = operation.get("set")?.as_object()?.clone();
        let ctx = json!({"param": ge.params.clone()});
        let mut changes = Map::new();
        for (name, expr_v) in &set {
            if let Some(src) = expr_v.as_str() {
                // A change equal to the current value is no change.
                if let EVal::Number(n) = eval(src, &ctx) {
                    if ge.params.get(name).and_then(Value::as_f64) != Some(n) {
                        changes.insert(name.clone(), json!(n));
                    }
                }
            }
        }
        Some(changes)
    });
    let changes = changes.filter(|c| !c.is_empty())?;
    Some(vec![json!({
        "op": "apply_concept_operation",
        "path": path,
        "op_id": op_id,
        "changes": Value::Object(changes),
    })])
}

/// Promote the single selected polygon or polyline to a generated concept
/// instance (CONCEPTS.md §10): try each registered concept's `fitter` over the
/// element's WORLD-space points, in sorted-id order, and take the first match.
/// A no-match is a silent no-op.
/// The one op Object > Promote to Concept applies (`doc.promote_to_concept`
/// in actions.yaml, CONCEPTS.md §10), or `None` unless exactly one polygon or
/// polyline is selected and a registered concept's fitter matches it: the
/// element's transform baked into its points, concepts in sorted-id order,
/// the first fitter returning k params + cx, cy, rot wins, placed at
/// translate(cx, cy) · rotate(rot). The reference's `promote_to_concept_ops`.
pub fn promote_to_concept_ops(doc: &crate::document::document::Document) -> Option<Vec<Value>> {
    let [es] = doc.selection.as_slice() else { return None };
    let path = es.path.clone();
    let elem = doc.get_element(&path).cloned()?;
    let raw_points: Vec<(f64, f64)> = match &elem {
        Element::Polygon(p) => p.points.clone(),
        Element::Polyline(p) => p.points.clone(),
        _ => return None,
    };
    let pts: Vec<(f64, f64)> = match elem.common().transform.as_ref() {
        Some(t) => raw_points.iter().map(|(x, y)| t.apply_point(*x, *y)).collect(),
        None => raw_points,
    };
    let ctx = json!({"shape": {"points": pts.iter().map(|(x, y)| json!([*x, *y])).collect::<Vec<_>>()}});
    let ws = Workspace::load()?;
    let registry = ws.concepts()?;
    let mut ids: Vec<&String> = registry.keys().collect();
    ids.sort();
    let mut chosen: Option<(String, Value, f64, f64, f64)> = None;
    for id in ids {
        let concept = &registry[id];
        let Some(fitter) = concept.get("fitter").and_then(Value::as_str) else { continue };
        let EVal::List(items) = eval(fitter, &ctx) else { continue };
        let names: Vec<String> = concept.get("params").and_then(Value::as_array)
            .map(|ps| ps.iter().filter_map(|p| p.get("name").and_then(Value::as_str).map(String::from))
                .collect())
            .unwrap_or_default();
        let k = names.len();
        if items.len() < k + 3 {
            continue; // malformed fitter output (need params + cx, cy, rot)
        }
        let nums: Vec<f64> = items.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect();
        let mut p = Map::new();
        for (i, name) in names.iter().enumerate() {
            p.insert(name.clone(), json!(nums[i]));
        }
        chosen = Some((id.clone(), Value::Object(p), nums[k], nums[k + 1], nums[k + 2]));
        break;
    }
    let (concept_id, params, cx, cy, rot) = chosen?;
    // Placement: translate(cx, cy) * rotate(rot).
    let t = Transform::translate(cx, cy).multiply(&Transform::rotate(rot));
    Some(vec![json!({
        "op": "promote_to_concept",
        "path": path,
        "concept_id": concept_id,
        "params": params,
        "transform": [t.a, t.b, t.c, t.d, t.e, t.f],
    })])
}
