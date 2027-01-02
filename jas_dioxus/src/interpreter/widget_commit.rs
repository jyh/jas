//! Widget commit rules: the pure part of "the user typed this into a widget,
//! what gets written to state".
//!
//! Lives outside `renderer` (which is `feature = "web"` only) so the same
//! functions the running app uses are reachable from the native
//! `algorithm_roundtrip` binary, i.e. gateable against JasSwift by
//! `scripts/cross_language_algorithms.py --algo number_commit`
//! (`test_fixtures/algorithms/number_commit.json`).

/// The value a `number_input` commit writes, or `None` to leave state
/// UNCHANGED.
///
/// Accept the text only if it is a number by the live reference's rule, then
/// clamp to the bounds the widget's YAML DECLARES. `None` means the reference
/// would have refused the write (`type_mismatch`), so nothing is written —
/// where this port previously wrote `parse().unwrap_or(0.0)`, turning "abc" and
/// a cleared field into a committed 0.
pub fn number_input_commit(text: &str, min: Option<f64>, max: Option<f64>) -> Option<f64> {
    parse_numeric_string(text).map(|v| clamp_to_declared(v, min, max))
}

/// What a `number_input` commits for a commit that names an arrow key: its text
/// one `step` up or down, as a browser's number field steps. With a declared
/// step the value goes to the next whole step from `min` (from 0 without one);
/// without, it moves by 1. An empty field counts as 0. The text itself for any
/// other widget or key, and for a text that is no number, which a commit refuses.
pub fn arrow_text(widget: &serde_json::Value, text: &str, key: Option<&str>, ctx: Option<&serde_json::Value>) -> String {
    let up = match key { Some("ArrowUp") => true, Some("ArrowDown") => false, _ => return text.to_string() };
    if widget["type"] != "number_input" { return text.to_string(); }
    let Some(now) = (if text.is_empty() { Some(0.0) } else { parse_numeric_string(text) }) else { return text.to_string() };
    let bound = |key: &str| resolved_bound(widget, key, ctx);
    let next = match bound("step").filter(|s| *s > 0.0) {
        None => if up { now + 1.0 } else { now - 1.0 },
        Some(step) => {
            let base = bound("min").unwrap_or(0.0);
            // A value a hair off a whole step, as 0.3 of 0.1 is, is on it.
            let steps = (now - base) / step;
            let whole = if (steps - steps.round()).abs() < 1e-6 { steps.round() } else { steps };
            base + step * if up { whole.floor() + 1.0 } else { whole.ceil() - 1.0 }
        }
    };
    crate::interpreter::character_host::fmt_num(clamp_to_declared(next, bound("min"), bound("max")))
}

/// A numeric string by the live reference's grammar — `^-?\d+(\.\d+)?$`
/// (`workspace_interpreter/schema.py`'s `_NUMBER_STR_RE`, applied by
/// `coerce_value` for a `type: number` field) — parsed to `f64`; `None` if the
/// string is not of that form.
///
/// Deliberately NARROWER than `str::parse::<f64>`, which also accepts `1e10`,
/// `+5`, `.5`, `12.`, `inf` and `NaN`. Those are what a number-typed field
/// REJECTS in the reference, and JasSwift's `coerceValue` already rejected them
/// via the same grammar; parsing them here is how a typed `inf` reached the
/// clamp (and a typed `NaN` reached `serde_json`, which stores a non-finite
/// number as `null`).
///
/// The digit test is ASCII. The reference's `\d` is Python's Unicode-aware one
/// and `float()` accepts Unicode decimal digits, so `float("\u{661}\u{662}")`
/// is 12.0 there; both active ports answer `None` for that string, because
/// Rust's and Swift's float parsers are ASCII-only. That difference is real,
/// it is NOT gated by the corpus, and it is banked as such — do not read this
/// function as claiming full agreement with the reference on non-ASCII input.
pub fn parse_numeric_string(s: &str) -> Option<f64> {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let all_digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(int_part) {
        return None;
    }
    if let Some(f) = frac_part {
        if !all_digits(f) {
            return None;
        }
    }
    s.parse::<f64>().ok()
}

/// A slider's step (WIDGET_EVENTS.md, Parsing): the nearest step from `min`
/// (or 0), half up. No step, or one that is not positive, does not snap.
/// The reference's `_snap`.
pub fn snap_to_step(v: f64, min: Option<f64>, step: Option<f64>) -> f64 {
    match step {
        Some(s) if s > 0.0 => {
            let base = min.unwrap_or(0.0);
            base + ((v - base) / s + 0.5).floor() * s
        }
        _ => v,
    }
}

/// What a field with `wrap: true` makes of `v` (WIDGET_EVENTS.md, *A number that
/// goes round*): a number beyond a limit comes in again from the other one, by
/// whole turns of `max` − `min`. Within the limits, both included, it stays.
pub fn wrap_to_declared(v: f64, min: Option<f64>, max: Option<f64>) -> f64 {
    let (Some(lo), Some(hi)) = (min, max) else { return clamp_to_declared(v, min, max) };
    let turn = hi - lo;
    if turn <= 0.0 || !v.is_finite() { return clamp_to_declared(v, min, max); }
    let turns = if v > hi { -((v - hi) / turn).ceil() } else if v < lo { ((lo - v) / turn).ceil() } else { 0.0 };
    clamp_to_declared(v + turns * turn, min, max)
}

/// Clamp a widget commit to the bounds its YAML DECLARES, leaving an
/// undeclared bound alone (Tracking is signed and declares neither).
///
/// One function rather than an inline pair of `if`s at each call site because
/// the call sites disagreed: the panel branch of `render_number_input`
/// clamped and the dialog branch did not, so typing 150 into the Color Picker's
/// `c` field (declared `max: 100`) committed 100 in JasSwift — whose
/// `renderNumberInput` clamps on commit — and 150 here, and that 150 then
/// reached `cmyk()`. Risk R9's widget half, transcripts/CORPUS_CENSUS.md §7.
pub fn clamp_to_declared(v: f64, min: Option<f64>, max: Option<f64>) -> f64 {
    let mut v = v;
    if let Some(lo) = min {
        if v < lo {
            v = lo;
        }
    }
    if let Some(hi) = max {
        if v > hi {
            v = hi;
        }
    }
    v
}

// ── The widget event contract (WIDGET_EVENTS.md) ─────────────────────────
//
// The native half of `workspace_interpreter/widget_event.py`: the event
// table, and the parse a committed value goes through before anything is
// written. The engine's panel door (`panel_behavior`) runs the rest of the
// procedure. `workspace_interpreter/tests/test_widget_event.py` is the
// executable meaning; `test_fixtures/widget_events/corpus.json` is what this
// port is held to.

/// The input kinds: a committed value is parsed, written, then its
/// `commit`/`change` behaviors run.
pub const INPUT_KINDS: [&str; 12] = [
    "number_input", "length_input", "text_input", "select", "icon_select", "icon_button_group",
    "reference_point_widget", "combo_box", "slider", "color_bar", "color_hue_bar", "color_gradient",
];
/// The nine anchors a `reference_point_widget` takes, row by row. The KIND
/// owns them (WIDGET_EVENTS.md, Parsing); no YAML declares them.
pub const REFERENCE_POINT_ANCHORS: [&str; 9] = [
    "top_left", "top_center", "top_right",
    "middle_left", "center", "middle_right",
    "bottom_left", "bottom_center", "bottom_right",
];
/// Row 328: the human label each anchor's cell is named by, in the same order
/// (`workspace/tests/reference_point_anchors.yaml`, which the tests pin). The
/// engine's plan carries it (the Windows shell's Name) and so does the web's
/// cell.
pub const REFERENCE_POINT_ANCHOR_LABELS: [&str; 9] = [
    "Top left", "Top center", "Top right",
    "Middle left", "Center", "Middle right",
    "Bottom left", "Bottom center", "Bottom right",
];
/// The boolean kinds: a declared `click`/`change` behavior IS the press.
pub const BOOLEAN_KINDS: [&str; 2] = ["toggle", "checkbox"];
/// Synonyms on an input kind: "a value was committed".
pub const COMMIT_EVENTS: [&str; 2] = ["commit", "change"];
/// Synonyms on a boolean kind: "the widget was pressed".
pub const PRESS_EVENTS: [&str; 2] = ["click", "change"];
/// Declared on `text_input`, and never a commit.
pub const TEXT_ENTRY_EVENTS: [&str; 3] = ["input", "blur", "keydown"];
/// The item kinds: a pick names one declared item by its `value`.
pub const ITEM_KINDS: [&str; 1] = ["dropdown"];
/// A plain pick and an Alt pick. NOT synonyms: each runs its own behaviors.
pub const PICK_EVENTS: [&str; 2] = ["toggle", "alt_toggle"];
/// The check kind: a press CHECKS it and never unchecks it. Its events are
/// the press synonyms ([`PRESS_EVENTS`]).
pub const CHECK_KINDS: [&str; 1] = ["radio"];
/// The option kind: a pick names one of its `options` by `id`.
pub const OPTION_KINDS: [&str; 1] = ["radio_group"];
/// The one event an option kind raises.
pub const CHOOSE_EVENTS: [&str; 1] = ["toggle"];
/// The click kinds (WIDGET_EVENTS.md, "Clicking a button").
pub const CLICK_KINDS: [&str; 2] = ["button", "icon_button"];
/// A click, then the two pointer events a click kind may also declare, which
/// the contract names and does not define.
pub const CLICK_EVENTS: [&str; 3] = ["click", "mouse_down", "mouse_up"];
/// The stops kind (WIDGET_EVENTS.md §The stops kind): a shell reports a
/// slider gesture with its raw parameters, and the slider law applies it.
pub const STOPS_KINDS: [&str; 1] = ["gradient_slider"];
/// The behavior events a stops kind declares: `commit`, "a gesture finished",
/// and `double_click`, "a stop was double-clicked" (row 198).
pub const STOPS_EVENTS: [&str; 2] = ["commit", "double_click"];
/// The gestures a shell reports on a stops kind, as the reference names them.
pub const STOPS_GESTURES: [&str; 9] = ["press", "drag", "release", "press_midpoint",
    "drag_midpoint", "release_midpoint", "add", "key", "double_press"];

/// The events `kind` may declare, in the contract's order; empty for a kind
/// outside the contract.
pub fn allowed_events(kind: &str) -> Vec<&'static str> {
    if kind == "text_input" {
        COMMIT_EVENTS.iter().chain(TEXT_ENTRY_EVENTS.iter()).copied().collect()
    } else if INPUT_KINDS.contains(&kind) {
        COMMIT_EVENTS.to_vec()
    } else if BOOLEAN_KINDS.contains(&kind) || CHECK_KINDS.contains(&kind) {
        PRESS_EVENTS.to_vec()
    } else if ITEM_KINDS.contains(&kind) {
        PICK_EVENTS.to_vec()
    } else if OPTION_KINDS.contains(&kind) {
        CHOOSE_EVENTS.to_vec()
    } else if CLICK_KINDS.contains(&kind) {
        CLICK_EVENTS.to_vec()
    } else if STOPS_KINDS.contains(&kind) {
        STOPS_EVENTS.to_vec()
    } else {
        vec![]
    }
}

/// A declared bound, or `None`. A bool is not a number here (serde agrees).
fn declared_bound(widget: &serde_json::Value, key: &str) -> Option<f64> {
    widget.get(key).and_then(serde_json::Value::as_f64).filter(|n| n.is_finite())
}

/// Resolve a numeric bound (`min` / `max` / `step`) from `widget[key]`, or
/// else from `widget["bind"][key]` evaluated against `ctx` (Item 272).
pub fn resolved_bound(
    widget: &serde_json::Value,
    key: &str,
    ctx: Option<&serde_json::Value>,
) -> Option<f64> {
    if let Some(v) = declared_bound(widget, key) {
        return Some(v);
    }
    let bind = widget.get("bind")?.as_object()?;
    let raw = bind.get(key)?;
    if let Some(n) = raw.as_f64().filter(|n| n.is_finite()) {
        return Some(n);
    }
    let expr_str = raw.as_str()?;
    let empty = serde_json::json!({});
    let scope = ctx.unwrap_or(&empty);
    match crate::interpreter::expr::eval(expr_str, scope) {
        crate::interpreter::expr_types::Value::Number(n) if n.is_finite() => Some(n),
        _ => None,
    }
}

/// An option's declared value, written as the reference's `str()` writes it,
/// so the committed text can be matched against it. The panel plan's options
/// channel sends a shell exactly this text, so what it commits back matches.
pub(crate) fn option_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Bool(b) => Some(if *b { "True" } else { "False" }.to_string()),
        other => Some(other.to_string()),
    }
}

/// A bare list item that is a divider between groups, never a value
/// (SCHEMA.md, `options`). The same token a menubar's `items` use.
pub const OPTION_DIVIDER: &str = "separator";

/// One item of a literal `options` list, read by the rule SCHEMA.md states:
/// `None` for a divider, `Some(None)` for an item that cannot be written (a map
/// with no `value`), else `Some(Some((value, label, glyph)))`. A bare item is an
/// option labelled by its own text.
///
/// ⛔ THE ONE HOME OF THE DIVIDER RULE. `option_rows` and the native panel
/// plan's `options` channel both read items through it, so the three readers
/// of one list cannot disagree about what a divider is.
#[allow(clippy::type_complexity)]
pub fn option_item(
    item: &serde_json::Value,
) -> Option<Option<(&serde_json::Value, String, Option<&str>)>> {
    use serde_json::Value;
    if item.as_str() == Some(OPTION_DIVIDER) {
        return None;
    }
    let (value, label, glyph) = match item.as_object() {
        Some(o) => (
            o.get("value").unwrap_or(&Value::Null),
            o.get("label").and_then(Value::as_str),
            o.get("glyph").and_then(Value::as_str),
        ),
        None => (item, None, None),
    };
    Some(option_text(value).map(|text| (value, label.map_or(text, str::to_string), glyph)))
}

/// How a literal `options` list reads (SCHEMA.md, `options`), or `None` for
/// computed options (an expression), which have no declared rows.
///
/// One row per offered item, in order: `{"kind": "option", "value": v,
/// "label": s}` (plus `"glyph"` when declared, and `"disabled": true` for one
/// that is shown grey) or `{"kind": "separator"}`. An item [`option_item`]
/// cannot write is not offered. Pinned by
/// `test_fixtures/algorithms/option_rows.json`.
pub fn option_rows(options: &serde_json::Value) -> Option<Vec<serde_json::Value>> {
    use serde_json::{json, Value};
    let list = options.as_array()?;
    let mut rows = vec![];
    for item in list {
        match option_item(item) {
            None => rows.push(json!({"kind": "separator"})),
            Some(None) => {}
            Some(Some((value, label, glyph))) => {
                let mut row = json!({"kind": "option", "value": value, "label": label});
                if let Some(g) = glyph {
                    row["glyph"] = Value::String(g.to_string());
                }
                if item.get("disabled") == Some(&Value::Bool(true)) {
                    row["disabled"] = Value::Bool(true);
                }
                rows.push(row);
            }
        }
    }
    Some(rows)
}

/// The text a field shows for `text`: in parentheses while `bind.automatic`
/// counts as true (WIDGET_EVENTS.md, *An automatic value*). A blank stays blank.
pub fn automatic_text(widget: &serde_json::Value, text: String, ctx: &serde_json::Value) -> String {
    let automatic = widget.get("bind").and_then(|b| b.get("automatic")).and_then(serde_json::Value::as_str);
    match automatic {
        Some(e) if !text.is_empty() && crate::interpreter::expr::eval(e, ctx).to_bool() => format!("({text})"),
        _ => text,
    }
}

/// The text such a field commits for what is in it: without one pair of
/// parentheses around it. On every other widget the text itself.
pub fn without_automatic<'a>(widget: &serde_json::Value, text: &'a str) -> &'a str {
    if widget.get("bind").and_then(|b| b.get("automatic")).is_none_or(serde_json::Value::is_null) { return text; }
    text.trim().strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap_or(text)
}

/// The text a person committed, parsed by the widget's kind. `None` is a
/// refusal (`BadValue`); `Some(Value::Null)` is a cleared nullable length.
pub fn parse_commit(widget: &serde_json::Value, text: &str) -> Option<serde_json::Value> {
    parse_commit_with_ctx(widget, text, None)
}

/// Same as [`parse_commit`] with an optional evaluation scope so bounds under
/// `widget["bind"]` (e.g. `min: "p.min"`, `max: "p.max"`) reach the clamp (Item 272).
pub fn parse_commit_with_ctx(
    widget: &serde_json::Value,
    text: &str,
    ctx: Option<&serde_json::Value>,
) -> Option<serde_json::Value> {
    use serde_json::{json, Value};
    let text = without_automatic(widget, text);
    let (lo, hi) = (resolved_bound(widget, "min", ctx), resolved_bound(widget, "max", ctx));
    match widget.get("type").and_then(Value::as_str).unwrap_or("") {
        "number_input" => number_input_commit(text, lo, hi).map(|v| json!(v)),
        "length_input" => {
            if text.trim().is_empty() {
                return (widget.get("nullable") == Some(&Value::Bool(true))).then_some(Value::Null);
            }
            let unit = widget.get("unit").and_then(Value::as_str).unwrap_or("pt");
            crate::interpreter::length::parse(text, unit)
                .map(|v| json!(clamp_to_declared(v, lo, hi)))
        }
        "text_input" => Some(json!(text)),
        // The sheet to show, from 1: what the buttons under the picture commit.
        "page_preview" => number_input_commit(text, Some(1.0), None).map(|v| json!(v)),
        // A number, clamped; snapped to `step` from `min`; clamped again, so a
        // `max` off the step grid is unreachable, as on an HTML range input.
        "slider" => number_input_commit(text, lo, hi).map(|v| {
            json!(clamp_to_declared(snap_to_step(v, lo, resolved_bound(widget, "step", ctx)), lo, hi))
        }),
        // ONE number v, clamped (finding 13, step 2b): the Color Picker strip's
        // pick (`color_util::strip_value`) never reads a u.
        "color_hue_bar" => number_input_commit(text, Some(0.0), Some(1.0)).map(|v| json!(v)),
        // A point normalized to [0,1]² (fork B2): "u,v", each coordinate in the
        // number grammar, each clamped. The colour bar's colour is
        // `color_util::color_bar_rgb(u, v)` and the Color Picker field's pick is
        // `color_util::gradient_sb(u, v)`; the parse stops at the point.
        "color_bar" | "color_gradient" => {
            let parts: Vec<&str> = text.split(',').collect();
            match parts.as_slice() {
                [u, v] => match (number_input_commit(u, Some(0.0), Some(1.0)),
                                 number_input_commit(v, Some(0.0), Some(1.0))) {
                    (Some(u), Some(v)) => Some(json!([u, v])),
                    _ => None,
                },
                _ => None,
            }
        }
        "reference_point_widget" => REFERENCE_POINT_ANCHORS.contains(&text).then(|| Value::String(text.to_string())),
        // A divider is not a row a commit can match, and a disabled option takes
        // none (SCHEMA.md, `options`).
        "select" | "icon_select" | "icon_button_group" => match widget.get("options").and_then(option_rows) {
            Some(rows) => rows.into_iter().find_map(|r| {
                (r["kind"] == "option" && r["disabled"] != true && option_text(&r["value"]).as_deref() == Some(text))
                    .then(|| r["value"].clone())
            }),
            // Computed options: the shell offered what the expression produced.
            None => Some(json!(text)),
        },
        "combo_box" => {
            if text.trim().is_empty() {
                return None;
            }
            Some(match parse_numeric_string(text) {
                Some(v) if widget.get("wrap") == Some(&Value::Bool(true)) => json!(wrap_to_declared(v, lo, hi)),
                Some(v) => json!(clamp_to_declared(v, lo, hi)),
                None => json!(text),
            })
        }
        _ => None,
    }
}

/// The widget's bound expression: `bind.value`, else `bind.checked`, else a
/// bare-string `bind`.
pub fn bound_target(widget: &serde_json::Value) -> Option<&str> {
    match widget.get("bind")? {
        serde_json::Value::String(s) => Some(s),
        bind => ["value", "checked"].iter().find_map(|k| bind.get(*k)?.as_str()),
    }
}

/// `(scope, key)` when the event layer may write `expr`: only
/// `panel.<ident>` and `dialog.<ident>`, with an ASCII identifier.
pub fn writable_target(expr: &str) -> Option<(&'static str, &str)> {
    let expr = expr.trim();
    for scope in ["panel", "dialog"] {
        if let Some(key) = expr.strip_prefix(scope).and_then(|r| r.strip_prefix('.')) {
            let ident = !key.is_empty()
                && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            return ident.then_some((scope, key));
        }
    }
    None
}

/// The global a panel field is two-way bound to: the `<ident>` of a bare
/// `state.<ident>` in the panel's `init:` for `key`. The bind write writes it
/// with the field (WIDGET_EVENTS.md, "The bound target").
pub fn mirrored_global<'a>(panel: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    let expr = panel.get("init")?.get(key)?.as_str()?.trim();
    let ident = expr.strip_prefix("state.")?;
    (!ident.is_empty() && ident.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some(ident)
}

/// Whether an action item's action is already IN FORCE: running it now would
/// change nothing (WIDGET_EVENTS.md, "Showing an item's check").
///
/// Stated as a dry run of the action's OWN effects rather than a per-item
/// expression, so the tick cannot disagree with what a pick does. It is only
/// answerable when every effect is a `set_panel_state` NAMING this panel, the
/// one kind whose whole result is visible in the scope: the row is `true`
/// exactly when each value, evaluated now, equals the key's current value.
/// Anything else (another effect kind, an unnamed or foreign panel, `params`
/// on the item, no effects, an undefined action) is `null`, never `false`,
/// because an unseen effect could change something.
pub fn action_in_force(
    item: &serde_json::Value,
    panel_id: &str,
    actions: &serde_json::Value,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    if item.get("params").is_some() || panel_id.is_empty() {
        return serde_json::Value::Null;
    }
    let effects = item.get("action").and_then(serde_json::Value::as_str)
        .and_then(|a| actions.get(a))
        .and_then(|a| a.get("effects"))
        .and_then(serde_json::Value::as_array);
    let Some(effects) = effects.filter(|e| !e.is_empty()) else { return serde_json::Value::Null };
    let own = crate::interpreter::state_store::panel_content_id(panel_id);
    let mut in_force = true;
    for effect in effects {
        let sps = effect.get("set_panel_state").and_then(serde_json::Value::as_object);
        let Some(sps) = sps else { return serde_json::Value::Null };
        let named = sps.get("panel").and_then(serde_json::Value::as_str).map(crate::interpreter::state_store::panel_content_id);
        let Some(key) = sps.get("key").and_then(serde_json::Value::as_str) else { return serde_json::Value::Null };
        if named.as_deref() != Some(own.as_str()) {
            return serde_json::Value::Null;
        }
        // "null" is the runner's own default for an absent value.
        let expr = sps.get("value").and_then(serde_json::Value::as_str).unwrap_or("null");
        let next = crate::interpreter::effects::value_to_json(&crate::interpreter::expr::eval(expr, ctx));
        let now = ctx.get("panel").and_then(|p| p.get(key)).unwrap_or(&serde_json::Value::Null);
        in_force &= json_value_eq(&next, now);
    }
    serde_json::Value::Bool(in_force)
}

/// JSON equality with numbers compared by value, so a store holding `45.0`
/// equals an expression's `45`.
fn json_value_eq(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    match (a, b) {
        (serde_json::Value::Number(x), serde_json::Value::Number(y)) => x.as_f64() == y.as_f64(),
        (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_value_eq(p, q))
        }
        (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| json_value_eq(v, w)))
        }
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn an_arrow_key_steps_a_number_field() {
        let step = |w: serde_json::Value, text: &str, key: &str| {
            let mut w = w;
            w["type"] = serde_json::json!("number_input");
            arrow_text(&w, text, Some(key), Some(&serde_json::json!({"p": {"max": 10}})))
        };
        use serde_json::json;
        // No step declared: by 1, from where it is.
        assert_eq!(step(json!({}), "2.5", "ArrowUp"), "3.5");
        assert_eq!(step(json!({}), "", "ArrowDown"), "-1");
        // A declared step: to the next whole one, counted from `min`.
        assert_eq!(step(json!({"step": 0.1}), "0.3", "ArrowUp"), "0.4");
        assert_eq!(step(json!({"step": 5}), "7", "ArrowUp"), "10");
        assert_eq!(step(json!({"step": 5}), "7", "ArrowDown"), "5");
        assert_eq!(step(json!({"step": 5, "min": 1}), "7", "ArrowDown"), "6");
        // Never past a bound, a bound one too.
        assert_eq!(step(json!({"min": 1}), "1", "ArrowDown"), "1");
        assert_eq!(step(json!({"bind": {"max": "p.max"}}), "10", "ArrowUp"), "10");
        // A text that is no number, another key and another widget: as it is.
        assert_eq!(step(json!({}), "abc", "ArrowUp"), "abc");
        assert_eq!(step(json!({}), "4", "Enter"), "4");
        assert_eq!(arrow_text(&json!({"type": "text_input"}), "4", Some("ArrowUp"), None), "4");
    }

    #[test]
    fn bind_bounds_commit_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "widget_events/bind_bounds_commit.json"));
        let data: Value = serde_json::from_str(raw).expect("valid bind_bounds_commit.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 10);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = parse_commit_with_ctx(&c["widget"], c["text"].as_str().unwrap(), Some(&c["ctx"]));
            let want = c["expect"].as_f64().unwrap();
            assert_eq!(got.and_then(|v| v.as_f64()), Some(want), "{name}");
        }
    }

    #[test]
    fn an_automatic_value_stands_in_parentheses() {
        let raw = include_str!(concat!("../../../test_fixtures/", "widget_events/automatic_value.json"));
        let data: Value = serde_json::from_str(raw).expect("valid automatic_value.json");
        for c in data["shown"].as_array().expect("shown") {
            let got = automatic_text(&c["widget"], c["text"].as_str().unwrap().to_string(), &c["ctx"]);
            assert_eq!(Some(got.as_str()), c["expect"].as_str(), "{}", c["name"]);
        }
        for c in data["committed"].as_array().expect("committed") {
            let got = parse_commit(&c["widget"], c["text"].as_str().unwrap());
            assert_eq!(got.as_ref(), c.get("expect"), "{}", c["name"]);
        }
    }

    #[test]
    fn only_a_bare_state_init_is_a_two_way_bind() {
        let panel = json!({"init": {"n": "state.gn", "s": " state.gs ", "e": "state.a + 1",
                                    "z": "0", "f": "hsb_h(state.c)", "x": "state."}});
        assert_eq!(mirrored_global(&panel, "n"), Some("gn"));
        assert_eq!(mirrored_global(&panel, "s"), Some("gs"));
        for k in ["e", "z", "f", "x", "absent"] {
            assert_eq!(mirrored_global(&panel, k), None, "{k}");
        }
        assert_eq!(mirrored_global(&json!({}), "n"), None);
    }

    fn parse(w: Value, text: &str) -> Option<Value> {
        parse_commit(&w, text)
    }

    /// The table, READ from WIDGET_EVENTS.md, where the lint holds the
    /// reference's copy to the same block. A third copy that nobody compares
    /// is how the three executors diverged in the first place.
    #[test]
    fn the_event_table_matches_the_document() {
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../WIDGET_EVENTS.md"))
            .expect("WIDGET_EVENTS.md is readable");
        let begin = "<!-- widget-event-table:begin -->";
        let end = "<!-- widget-event-table:end -->";
        assert_eq!(doc.matches(begin).count(), 1);
        let body = doc.split(begin).nth(1).unwrap().split(end).next().unwrap();
        let mut seen = 0;
        for line in body.lines().map(str::trim) {
            if line.is_empty() || line.starts_with("```") {
                continue;
            }
            let (kind, events) = line.split_once(':').expect("kind: events");
            let events: Vec<&str> = events.split(',').map(str::trim).collect();
            assert_eq!(allowed_events(kind.trim()), events, "{kind}");
            seen += 1;
        }
        assert_eq!(seen, INPUT_KINDS.len() + BOOLEAN_KINDS.len() + ITEM_KINDS.len()
                   + CHECK_KINDS.len() + OPTION_KINDS.len() + CLICK_KINDS.len()
                   + STOPS_KINDS.len());
        // A kind outside the table has no events. `slider`, `color_bar`,
        // `radio_group` and `icon_button_group` were this control until each
        // joined (2026-10-13 forks A and B2; 2026-10-15 twice);
        // `reference_point_widget` joined the same day; `color_hue_bar` and
        // `color_gradient` joined with finding 13's step 2b (2026-10-31), when
        // the Color Picker's strip and field became pickable on a native
        // shell. `color_swatch` is still outside by the contract's own list.
        assert!(allowed_events("color_swatch").is_empty());
        assert_eq!(allowed_events("color_hue_bar"), COMMIT_EVENTS.to_vec());
        assert_eq!(allowed_events("color_gradient"), COMMIT_EVENTS.to_vec());
    }

    #[test]
    fn number_input_takes_the_number_rule_and_its_bounds() {
        let w = json!({"type": "number_input", "min": 0, "max": 255});
        assert_eq!(parse(w.clone(), "300"), Some(json!(255.0)));
        assert_eq!(parse(w.clone(), "12.5"), Some(json!(12.5)));
        for t in ["abc", "1e3", " 12", "12\n", "\u{661}\u{662}", ""] {
            assert_eq!(parse(w.clone(), t), None, "{t:?}");
        }
        // A bool is not a bound.
        assert_eq!(parse(json!({"type": "number_input", "min": true}), "-5"), Some(json!(-5.0)));
    }

    #[test]
    fn length_input_converts_clamps_and_reads_its_own_nullability() {
        let w = json!({"type": "length_input", "unit": "pt", "min": 0, "max": 1000});
        assert_eq!(parse(w.clone(), "3 in"), Some(json!(216.0)));
        assert_eq!(parse(w.clone(), "2000"), Some(json!(1000.0)));
        assert_eq!(parse(w.clone(), "-3"), Some(json!(0.0)));
        assert_eq!(parse(w.clone(), "5 dpi"), None);
        assert_eq!(parse(w.clone(), "  "), None);
        assert_eq!(parse(json!({"type": "length_input", "unit": "in"}), "2"), Some(json!(144.0)));
        assert_eq!(parse(json!({"type": "length_input"}), "3"), Some(json!(3.0)));
        assert_eq!(parse(json!({"type": "length_input", "nullable": true}), " "), Some(Value::Null));
        assert_eq!(parse(json!({"type": "length_input", "nullable": false}), ""), None);
    }

    #[test]
    fn text_input_is_verbatim() {
        for t in ["", "  padded  ", "12", "Layer 1"] {
            assert_eq!(parse(json!({"type": "text_input"}), t), Some(json!(t)));
        }
    }

    /// Row 328: the nine anchors and the human label each cell is named by are
    /// `workspace/tests/reference_point_anchors.yaml`, row by row (one row per
    /// line; an unparsed row is refused by name). The reference's and Swift's
    /// twins read the same file.
    #[test]
    fn the_anchors_and_their_labels_are_the_spec_fixture() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../workspace/tests/reference_point_anchors.yaml");
        let text = std::fs::read_to_string(path).expect("the fixture");
        let mut rows: Vec<(String, String)> = Vec::new();
        for line in text.lines().filter(|l| l.trim_start().starts_with("- {")) {
            let value = line.split("value: ").nth(1).and_then(|r| r.split(',').next()).map(str::trim);
            let label = line.split("label: \"").nth(1).and_then(|r| r.split('"').next());
            match (value, label) {
                (Some(v), Some(l)) if !v.is_empty() && !l.is_empty() => rows.push((v.to_string(), l.to_string())),
                _ => panic!("unparsed fixture row: {line}"),
            }
        }
        assert_eq!(rows.len(), 9, "nine anchors");
        let values: Vec<&str> = rows.iter().map(|(v, _)| v.as_str()).collect();
        let labels: Vec<&str> = rows.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(REFERENCE_POINT_ANCHORS.to_vec(), values);
        assert_eq!(REFERENCE_POINT_ANCHOR_LABELS.to_vec(), labels);
    }

    /// The KIND owns its nine anchors, as the reference's
    /// `test_reference_point_widget_takes_one_of_its_nine_anchors`.
    #[test]
    fn reference_point_widget_takes_one_of_its_nine_anchors() {
        assert_eq!(REFERENCE_POINT_ANCHORS, ["top_left", "top_center", "top_right", "middle_left",
            "center", "middle_right", "bottom_left", "bottom_center", "bottom_right"]);
        let w = json!({"type": "reference_point_widget", "bind": {"value": "panel.rp"}});
        for a in REFERENCE_POINT_ANCHORS {
            assert_eq!(parse(w.clone(), a), Some(json!(a)), "{a}");
        }
        for t in ["", "Center", "middle_center", " center"] {
            assert_eq!(parse(w.clone(), t), None, "{t:?}");
        }
    }

    #[test]
    fn select_takes_the_matching_options_declared_value() {
        let w = json!({"type": "select", "options": [
            {"label": "Letter", "value": "letter"}, {"label": "Two", "value": 2}]});
        assert_eq!(parse(w.clone(), "letter"), Some(json!("letter")));
        assert_eq!(parse(w.clone(), "2"), Some(json!(2)));
        assert_eq!(parse(w.clone(), "Letter"), None);
        let icons = json!({"type": "icon_select", "options": [{"value": "", "label": "None"}]});
        assert_eq!(parse(icons.clone(), ""), Some(json!("")));
        assert_eq!(parse(icons, "x"), None);
        let computed = json!({"type": "select", "options": "state.font_families"});
        assert_eq!(parse(computed, "Helvetica"), Some(json!("Helvetica")));
    }

    #[test]
    fn combo_box_is_a_clamped_number_or_its_text_and_never_blank() {
        let w = json!({"type": "combo_box", "min": 1, "options": [50, 100]});
        assert_eq!(parse(w.clone(), "150"), Some(json!(150.0)));
        assert_eq!(parse(w.clone(), "0"), Some(json!(1.0)));
        assert_eq!(parse(w.clone(), "Auto"), Some(json!("Auto")));
        assert_eq!(parse(w.clone(), "1e3"), Some(json!("1e3")));
        assert_eq!(parse(w.clone(), "inf"), Some(json!("inf")));
        assert_eq!(parse(w.clone(), ""), None);
        assert_eq!(parse(w, "  "), None);
    }

    /// The colour bar (fork B2): a point "u,v", each coordinate clamped to
    /// [0, 1]. Mirrors the reference's `test_a_color_bar_*` lists.
    #[test]
    fn a_colour_bar_commit_is_a_clamped_point_or_refused() {
        let w = json!({"type": "color_bar"});
        for (text, want) in [("0.25,0.5", [0.25, 0.5]), ("0,0", [0.0, 0.0]), ("1,1", [1.0, 1.0]),
                             ("1.4,-0.2", [1.0, 0.0]), ("-3,7", [0.0, 1.0])] {
            assert_eq!(parse(w.clone(), text), Some(json!(want)), "{text}");
        }
        for text in ["0.5", "0.5,0.5,0.5", "0.5, 0.5", "a,b", ",0.5", "0.5,", "", ".5,.5"] {
            assert_eq!(parse(w.clone(), text), None, "{text:?}");
        }
    }

    /// The Color Picker's strip (finding 13, step 2b): ONE number `v`, clamped
    /// to [0, 1]. Its pick never reads a `u`, so its text carries none. Mirrors
    /// the reference's `test_a_hue_strip_*` lists.
    #[test]
    fn a_hue_strip_commit_is_one_clamped_number_or_refused() {
        let w = json!({"type": "color_hue_bar"});
        for (text, want) in [("0.25", 0.25), ("0", 0.0), ("1", 1.0), ("1.4", 1.0), ("-0.2", 0.0)] {
            assert_eq!(parse(w.clone(), text), Some(json!(want)), "{text}");
        }
        for text in ["0.5,0.5", "a", "", ".5", "0.5 ", "+0.5"] {
            assert_eq!(parse(w.clone(), text), None, "{text:?}");
        }
    }

    /// The Color Picker's field (finding 13, step 2b): a point `u,v`, parsed
    /// exactly as the colour bar's. Mirrors the reference's `test_a_field_*`.
    #[test]
    fn a_field_commit_is_a_clamped_point_as_the_colour_bars() {
        let w = json!({"type": "color_gradient"});
        for (text, want) in [("0.25,0.5", [0.25, 0.5]), ("1.4,-0.2", [1.0, 0.0]), ("-3,7", [0.0, 1.0])] {
            assert_eq!(parse(w.clone(), text), Some(json!(want)), "{text}");
        }
        for text in ["0.5", "0.5,0.5,0.5", "0.5, 0.5", ",0.5", ""] {
            assert_eq!(parse(w.clone(), text), None, "{text:?}");
        }
    }

    /// `test_fixtures/algorithms/picker_commits.json` (finding 13, step 2b):
    /// every vector's text parses to its `value`, or is refused when the
    /// vector's refusal is `BadValue`.
    #[test]
    fn the_picker_kinds_parse_replays_picker_commits_json() {
        let text = std::fs::read_to_string("../test_fixtures/algorithms/picker_commits.json").unwrap();
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        let vectors = doc["vectors"].as_array().unwrap();
        for vec in vectors {
            let w = json!({"type": vec["kind"]});
            let got = parse(w, vec["text"].as_str().unwrap());
            if vec["refusal"] == "BadValue" {
                assert_eq!(got, None, "{}", vec["name"]);
            } else {
                assert_eq!(got, Some(vec["value"].clone()), "{}", vec["name"]);
            }
        }
        assert!(vectors.len() >= 20, "the fixture reached the arm");
    }

    #[test]
    fn a_boolean_or_unknown_kind_has_no_text_parse() {
        assert_eq!(parse(json!({"type": "toggle"}), "true"), None);
        // `slider`, then `color_bar`, were this example until each became an
        // input kind (forks A and B2).
        assert_eq!(parse(json!({"type": "radio_group"}), "3"), None);
    }

    /// A slider (WIDGET_EVENTS.md, Parsing; the reference's `_snap`): a
    /// number, clamped, snapped to `step` from `min` half up, clamped again,
    /// so a `max` off the step grid is unreachable. The corpus drives it
    /// through the door; these pin the arithmetic's edges directly.
    #[test]
    fn a_slider_clamps_snaps_from_min_and_clamps_again() {
        let w = json!({"type": "slider", "min": 0, "max": 255, "step": 51});
        assert_eq!(parse(w.clone(), "100"), Some(json!(102.0)), "nearest step");
        assert_eq!(parse(w.clone(), "25.5"), Some(json!(51.0)), "half up");
        assert_eq!(parse(w.clone(), "-9"), Some(json!(0.0)), "clamped below");
        assert_eq!(parse(w.clone(), "abc"), None, "not a number");
        // From `min`, not from 0: 10 + 3k.
        let w = json!({"type": "slider", "min": 10, "max": 30, "step": 3});
        assert_eq!(parse(w.clone(), "14"), Some(json!(13.0)));
        // An off-grid max: 28 is the last step; 29.9 snaps to 31, clamped to 30.
        assert_eq!(parse(w.clone(), "29.9"), Some(json!(30.0)));
        // No step, or a non-positive one, does not snap.
        assert_eq!(parse(json!({"type": "slider", "min": 0, "max": 10}), "3.7"), Some(json!(3.7)));
        assert_eq!(parse(json!({"type": "slider", "step": 0}), "3.7"), Some(json!(3.7)));
    }

    #[test]
    fn the_bound_target_and_what_is_writable() {
        assert_eq!(bound_target(&json!({"bind": {"value": "panel.a", "checked": "panel.b"}})), Some("panel.a"));
        assert_eq!(bound_target(&json!({"bind": {"checked": "panel.b"}})), Some("panel.b"));
        assert_eq!(bound_target(&json!({"bind": "dialog.c"})), Some("dialog.c"));
        assert_eq!(bound_target(&json!({"bind": {"disabled": "x"}})), None);
        assert_eq!(writable_target("panel.fill_tolerance"), Some(("panel", "fill_tolerance")));
        assert_eq!(writable_target(" dialog.web_only "), Some(("dialog", "web_only")));
        for e in ["state.x", "selection_mask_clip", "ab.name", "not panel.x",
                  "panel.stops[panel.i].opacity", "panel.", "panel.caf\u{e9}"] {
            assert_eq!(writable_target(e), None, "{e}");
        }
    }
}
