//! The Gradient panel's write to the selection, hosted without a web
//! dependency.
//!
//! The law is `transcripts/GRADIENT.md` §Fill-type coupling: a Gradient panel
//! edit writes a gradient onto the ACTIVE attribute (fill or stroke, per
//! `fill_on_top`) of every selected element, and when that attribute is solid
//! or none the first edit PROMOTES it, from the seed table's gradient
//! (`[C@0, #ffffff@100]`, linear, 0°, 100 %, classic, no dither). There is no
//! reference law: the Python interpreter has no Gradient panel write.
//!
//! This module is the ONE Rust implementation of the three pieces of that law:
//! reading what the selection holds ([`selection_gradient`]), the seed
//! ([`seed_gradient`]) and the write ([`apply_gradient_to_selection`]). The web
//! app keeps a panel struct, syncs it from the selection when the selection
//! changes and applies the whole struct after a `gradient_*` write; it calls
//! all three from `AppState`. The engine keeps no such struct, so on each
//! `gradient_*` global write it takes its base from the DOCUMENT, applies the
//! one written key, and writes the result ([`apply_render_key`]) — the
//! W2b-7 rule that a panel's scope comes from the document, not the store.
//! Until 2026-10-18 the engine had no `gradient_*` branch at all: a Gradient
//! panel act replayed ACCEPTED and changed nothing.

use crate::document::controller::Controller;
use crate::document::document::Document;
use crate::document::model::Model;
use crate::geometry::element::{Color, Gradient, GradientStop};
use serde_json::{json, Value};

/// The Gradient panel's id: the store scope its fields live in.
pub const GRADIENT_PANEL: &str = "gradient_panel_content";

/// The global `state.*` keys whose write reaches the selection: the six the
/// panel's widgets `set`, and the whole gradient that a library's tile does.
/// Swift's `gradientRenderKeys` is the same set.
pub const GRADIENT_RENDER_KEYS: &[&str] = &[
    "gradient_type", "gradient_angle", "gradient_aspect_ratio",
    "gradient_method", "gradient_dither", "gradient_stroke_sub_mode", VALUE_KEY,
];

/// The key whose value is a whole gradient, as a library holds it: its stops too,
/// and where a radial stands (GRADIENT.md, GRADIENT_TILE).
pub const VALUE_KEY: &str = "gradient_value";

/// A library's gradient: the canonical form but for its colours, which are the
/// YAML's `#rrggbb`. As a `set` writes it: a whole object is its JSON text in the
/// expression language. `None` without two stops. One from before there was a radius
/// reads as such a document does.
pub fn gradient_from_library(v: &Value) -> Option<Gradient> {
    let read = v.as_str().map(serde_json::from_str::<Value>);
    let v = match &read { Some(Ok(object)) => object, Some(Err(_)) => return None, None => v };
    let stops = stops_from_json(v.get("stops")?).filter(|s| s.len() >= 2)?;
    Some(Gradient { stops, ..*crate::geometry::test_json::parse_gradient(v)? })
}

/// True when `key` is one of [`GRADIENT_RENDER_KEYS`].
pub fn is_render_key(key: &str) -> bool {
    GRADIENT_RENDER_KEYS.contains(&key)
}

/// What the selection's active attribute holds, per GRADIENT.md
/// §Multi-selection.
#[derive(Debug, Clone, PartialEq)]
pub enum SelectionGradient {
    /// Nothing is selected.
    Empty,
    /// The elements disagree: two distinct gradients, or some gradient and
    /// some solid/none.
    Mixed,
    /// Every selected element carries this gradient.
    Uniform(Gradient),
    /// Every selected element is solid or none; the colour is the FIRST
    /// element's solid colour, the seed's first stop (`None` for none).
    Solid(Option<Color>),
}

/// Read the active attribute (`fill_on_top` ⇒ fill, else stroke) of every
/// selected element.
pub fn selection_gradient(doc: &Document, fill_on_top: bool) -> SelectionGradient {
    // A selected CONTAINER speaks for its paintable members at any depth, the
    // read twin of the write (which recurses into members), as
    // `selection_fill_summary` does for a fill. An empty container visits
    // nothing, so it contributes no value.
    let mut first: Option<Option<Gradient>> = None;
    let mut first_solid: Option<Color> = None;
    let mut mixed = false;
    for es in &doc.selection {
        let Some(elem) = doc.get_element(&es.path) else { continue };
        crate::geometry::element::for_each_paintable(elem, &mut |leaf| {
            if mixed {
                return;
            }
            let g = if fill_on_top { leaf.fill_gradient().cloned() } else { leaf.stroke_gradient().cloned() };
            if first_solid.is_none() && g.is_none() {
                first_solid = if fill_on_top { leaf.fill().map(|f| f.color) } else { leaf.stroke().map(|s| s.color) };
            }
            match &first {
                None => first = Some(g),
                Some(prev) if *prev != g => mixed = true,
                Some(_) => {}
            }
        });
        if mixed {
            return SelectionGradient::Mixed;
        }
    }
    match first {
        None => SelectionGradient::Empty,
        Some(Some(g)) => SelectionGradient::Uniform(g),
        Some(None) => SelectionGradient::Solid(first_solid),
    }
}

/// The seed table's gradient: from a solid colour `C`, `[C@0, #ffffff@100]`;
/// from none, `[#000000@0, #ffffff@100]`; linear, 0°, 100 %, classic, no
/// dither, within.
pub fn seed_gradient(solid: Option<Color>) -> Gradient {
    Gradient::seed(solid)
}

/// The one op the fill/stroke widget's Gradient button applies
/// (`doc.promote_to_gradient`, GRADIENT.md §Fill-type coupling: "ensure the
/// active attribute is a gradient object"): `promote_to_gradient` of the
/// active attribute, or none when promoting would change no selected element
/// (nothing selected, every member already a gradient, or no member able to
/// carry one), so a click that changes nothing builds no op. The op is
/// selection-relative: each member's seed is a function of the document it
/// applies to. The reference's `promote_to_gradient_ops`.
pub fn promote_to_gradient_ops(doc: &Document, fill_on_top: bool) -> Vec<Value> {
    use crate::geometry::element::{map_paintable, promote_leaf_to_gradient};
    let changes = doc.selection.iter().any(|es| {
        doc.get_element(&es.path)
            .is_some_and(|elem| map_paintable(elem, &|leaf| promote_leaf_to_gradient(leaf, fill_on_top)) != *elem)
    });
    if changes { vec![json!({"op": "promote_to_gradient", "fill_on_top": fill_on_top})] } else { Vec::new() }
}

/// The one op the fill/stroke widget's Color button applies after its null
/// guard (`doc.demote_to_solid`, GRADIENT.md §Demotion to solid):
/// `demote_to_solid` of the active attribute, or none when no selected member
/// holds a gradient there, so a click that changes nothing builds no op.
/// Selection-relative, as [`promote_to_gradient_ops`]. The reference's
/// `demote_to_solid_ops`.
pub fn demote_to_solid_ops(doc: &Document, fill_on_top: bool) -> Vec<Value> {
    use crate::geometry::element::{demote_leaf_to_solid, map_paintable};
    let changes = doc.selection.iter().any(|es| {
        doc.get_element(&es.path)
            .is_some_and(|elem| map_paintable(elem, &|leaf| demote_leaf_to_solid(leaf, fill_on_top)) != *elem)
    });
    if changes { vec![json!({"op": "demote_to_solid", "fill_on_top": fill_on_top})] } else { Vec::new() }
}

/// Write `g` onto the active attribute of every selected element. The solid
/// `fill` / `stroke` is left alone: it is the demote target.
pub fn apply_gradient_to_selection(model: &mut Model, fill_on_top: bool, g: Gradient) {
    // A selection that already holds exactly `g` is left alone: an equal write
    // would move the model's generation, and the engine door would report a
    // document change that did not happen (flask §518). No undo step was ever
    // at stake; the model's no-op rule drops an identical transaction.
    if let SelectionGradient::Uniform(held) = selection_gradient(model.document(), fill_on_top) {
        if held == g {
            return;
        }
    }
    let boxed = Some(Box::new(g));
    if fill_on_top {
        Controller::set_selection_fill_gradient(model, boxed);
    } else {
        Controller::set_selection_stroke_gradient(model, boxed);
    }
}

/// Set the field a render key names on `g` from a stored value. An enum
/// value outside its declared set, or a value of the wrong type, is refused
/// (returns false) and `g` is unchanged.
pub fn set_render_field(g: &mut Gradient, key: &str, value: &Value) -> bool {
    fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Option<T> {
        v.as_str().and_then(|s| serde_json::from_value(Value::String(s.into())).ok())
    }
    match key {
        "gradient_type" => parse(value).map(|t| g.gtype = t).is_some(),
        "gradient_angle" => value.as_f64().map(|n| g.angle = n).is_some(),
        "gradient_aspect_ratio" => value.as_f64().map(|n| g.aspect_ratio = n).is_some(),
        "gradient_method" => parse(value).map(|m| g.method = m).is_some(),
        "gradient_dither" => value.as_bool().map(|b| g.dither = b).is_some(),
        "gradient_stroke_sub_mode" => parse(value).map(|m| g.stroke_sub_mode = m).is_some(),
        VALUE_KEY => gradient_from_library(value).map(|whole| *g = whole).is_some(),
        _ => false,
    }
}

/// The engine's write: a `gradient_*` global was just written with `value`.
/// The base is what the selection holds — its shared gradient, or the seed
/// when it is solid/none (the promotion) — and the one key is applied on top.
/// A MIXED selection sets the field on each member's OWN gradient (a member
/// with none is promoted from its own seed): GRADIENT.md §Multi-selection,
/// "each control is evaluated independently". Nothing selected writes
/// nothing. Returns whether a gradient was written.
pub fn apply_render_key(model: &mut Model, fill_on_top: bool, key: &str, value: &Value) -> bool {
    let mut g = match selection_gradient(model.document(), fill_on_top) {
        SelectionGradient::Empty => return false,
        SelectionGradient::Uniform(g) => g,
        SelectionGradient::Solid(c) => seed_gradient(c),
        SelectionGradient::Mixed => {
            if !set_render_field(&mut seed_gradient(None), key, value) {
                return false;
            }
            map_member_gradients(model, fill_on_top, &|mut g| { set_render_field(&mut g, key, value); g });
            return true;
        }
    };
    if !set_render_field(&mut g, key, value) {
        return false;
    }
    apply_gradient_to_selection(model, fill_on_top, g);
    true
}

/// A member's active-attribute gradient: its own, or the seed its solid
/// colour (or none) promotes to.
pub(crate) fn member_gradient(leaf: &crate::geometry::element::Element, fill_on_top: bool) -> Gradient {
    let own = if fill_on_top { leaf.fill_gradient() } else { leaf.stroke_gradient() };
    own.cloned().unwrap_or_else(|| seed_gradient(
        if fill_on_top { leaf.fill().map(|f| f.color) } else { leaf.stroke().map(|s| s.color) }))
}

/// The first selected member's gradient (selection order, then paint order
/// within a container): the base the slider and the stop combos show and edit
/// on a MIXED selection (GRADIENT.md §Multi-selection).
fn first_member_gradient(doc: &Document, fill_on_top: bool) -> Option<Gradient> {
    let mut first = None;
    for es in &doc.selection {
        let Some(elem) = doc.get_element(&es.path) else { continue };
        crate::geometry::element::for_each_paintable(elem, &mut |leaf| {
            if first.is_none() {
                first = Some(member_gradient(leaf, fill_on_top));
            }
        });
        if first.is_some() {
            break;
        }
    }
    first
}

/// Each selected member's active-attribute gradient replaced by `f` of its
/// own ([`member_gradient`]), in one document edit.
fn map_member_gradients(model: &mut Model, fill_on_top: bool, f: &dyn Fn(Gradient) -> Gradient) {
    use crate::geometry::element::{map_paintable, with_fill_gradient, with_stroke_gradient};
    let doc = model.document().clone();
    let mut new_doc = doc.clone();
    for es in &doc.selection {
        if let Some(elem) = doc.get_element(&es.path) {
            new_doc = new_doc.replace_element(&es.path, map_paintable(elem, &|leaf| {
                let g = Some(Box::new(f(member_gradient(leaf, fill_on_top))));
                if fill_on_top { with_fill_gradient(leaf, g) } else { with_stroke_gradient(leaf, g) }
            }));
        }
    }
    model.edit_document(new_doc);
}

/// The Gradient panel's fields as the SELECTION holds them, for the engine's
/// panel scope (the role `stroke_host::live_values` plays for Stroke). A
/// uniform gradient reads as itself; a solid/none selection reads as the seed
/// its first edit will promote from. Nothing selected returns nothing, so the
/// store's panel stands. A mixed selection shows each field its members share
/// and a blank where they differ (ruled 2026-12-29), but for `stops`, the first
/// member's (GRADIENT.md §Multi-selection: the slider shows them and the stop
/// combos edit them). `stops` is the YAML's shape, the one [`stops_from_json`]
/// parses back.
pub fn live_values(doc: &Document, fill_on_top: bool) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    let g = match selection_gradient(doc, fill_on_top) {
        SelectionGradient::Empty => return m,
        SelectionGradient::Mixed => {
            let mut stops_differ = false;
            for es in &doc.selection {
                let Some(elem) = doc.get_element(&es.path) else { continue };
                crate::geometry::element::for_each_paintable(elem, &mut |leaf| {
                    let own = panel_values(&member_gradient(leaf, fill_on_top));
                    if m.is_empty() {
                        m = own;
                        return;
                    }
                    stops_differ |= own.get("stops") != m.get("stops");
                    for (k, v) in m.iter_mut().filter(|(k, v)| *k != "stops" && own.get(*k) != Some(&**v)) {
                        // A choice by name has no null: its blank is the empty word.
                        *v = if v.is_string() { "".into() } else { Value::Null };
                    }
                });
            }
            m.insert("preview_state".into(), json!(false));
            m.insert("stops_differ".into(), json!(stops_differ));
            return m;
        }
        // `preview_state`: the panel shows a SEED when the active attribute is
        // solid or none (gradient.yaml; the web's
        // `sync_gradient_panel_from_selection`), which the Gradient menu's
        // transforms are disabled on (row 147).
        SelectionGradient::Uniform(g) => { m.insert("preview_state".into(), json!(false)); g }
        SelectionGradient::Solid(c) => { m.insert("preview_state".into(), json!(true)); seed_gradient(c) }
    };
    m.append(&mut panel_values(&g));
    m.insert("stops_differ".into(), json!(false));
    m
}

/// The panel's fields that show `g`.
pub fn panel_values(g: &Gradient) -> serde_json::Map<String, Value> {
    fn name(v: impl serde::Serialize) -> Value { serde_json::to_value(v).unwrap_or(Value::Null) }
    let mut m = serde_json::Map::new();
    m.insert("type".into(), name(g.gtype));
    m.insert("angle".into(), json!(g.angle));
    m.insert("aspect_ratio".into(), json!(g.aspect_ratio));
    m.insert("method".into(), name(g.method));
    m.insert("dither".into(), json!(g.dither));
    m.insert("stroke_sub_mode".into(), name(g.stroke_sub_mode));
    m.insert("stops".into(), stops_to_json(&g.stops));
    m
}

/// The chosen stop of a gradient of `stops` stops (GRADIENT.md §Selection
/// model, "Clamp to 0 when the gradient is replaced by a shorter one"): an
/// `index` that the gradient does not have, left by a longer one, is the first
/// stop. -1, nothing chosen, stays, and is all that a gradient without stops has.
pub fn chosen_stop(index: i64, stops: usize) -> i64 {
    if index < stops as i64 { index } else if stops == 0 { -1 } else { 0 }
}

/// [`chosen_stop`] on a panel's fields, over the stops that they show.
pub fn show_chosen_stop(panel: &mut serde_json::Map<String, Value>) {
    let stops = panel.get("stops").and_then(Value::as_array).map(Vec::len);
    if let (Some(n), Some(i)) = (stops, panel.get("selected_stop_index").and_then(Value::as_i64)) {
        panel.insert("selected_stop_index".into(), json!(chosen_stop(i, n)));
    }
}

/// The store's chosen stop, over the stops that the selection shows: the one a
/// write to it edits.
pub fn stored_stop(store: &crate::interpreter::state_store::StateStore, doc: &Document, fill_on_top: bool) -> i64 {
    let index = store.get_panel(GRADIENT_PANEL, "selected_stop_index").as_i64().unwrap_or(-1);
    match live_values(doc, fill_on_top).get("stops").and_then(Value::as_array) {
        Some(stops) => chosen_stop(index, stops.len()),
        None => index,
    }
}

/// Stops in the YAML's shape (`{color, opacity, location, midpoint_to_next}`),
/// the one the panel's `stops` field holds. `None` when any stop does not
/// parse; a missing midpoint reads as 50.
pub fn stops_from_json(v: &Value) -> Option<Vec<GradientStop>> {
    v.as_array()?.iter().map(|s| Some(GradientStop {
        color: Color::from_hex(s.get("color")?.as_str()?)?,
        opacity: s.get("opacity")?.as_f64()?,
        location: s.get("location")?.as_f64()?,
        midpoint_to_next: s.get("midpoint_to_next").and_then(Value::as_f64).unwrap_or(50.0),
    })).collect()
}

/// The inverse of [`stops_from_json`].
pub fn stops_to_json(stops: &[GradientStop]) -> Value {
    Value::Array(stops.iter().map(|s| json!({
        "color": format!("#{}", s.color.to_hex()),
        "opacity": s.opacity,
        "location": s.location,
        "midpoint_to_next": s.midpoint_to_next,
    })).collect())
}

/// The global keys the two stop combos `set` (their bind is an indexed path,
/// which the widget-event layer never writes), each with the stop field it
/// edits. Not render keys: they need the selected stop's index.
pub const STOP_KEYS: &[(&str, &str)] = &[
    ("gradient_stop_opacity", "opacity"),
    ("gradient_stop_location", "location"),
    // The trash button (GRADIENT.md TRASH_BUTTON): its value is not read.
    ("gradient_stop_delete", "delete"),
    // The colour picker's OK for a stop, and the eyedropper (row 198).
    ("gradient_stop_color", "color"),
];

/// A [`STOP_KEYS`] write on `stops` at the selected `index`: `delete` is
/// [`delete_stop`] (the value is not read), any other field [`edit_stop`].
/// The stops and the index now selected, or `None` when the law refuses.
pub fn stop_key_edit(stops: &[GradientStop], index: i64, field: &str, value: &Value)
                     -> Option<(Vec<GradientStop>, usize)> {
    match field {
        "delete" => delete_stop(stops, index),
        "color" => set_stop_color(stops, index, value),
        _ => edit_stop(stops, index, field, value),
    }
}

/// The stop-colour law (row 198; reference `gradient_law.set_stop_color`,
/// pinned by `test_fixtures/gradient_stop/stop_color.json`): stop `index`
/// takes `color`, a `#rrggbb` string with six hex digits, and the index
/// stays. A plain set: no re-sort, no midpoint reset. `None` when `index`
/// names no stop or `color` is anything else.
pub fn set_stop_color(stops: &[GradientStop], index: i64, color: &Value)
                      -> Option<(Vec<GradientStop>, usize)> {
    let i = usize::try_from(index).ok().filter(|&i| i < stops.len())?;
    let hex = color.as_str().filter(|s| s.len() == 7 && s.starts_with('#')
        && s[1..].chars().all(|c| c.is_ascii_hexdigit()))?;
    let mut out = stops.to_vec();
    out[i].color = crate::geometry::element::Color::from_hex(hex)?;
    Some((out, i))
}

/// The stop field a [`STOP_KEYS`] key edits, or `None` for any other key.
pub fn stop_field(key: &str) -> Option<&'static str> {
    STOP_KEYS.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}

/// The engine's stop write: stop `index` of the selection's gradient (the
/// same base as [`apply_render_key`]: its own gradient, the seed when it is
/// solid/none; when mixed, the first member's stops, which then overwrite every
/// member's stops) gets `field` by [`stop_key_edit`].
/// Returns the index the stop now sits at, or `None` when nothing is
/// selected or the law refuses; nothing is written then.
pub fn apply_stop_edit(model: &mut Model, fill_on_top: bool, field: &str, value: &Value,
                       index: i64) -> Option<usize> {
    let mut g = match selection_gradient(model.document(), fill_on_top) {
        SelectionGradient::Empty => return None,
        SelectionGradient::Uniform(g) => g,
        SelectionGradient::Solid(c) => seed_gradient(c),
        SelectionGradient::Mixed => {
            let first = first_member_gradient(model.document(), fill_on_top)?;
            let (stops, moved) = stop_key_edit(&first.stops, index, field, value)?;
            map_member_gradients(model, fill_on_top, &|mut g| { g.stops = stops.clone(); g });
            return Some(moved);
        }
    };
    let (stops, moved) = stop_key_edit(&g.stops, index, field, value)?;
    g.stops = stops;
    apply_gradient_to_selection(model, fill_on_top, g);
    Some(moved)
}

/// The global key the Gradient panel's eyedropper button sets (row 198, step
/// 4): while true, the canvas's next press picks a stop colour
/// ([`pick_stop_colour`]) and the tool never sees it.
pub const PICKING_KEY: &str = "gradient_stop_picking";

/// The eyedropper's sample (GRADIENT.md EYEDROPPER_BUTTON; design brief
/// 2026-11-21 §3): the colour, as `#rrggbb`, of the topmost element under
/// CANVAS point (`x`, `y`), through groups (`doc_primitives::hit_test_deep`),
/// on the ACTIVE attribute: its fill when `fill_on_top`, else its stroke.
/// `None` when nothing is hit or that attribute has no solid colour (none, or a
/// gradient over it).
pub fn stop_colour_at(model: &Model, x: f64, y: f64, fill_on_top: bool) -> Option<String> {
    let zoom = model.zoom_level;
    let (doc_x, doc_y) = ((x - model.view_offset_x) / zoom, (y - model.view_offset_y) / zoom);
    let _doc = crate::interpreter::doc_primitives::register_document_at(model.document().clone(), zoom);
    let crate::interpreter::expr_types::Value::Path(path) =
        crate::interpreter::doc_primitives::hit_test_deep(doc_x, doc_y) else { return None };
    let e = model.document().get_element(&path)?;
    let (gradient, colour) = if fill_on_top {
        (e.fill_gradient().is_some(), e.fill().map(|f| f.color))
    } else {
        (e.stroke_gradient().is_some(), e.stroke().map(|s| s.color))
    };
    if gradient {
        return None;
    }
    colour.map(|c| format!("#{}", c.to_hex()))
}

/// The picking press (row 198, step 4), on the engine's store: when
/// [`PICKING_KEY`] is set, clear it and write [`stop_colour_at`]'s sample to
/// the selected stop by the stop-colour law, in one transaction. `true` when
/// the press was the pick's (the key was set), whether or not anything was
/// hit, so a miss also leaves the mode; the tool must not see it.
pub fn pick_stop_colour(model: &mut Model, store: &mut crate::interpreter::state_store::StateStore,
                        x: f64, y: f64) -> bool {
    if store.get(PICKING_KEY).as_bool() != Some(true) {
        return false;
    }
    store.set(PICKING_KEY, json!(false));
    let fill_on_top = store.get("fill_on_top").as_bool().unwrap_or(true);
    let index = stored_stop(store, model.document(), fill_on_top);
    if let Some(colour) = stop_colour_at(model, x, y, fill_on_top) {
        model.with_txn(|m| { apply_stop_edit(m, fill_on_top, "color", &json!(colour), index); });
    }
    true
}

/// The pick's Escape (row 198, GRADIENT.md EYEDROPPER_BUTTON): when
/// [`PICKING_KEY`] is set, clear it. `true` when the Escape was the pick's, so
/// nothing else sees it (the tool, the mask law); the next Escape is ordinary.
pub fn cancel_pick(store: &mut crate::interpreter::state_store::StateStore) -> bool {
    if store.get(PICKING_KEY).as_bool() != Some(true) {
        return false;
    }
    store.set(PICKING_KEY, json!(false));
    true
}

/// The global key the Location combo sets with a MIDPOINT selected (GRADIENT.md
/// STOP_LOCATION_COMBO): the midpoint's absolute location, applied by
/// [`drag_midpoint`] to the selected pair.
pub const MIDPOINT_KEY: &str = "gradient_midpoint_location";

/// The engine's midpoint write: pair `pair` of the selection's gradient (the
/// same base as [`apply_stop_edit`]) takes the absolute `location` by
/// [`drag_midpoint`]. `None`, and nothing written, when nothing is selected or
/// the law refuses. The selection indices do not move.
pub fn apply_midpoint_edit(model: &mut Model, fill_on_top: bool, location: &Value,
                           pair: i64) -> Option<()> {
    let mut g = match selection_gradient(model.document(), fill_on_top) {
        SelectionGradient::Empty => return None,
        SelectionGradient::Uniform(g) => g,
        SelectionGradient::Solid(c) => seed_gradient(c),
        SelectionGradient::Mixed => {
            let first = first_member_gradient(model.document(), fill_on_top)?;
            let stops = drag_midpoint(&first.stops, pair, location)?;
            map_member_gradients(model, fill_on_top, &|mut g| { g.stops = stops.clone(); g });
            return Some(());
        }
    };
    g.stops = drag_midpoint(&g.stops, pair, location)?;
    apply_gradient_to_selection(model, fill_on_top, g);
    Some(())
}

/// The global key the slider's `commit` behavior sets (gradient.yaml
/// `grad_slider`; WIDGET_EVENTS.md §The stops kind): the whole stops list.
pub const STOPS_KEY: &str = "gradient_stops";

/// The engine's whole-list write: the selection's gradient (the same base as
/// [`apply_stop_edit`]) takes `stops`. `false`, and nothing written, when
/// nothing is selected, `stops` does not parse, or it has fewer than two stops.
/// A list equal to the selection's own writes nothing
/// ([`apply_gradient_to_selection`]).
pub fn apply_stops(model: &mut Model, fill_on_top: bool, stops: &Value) -> bool {
    let Some(stops) = stops_from_json(stops).filter(|s| s.len() >= 2) else { return false };
    let mut g = match selection_gradient(model.document(), fill_on_top) {
        SelectionGradient::Empty => return false,
        SelectionGradient::Uniform(g) => g,
        SelectionGradient::Solid(c) => seed_gradient(c),
        // A mixed slider commit overwrites every member's stops, and only them.
        SelectionGradient::Mixed => {
            map_member_gradients(model, fill_on_top, &|mut g| { g.stops = stops.clone(); g });
            return true;
        }
    };
    g.stops = stops;
    apply_gradient_to_selection(model, fill_on_top, g);
    true
}

/// The Gradient panel's stop-edit law (GRADIENT.md, STOP_OPACITY_COMBO and
/// STOP_LOCATION_COMBO; the reference is `gradient_law.edit_stop`, pinned by
/// `test_fixtures/gradient_stop/stop_edit.json`). Returns `stops` with stop
/// `index`'s `field` set to `value`, and the index that stop now sits at;
/// `None` (nothing written) when `index` names no stop, `field` is not
/// `opacity` or `location`, or `value` is not a number in [0, 100].
///
/// `opacity` is a plain set. `location` sets, then re-sorts STABLY by
/// location (a tie does not cross); the index follows the moved stop, and
/// every stop whose NEXT stop changed resets `midpoint_to_next` to 50.
pub fn edit_stop(stops: &[GradientStop], index: i64, field: &str, value: &Value)
                 -> Option<(Vec<GradientStop>, usize)> {
    let i = usize::try_from(index).ok().filter(|&i| i < stops.len())?;
    let v = value.as_f64().filter(|v| (0.0..=100.0).contains(v))?;
    let mut out = stops.to_vec();
    match field {
        "opacity" => { out[i].opacity = v; return Some((out, i)); }
        "location" => out[i].location = v,
        _ => return None,
    }
    // Sort positions, not stops, so "the next stop changed" compares
    // identities (two stops may be equal as values). `sort_by` is stable.
    let mut order: Vec<usize> = (0..out.len()).collect();
    order.sort_by(|&a, &b| out[a].location.total_cmp(&out[b].location));
    for (k, &p) in order.iter().enumerate() {
        let old_next = (p + 1 < out.len()).then_some(p + 1);
        if order.get(k + 1).copied() != old_next {
            out[p].midpoint_to_next = 50.0;
        }
    }
    let moved = order.iter().position(|&p| p == i)?;
    Some((order.iter().map(|&p| out[p]).collect(), moved))
}

// ── The slider law (GRADIENT.md, "The slider law (precisely)") ──────────
//
// The GRADIENT_SLIDER's five gestures, mirroring `gradient_law.py` and pinned
// by `test_fixtures/gradient_stop/slider.json`. They share `edit_stop`'s two
// rules: a sort is stable, and a midpoint resets to 50 exactly when its
// stop's NEXT stop changed, compared by identity.

/// A stop drag released further than this from the bar's centre line, in
/// pixels, deletes the stop. Strict: exactly this far is still on the bar.
const OFF_BAR_PX: f64 = 20.0;

fn slider_index(index: i64, n: usize) -> Option<usize> {
    usize::try_from(index).ok().filter(|&i| i < n)
}

fn clamp_percent(v: f64) -> f64 {
    v.max(0.0).min(100.0)
}

/// The output stops for `order` (each output position's index in `old`, or
/// `None` for a new stop, which is left as a placeholder copy for the caller
/// to replace), with every OLD stop whose next stop changed reset to 50. A
/// new stop as the next stop is always a change, even for the old last stop.
fn reset_changed_nexts(old: &[GradientStop], order: &[Option<usize>]) -> Vec<GradientStop> {
    order.iter().enumerate().map(|(k, src)| {
        let Some(p) = *src else { return old[0] };
        let mut s = old[p];
        let old_next = (p + 1 < old.len()).then_some(p + 1);
        let new_next = order.get(k + 1).copied();
        let gained_new = matches!(new_next, Some(None));
        if gained_new || old_next != new_next.flatten() {
            s.midpoint_to_next = 50.0;
        }
        s
    }).collect()
}

/// A colour's sRGB channels on the 0–255 scale.
fn channels_255(c: &Color) -> [f64; 3] {
    let (r, g, b, _) = c.to_rgba();
    [(r * 255.0).round(), (g * 255.0).round(), (b * 255.0).round()]
}

/// The gradient's colour and opacity at `location`, over `stops` taken in
/// location order, with the midpoint honoured and classic sRGB interpolation
/// (channels rounded half UP). Mirrors `gradient_law.value_at`.
pub fn value_at(stops: &[GradientStop], location: f64) -> Option<(Color, f64)> {
    let mut s = stops.to_vec();
    s.sort_by(|a, b| a.location.total_cmp(&b.location));
    let below = s.iter().filter(|t| t.location <= location).count();
    let (a, b, u) = if below == 0 {
        (*s.first()?, None, 0.0)
    } else if below == s.len() {
        (s[s.len() - 1], None, 0.0)
    } else {
        let (a, b) = (s[below - 1], s[below]);
        let t = (location - a.location) / (b.location - a.location);
        let m = a.midpoint_to_next / 100.0;
        let u = if t < m { 0.5 * (t / m) } else { 0.5 + 0.5 * ((t - m) / (1.0 - m)) };
        (a, Some(b), u)
    };
    let Some(b) = b else { return Some((a.color, a.opacity)) };
    let (ca, cb) = (channels_255(&a.color), channels_255(&b.color));
    let ch = |i: usize| (ca[i] + u * (cb[i] - ca[i]) + 0.5).floor() / 255.0;
    Some((Color::rgb(ch(0), ch(1), ch(2)), a.opacity + u * (b.opacity - a.opacity)))
}

/// A click on the empty bar: `stops` sorted stably by location, with a new
/// stop inserted after every stop at or below `location`, carrying the
/// gradient's value there and midpoint 50; and the new stop's index. `None`
/// when `location` is not a number in [0, 100] or there are no stops.
pub fn add_stop(stops: &[GradientStop], location: &Value) -> Option<(Vec<GradientStop>, usize)> {
    let loc = location.as_f64().filter(|v| (0.0..=100.0).contains(v))?;
    let (color, opacity) = value_at(stops, loc)?;
    let mut order: Vec<usize> = (0..stops.len()).collect();
    order.sort_by(|&a, &b| stops[a].location.total_cmp(&stops[b].location));
    let at = order.iter().filter(|&&i| stops[i].location <= loc).count();
    let mut order: Vec<Option<usize>> = order.into_iter().map(Some).collect();
    order.insert(at, None);
    let mut out = reset_changed_nexts(stops, &order);
    out[at] = GradientStop { color, opacity, location: loc, midpoint_to_next: 50.0 };
    Some((out, at))
}

/// The trash button, Delete, or a drag off the bar: `stops` without stop
/// `index` (stored order, no sort) and the selected stop afterwards, the
/// deleted stop's left neighbour or 0. `None` at the two-stop floor.
pub fn delete_stop(stops: &[GradientStop], index: i64) -> Option<(Vec<GradientStop>, usize)> {
    let i = slider_index(index, stops.len()).filter(|_| stops.len() > 2)?;
    let order: Vec<Option<usize>> = (0..stops.len()).filter(|&k| k != i).map(Some).collect();
    Some((reset_changed_nexts(stops, &order), i.saturating_sub(1)))
}

/// A stop drag, computed from the stops at the PRESS: a delete when `|dy|`
/// exceeds [`OFF_BAR_PX`] and three or more stops remain, else the location
/// (clamped to [0, 100]) applied by [`edit_stop`].
pub fn drag_stop(press_stops: &[GradientStop], index: i64, location: &Value, dy: &Value)
                 -> Option<(Vec<GradientStop>, usize)> {
    slider_index(index, press_stops.len())?;
    let (loc, d) = (location.as_f64()?, dy.as_f64()?);
    if d.abs() > OFF_BAR_PX && press_stops.len() > 2 {
        return delete_stop(press_stops, index);
    }
    edit_stop(press_stops, index, "location", &json!(clamp_percent(loc)))
}

/// `stops[pair].midpoint_to_next` set to `value` clamped to [0, 100]. `None`
/// when `pair` names no stop with a next stop.
pub fn set_midpoint(stops: &[GradientStop], pair: i64, value: &Value) -> Option<Vec<GradientStop>> {
    let p = slider_index(pair, stops.len().saturating_sub(1))?;
    let v = value.as_f64()?;
    let mut out = stops.to_vec();
    out[p].midpoint_to_next = clamp_percent(v);
    Some(out)
}

/// A midpoint drag to absolute `location`: the pair's midpoint set to
/// `(location - a) / (b - a) * 100`, clamped, for `a`, `b` the pair's two
/// stops in stored order. `None` for a zero-width pair.
pub fn drag_midpoint(stops: &[GradientStop], pair: i64, location: &Value) -> Option<Vec<GradientStop>> {
    let p = slider_index(pair, stops.len().saturating_sub(1))?;
    let loc = location.as_f64()?;
    let (a, b) = (stops[p].location, stops[p + 1].location);
    if a == b {
        return None;
    }
    set_midpoint(stops, pair, &json!(((loc - a) / (b - a)) * 100.0))
}

/// What one stops gesture writes: the stops and selection, the snapshot
/// (`Some(Null)` clears it, `None` leaves it), and whether the gesture
/// finished, so its `commit` behaviors run. `double_click` is a double press's
/// `event.value`, the stop's colour (row 198): its `double_click` behaviors run.
#[derive(Debug, Clone, PartialEq)]
pub struct StopsStep {
    pub stops: Value,
    pub stop: i64,
    pub midpoint: i64,
    pub snapshot: Option<Value>,
    pub commit: bool,
    pub double_click: Option<Value>,
}

/// One slider gesture over the panel's CURRENT stops and selection and the
/// press `snapshot` (WIDGET_EVENTS.md §The stops kind; the reference is
/// `widget_event.gesture`). `Ok(None)` is the contract's `inert`; `Err` is a
/// refusal class (`WrongEvent`, `NoPress`, `LawRefused`). Pure: the caller
/// reads its panel and writes the step. The engine's door
/// (`panel_behavior::stops_gesture`) and the web app
/// (`AppState::gradient_slider_gesture`) both call it.
pub fn stops_step(gesture: &str, params: &Value, current: &Value, stop: i64, midpoint: i64,
                  snapshot: &Value) -> Result<Option<StopsStep>, &'static str> {
    if !crate::interpreter::widget_commit::STOPS_GESTURES.contains(&gesture) {
        return Err("WrongEvent");
    }
    let p = |k: &str| params.get(k).cloned().unwrap_or(Value::Null);
    let int = |k: &str| params.get(k).and_then(Value::as_i64);
    let stops = stops_from_json(current).ok_or("LawRefused")?;
    let step = |s: &[GradientStop], stop: i64, midpoint: i64,
                snapshot: Option<Value>, commit: bool| Some(StopsStep {
        stops: stops_to_json(s), stop, midpoint, snapshot, commit, double_click: None,
    });
    match gesture {
        "press" | "press_midpoint" => {
            let is_stop = gesture == "press";
            let i = int(if is_stop { "index" } else { "pair" }).ok_or("LawRefused")?;
            let n = if is_stop { stops.len() } else { stops.len().saturating_sub(1) };
            if i < 0 || i as usize >= n {
                return Err("LawRefused");
            }
            // The grab (WIDGET_EVENTS.md §The stops kind): how far the pointer
            // lay from the pressed marker. A press with no number is refused,
            // never read as a grab of 0.
            let at = params.get("location").and_then(Value::as_f64).ok_or("LawRefused")?;
            let s = &stops[i as usize];
            let here = if is_stop {
                s.location
            } else {
                let b = &stops[i as usize + 1];
                s.location + (b.location - s.location) * s.midpoint_to_next / 100.0
            };
            let snap = json!({"kind": if is_stop { "stop" } else { "midpoint" }, "index": i,
                              "stops": current, "grab": at - here});
            let (st, mid) = if is_stop { (i, -1) } else { (-1, i) };
            Ok(step(&stops, st, mid, Some(snap), false))
        }
        "drag" | "release" | "drag_midpoint" | "release_midpoint" => {
            let is_stop = gesture == "drag" || gesture == "release";
            let kind = if is_stop { "stop" } else { "midpoint" };
            if snapshot.get("kind").and_then(Value::as_str) != Some(kind) {
                return Err("NoPress");
            }
            let at = snapshot.get("index").and_then(Value::as_i64).ok_or("NoPress")?;
            let press = stops_from_json(&snapshot["stops"]).ok_or("NoPress")?;
            // The pointer less the grab, so the marker moves by how far the
            // pointer moved; a location that is not a number goes to the law as is.
            let grab = snapshot.get("grab").and_then(Value::as_f64).unwrap_or(0.0);
            let location = params.get("location").and_then(Value::as_f64)
                .map_or_else(|| p("location"), |x| json!(x - grab));
            let (out, st, mid) = if is_stop {
                let (out, sel) = drag_stop(&press, at, &location, &p("dy")).ok_or("LawRefused")?;
                (out, sel as i64, -1)
            } else {
                (drag_midpoint(&press, at, &location).ok_or("LawRefused")?, -1, at)
            };
            let finished = gesture.starts_with("release");
            Ok(step(&out, st, mid, finished.then_some(Value::Null), finished))
        }
        "double_press" => {
            // Row 198: select the stop as a press does, with no snapshot and
            // no stops written; the caller runs the double_click behaviors
            // with the stop's colour.
            let i = int("index").filter(|&i| i >= 0 && (i as usize) < stops.len()).ok_or("LawRefused")?;
            let color = json!(format!("#{}", stops[i as usize].color.to_hex()));
            Ok(step(&stops, i, -1, None, false).map(|s| StopsStep { double_click: Some(color), ..s }))
        }
        "add" => {
            let (out, at) = add_stop(&stops, &p("location")).ok_or("LawRefused")?;
            Ok(step(&out, at as i64, -1, None, true))
        }
        _ => {
            // key: GRADIENT.md's keyboard table.
            let key = params.get("key").and_then(Value::as_str).unwrap_or("");
            let shift = params.get("shift").and_then(Value::as_bool).unwrap_or(false);
            let nudge = match key {
                "Left" => Some(if shift { -10.0 } else { -1.0 }),
                "Right" => Some(if shift { 10.0 } else { 1.0 }),
                _ => None,
            };
            let to = |here: f64| match key {
                "Home" => Some(0.0),
                "End" => Some(100.0),
                _ => nudge.map(|d| here + d),
            };
            if stop >= 0 && (stop as usize) < stops.len() {
                let here = stops[stop as usize].location;
                let got = match key {
                    "Delete" | "Backspace" => delete_stop(&stops, stop),
                    _ => match to(here) {
                        Some(v) => drag_stop(&stops, stop, &json!(v), &json!(0)),
                        None => return Ok(None),
                    },
                };
                let (out, sel) = got.ok_or("LawRefused")?;
                return Ok(step(&out, sel as i64, -1, None, true));
            }
            if midpoint >= 0 && (midpoint as usize) + 1 < stops.len() {
                let Some(v) = to(stops[midpoint as usize].midpoint_to_next) else { return Ok(None) };
                let out = set_midpoint(&stops, midpoint, &json!(v)).ok_or("LawRefused")?;
                return Ok(step(&out, -1, midpoint, None, true));
            }
            Ok(None)
        }
    }
}

// ── The panel menu's three stop transforms ──────────────────────────────
// GRADIENT.md §Panel menu: Reverse Gradient, Distribute Stops Evenly, Reset
// Midpoints. They mirror `gradient_law.reverse_stops` / `distribute_stops` /
// `reset_midpoints` and are pinned by
// `test_fixtures/gradient_stop/menu_transform.json`. They work on the YAML's
// JSON stops, not on `GradientStop`, so a colour string passes through
// verbatim, as it does in the reference; the expression builtins
// `gradient_reversed` / `gradient_distributed` / `gradient_midpoints_reset`
// call them, and the menu's YAML hands the result to `gradient_stops`.

/// A stops list the transforms accept, as (colour, opacity, location,
/// midpoint) rows: `None` unless `stops` is a list of at least two objects
/// each with a string `color` and a numeric `opacity` and `location`. A
/// missing or non-numeric `midpoint_to_next` reads as 50.
fn transform_rows(stops: &Value) -> Option<Vec<(String, f64, f64, f64)>> {
    let arr = stops.as_array()?;
    if arr.len() < 2 { return None; }
    arr.iter().map(|s| Some((
        s.get("color")?.as_str()?.to_string(),
        s.get("opacity")?.as_f64()?,
        s.get("location")?.as_f64()?,
        s.get("midpoint_to_next").and_then(Value::as_f64).unwrap_or(50.0),
    ))).collect()
}

fn transform_stop(color: &str, opacity: f64, location: f64, mid: f64) -> Value {
    json!({"color": color, "opacity": opacity, "location": location, "midpoint_to_next": mid})
}

/// `rows` in location order; ties keep their stored order.
fn by_location(mut rows: Vec<(String, f64, f64, f64)>) -> Vec<(String, f64, f64, f64)> {
    rows.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    rows
}

/// Reverse Gradient: the stops in location order, reversed, each at
/// `100 - location`. The midpoint between new neighbours `j` and `j+1` is
/// that pair's old midpoint from the other end, `100 - m`; the new last
/// stop's midpoint is 50.
pub fn reverse_stops(stops: &Value) -> Option<Vec<Value>> {
    let s = by_location(transform_rows(stops)?);
    let n = s.len();
    Some((0..n).map(|j| {
        let (c, o, l, _) = &s[n - 1 - j];
        let mid = if j < n - 1 { 100.0 - s[n - 2 - j].3 } else { 50.0 };
        transform_stop(c, *o, 100.0 - l, mid)
    }).collect())
}

/// Distribute Stops Evenly: the stops in location order, stop `i` of `n` at
/// `100 * i / (n - 1)`, every midpoint 50.
pub fn distribute_stops(stops: &Value) -> Option<Vec<Value>> {
    let s = by_location(transform_rows(stops)?);
    let n = s.len();
    Some(s.iter().enumerate()
        .map(|(i, (c, o, _, _))| transform_stop(c, *o, 100.0 * i as f64 / (n - 1) as f64, 50.0))
        .collect())
}

/// Reset Midpoints: every midpoint is 50; the stored order and the locations
/// are unchanged.
pub fn reset_midpoints(stops: &Value) -> Option<Vec<Value>> {
    Some(transform_rows(stops)?.iter().map(|(c, o, l, _)| transform_stop(c, *o, *l, 50.0)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::document::ElementSelection;
    use crate::geometry::element::{CommonProps, Element, Fill, GradientType, LayerElem, RectElem};
    use serde_json::json;

    const BLUE: Color = Color::rgb(0.0, 0.0, 1.0);
    const RED: Color = Color::rgb(1.0, 0.0, 0.0);

    fn rect(fill: Option<Color>) -> Element {
        Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: fill.map(Fill::new), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        })
    }

    /// One layer holding `elems`, with `selected` (child indices) selected.
    fn model_with(elems: Vec<Element>, selected: &[usize]) -> Model {
        let layer = Element::Layer(LayerElem {
            children: elems.into_iter().map(std::rc::Rc::new).collect(),
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None, prints: true,
        });
        let selection = selected.iter().map(|&i| ElementSelection::all(vec![0, i])).collect();
        let doc = Document { layers: vec![layer], selected_layer: 0, selection, ..Document::default() };
        let mut model = Model::default();
        model.set_document_for_test(doc);
        model
    }

    /// `rect(fill)` with a fill gradient of `stops` colours at 0 and 100.
    fn graded(fill: Option<Color>, from: Color, to: Color) -> Element {
        let mut e = rect(fill);
        if let Element::Rect(ref mut r) = e {
            r.fill_gradient = Some(Box::new(Gradient { stops: vec![
                GradientStop { color: from, opacity: 100.0, location: 0.0, midpoint_to_next: 50.0 },
                GradientStop { color: to, opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
            ], ..Gradient::default() }));
        }
        e
    }

    fn group(children: Vec<Element>) -> Element {
        Element::Group(crate::geometry::element::GroupElem {
            children: children.into_iter().map(std::rc::Rc::new).collect(),
            ..Default::default()
        })
    }

    fn colours(s: SelectionGradient) -> Option<Vec<Color>> {
        match s { SelectionGradient::Uniform(g) => Some(g.stops.iter().map(|s| s.color).collect()), _ => None }
    }

    #[test]
    fn a_selected_group_reads_its_members_gradient() {
        // The read twin of the write, which recurses into members: a group
        // speaks for its paintable leaves at any depth, as
        // `selection_fill_summary` does for a fill.
        let rb = || graded(Some(BLUE), RED, BLUE);
        let read = |e: Element| selection_gradient(model_with(vec![e], &[0]).document(), true);
        assert_eq!(colours(read(group(vec![rb()]))), Some(vec![RED, BLUE]));
        assert_eq!(colours(read(group(vec![rb(), group(vec![rb()])]))), Some(vec![RED, BLUE]), "nested");
        assert!(matches!(read(group(vec![rb(), graded(None, BLUE, RED)])), SelectionGradient::Mixed));
        assert!(matches!(read(group(vec![rb(), rect(Some(RED))])), SelectionGradient::Mixed),
                "a gradient member beside a solid one");
        assert!(matches!(read(group(vec![rect(Some(RED)), rect(Some(BLUE))])), SelectionGradient::Solid(Some(RED))),
                "all solid: the first member's colour seeds");
        assert!(matches!(read(group(vec![])), SelectionGradient::Empty), "an empty group contributes nothing");
    }

    /// The Gradient button's op builder and its op, each guarded on its own:
    /// the builder returns no op when promoting would change nothing (the
    /// reference's `promote_to_gradient_ops` the same), and the op applied to a
    /// document with nothing to promote does not edit it, so a replayed or
    /// hand-sent op cannot move the generation either. In the engine one guard
    /// hides the other (a builder that always built survived the engine arm).
    #[test]
    fn the_gradient_button_builds_and_applies_nothing_when_nothing_would_change() {
        use crate::geometry::element::LineElem;
        let line = Element::Line(LineElem {
            x1: 0.0, y1: 0.0, x2: 10.0, y2: 0.0, stroke: None, width_points: Vec::new(),
            common: CommonProps::default(), stroke_gradient: None,
        });
        let op = |f: bool| vec![json!({"op": "promote_to_gradient", "fill_on_top": f})];
        let ops = |e: Element, f: bool| promote_to_gradient_ops(model_with(vec![e], &[0]).document(), f);
        assert_eq!(ops(rect(Some(RED)), true), op(true));
        assert_eq!(ops(graded(Some(RED), RED, BLUE), true), Vec::<Value>::new(), "already a gradient");
        assert_eq!(ops(line.clone(), true), Vec::<Value>::new(), "a line carries no fill gradient");
        assert_eq!(ops(line, false), op(false), "but a stroke one");
        assert_eq!(promote_to_gradient_ops(model_with(vec![rect(Some(RED))], &[]).document(), true), Vec::<Value>::new(),
                   "nothing selected");

        let mut m = model_with(vec![graded(Some(RED), RED, BLUE)], &[0]);
        let generation = m.generation();
        crate::document::op_apply::op_apply(&mut m, &op(true)[0]).expect("a well-formed op");
        assert_eq!(m.generation(), generation, "nothing to promote: the document is not edited");
    }

    /// The Color button's demote builder and op, each guarded on its own, as
    /// the Gradient button's: no op when no selected member holds a gradient
    /// on the active attribute, and the op on such a document edits nothing.
    #[test]
    fn the_color_button_builds_and_applies_nothing_when_nothing_would_change() {
        let op = |f: bool| vec![json!({"op": "demote_to_solid", "fill_on_top": f})];
        let ops = |e: Element, f: bool| demote_to_solid_ops(model_with(vec![e], &[0]).document(), f);
        assert_eq!(ops(graded(Some(RED), RED, BLUE), true), op(true));
        assert_eq!(ops(graded(Some(RED), RED, BLUE), false), Vec::<Value>::new(), "no stroke gradient");
        assert_eq!(ops(rect(Some(RED)), true), Vec::<Value>::new(), "solid already");
        assert_eq!(demote_to_solid_ops(model_with(vec![graded(None, RED, BLUE)], &[]).document(), true),
                   Vec::<Value>::new(), "nothing selected");

        let mut m = model_with(vec![rect(Some(RED))], &[0]);
        let generation = m.generation();
        crate::document::op_apply::op_apply(&mut m, &op(true)[0]).expect("a well-formed op");
        assert_eq!(m.generation(), generation, "nothing to demote: the document is not edited");

        let mut m = model_with(vec![group(vec![graded(None, BLUE, RED)])], &[0]);
        crate::document::op_apply::op_apply(&mut m, &op(true)[0]).expect("a well-formed op");
        let Element::Group(g) = m.document().get_element(&vec![0, 0]).unwrap() else { panic!("still a group") };
        assert_eq!((g.children[0].fill_gradient(), g.children[0].fill().map(|f| f.color)), (None, Some(BLUE)),
                   "a group reaches its member");
    }

    #[test]
    fn an_edit_on_a_selected_group_keeps_its_members_stops() {
        let mut m = model_with(vec![group(vec![graded(Some(BLUE), RED, BLUE), graded(None, RED, BLUE)])], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_angle", &json!(45)));
        let Element::Group(g) = m.document().get_element(&vec![0, 0]).unwrap() else { panic!("still a group") };
        for c in &g.children {
            let fg = c.fill_gradient().expect("each member carries the gradient");
            assert_eq!((fg.angle, fg.stops.iter().map(|s| s.color).collect::<Vec<_>>()), (45.0, vec![RED, BLUE]));
        }
    }

    #[test]
    fn a_selected_groups_stroke_reads_its_members_stroke_gradient() {
        let mut leaf = rect(Some(BLUE));
        if let Element::Rect(ref mut r) = leaf {
            r.stroke = Some(crate::geometry::element::Stroke::new(BLUE, 1.0));
            r.stroke_gradient = Some(Box::new(Gradient { stops: vec![
                GradientStop { color: RED, opacity: 100.0, location: 0.0, midpoint_to_next: 50.0 },
                GradientStop { color: BLUE, opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
            ], ..Gradient::default() }));
        }
        let m = model_with(vec![group(vec![leaf])], &[0]);
        assert_eq!(colours(selection_gradient(m.document(), false)), Some(vec![RED, BLUE]));
    }

    fn select(m: &mut Model, selected: &[usize]) {
        let mut doc = m.document().clone();
        doc.selection = selected.iter().map(|&i| ElementSelection::all(vec![0, i])).collect();
        m.set_document_for_test(doc);
    }

    fn fill_gradient(m: &Model, i: usize) -> Option<Gradient> {
        m.document().get_element(&vec![0, i]).and_then(|e| e.fill_gradient().cloned())
    }

    #[test]
    fn the_seed_is_the_solid_colour_then_white_and_none_seeds_black() {
        let g = seed_gradient(Some(BLUE));
        assert_eq!(g.stops.iter().map(|s| (s.color, s.location)).collect::<Vec<_>>(),
                   vec![(BLUE, 0.0), (Color::WHITE, 100.0)]);
        assert_eq!((g.gtype, g.angle, g.aspect_ratio, g.dither), (GradientType::Linear, 0.0, 100.0, false));
        assert_eq!(seed_gradient(None).stops[0].color, Color::BLACK);
    }

    #[test]
    fn a_first_edit_on_a_solid_selection_promotes_from_the_seed_with_the_edit_applied() {
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_type", &json!("radial")));
        let mut want = seed_gradient(Some(BLUE));
        want.gtype = GradientType::Radial;
        assert_eq!(fill_gradient(&m, 0), Some(want));
    }

    /// An edit that leaves the selection's gradient as it was writes nothing,
    /// so the model's generation (what the engine door reports as
    /// `doc_changed`) does not move: a render key set to its own value, a stop
    /// combo set to its own value, and the slider's whole list (flask §518).
    /// The control: a real change does move it.
    #[test]
    fn an_edit_that_changes_nothing_writes_nothing() {
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        let mut held = seed_gradient(Some(RED));
        held.angle = 30.0;
        apply_gradient_to_selection(&mut m, true, held.clone());
        let g0 = m.generation();
        assert!(apply_render_key(&mut m, true, "gradient_angle", &json!(30.0)));
        assert_eq!(m.generation(), g0, "a render key set to its own value");
        apply_stop_edit(&mut m, true, "opacity", &json!(100.0), 0).unwrap();
        assert_eq!(m.generation(), g0, "a stop combo set to its own value");
        apply_stops(&mut m, true, &stops_to_json(&held.stops));
        assert_eq!(m.generation(), g0, "the slider's list unchanged");
        assert!(apply_render_key(&mut m, true, "gradient_angle", &json!(45.0)));
        assert_ne!(m.generation(), g0, "the control: a real change writes");
    }

    #[test]
    fn an_edit_on_a_uniform_gradient_keeps_its_stops_and_changes_one_field() {
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        let mut held = seed_gradient(Some(RED));
        held.angle = 30.0;
        apply_gradient_to_selection(&mut m, true, held.clone());
        assert!(apply_render_key(&mut m, true, "gradient_aspect_ratio", &json!(150.0)));
        held.aspect_ratio = 150.0;
        assert_eq!(fill_gradient(&m, 0), Some(held));
    }

    /// Every way the panel edits a gradient changes what it names and nothing
    /// else: a radial keeps its radius, its centre, its focus and its spread.
    /// Uniform and mixed. Swift twin: `anEditOfAGradientKeepsWhereItStands`.
    #[test]
    fn an_edit_of_a_gradient_keeps_where_it_stands() {
        use crate::geometry::element::{GradientMethod, SpreadMethod, StrokeSubMode};
        let stop = |color, location, midpoint_to_next| GradientStop { color, opacity: 90.0, location, midpoint_to_next };
        let a = Gradient {
            gtype: GradientType::Radial, angle: 15.0, aspect_ratio: 60.0, method: GradientMethod::Smooth, dither: true,
            stroke_sub_mode: StrokeSubMode::Along, nodes: Vec::new(),
            stops: vec![stop(RED, 0.0, 40.0), stop(BLUE, 50.0, 60.0), stop(Color::WHITE, 100.0, 50.0)],
            radius: 120.0, center_x: 0.3, center_y: 0.7, focus_x: Some(0.4), focus_y: Some(0.6),
            spread_method: SpreadMethod::Repeat,
        };
        let b = Gradient { center_x: 0.1, focus_x: None, ..a.clone() };
        type Edit = Box<dyn Fn(&mut Model)>;
        let field = |key: &'static str, value: Value| -> (&'static str, Edit) {
            (key, Box::new(move |m| assert!(apply_render_key(m, true, key, &value), "{key}")))
        };
        let edits: Vec<(&str, Edit)> = vec![
            ("the slider's list", Box::new(|m| assert!(apply_stops(m, true, &stops_to_json(&seed_gradient(None).stops))))),
            ("a stop's opacity", Box::new(|m| { apply_stop_edit(m, true, "opacity", &json!(33.0), 1).unwrap(); })),
            ("a midpoint", Box::new(|m| apply_midpoint_edit(m, true, &json!(10.0), 0).unwrap())),
            field("gradient_type", json!("linear")),
            field("gradient_angle", json!(77.0)),
            field("gradient_aspect_ratio", json!(45.0)),
            field("gradient_method", json!("classic")),
            field("gradient_dither", json!(false)),
            field("gradient_stroke_sub_mode", json!("within")),
        ];
        for (label, held) in [("one gradient", [&a, &a]), ("two gradients", [&a, &b])] {
            for (name, edit) in &edits {
                let shapes = held.iter().map(|g| {
                    let mut e = rect(Some(BLUE));
                    if let crate::geometry::element::Element::Rect(r) = &mut e { r.fill_gradient = Some(Box::new((*g).clone())); }
                    e
                }).collect();
                let mut m = model_with(shapes, &[0, 1]);
                edit(&mut m);
                for (i, was) in held.iter().enumerate() {
                    let now = fill_gradient(&m, i).expect("a gradient");
                    let at = format!("{label}, {name}, member {i}");
                    assert_ne!(&now, *was, "{at}: the edit did nothing, so this asks nothing");
                    let place = |g: &Gradient| (g.radius, g.center_x, g.center_y, g.focus_x, g.focus_y, g.spread_method);
                    assert_eq!(place(&now), place(was), "{at}");
                }
            }
        }
    }

    /// GRADIENT.md §Multi-selection: "Each control is evaluated independently"
    /// and "any edit applies to every element": on a MIXED selection a field
    /// commit sets THAT FIELD on each member's own gradient, and a member with
    /// no gradient is promoted from its own seed (§Fill-type coupling).
    #[test]
    fn a_mixed_field_edit_sets_that_field_on_each_members_own_gradient() {
        let mut m = model_with(vec![graded(Some(BLUE), RED, BLUE), graded(None, BLUE, RED), rect(Some(RED))], &[0, 1, 2]);
        assert_eq!(selection_gradient(m.document(), true), SelectionGradient::Mixed);
        assert!(apply_render_key(&mut m, true, "gradient_dither", &json!(true)));
        let got = |m: &Model, i| { let g = fill_gradient(m, i).expect("a gradient"); (g.dither, g.stops.iter().map(|s| s.color).collect::<Vec<_>>()) };
        assert_eq!(got(&m, 0), (true, vec![RED, BLUE]), "the first member keeps its stops");
        assert_eq!(got(&m, 1), (true, vec![BLUE, RED]), "the second keeps its own, not the first's");
        assert_eq!(got(&m, 2), (true, vec![RED, Color::WHITE]), "a solid member is promoted from its own seed");
        assert!(!apply_render_key(&mut m, true, "gradient_angle", &json!("45")), "a refused value writes nothing");
    }

    /// `stops_differ`, which greys the bin: true only when the members' stops are
    /// not all the same; a member without a gradient counts with its seed.
    /// Swift twin: `theBinGoesByWhetherTheStopsDiffer`.
    #[test]
    fn the_bin_goes_by_whether_the_stops_differ() {
        let mut m = model_with(vec![graded(None, RED, BLUE), graded(None, RED, BLUE), rect(Some(RED)), rect(Some(RED))], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_angle", &json!(30.0)));
        for (selected, differ) in [(&[0usize][..], false), (&[0, 1], false), (&[2, 3], false), (&[0, 2], true), (&[0, 1, 3], true)] {
            select(&mut m, selected);
            assert_eq!(live_values(m.document(), true)["stops_differ"], json!(differ), "{selected:?}");
        }
    }

    /// Each field by itself: what the members share, and a blank where they
    /// differ. Swift twin: `aMixedSelectionShowsWhatItsMembersShare`.
    #[test]
    fn a_mixed_selection_shows_what_its_members_share() {
        let mut m = model_with(vec![graded(None, RED, BLUE), graded(None, BLUE, RED), rect(Some(RED))], &[0]);
        for (k, v) in [("gradient_angle", json!(30.0)), ("gradient_method", json!("smooth")), ("gradient_dither", json!(true))] {
            assert!(apply_render_key(&mut m, true, k, &v));
        }
        select(&mut m, &[0, 1]);
        let shown = |m: &Model| { let mut v = live_values(m.document(), true); v.remove("stops"); Value::Object(v) };
        assert_eq!(shown(&m), json!({"type": "linear", "angle": null, "aspect_ratio": 100.0, "method": "",
                                     "dither": null, "stroke_sub_mode": "within", "preview_state": false, "stops_differ": true}));
        assert!(apply_render_key(&mut m, true, "gradient_type", &json!("radial")));
        select(&mut m, &[1, 2]);
        assert_eq!((shown(&m)["type"].clone(), shown(&m)["angle"].clone()), (json!(""), json!(0.0)),
                   "a member without a gradient counts as its seed, a linear one");
    }

    /// The slider and the stop combos on a MIXED selection start from the FIRST
    /// member's stops, and a commit overwrites the others' stops (and only
    /// their stops: their angle and the rest stay theirs).
    #[test]
    fn a_mixed_stop_edit_starts_from_the_first_members_stops() {
        let mut m = model_with(vec![graded(Some(BLUE), RED, BLUE), graded(None, BLUE, RED)], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_angle", &json!(30.0)));
        select(&mut m, &[0, 1]);
        assert_eq!(live_values(m.document(), true).get("stops"), Some(&stops_to_json(&fill_gradient(&m, 0).unwrap().stops)),
                   "a mixed panel shows the first member's stops");
        assert_eq!(apply_stop_edit(&mut m, true, "opacity", &json!(25.0), 0), Some(0));
        for i in 0..2 {
            let g = fill_gradient(&m, i).unwrap();
            assert_eq!((g.stops.iter().map(|s| (s.color, s.opacity)).collect::<Vec<_>>()),
                       vec![(RED, 25.0), (BLUE, 100.0)], "member {i}");
        }
        assert_eq!((fill_gradient(&m, 0).unwrap().angle, fill_gradient(&m, 1).unwrap().angle), (30.0, 0.0),
                   "each keeps its own angle");
        assert!(apply_stops(&mut m, true, &json!([
            {"color": "#00ff00", "opacity": 100, "location": 0}, {"color": "#ffffff", "opacity": 100, "location": 100}])));
        assert_eq!(fill_gradient(&m, 1).unwrap().stops[0].color, Color::rgb(0.0, 1.0, 0.0));
    }

    #[test]
    fn nothing_selected_writes_nothing() {
        let mut empty = model_with(vec![rect(Some(BLUE))], &[]);
        assert!(!apply_render_key(&mut empty, true, "gradient_type", &json!("radial")));
        assert_eq!(fill_gradient(&empty, 0), None);
    }

    #[test]
    fn the_stroke_side_is_written_when_fill_is_not_on_top() {
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        assert!(apply_render_key(&mut m, false, "gradient_type", &json!("linear")));
        let e = m.document().get_element(&vec![0, 0]).unwrap().clone();
        assert_eq!((e.fill_gradient().is_some(), e.stroke_gradient().is_some()), (false, true));
    }

    #[test]
    fn a_value_outside_its_set_is_refused_and_writes_nothing() {
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        assert!(!apply_render_key(&mut m, true, "gradient_type", &json!("conic")));
        assert!(!apply_render_key(&mut m, true, "gradient_angle", &json!("45")));
        assert_eq!(fill_gradient(&m, 0), None);
    }

    #[test]
    fn every_render_key_sets_a_distinct_field() {
        let base = seed_gradient(None);
        let values = [json!("radial"), json!(45.0), json!(150.0), json!("smooth"), json!(true), json!("along")];
        let mut outs = vec![];
        for (k, v) in GRADIENT_RENDER_KEYS.iter().zip(values.iter()) {
            let mut g = base.clone();
            assert!(set_render_field(&mut g, k, v), "{k}");
            assert_ne!(g, base, "{k} changed nothing");
            outs.push(g);
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                assert_ne!(outs[i], outs[j], "{} and {} set the same field", GRADIENT_RENDER_KEYS[i], GRADIENT_RENDER_KEYS[j]);
            }
        }
    }
    /// The Gradient panel's scope describes the SELECTION (W2b-7's law, the
    /// Gradient panel): a selected radial gradient reads as `radial`, with its
    /// own stops in the YAML's shape, not the store's black→white default.
    #[test]
    fn live_values_read_the_selected_gradient() {
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_type", &json!("radial")));
        let v = live_values(m.document(), true);
        assert_eq!(v["type"], json!("radial"), "{v:?}");
        assert_eq!(v["angle"], json!(0.0));
        assert_eq!(v["aspect_ratio"], json!(100.0));
        assert_eq!(v["method"], json!("classic"));
        assert_eq!(v["dither"], json!(false));
        assert_eq!(v["stroke_sub_mode"], json!("within"));
        // The selection holds a gradient, so the panel shows it, not a seed.
        assert_eq!(v["preview_state"], json!(false));
        assert_eq!(v["stops"], json!([
            {"color": "#0000ff", "opacity": 100.0, "location": 0.0, "midpoint_to_next": 50.0},
            {"color": "#ffffff", "opacity": 100.0, "location": 100.0, "midpoint_to_next": 50.0},
        ]));
    }

    /// The other attribute is read when the stroke is on top, and a solid
    /// selection reads as the seed (what the first edit will promote from).
    #[test]
    fn live_values_follow_fill_on_top_and_seed_a_solid_selection() {
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_type", &json!("radial")));
        let stroke = live_values(m.document(), false);
        assert_eq!(stroke["type"], json!("linear"), "no stroke ⇒ the black seed: {stroke:?}");
        assert_eq!(stroke["stops"][0]["color"], json!("#000000"));
        let solid = model_with(vec![rect(Some(RED))], &[0]);
        let v = live_values(solid.document(), true);
        assert_eq!(v["stops"][0]["color"], json!("#ff0000"), "{v:?}");
        // A seed is a preview (gradient.yaml `preview_state`, the web's
        // `sync_gradient_panel_from_selection`): the Gradient menu's three
        // transforms are disabled on it (row 147).
        assert_eq!(v["preview_state"], json!(true), "{v:?}");
        assert_eq!(stroke["preview_state"], json!(true), "the stroke seed too: {stroke:?}");
    }

    /// Nothing selected contributes NOTHING, so the panel keeps the store's
    /// values. A mixed selection gives what its members share, and the first
    /// one's stops.
    #[test]
    fn live_values_are_empty_with_no_selection_and_the_first_stops_when_mixed() {
        assert!(live_values(model_with(vec![rect(Some(BLUE))], &[]).document(), true).is_empty());
        let mut m = model_with(vec![rect(Some(BLUE)), rect(Some(RED))], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_type", &json!("radial")));
        select(&mut m, &[0, 1]);
        assert!(matches!(selection_gradient(m.document(), true), SelectionGradient::Mixed));
        // GRADIENT.md §Multi-selection: the slider shows the first element's
        // stops, and a mixed selection is not a seeded preview.
        let v = live_values(m.document(), true);
        assert_eq!(v["preview_state"], json!(false));
        assert_eq!(stops_from_json(&v["stops"]), Some(fill_gradient(&m, 0).unwrap().stops.clone()));
    }

    /// Every key is a declared Gradient panel state field, and the stops are
    /// the shape the write side's reader (`stops_from_json`) parses back.
    #[test]
    fn live_values_name_declared_fields_and_round_trip_through_the_store_reader() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        let spec = ws.panel(GRADIENT_PANEL).expect("gradient panel");
        let declared = spec["state"].as_object().expect("declared state");
        let mut m = model_with(vec![rect(Some(BLUE))], &[0]);
        assert!(apply_render_key(&mut m, true, "gradient_angle", &json!(30.0)));
        let v = live_values(m.document(), true);
        // The six gradient fields, the stops, `preview_state` (row 147) and `stops_differ`.
        assert_eq!(v.len(), 9, "{v:?}");
        for k in v.keys() {
            assert!(declared.contains_key(k), "{k} is not a declared Gradient panel field");
        }
        assert_eq!(stops_from_json(&v["stops"]), Some(fill_gradient(&m, 0).unwrap().stops.clone()));
    }
}
