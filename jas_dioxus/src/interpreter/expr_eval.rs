//! Tree-walking evaluator for the expression language AST.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json;

use super::color_util;
use super::expr_parser::{BinOp, Expr, LiteralKind};
use super::expr_types::Value;

/// Store callback type: called when an assignment `x <- val` is evaluated.
pub type StoreCb = Box<dyn Fn(&str, &Value)>;

/// Local scope for let-bindings and lambda parameters.
///
/// This is separate from the JSON context because closures (which contain
/// AST nodes) cannot be serialised into `serde_json::Value`.
#[derive(Debug, Clone)]
struct Scope {
    bindings: HashMap<String, Value>,
}

impl Scope {
    fn new() -> Self {
        Self {
            bindings: HashMap::new(),
        }
    }

    fn get(&self, name: &str) -> Option<&Value> {
        self.bindings.get(name)
    }

    fn with_binding(&self, name: &str, val: Value) -> Self {
        let mut s = self.clone();
        s.bindings.insert(name.to_string(), val);
        s
    }

    fn with_bindings(&self, pairs: &[(&str, Value)]) -> Self {
        let mut s = self.clone();
        for (k, v) in pairs {
            s.bindings.insert(k.to_string(), v.clone());
        }
        s
    }
}

/// Evaluate an AST node against a JSON context.
///
/// `ctx` is a JSON object with namespace keys like `"state"`, `"panel"`,
/// `"theme"`, `"data"`.
pub fn eval_node(node: &Expr, ctx: &serde_json::Value) -> Value {
    eval_inner(node, ctx, &Scope::new(), None)
}

/// Evaluate with an optional store callback for assignments.
pub fn eval_node_with_store(
    node: &Expr,
    ctx: &serde_json::Value,
    store_cb: Option<&StoreCb>,
) -> Value {
    eval_inner(node, ctx, &Scope::new(), store_cb)
}

/// Core evaluator that threads a scope for local bindings.
fn eval_inner(
    node: &Expr,
    ctx: &serde_json::Value,
    scope: &Scope,
    store_cb: Option<&StoreCb>,
) -> Value {
    match node {
        Expr::Literal(lit) => eval_literal(lit, ctx, scope, store_cb),
        Expr::Path(segs) => eval_path(segs, ctx, scope),
        Expr::FuncCall { name, args } => eval_func(name, args, ctx, scope, store_cb),
        Expr::DotAccess { obj, member } => eval_dot_access(obj, member, ctx, scope, store_cb),
        Expr::IndexAccess { obj, index } => eval_index_access(obj, index, ctx, scope, store_cb),
        Expr::BinaryOp { op, left, right } => eval_binary(op, left, right, ctx, scope, store_cb),
        Expr::UnaryNot(operand) => {
            let val = eval_inner(operand, ctx, scope, store_cb);
            Value::Bool(!val.to_bool())
        }
        Expr::UnaryMinus(operand) => {
            let val = eval_inner(operand, ctx, scope, store_cb);
            if let Value::Number(n) = val {
                Value::Number(-n)
            } else {
                Value::Null
            }
        }
        Expr::Ternary {
            cond,
            true_expr,
            false_expr,
        } => {
            let cond_val = eval_inner(cond, ctx, scope, store_cb);
            if cond_val.to_bool() {
                eval_inner(true_expr, ctx, scope, store_cb)
            } else {
                eval_inner(false_expr, ctx, scope, store_cb)
            }
        }
        Expr::LogicalAnd(left, right) => {
            let lv = eval_inner(left, ctx, scope, store_cb);
            if !lv.to_bool() {
                lv
            } else {
                eval_inner(right, ctx, scope, store_cb)
            }
        }
        Expr::LogicalOr(left, right) => {
            let lv = eval_inner(left, ctx, scope, store_cb);
            if lv.to_bool() {
                lv
            } else {
                eval_inner(right, ctx, scope, store_cb)
            }
        }
        Expr::Lambda { params, body } => {
            // Capture the current context + scope as the closure's environment
            Value::Closure {
                params: params.clone(),
                body: Box::new(*body.clone()),
                captured_ctx: copy_of(ctx),
                captured_scope: Some(Box::new(scope.bindings.clone())),
            }
        }
        Expr::Let { name, value, body } => {
            let val = eval_inner(value, ctx, scope, store_cb);
            // Extend the scope with the new binding
            let child_scope = scope.with_binding(name, val.clone());
            // Also put non-closure values into JSON context for path resolution
            if matches!(val, Value::Closure { .. }) {
                return eval_inner(body, ctx, &child_scope, store_cb);
            }
            let mut child_ctx = copy_of(ctx);
            if let serde_json::Value::Object(ref mut map) = child_ctx {
                map.insert(name.clone(), value_to_json(&val));
            }
            eval_inner(body, &child_ctx, &child_scope, store_cb)
        }
        Expr::Assign { target, value } => {
            let val = eval_inner(value, ctx, scope, store_cb);
            if let Some(cb) = store_cb {
                cb(target, &val);
            }
            val
        }
        Expr::Sequence { left, right } => {
            eval_inner(left, ctx, scope, store_cb);
            eval_inner(right, ctx, scope, store_cb)
        }
    }
}

/// Convert a Value to a serde_json::Value for context storage.
fn value_to_json(val: &Value) -> serde_json::Value {
    match val {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Number(n) => serde_json::json!(*n),
        Value::Str(s) => serde_json::Value::String(s.clone()),
        Value::Color(c) => serde_json::Value::String(c.clone()),
        Value::List(arr) => serde_json::Value::Array(arr.clone()),
        // Path is encoded with a reserved key so from_json round-trips
        // it back to Value::Path. Users never see this JSON form.
        Value::Path(indices) => serde_json::json!({
            "__path__": indices.iter().map(|&i| i as u64).collect::<Vec<_>>()
        }),
        Value::Closure { .. } => serde_json::Value::Null,
    }
}

// -- Literals ----------------------------------------------------------------

fn eval_literal(
    lit: &LiteralKind,
    ctx: &serde_json::Value,
    scope: &Scope,
    store_cb: Option<&StoreCb>,
) -> Value {
    match lit {
        LiteralKind::Number(n) => Value::Number(*n),
        LiteralKind::Str(s) => Value::Str(s.clone()),
        LiteralKind::Color(c) => Value::color(c),
        LiteralKind::Bool(b) => Value::Bool(*b),
        LiteralKind::Null => Value::Null,
        LiteralKind::List(items) => {
            let values: Vec<serde_json::Value> = items
                .iter()
                .map(|item| value_to_json(&eval_inner(item, ctx, scope, store_cb)))
                .collect();
            Value::List(values)
        }
    }
}

// -- Path resolution ---------------------------------------------------------

/// Drill into a scope-bound Value using a sequence of dot segments.
/// Handles the Value::Str(serialized_json) representation of dicts that
/// foreach/HOF bind into scope, plus Path properties and List indexing.
fn drill_into_value(val: &Value, segments: &[String]) -> Value {
    let mut current: serde_json::Value = match val {
        Value::Str(s) => {
            // Try to deserialize — scope dicts are stored as serialized JSON
            serde_json::from_str(s).unwrap_or_else(|_| serde_json::Value::String(s.clone()))
        }
        Value::Path(indices) => {
            // Path property access via segments
            if segments.is_empty() { return val.clone(); }
            return path_property(indices, &segments[0]);
        }
        Value::List(arr) => serde_json::Value::Array(arr.clone()),
        Value::Null => return Value::Null,
        Value::Bool(b) => serde_json::json!(*b),
        Value::Number(n) => serde_json::json!(*n),
        Value::Color(c) => serde_json::Value::String(c.clone()),
        Value::Closure { .. } => return Value::Null,
    };
    for seg in segments {
        match current {
            serde_json::Value::Object(map) => match map.get(seg.as_str()) {
                Some(v) => current = v.clone(),
                None => return Value::Null,
            },
            serde_json::Value::Array(arr) => {
                if let Ok(idx) = seg.parse::<usize>() {
                    if idx < arr.len() {
                        current = arr[idx].clone();
                    } else {
                        return Value::Null;
                    }
                } else if seg == "length" {
                    return Value::Number(arr.len() as f64);
                } else {
                    return Value::Null;
                }
            }
            serde_json::Value::String(ref s) => {
                if seg == "length" {
                    return Value::Number(s.len() as f64);
                }
                return Value::Null;
            }
            _ => return Value::Null,
        }
    }
    Value::from_json(&current)
}

fn path_property(indices: &[usize], member: &str) -> Value {
    match member {
        "depth" => Value::Number(indices.len() as f64),
        "parent" => {
            if indices.is_empty() {
                Value::Null
            } else {
                Value::Path(indices[..indices.len() - 1].to_vec())
            }
        }
        "id" => Value::Str(indices.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(".")),
        "indices" => Value::List(indices.iter().map(|&i| serde_json::json!(i)).collect()),
        _ => Value::Null,
    }
}

fn eval_path(segments: &[String], ctx: &serde_json::Value, scope: &Scope) -> Value {
    if segments.is_empty() {
        return Value::Null;
    }

    let namespace = &segments[0];

    // Single-segment path: check scope first (for let bindings / lambda params)
    if segments.len() == 1 {
        if let Some(val) = scope.get(namespace) {
            return val.clone();
        }
    }

    let obj = match ctx.get(namespace) {
        Some(v) => v,
        None => {
            // Check scope for the namespace — lets and foreach bindings live
            // here. For single-segment paths we already handled it above.
            // For multi-segment paths, try drilling into the scope value.
            if let Some(val) = scope.get(namespace) {
                if segments.len() == 1 {
                    return val.clone();
                }
                return drill_into_value(val, &segments[1..]);
            }
            return Value::Null;
        }
    };

    if segments.len() == 1 {
        return Value::from_json(obj);
    }

    let mut current = obj;
    // Temp storage for serialized-JSON strings we parse along the way —
    // keeps references valid across loop iterations.
    let mut parsed: Option<serde_json::Value> = None;
    for seg in &segments[1..] {
        match current {
            serde_json::Value::Object(map) => match map.get(seg.as_str()) {
                Some(v) => current = v,
                None => return Value::Null,
            },
            serde_json::Value::Array(arr) => {
                if let Ok(idx) = seg.parse::<usize>() {
                    if idx < arr.len() {
                        current = &arr[idx];
                    } else {
                        return Value::Null;
                    }
                } else if seg == "length" {
                    return Value::Number(arr.len() as f64);
                } else {
                    return Value::Null;
                }
            }
            serde_json::Value::String(s) => {
                if seg == "length" {
                    return Value::Number(s.len() as f64);
                }
                // A String may be a serialized-JSON dict (from
                // Value::from_json's object-stringification path, or
                // from element_at). Try parsing and continue drilling.
                match serde_json::from_str::<serde_json::Value>(s) {
                    Ok(v @ serde_json::Value::Object(_))
                    | Ok(v @ serde_json::Value::Array(_)) => {
                        parsed = Some(v);
                        current = parsed.as_ref().unwrap();
                        match current {
                            serde_json::Value::Object(map) => match map.get(seg.as_str()) {
                                Some(v) => current = v,
                                None => return Value::Null,
                            },
                            serde_json::Value::Array(arr) => {
                                if let Ok(idx) = seg.parse::<usize>() {
                                    if idx < arr.len() {
                                        current = &arr[idx];
                                    } else {
                                        return Value::Null;
                                    }
                                } else {
                                    return Value::Null;
                                }
                            }
                            _ => return Value::Null,
                        }
                    }
                    _ => return Value::Null,
                }
            }
            _ => return Value::Null,
        }
    }

    Value::from_json(current)
}

// -- Dot access on computed values -------------------------------------------

fn eval_dot_access(
    obj_expr: &Expr,
    member: &str,
    ctx: &serde_json::Value,
    scope: &Scope,
    store_cb: Option<&StoreCb>,
) -> Value {
    if let Some(v) = held(obj_expr, ctx, scope, store_cb).and_then(|obj| member_held(obj, member)) {
        return Value::from_json(v);
    }
    member_of(eval_inner(obj_expr, ctx, scope, store_cb), member)
}

/// `.member` of a value.
fn member_of(obj_val: Value, member: &str) -> Value {
    // Path computed properties (Phase 3 §6.2)
    if let Value::Path(ref indices) = obj_val {
        match member {
            "depth" => return Value::Number(indices.len() as f64),
            "parent" => {
                if indices.is_empty() {
                    return Value::Null;
                }
                let mut parent = indices.clone();
                parent.pop();
                return Value::Path(parent);
            }
            "id" => {
                return Value::Str(
                    indices.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(".")
                );
            }
            "indices" => {
                return Value::List(
                    indices.iter().map(|&i| serde_json::json!(i)).collect()
                );
            }
            _ => return Value::Null,
        }
    }

    // List .length
    if let Value::List(ref arr) = obj_val {
        if member == "length" {
            return Value::Number(arr.len() as f64);
        }
    }

    // String .length
    if let Value::Str(ref s) = obj_val {
        if member == "length" {
            return Value::Number(s.len() as f64);
        }
    }

    // Dict property access -- Str that is actually serialised JSON object
    if let Value::Str(ref s) = obj_val {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(s) {
            if let Some(v) = map.get(member) {
                return Value::from_json(v);
            }
        }
    }

    // List numeric index via dot (e.g. computed_list.0)
    if let Value::List(ref arr) = obj_val {
        if let Ok(idx) = member.parse::<usize>() {
            if idx < arr.len() {
                return Value::from_json(&arr[idx]);
            }
        }
    }

    Value::Null
}

// -- Index access ------------------------------------------------------------

fn eval_index_access(
    obj_expr: &Expr,
    index_expr: &Expr,
    ctx: &serde_json::Value,
    scope: &Scope,
    store_cb: Option<&StoreCb>,
) -> Value {
    let key = |v: Value| v.to_string_coerce();
    if let Some(obj) = held(obj_expr, ctx, scope, store_cb)
        && let Some(v) = item_held(obj, &key(eval_inner(index_expr, ctx, scope, store_cb)))
    {
        return Value::from_json(v);
    }
    let obj = eval_inner(obj_expr, ctx, scope, store_cb);
    item_of(obj, &key(eval_inner(index_expr, ctx, scope, store_cb)))
}

/// `[key]` of a value.
fn item_of(obj_val: Value, key: &str) -> Value {
    // Dict-like access via serialised JSON object
    if let Value::Str(ref s) = obj_val {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(s) {
            if let Some(v) = map.get(key) {
                return Value::from_json(v);
            }
        }
    }

    // List numeric index
    if let Value::List(ref arr) = obj_val {
        if let Ok(idx) = key.parse::<usize>() {
            if idx < arr.len() {
                return Value::from_json(&arr[idx]);
            }
        }
    }

    Value::Null
}

/// What `expr` names, where the context holds it: a path, and members and items
/// of one. None when it must be worked out, and for a name that is bound in
/// `scope`.
///
/// A value is a copy of what it is the value of, and a map's is its JSON text,
/// parsed again by whoever asks it for a member. So `rows[1]` copied every row,
/// and `data.brush_libraries[id].brushes` wrote out each library and read one
/// back, for the sake of one (row 580).
fn held<'c>(expr: &Expr, ctx: &'c serde_json::Value, scope: &Scope, store_cb: Option<&StoreCb>) -> Option<&'c serde_json::Value> {
    match expr {
        Expr::Path(segments) => {
            let (root, rest) = segments.split_first()?;
            if rest.is_empty() && scope.get(root).is_some() {
                return None;
            }
            rest.iter().try_fold(ctx.get(root)?, |at, seg| member_held(at, seg))
        }
        Expr::DotAccess { obj, member } => member_held(held(obj, ctx, scope, store_cb)?, member),
        Expr::IndexAccess { obj, index } => {
            let obj = held(obj, ctx, scope, store_cb)?;
            item_held(obj, &eval_inner(index, ctx, scope, store_cb).to_string_coerce())
        }
        _ => None,
    }
}

/// [`member_of`] a value held as `at`, where that is something held too.
fn member_held<'c>(at: &'c serde_json::Value, member: &str) -> Option<&'c serde_json::Value> {
    // A map's `length` is that of its text, whatever it holds by that name.
    if member == "length" { None } else { item_held(at, member) }
}

/// [`item_of`] a value held as `at`, where there is one.
fn item_held<'c>(at: &'c serde_json::Value, key: &str) -> Option<&'c serde_json::Value> {
    match at {
        // A path marker is a path, which has no items.
        serde_json::Value::Object(m) if m.contains_key("__path__") => None,
        serde_json::Value::Object(m) => m.get(key),
        serde_json::Value::Array(a) => a.get(key.parse::<usize>().ok()?),
        _ => None,
    }
}

// -- Function calls ----------------------------------------------------------

/// Extract a hex color string from a Value for color functions.
fn color_arg(val: &Value) -> String {
    match val {
        Value::Color(c) => c.clone(),
        Value::Str(s) => s.clone(),
        Value::Null => "#000000".to_string(),
        _ => "#000000".to_string(),
    }
}

/// (dx, dy) held to steps of 45 degrees: the point nearest to it on the nearest
/// of the eight directions. A level way keeps its dx and an upright one its dy
/// to the last bit, and the two parts of a slanting one are equal but for their
/// signs, so nothing is lost to a sine. Exactly between two steps the level or
/// the upright one wins. Swift `hold45`, the reference's `_hold_45`.
pub(crate) fn hold_45(dx: f64, dy: f64) -> (f64, f64) {
    let (a, b) = (dx.abs(), dy.abs());
    let half_step = std::f64::consts::SQRT_2 - 1.0; // the tangent of 22.5 degrees
    if b <= a * half_step {
        (dx, 0.0)
    } else if a <= b * half_step {
        (0.0, dy)
    } else {
        let m = (a + b) / 2.0;
        (m.copysign(dx), m.copysign(dy))
    }
}

fn eval_func(
    name: &str,
    args: &[Expr],
    ctx: &serde_json::Value,
    scope: &Scope,
    store_cb: Option<&StoreCb>,
) -> Value {
    // __apply__: first arg is the callee expression result
    if name == "__apply__" && !args.is_empty() {
        let callee = eval_inner(&args[0], ctx, scope, store_cb);
        return apply_closure(&callee, &args[1..], ctx, scope, store_cb);
    }

    // Check if name resolves to a closure in scope
    if let Some(val) = scope.get(name) {
        if let Value::Closure { .. } = val {
            return apply_closure(val, args, ctx, scope, store_cb);
        }
    }

    // Color decomposition: single color argument -> number
    let decompose: Option<fn(u8, u8, u8) -> i32> = match name {
        "hsb_h" => Some(|r, g, b| color_util::rgb_to_hsb(r, g, b).0),
        "hsb_s" => Some(|r, g, b| color_util::rgb_to_hsb(r, g, b).1),
        "hsb_b" => Some(|r, g, b| color_util::rgb_to_hsb(r, g, b).2),
        "rgb_r" => Some(|r, _g, _b| r as i32),
        "rgb_g" => Some(|_r, g, _b| g as i32),
        "rgb_b" => Some(|_r, _g, b| b as i32),
        "cmyk_c" => Some(|r, g, b| color_util::rgb_to_cmyk(r, g, b).0),
        "cmyk_m" => Some(|r, g, b| color_util::rgb_to_cmyk(r, g, b).1),
        "cmyk_y" => Some(|r, g, b| color_util::rgb_to_cmyk(r, g, b).2),
        "cmyk_k" => Some(|r, g, b| color_util::rgb_to_cmyk(r, g, b).3),
        _ => None,
    };

    if let Some(func) = decompose {
        if args.len() != 1 {
            return Value::Number(0.0);
        }
        let arg = eval_inner(&args[0], ctx, scope, store_cb);
        let c = color_arg(&arg);
        let (r, g, b) = color_util::parse_hex(&c);
        return Value::Number(func(r, g, b) as f64);
    }

    match name {
        // hex: color -> string (6 hex digits without #)
        "hex" => {
            if args.len() != 1 {
                return Value::Str(String::new());
            }
            let arg = eval_inner(&args[0], ctx, scope, store_cb);
            let c = color_arg(&arg);
            let (r, g, b) = color_util::parse_hex(&c);
            Value::Str(format!("{:02x}{:02x}{:02x}", r, g, b))
        }

        // typed_hex: (text, web_safe) -> color | null (shared typed_hex law, row 692)
        "typed_hex" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let text_val = eval_inner(&args[0], ctx, scope, store_cb);
            let ws_val = eval_inner(&args[1], ctx, scope, store_cb);
            let text = match &text_val {
                Value::Str(s) | Value::Color(s) => s.as_str(),
                _ => return Value::Null,
            };
            match color_util::typed_hex(text, ws_val.to_bool()) {
                Some((r, g, b)) => Value::color(&color_util::rgb_to_hex(r, g, b)),
                None => Value::Null,
            }
        }

        // trim, lower: one text -> the text without its outer whitespace
        // (Unicode's White_Space, which is what `str::trim` takes), or with A
        // to Z made small. A text that reads as a colour ("#abc") is a Color
        // from the moment it enters, so it is taken too, and the answer is
        // read again as any text is; anything else, and a wrong arity, is "".
        "trim" | "lower" => {
            if args.len() != 1 {
                return Value::Str(String::new());
            }
            let text = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Str(s) | Value::Color(s) => s,
                _ => return Value::Str(String::new()),
            };
            Value::from_json(&serde_json::Value::String(if name == "trim" {
                text.trim().to_string()
            } else {
                text.to_ascii_lowercase()
            }))
        }

        // rgb: (r, g, b) -> color
        "rgb" => {
            if args.len() != 3 {
                return Value::Null;
            }
            let vals: Vec<Value> = args
                .iter()
                .map(|a| eval_inner(a, ctx, scope, store_cb))
                .collect();
            let r = val_to_u8(&vals[0]);
            let g = val_to_u8(&vals[1]);
            let b = val_to_u8(&vals[2]);
            Value::color(&color_util::rgb_to_hex(r, g, b))
        }

        // hsb: (h, s, b) -> color
        "hsb" => {
            if args.len() != 3 {
                return Value::Null;
            }
            let vals: Vec<Value> = args
                .iter()
                .map(|a| eval_inner(a, ctx, scope, store_cb))
                .collect();
            let h = val_to_f64(&vals[0]);
            let s = val_to_f64(&vals[1]);
            let bv = val_to_f64(&vals[2]);
            let (r, g, b) = color_util::hsb_to_rgb(h, s, bv);
            Value::color(&color_util::rgb_to_hex(r, g, b))
        }

        // cmyk: (c, m, y, k) -> color
        "cmyk" => {
            if args.len() != 4 {
                return Value::Null;
            }
            let vals: Vec<Value> = args
                .iter()
                .map(|a| eval_inner(a, ctx, scope, store_cb))
                .collect();
            // Each channel is clamped to its documented 0-100 range BEFORE the
            // arithmetic — see color_util::clamp_channel for why input-clamping
            // and not output-saturation (risk R9).
            let c = color_util::clamp_channel(val_to_f64(&vals[0]), 0.0, 100.0) / 100.0;
            let m = color_util::clamp_channel(val_to_f64(&vals[1]), 0.0, 100.0) / 100.0;
            let y = color_util::clamp_channel(val_to_f64(&vals[2]), 0.0, 100.0) / 100.0;
            let k = color_util::clamp_channel(val_to_f64(&vals[3]), 0.0, 100.0) / 100.0;
            let r = ((1.0 - c) * (1.0 - k) * 255.0).round() as u8;
            let g = ((1.0 - m) * (1.0 - k) * 255.0).round() as u8;
            let b = ((1.0 - y) * (1.0 - k) * 255.0).round() as u8;
            Value::color(&color_util::rgb_to_hex(r, g, b))
        }

        // grayscale: (k) -> color  (k is 0-100, 0=white, 100=black)
        "grayscale" => {
            if args.len() != 1 {
                return Value::Null;
            }
            let k = color_util::clamp_channel(
                val_to_f64(&eval_inner(&args[0], ctx, scope, store_cb)),
                0.0,
                100.0,
            );
            let v = ((1.0 - k / 100.0) * 255.0).round() as u8;
            Value::color(&color_util::rgb_to_hex(v, v, v))
        }

        // invert: color -> color
        "invert" => {
            if args.len() != 1 {
                return Value::Null;
            }
            let arg = eval_inner(&args[0], ctx, scope, store_cb);
            let c = color_arg(&arg);
            let (r, g, b) = color_util::parse_hex(&c);
            Value::color(&color_util::rgb_to_hex(255 - r, 255 - g, 255 - b))
        }

        // complement: color -> color (rotate hue 180 degrees)
        "complement" => {
            if args.len() != 1 {
                return Value::Null;
            }
            let arg = eval_inner(&args[0], ctx, scope, store_cb);
            let c = color_arg(&arg);
            let (r, g, b) = color_util::parse_hex(&c);
            // Exact form (row 401): each channel becomes max + min - c, which keeps
            // max and min (so S and B, as the spec promises) and turns the hue by 180
            // degrees; a gray (max == min) comes back unchanged. Rounding H, S and B
            // to whole numbers first lost a step (#c86432 gave #3295c7, not #3296c8).
            // max + min <= 510 and each result lies in [min, max], so u16 never wraps.
            let sum = r.max(g).max(b) as u16 + r.min(g).min(b) as u16;
            Value::color(&color_util::rgb_to_hex(
                (sum - r as u16) as u8,
                (sum - g as u16) as u8,
                (sum - b as u16) as u8,
            ))
        }

        // Higher-order functions (Phase 3 §6.1)
        "any" | "all" | "map" | "filter" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let lst = eval_inner(&args[0], ctx, scope, store_cb);
            let callable = Applied::written(&args[1], ctx, scope, store_cb);
            let (Value::List(items), Some(mut callable)) = (lst, callable) else {
                return Value::Null;
            };
            let results: Vec<Value> = items.iter()
                .map(|item| callable.call(vec![Value::from_json(item)], store_cb)).collect();
            match name {
                "any" => Value::Bool(results.iter().any(|r| r.to_bool())),
                "all" => Value::Bool(results.iter().all(|r| r.to_bool())),
                "map" => Value::List(
                    results.into_iter()
                        .map(|r| value_to_json(&r))
                        .collect()
                ),
                "filter" => Value::List(
                    items.iter().zip(results.iter())
                        .filter(|(_, r)| r.to_bool())
                        .map(|(i, _)| i.clone())
                        .collect()
                ),
                _ => Value::Null,
            }
        }

        // Path functions (Phase 3 §6.2)
        "path" => {
            let mut idx: Vec<usize> = Vec::with_capacity(args.len());
            for a in args {
                let v = eval_inner(a, ctx, scope, store_cb);
                match v {
                    Value::Number(n) if n >= 0.0 => idx.push(n as usize),
                    _ => return Value::Null,
                }
            }
            Value::Path(idx)
        }

        // A list of child indices, or a path marker, as a PATH value; null for
        // anything else (STATUS-jas item 38 step 3c: an effect writing paths
        // from a row's `node.path`, which is a list). The reference's `as_path`.
        "as_path" => {
            if args.len() != 1 { return Value::Null; }
            index_path(&eval_inner(&args[0], ctx, scope, store_cb)).map_or(Value::Null, Value::Path)
        }

        // The rows' paths from one row to another, inclusive, in row order, as
        // path markers; [] when either end is not a row (STATUS-jas item 38
        // step 3c: a Shift-click on a Layers row). The reference's
        // `tree_row_range`; an end is read as `as_path` reads one. An optional
        // fourth argument is the element tree's full row list: a row in the
        // range marked `collapsed` then brings every row under it from that
        // list, right after it, in its order.
        "tree_row_range" => {
            if args.len() != 3 && args.len() != 4 { return Value::Null; }
            let Value::List(rows) = eval_inner(&args[0], ctx, scope, store_cb) else { return Value::Null };
            let path_of = |r: &serde_json::Value| r.get("path").and_then(|p| index_path(&Value::from_json(p)));
            let paths: Vec<Option<Vec<usize>>> = rows.iter().map(path_of).collect();
            let ends: Vec<Option<Vec<usize>>> = args[1..3].iter()
                .map(|a| index_path(&eval_inner(a, ctx, scope, store_cb))).collect();
            let every: Vec<Vec<usize>> = match args.get(3).map(|a| eval_inner(a, ctx, scope, store_cb)) {
                Some(Value::List(full)) => full.iter().filter_map(path_of).collect(),
                _ => vec![],
            };
            let at = |e: &Option<Vec<usize>>| e.as_ref().and_then(|e| paths.iter().position(|p| p.as_ref() == Some(e)));
            match (at(&ends[0]), at(&ends[1])) {
                (Some(a), Some(b)) => {
                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                    let mut out: Vec<Vec<usize>> = vec![];
                    for k in lo..=hi {
                        let Some(p) = &paths[k] else { continue };
                        out.push(p.clone());
                        if rows[k].get("collapsed").and_then(|c| c.as_bool()) == Some(true) {
                            out.extend(every.iter().filter(|q| q.len() > p.len() && q.starts_with(p)).cloned());
                        }
                    }
                    Value::List(out.into_iter().map(|p| serde_json::json!({"__path__": p})).collect())
                }
                _ => Value::List(vec![]),
            }
        }

        "path_child" => {
            if args.len() != 2 { return Value::Null; }
            let p = eval_inner(&args[0], ctx, scope, store_cb);
            let i = eval_inner(&args[1], ctx, scope, store_cb);
            match (p, i) {
                (Value::Path(mut indices), Value::Number(n)) if n >= 0.0 => {
                    indices.push(n as usize);
                    Value::Path(indices)
                }
                _ => Value::Null,
            }
        }

        "tree_rows_at" => {
            // The rows of `element_tree` at the given paths, IN THE ORDER OF
            // THE PATHS; a path with no row is skipped (row 72(a): `layers.yaml`
            // `lp_breadcrumb`'s foreach source, over `panel.isolation_stack`).
            // Paths arrive as lists or path markers. Twin of the reference's.
            if args.len() != 2 { return Value::Null; }
            let rows = eval_inner(&args[0], ctx, scope, store_cb);
            let ps = eval_inner(&args[1], ctx, scope, store_cb);
            fn json_path(v: &serde_json::Value) -> Option<Vec<usize>> {
                let v = v.get("__path__").unwrap_or(v);
                v.as_array()?.iter().map(|i| i.as_u64().map(|i| i as usize)).collect()
            }
            let Value::List(rows) = rows else { return Value::Null };
            let mut by_path: std::collections::HashMap<Vec<usize>, serde_json::Value> =
                std::collections::HashMap::new();
            for r in &rows {
                if let Some(p) = r.get("path").and_then(json_path) {
                    by_path.entry(p).or_insert_with(|| r.clone());
                }
            }
            let wanted: Vec<Vec<usize>> = match ps {
                Value::List(l) => l.iter().filter_map(json_path).collect(),
                _ => Vec::new(),
            };
            Value::List(wanted.iter().filter_map(|p| by_path.get(p).cloned()).collect())
        }

        "tree_reveal" => {
            // The Layers reveal (row 78, layers.yaml "When an element is
            // selected on the canvas ..."): `scroll_to_selected`'s value for
            // collapsed_paths. The collapsed entries that are NOT a strict
            // ancestor of a selected path, in stored order and stored form; a
            // selected container itself stays collapsed, and an entry that is
            // not a path is kept. Twin of the reference's and Swift's
            // (`element_tree.json` `reveal_cases`).
            if args.len() != 2 { return Value::Null; }
            let collapsed = eval_inner(&args[0], ctx, scope, store_cb);
            let selection = eval_inner(&args[1], ctx, scope, store_cb);
            let (Value::List(collapsed), Value::List(selection)) = (collapsed, selection) else {
                return Value::Null;
            };
            let selected: Vec<Vec<usize>> = selection.iter().filter_map(reveal_index_path).collect();
            Value::List(tree_reveal_keep(collapsed, &selected))
        }

        "tree_visible_rows" => {
            // The Layers tree's rows to draw (STATUS-jas item 38): `layers.yaml`
            // `lp_tree`'s foreach source. Paths arrive as lists or path markers.
            if args.len() != 4 { return Value::Null; }
            let vals: Vec<Value> = args.iter().map(|a| eval_inner(a, ctx, scope, store_cb)).collect();
            fn json_path(v: &serde_json::Value) -> Option<Vec<usize>> {
                let v = v.get("__path__").unwrap_or(v);
                v.as_array()?.iter().map(|i| i.as_u64().map(|i| i as usize)).collect()
            }
            fn as_path(v: &Value) -> Option<Vec<usize>> {
                match v {
                    Value::Path(p) => Some(p.clone()),
                    Value::List(l) => json_path(&serde_json::Value::Array(l.clone())),
                    _ => None,
                }
            }
            fn paths(v: &Value) -> Vec<Vec<usize>> {
                match v {
                    Value::List(l) => l.iter().filter_map(json_path).collect(),
                    _ => Vec::new(),
                }
            }
            let Value::List(rows) = &vals[0] else { return Value::Null };
            let out = crate::interpreter::document_views::tree_visible_rows(
                &serde_json::Value::Array(rows.clone()), &paths(&vals[1]), &paths(&vals[2]),
                as_path(&vals[3]).as_deref());
            match out {
                serde_json::Value::Array(a) => Value::List(a),
                _ => Value::Null,
            }
        }

        "path_from_id" => {
            if args.len() != 1 { return Value::Null; }
            let s = eval_inner(&args[0], ctx, scope, store_cb);
            let s = match s { Value::Str(s) => s, _ => return Value::Null };
            if s.is_empty() {
                return Value::Path(Vec::new());
            }
            let mut parts: Vec<usize> = Vec::new();
            for p in s.split('.') {
                match p.parse::<usize>() {
                    Ok(n) => parts.push(n),
                    Err(_) => return Value::Null,
                }
            }
            Value::Path(parts)
        }

        // element_at(path) — resolve a path against active_document's
        // layer tree. For a single-element path returns the matching
        // top-level layer view; for deeper paths descends through the
        // layer's .children. Returns Null for non-path args, out-of-range
        // indices, or empty paths (Phase 4).
        "element_at" => {
            if args.len() != 1 { return Value::Null; }
            let p = eval_inner(&args[0], ctx, scope, store_cb);
            let indices = match p {
                Value::Path(v) => v,
                _ => return Value::Null,
            };
            if indices.is_empty() { return Value::Null; }
            let top = match ctx.get("active_document")
                .and_then(|ad| ad.get("top_level_layers"))
                .and_then(|t| t.as_array())
            {
                Some(arr) => arr,
                None => return Value::Null,
            };
            let first = indices[0];
            let mut cur = match top.get(first) {
                Some(v) => v,
                None => return Value::Null,
            };
            for &idx in &indices[1..] {
                let children = match cur.get("children").and_then(|c| c.as_array()) {
                    Some(a) => a,
                    None => return Value::Null,
                };
                cur = match children.get(idx) {
                    Some(v) => v,
                    None => return Value::Null,
                };
            }
            Value::from_json(cur)
        }

        // reverse: list -> list
        "keys" => {
            // A map's keys, sorted by code point; anything else, and the wrong
            // arity, is the empty list (row 75). A map reaches the evaluator
            // as its JSON text (`Value::from_json`), so it is parsed back, as
            // Swift's arm does; the reference holds the dict itself.
            if args.len() != 1 { return Value::List(Vec::new()); }
            let Value::Str(s) = eval_inner(&args[0], ctx, scope, store_cb) else {
                return Value::List(Vec::new());
            };
            let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&s) else {
                return Value::List(Vec::new());
            };
            let mut keys: Vec<String> = map.keys().cloned().collect();
            keys.sort();
            Value::List(keys.into_iter().map(serde_json::Value::String).collect())
        }

        // gradient_reversed / gradient_distributed / gradient_midpoints_reset:
        // stops -> stops, the Gradient panel menu's three transforms
        // (GRADIENT.md §Panel menu; gradient_host, pinned by
        // test_fixtures/gradient_stop/menu_transform.json). Null when refused.
        "gradient_reversed" | "gradient_distributed" | "gradient_midpoints_reset" => {
            if args.len() != 1 { return Value::Null; }
            let v = eval_inner(&args[0], ctx, scope, store_cb);
            let Value::List(arr) = v else { return Value::Null; };
            let stops = serde_json::Value::Array(arr);
            let out = match name {
                "gradient_reversed" => super::gradient_host::reverse_stops(&stops),
                "gradient_distributed" => super::gradient_host::distribute_stops(&stops),
                _ => super::gradient_host::reset_midpoints(&stops),
            };
            out.map(Value::List).unwrap_or(Value::Null)
        }
        "reverse" => {
            if args.len() != 1 { return Value::Null; }
            let v = eval_inner(&args[0], ctx, scope, store_cb);
            match v {
                Value::List(mut arr) => {
                    arr.reverse();
                    Value::List(arr)
                }
                _ => Value::Null,
            }
        }

        // anchor_offset_x / anchor_offset_y: (anchor, size) -> number
        // — ARTBOARDS.md §Coordinates and units.
        //
        // Reference-point anchor to x/y offset from the top-left
        // corner of an artboard of the given width/height. Used by
        // the Artboard Options Dialogue's x_rp / y_rp computed
        // properties to convert between top-left storage and
        // reference-point-relative display.
        "anchor_offset_x" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let anchor = eval_inner(&args[0], ctx, scope, store_cb);
            let size = eval_inner(&args[1], ctx, scope, store_cb);
            let (Value::Str(a), Value::Number(s)) = (anchor, size) else {
                return Value::Null;
            };
            let s = s as f64;
            let result = match a.as_str() {
                "top_left" | "middle_left" | "bottom_left" => 0.0,
                "top_center" | "center" | "bottom_center" => s / 2.0,
                "top_right" | "middle_right" | "bottom_right" => s,
                _ => 0.0,
            };
            Value::Number(result)
        }

        "anchor_offset_y" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let anchor = eval_inner(&args[0], ctx, scope, store_cb);
            let size = eval_inner(&args[1], ctx, scope, store_cb);
            let (Value::Str(a), Value::Number(s)) = (anchor, size) else {
                return Value::Null;
            };
            let s = s as f64;
            let result = match a.as_str() {
                "top_left" | "top_center" | "top_right" => 0.0,
                "middle_left" | "center" | "middle_right" => s / 2.0,
                "bottom_left" | "bottom_center" | "bottom_right" => s,
                _ => 0.0,
            };
            Value::Number(result)
        }

        // mem: (element, list) -> bool — list membership
        "mem" => {
            if args.len() != 2 {
                return Value::Bool(false);
            }
            let elem = eval_inner(&args[0], ctx, scope, store_cb);
            let lst = eval_inner(&args[1], ctx, scope, store_cb);
            if let Value::List(ref arr) = lst {
                for item in arr {
                    let item_val = Value::from_json(item);
                    if elem.strict_eq(&item_val) {
                        return Value::Bool(true);
                    }
                }
            }
            Value::Bool(false)
        }

        // ── Math primitives ───────────────────────────────────
        // min/max over any number of numeric args; abs over one.
        // Mirror jas_flask/static/js/engine/evaluator.mjs's PRIMITIVES.
        // Non-numeric args collapse the call to Null — the lenient-mode
        // behavior every interpreter in this repo follows.
        "min" | "max" => {
            if args.is_empty() {
                return Value::Null;
            }
            let fold: fn(f64, f64) -> f64 = if name == "min" {
                |a, b| a.min(b)
            } else {
                |a, b| a.max(b)
            };
            let mut acc: Option<f64> = None;
            for a in args {
                match eval_inner(a, ctx, scope, store_cb) {
                    Value::Number(n) => {
                        acc = Some(acc.map(|prev| fold(prev, n)).unwrap_or(n));
                    }
                    _ => return Value::Null,
                }
            }
            Value::Number(acc.unwrap_or(0.0))
        }

        "abs" => {
            if args.len() != 1 {
                return Value::Null;
            }
            match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => Value::Number(n.abs()),
                _ => Value::Null,
            }
        }

        // sqrt(x) -> Number | Null
        "sqrt" => {
            if args.len() != 1 {
                return Value::Null;
            }
            match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) if n >= 0.0 => Value::Number(n.sqrt()),
                _ => Value::Null,
            }
        }

        // hypot(dx, dy) -> the euclidean length of (dx, dy), via
        // `f64::hypot` — NOT `(dx*dx + dy*dy).sqrt()`, which overflows
        // to +inf and underflows to 0 on the intermediate square. Used
        // by tools that test a 2D distance threshold (Line's "ignore
        // too-short drags", Pen's click-vs-drag disambiguation).
        "hypot" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let dx = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let dy = match eval_inner(&args[1], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            Value::Number(dx.hypot(dy))
        }

        // A way (dx, dy) held to steps of 45 degrees: what Shift does to every
        // line and every move. Each of the two answers one coordinate.
        "hold_45_x" | "hold_45_y" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let (dx, dy) = match (eval_inner(&args[0], ctx, scope, store_cb), eval_inner(&args[1], ctx, scope, store_cb)) {
                (Value::Number(dx), Value::Number(dy)) => (dx, dy),
                _ => return Value::Null,
            };
            let (hx, hy) = hold_45(dx, dy);
            Value::Number(if name == "hold_45_x" { hx } else { hy })
        }

        // ── Geometry generators (trig in DEGREES, pow, range, fold) ──

        // sin/cos/tan take DEGREES (the app's artist-facing convention).
        "sin" | "cos" | "tan" => {
            if args.len() != 1 {
                return Value::Null;
            }
            match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => {
                    let rad = n.to_radians();
                    Value::Number(match name {
                        "sin" => rad.sin(),
                        "cos" => rad.cos(),
                        _ => rad.tan(),
                    })
                }
                _ => Value::Null,
            }
        }

        // atan2(y, x) -> DEGREES (the inverse of sin/cos; concept fitters use it
        // to recover a placement angle). Args are (y, x), matching libm order.
        "atan2" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let y = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let x = match eval_inner(&args[1], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            Value::Number(y.atan2(x).to_degrees())
        }

        // pow(base, exp) -> Number | Null (Null on a non-finite result,
        // e.g. negative base with a fractional exponent).
        "pow" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let base = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let exp = match eval_inner(&args[1], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let r = base.powf(exp);
            if r.is_finite() {
                Value::Number(r)
            } else {
                Value::Null
            }
        }

        // range(start, end) or range(start, end, step); end-exclusive.
        // Caps cardinality at RANGE_CAP (1,000,000) and guards float ULP stalls (Item 272).
        "range" => {
            if args.len() != 2 && args.len() != 3 {
                return Value::Null;
            }
            let mut nums = Vec::with_capacity(args.len());
            for a in args {
                match eval_inner(a, ctx, scope, store_cb) {
                    Value::Number(n) => nums.push(n),
                    _ => return Value::Null,
                }
            }
            let start = nums[0];
            let end = nums[1];
            let step = if nums.len() == 3 { nums[2] } else { 1.0 };
            if !start.is_finite() || !end.is_finite() || !step.is_finite() || step == 0.0 {
                return Value::Null;
            }
            if (step > 0.0 && start >= end) || (step < 0.0 && start <= end) {
                return Value::List(Vec::new());
            }
            let span = (end - start) / step;
            if !span.is_finite() || span > RANGE_CAP as f64 {
                return Value::Null;
            }
            let mut out: Vec<serde_json::Value> = Vec::new();
            let mut n = start;
            if step > 0.0 {
                while n < end {
                    if out.len() >= RANGE_CAP {
                        return Value::Null;
                    }
                    out.push(value_to_json(&Value::Number(n)));
                    let nxt = n + step;
                    if nxt == n {
                        return Value::Null;
                    }
                    n = nxt;
                }
            } else {
                while n > end {
                    if out.len() >= RANGE_CAP {
                        return Value::Null;
                    }
                    out.push(value_to_json(&Value::Number(n)));
                    let nxt = n + step;
                    if nxt == n {
                        return Value::Null;
                    }
                    n = nxt;
                }
            }
            Value::List(out)
        }

        // fold(list, init, fn) — left fold; fn is called as fn(acc, item).
        "fold" => {
            if args.len() != 3 {
                return Value::Null;
            }
            let lst = eval_inner(&args[0], ctx, scope, store_cb);
            let mut acc = eval_inner(&args[1], ctx, scope, store_cb);
            let callable = Applied::written(&args[2], ctx, scope, store_cb);
            let (Value::List(items), Some(mut callable)) = (lst, callable) else {
                return Value::Null;
            };
            for item in &items {
                acc = callable.call(vec![acc, Value::from_json(item)], store_cb);
            }
            acc
        }

        // floor(x) -> Number | Null (rounds toward negative infinity).
        "floor" => {
            if args.len() != 1 {
                return Value::Null;
            }
            match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => Value::Number(n.floor()),
                _ => Value::Null,
            }
        }

        // mod(a, b) -> floored modulo a - b*floor(a/b) (sign of b); Null on b == 0.
        // Defined explicitly so every interpreter agrees regardless of its native
        // remainder operator's sign convention.
        "mod" => {
            if args.len() != 2 {
                return Value::Null;
            }
            let a = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let b = match eval_inner(&args[1], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            if b == 0.0 {
                return Value::Null;
            }
            Value::Number(a - b * (a / b).floor())
        }

        // ── Document-aware primitives ─────────────────────────
        //
        // Available only during a tool dispatch that has registered a
        // Document via interpreter::doc_primitives::register_document.
        // Outside dispatch they degrade to null / false rather than
        // panicking, mirroring Flask's lenient-mode behavior.

        // hit_test(x, y) -> Path | null
        // hit_test(x, y[, root]) — the third argument, the isolation root
        // (G11, STATUS-jas row 73), scopes the scan to that container's
        // children. null (or an empty path) is the plain scan; a non-path
        // reads as null. Pinned by `test_fixtures/layers/hit_test_root.json`.
        "hit_test" => {
            if args.len() != 2 && args.len() != 3 {
                return Value::Null;
            }
            let x = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let y = match eval_inner(&args[1], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let mut root = Vec::new();
            if args.len() == 3 {
                let r = eval_inner(&args[2], ctx, scope, store_cb);
                if r != Value::Null {
                    match index_path(&r) {
                        Some(p) => root = p,
                        None => return Value::Null,
                    }
                }
            }
            if root.is_empty() {
                super::doc_primitives::hit_test(x, y)
            } else {
                super::doc_primitives::hit_test_root(x, y, &root)
            }
        }

        // hit_test_deep(x, y[, include_locked]) -> Path | null
        // Like hit_test but recurses into groups. Used by the
        // Interior Selection tool, Magic Wand, and Eyedropper source sampling
        // (row 896: third arg `true` includes locked elements, still skipping
        // hidden ones).
        "hit_test_deep" => {
            if args.len() != 2 && args.len() != 3 {
                return Value::Null;
            }
            let x = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let y = match eval_inner(&args[1], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Null,
            };
            let include_locked = if args.len() == 3 {
                match eval_inner(&args[2], ctx, scope, store_cb) {
                    Value::Bool(b) => b,
                    Value::Null => false,
                    _ => return Value::Null,
                }
            } else {
                false
            };
            if include_locked {
                super::doc_primitives::hit_test_deep_including_locked(x, y)
            } else {
                super::doc_primitives::hit_test_deep(x, y)
            }
        }

        // selection_contains(path) -> bool
        // is_group(path) -> bool: whether the registered document resolves the
        // path to a Group (G11; a Layer is not one). False otherwise.
        "is_group" => {
            if args.len() != 1 {
                return Value::Bool(false);
            }
            let arg = eval_inner(&args[0], ctx, scope, store_cb);
            super::doc_primitives::is_group(&arg)
        }

        "selection_contains" => {
            if args.is_empty() {
                return Value::Bool(false);
            }
            let arg = eval_inner(&args[0], ctx, scope, store_cb);
            super::doc_primitives::selection_contains(&arg)
        }

        // selection_empty() -> bool
        "selection_empty" => super::doc_primitives::selection_empty(),

        // buffer_length("<name>") -> number
        // Count of points currently in the named thread-local buffer.
        // Lasso uses this for the "polygon must have >= 3 points"
        // mouseup guard.
        "buffer_length" => {
            if args.len() != 1 {
                return Value::Number(0.0);
            }
            let name_val = eval_inner(&args[0], ctx, scope, store_cb);
            let name = match name_val {
                Value::Str(s) => s,
                _ => return Value::Number(0.0),
            };
            Value::Number(super::point_buffers::length(&name) as f64)
        }

        // anchor_buffer_length("<name>") -> number
        // Count of anchors in the named buffer.
        "anchor_buffer_length" => {
            if args.len() != 1 {
                return Value::Number(0.0);
            }
            let name_val = eval_inner(&args[0], ctx, scope, store_cb);
            let name = match name_val {
                Value::Str(s) => s,
                _ => return Value::Number(0.0),
            };
            Value::Number(super::anchor_buffers::length(&name) as f64)
        }

        // anchor_buffer_hit("<name>", x, y, radius) -> bool
        // Whether a handle or an anchor of the buffer lies within `radius`
        // of (x, y): what a press of the Pen takes hold of.
        "anchor_buffer_hit" => {
            if args.len() != 4 {
                return Value::Bool(false);
            }
            let mut v = args.iter().map(|a| eval_inner(a, ctx, scope, store_cb));
            match (v.next(), v.next(), v.next(), v.next()) {
                (Some(Value::Str(name)), Some(Value::Number(x)), Some(Value::Number(y)), Some(Value::Number(r))) =>
                    Value::Bool(super::anchor_buffers::hit(&name, x, y, r).is_some()),
                _ => Value::Bool(false),
            }
        }

        // anchor_buffer_close_hit("<name>", x, y, radius) -> bool
        // True when the buffer has >= 2 anchors and (x, y) lies
        // within `radius` pixels of the first anchor. Used by Pen's
        // "click near start to close the path" gesture.
        "anchor_buffer_close_hit" => {
            if args.len() != 4 {
                return Value::Bool(false);
            }
            let name = match eval_inner(&args[0], ctx, scope, store_cb) {
                Value::Str(s) => s,
                _ => return Value::Bool(false),
            };
            let x = match eval_inner(&args[1], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Bool(false),
            };
            let y = match eval_inner(&args[2], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Bool(false),
            };
            let r = match eval_inner(&args[3], ctx, scope, store_cb) {
                Value::Number(n) => n,
                _ => return Value::Bool(false),
            };
            if super::anchor_buffers::length(&name) < 2 {
                return Value::Bool(false);
            }
            let Some(first) = super::anchor_buffers::first(&name) else {
                return Value::Bool(false);
            };
            let dx = x - first.x;
            let dy = y - first.y;
            Value::Bool(dx.hypot(dy) <= r)
        }

        // brush_type_of(slug) — look up a brush in brush_libraries
        // by "lib_id/brush_slug" and return its `type` field as a
        // string. Returns Value::Null if the slug doesn't resolve.
        // Consumed by BLOB_BRUSH_TOOL.md §Runtime tip resolution to
        // gate the dialog's Size/Angle/Roundness rows on the active
        // brush being Calligraphic.
        "brush_type_of" => {
            if args.len() != 1 {
                return Value::Null;
            }
            let arg = eval_inner(&args[0], ctx, scope, store_cb);
            let slug = match arg {
                Value::Str(s) => s,
                _ => return Value::Null,
            };
            let (lib_id, brush_slug) = match slug.split_once('/') {
                Some(pair) => pair,
                None => return Value::Null,
            };
            let libs = match ctx.get("brush_libraries") {
                Some(v) => v,
                None => return Value::Null,
            };
            let lib = match libs.get(lib_id) {
                Some(v) => v,
                None => return Value::Null,
            };
            let brushes = match lib.get("brushes").and_then(|v| v.as_array()) {
                Some(v) => v,
                None => return Value::Null,
            };
            for b in brushes {
                if b.get("slug").and_then(|s| s.as_str()) == Some(brush_slug) {
                    if let Some(t) = b.get("type").and_then(|t| t.as_str()) {
                        return Value::Str(t.to_string());
                    }
                    return Value::Null;
                }
            }
            Value::Null
        }

        // Unknown function
        _ => Value::Null,
    }
}

/// Apply a closure value to evaluated arguments.
fn apply_closure(
    callee: &Value,
    arg_exprs: &[Expr],
    ctx: &serde_json::Value,
    scope: &Scope,
    store_cb: Option<&StoreCb>,
) -> Value {
    let call_args: Vec<Value> = arg_exprs
        .iter()
        .map(|a| eval_inner(a, ctx, scope, store_cb))
        .collect();
    Applied::value(callee, ctx).map_or(Value::Null, |mut f| f.call(call_args, store_cb))
}

/// A function ready to be applied to values already evaluated, as often as a
/// list has items. Lexical scoping: the body sees the bindings that were in
/// scope where the function was WRITTEN, never the caller's; only the runtime
/// namespaces (state, panel, …) are read live from the call site.
///
/// A function written in the call itself, `filter(rows, fun r -> …)`, was
/// written where it is called, so it reads the call's own context and nothing
/// is copied. Until 2026-12-18 each call for each item copied the whole
/// context twice: a key press in the Layers panel of a large drawing, and each
/// row of one with folded groups, copied every element of the drawing once for
/// every element (row 580).
struct Applied<'a> {
    params: Cow<'a, [String]>,
    body: Cow<'a, Expr>,
    ctx: Cow<'a, serde_json::Value>,
    scope: Scope,
}

impl<'a> Applied<'a> {
    /// The function that `written`, an argument of a call in `ctx`, stands for.
    fn written(written: &'a Expr, ctx: &'a serde_json::Value, scope: &Scope, store_cb: Option<&StoreCb>) -> Option<Self> {
        if let Expr::Lambda { params, body } = written {
            return Some(Applied { params: Cow::Borrowed(params), body: Cow::Borrowed(body), ctx: Cow::Borrowed(ctx), scope: scope.clone() });
        }
        let held = eval_inner(written, ctx, scope, store_cb);
        let Applied { params, body, ctx, scope } = Applied::value(&held, ctx)?;
        Some(Applied { params: Cow::Owned(params.into_owned()), body: Cow::Owned(body.into_owned()), ctx: Cow::Owned(ctx.into_owned()), scope })
    }

    /// The function a closure is, called in `ctx`. None for any other value.
    fn value(callee: &'a Value, ctx: &serde_json::Value) -> Option<Self> {
        let Value::Closure { params, body, captured_ctx, captured_scope } = callee else { return None };
        // The captured bindings and the caller's namespaces: the bindings that
        // `let` puts in the caller's context must not leak in, which would be
        // dynamic scoping and diverge from the other apps.
        let bindings = captured_scope.as_deref().cloned().unwrap_or_default();
        Some(Applied { params: Cow::Borrowed(params), body: Cow::Borrowed(body),
                       ctx: Cow::Owned(merge_namespaces(captured_ctx, ctx)), scope: Scope { bindings } })
    }

    /// Its value for `args`; null when there are more or fewer than it takes.
    fn call(&mut self, args: Vec<Value>, store_cb: Option<&StoreCb>) -> Value {
        if args.len() != self.params.len() {
            return Value::Null;
        }
        // Each call binds every parameter again, so no call sees another's.
        for (p, a) in self.params.iter().zip(args) {
            self.scope.bindings.insert(p.clone(), a);
        }
        eval_inner(&self.body, &self.ctx, &self.scope, store_cb)
    }
}

#[cfg(test)]
thread_local! {
    /// How often this thread's expressions have copied the whole context.
    static COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Maximum item count returned by `range(...)` (Item 272).
pub(crate) const RANGE_CAP: usize = 1_000_000;

/// A copy of the whole context: 300 KB for a drawing of 1,000 shapes.
fn copy_of(ctx: &serde_json::Value) -> serde_json::Value {
    #[cfg(test)]
    COPIES.with(|n| n.set(n.get() + 1));
    ctx.clone()
}

fn val_to_u8(v: &Value) -> u8 {
    match v {
        Value::Number(n) => *n as u8,
        _ => 0,
    }
}

fn val_to_f64(v: &Value) -> f64 {
    match v {
        Value::Number(n) => *n,
        _ => 0.0,
    }
}

/// Merge two JSON contexts. The second context's top-level keys override the first.
/// Runtime-context namespace keys — the only keys refreshed from the caller
/// when a closure is applied. Must match the namespace set in the Python /
/// Swift / OCaml interpreters (`_NAMESPACE_KEYS` / `namespaceKeys`).
const NAMESPACE_KEYS: &[&str] = &[
    "state", "panel", "theme", "dialog", "param", "event", "node", "prop",
    "active_document", "workspace", "data",
];

/// Overlay only the runtime-context namespaces from `overlay` onto `base`.
/// Unlike a full merge, caller-side user bindings do NOT leak into the closure
/// body (lexical scoping); only `state`/`panel`/… are read live from the call
/// site so runtime-context reads stay current.
fn merge_namespaces(
    base: &serde_json::Value,
    overlay: &serde_json::Value,
) -> serde_json::Value {
    let mut result = copy_of(base);
    if let (serde_json::Value::Object(rmap), serde_json::Value::Object(omap)) =
        (&mut result, overlay)
    {
        for key in NAMESPACE_KEYS {
            if let Some(v) = omap.get(*key) {
                rmap.insert((*key).to_string(), v.clone());
            }
        }
    }
    result
}

// -- Binary operators --------------------------------------------------------

fn eval_binary(
    op: &BinOp,
    left: &Expr,
    right: &Expr,
    ctx: &serde_json::Value,
    scope: &Scope,
    store_cb: Option<&StoreCb>,
) -> Value {
    let lv = eval_inner(left, ctx, scope, store_cb);
    let rv = eval_inner(right, ctx, scope, store_cb);

    match op {
        BinOp::Eq => Value::Bool(lv.strict_eq(&rv)),
        BinOp::Neq => Value::Bool(!lv.strict_eq(&rv)),
        BinOp::Lt => numeric_cmp(&lv, &rv, |a, b| a < b),
        BinOp::Gt => numeric_cmp(&lv, &rv, |a, b| a > b),
        BinOp::Lte => numeric_cmp(&lv, &rv, |a, b| a <= b),
        BinOp::Gte => numeric_cmp(&lv, &rv, |a, b| a >= b),
        BinOp::Add => {
            if let (Value::Number(a), Value::Number(b)) = (&lv, &rv) {
                Value::Number(a + b)
            } else {
                // String concatenation
                Value::Str(format!("{}{}", lv.to_string_coerce(), rv.to_string_coerce()))
            }
        }
        BinOp::Sub => {
            if let (Value::Number(a), Value::Number(b)) = (&lv, &rv) {
                Value::Number(a - b)
            } else {
                Value::Null
            }
        }
        BinOp::Mul => {
            if let (Value::Number(a), Value::Number(b)) = (&lv, &rv) {
                Value::Number(a * b)
            } else {
                Value::Null
            }
        }
        BinOp::Div => {
            if let (Value::Number(a), Value::Number(b)) = (&lv, &rv) {
                if *b == 0.0 {
                    Value::Null
                } else {
                    Value::Number(a / b)
                }
            } else {
                Value::Null
            }
        }
    }
}

fn numeric_cmp(left: &Value, right: &Value, f: fn(f64, f64) -> bool) -> Value {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => Value::Bool(f(*a, *b)),
        _ => Value::Bool(false),
    }
}

// -- Tests -------------------------------------------------------------------


/// A path as `tree_reveal` reads one: a list of non-negative whole numbers, or
/// a `{"__path__": [..]}` marker; `None` for anything else.
fn reveal_index_path(v: &serde_json::Value) -> Option<Vec<usize>> {
    let v = match v.as_object() {
        Some(o) if o.len() == 1 => o.get("__path__")?,
        _ => v,
    };
    v.as_array()?.iter().map(|i| {
        let f = i.as_f64()?;
        if i.is_boolean() || f < 0.0 || f.fract() != 0.0 { None } else { Some(f as usize) }
    }).collect()
}

/// The law of `tree_reveal` (row 78), shared by the evaluator's arm and the FFI
/// engine's selection-change reveal: the `collapsed` entries that are NOT a
/// strict ancestor of a `selected` path, in stored order and stored form.
pub(crate) fn tree_reveal_keep(collapsed: Vec<serde_json::Value>, selected: &[Vec<usize>]) -> Vec<serde_json::Value> {
    let opens = |e: &serde_json::Value| reveal_index_path(e).is_some_and(|c| {
        selected.iter().any(|q| c.len() < q.len() && q[..c.len()] == c[..])
    });
    collapsed.into_iter().filter(|e| !opens(e)).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpreter::expr_parser::parse;
    use serde_json::json;

    /// Helper: evaluate an expression string against a context.
    fn eval(source: &str, ctx: &serde_json::Value) -> Value {
        match parse(source) {
            Some(ast) => eval_node(&ast, ctx),
            None => Value::Null,
        }
    }

    #[test]
    fn literal_number() {
        assert_eq!(eval("42", &json!({})), Value::Number(42.0));
    }

    /// The close-hit distance comes from `f64::hypot`, which does not overflow
    /// on the intermediate square. First anchor at the origin, cursor at
    /// (1e200, 1e200): the true distance is 1.414e200, inside a radius of
    /// 2e200 — but `(dx*dx + dy*dy).sqrt()` would square to 1e400, saturate to
    /// +inf, and report a miss. Pins the behaviour JasSwift and the Python
    /// reference are held to. `pow(10, 200)` stands in for a `1e200` literal
    /// because the expression lexer accepts no exponent notation.
    #[test]
    fn anchor_buffer_close_hit_uses_hypot_not_naive_squares() {
        use crate::interpreter::anchor_buffers;
        anchor_buffers::clear("test_anc_hypot");
        anchor_buffers::push("test_anc_hypot", 0.0, 0.0);
        anchor_buffers::push("test_anc_hypot", 100.0, 0.0);
        let v = eval(
            "anchor_buffer_close_hit(\"test_anc_hypot\", pow(10, 200), pow(10, 200), 2 * pow(10, 200))",
            &json!({}),
        );
        assert_eq!(v, Value::Bool(true));
        anchor_buffers::clear("test_anc_hypot");
    }

    #[test]
    fn literal_string() {
        assert_eq!(eval("\"hello\"", &json!({})), Value::Str("hello".to_string()));
    }

    #[test]
    fn literal_color() {
        assert_eq!(eval("#ff0000", &json!({})), Value::Color("#ff0000".to_string()));
    }

    #[test]
    fn literal_bool() {
        assert_eq!(eval("true", &json!({})), Value::Bool(true));
        assert_eq!(eval("false", &json!({})), Value::Bool(false));
    }

    #[test]
    fn literal_null() {
        assert_eq!(eval("null", &json!({})), Value::Null);
    }

    #[test]
    fn path_resolution() {
        let ctx = json!({"state": {"fill_color": "#00ff00"}});
        assert_eq!(
            eval("state.fill_color", &ctx),
            Value::Color("#00ff00".to_string())
        );
    }

    #[test]
    fn path_missing() {
        let ctx = json!({"state": {}});
        assert_eq!(eval("state.missing", &ctx), Value::Null);
    }

    #[test]
    fn path_array_index() {
        let ctx = json!({"data": {"items": ["a", "b", "c"]}});
        assert_eq!(
            eval("data.items.1", &ctx),
            Value::Str("b".to_string())
        );
    }

    #[test]
    fn path_array_length() {
        let ctx = json!({"data": {"items": [1, 2, 3]}});
        assert_eq!(eval("data.items.length", &ctx), Value::Number(3.0));
    }

    #[test]
    fn comparison_eq_true() {
        let ctx = json!({"state": {"mode": "fill"}});
        assert_eq!(
            eval("state.mode == \"fill\"", &ctx),
            Value::Bool(true)
        );
    }

    #[test]
    fn comparison_eq_false() {
        let ctx = json!({"state": {"mode": "stroke"}});
        assert_eq!(
            eval("state.mode == \"fill\"", &ctx),
            Value::Bool(false)
        );
    }

    #[test]
    fn comparison_neq() {
        let ctx = json!({"state": {"mode": "stroke"}});
        assert_eq!(
            eval("state.mode != \"fill\"", &ctx),
            Value::Bool(true)
        );
    }

    #[test]
    fn comparison_lt() {
        let ctx = json!({"state": {"x": 5}});
        assert_eq!(eval("state.x < 10", &ctx), Value::Bool(true));
        assert_eq!(eval("state.x < 3", &ctx), Value::Bool(false));
    }

    #[test]
    fn comparison_different_types() {
        let ctx = json!({"state": {"x": 5}});
        assert_eq!(
            eval("state.x == \"5\"", &ctx),
            Value::Bool(false) // strict typed: number != string
        );
    }

    #[test]
    fn logical_and_short_circuit() {
        let ctx = json!({"state": {"a": false, "b": true}});
        assert_eq!(eval("state.a and state.b", &ctx), Value::Bool(false));
    }

    #[test]
    fn logical_or_short_circuit() {
        let ctx = json!({"state": {"a": true, "b": false}});
        assert_eq!(eval("state.a or state.b", &ctx), Value::Bool(true));
    }

    #[test]
    fn unary_not() {
        assert_eq!(eval("not true", &json!({})), Value::Bool(false));
        assert_eq!(eval("not false", &json!({})), Value::Bool(true));
    }

    #[test]
    fn unary_minus() {
        assert_eq!(eval("-5", &json!({})), Value::Number(-5.0));
        let ctx = json!({"state": {"x": 10}});
        assert_eq!(eval("-state.x", &ctx), Value::Number(-10.0));
    }

    #[test]
    fn ternary_true_branch() {
        let ctx = json!({"state": {"on": true}});
        assert_eq!(
            eval("if state.on then \"yes\" else \"no\"", &ctx),
            Value::Str("yes".to_string())
        );
    }

    #[test]
    fn ternary_false_branch() {
        let ctx = json!({"state": {"on": false}});
        assert_eq!(
            eval("if state.on then \"yes\" else \"no\"", &ctx),
            Value::Str("no".to_string())
        );
    }

    #[test]
    fn func_hsb_h() {
        let ctx = json!({"state": {"c": "#ff0000"}});
        assert_eq!(eval("hsb_h(state.c)", &ctx), Value::Number(0.0));
    }

    #[test]
    fn func_rgb_r() {
        let ctx = json!({"state": {"c": "#ff8040"}});
        assert_eq!(eval("rgb_r(state.c)", &ctx), Value::Number(255.0));
    }

    #[test]
    fn func_hex() {
        let ctx = json!({"state": {"c": "#ff0000"}});
        assert_eq!(
            eval("hex(state.c)", &ctx),
            Value::Str("ff0000".to_string())
        );
    }

    #[test]
    fn func_rgb_construct() {
        let result = eval("rgb(255, 0, 128)", &json!({}));
        assert_eq!(result, Value::Color("#ff0080".to_string()));
    }

    #[test]
    fn func_invert() {
        let ctx = json!({"state": {"c": "#ff0000"}});
        assert_eq!(
            eval("invert(state.c)", &ctx),
            Value::Color("#00ffff".to_string())
        );
    }

    #[test]
    fn func_complement() {
        let ctx = json!({"state": {"c": "#ff0000"}});
        let result = eval("complement(state.c)", &ctx);
        assert_eq!(result, Value::Color("#00ffff".to_string()));
    }

    // Row 401 (G8): `complement` keeps S and B exactly via `max + min - c` per
    // channel, mirroring `JasSwift/Tests/Interpreter/ComplementExactTests.swift`.
    #[test]
    fn complement_keeps_the_brightest_channel_exactly() {
        assert_eq!(
            eval("complement(#c86432)", &json!({})),
            Value::Color("#3296c8".to_string())
        );
    }

    #[test]
    fn complement_of_a_gray_is_the_gray() {
        assert_eq!(
            eval("complement(#808080)", &json!({})),
            Value::Color("#808080".to_string())
        );
    }

    #[test]
    fn complement_of_a_near_gray_turns_it() {
        // Its saturation rounded to 0 under the old form, so it came back unchanged.
        // (255, 254, 254): max + min = 509, so (254, 255, 255) = #feffff.
        assert_eq!(
            eval("complement(#fffefe)", &json!({})),
            Value::Color("#feffff".to_string())
        );
    }

    #[test]
    fn complement_keeps_max_and_min_and_is_its_own_inverse_on_a_grid() {
        let ctx = json!({});
        let mut checked = 0usize;
        let mut bad: Vec<String> = Vec::new();
        for r in (0u8..=255).step_by(15) {
            for g in (0u8..=255).step_by(15) {
                for b in (0u8..=255).step_by(15) {
                    let c = format!("#{r:02x}{g:02x}{b:02x}");
                    let got = eval(&format!("complement({c})"), &ctx);
                    let hex_out = match got {
                        Value::Color(s) => s,
                        _ => {
                            bad.push(format!("{c}: not a colour"));
                            continue;
                        }
                    };
                    let (cr, cg, cb) = color_util::parse_hex(&hex_out);
                    let back = eval(&format!("complement({hex_out})"), &ctx);
                    let mx = r.max(g).max(b) as u16;
                    let mn = r.min(g).min(b) as u16;
                    let keeps = cr.max(cg).max(cb) as u16 == mx && cr.min(cg).min(cb) as u16 == mn;
                    let sum_ok = (cr as u16 + r as u16 == mx + mn)
                        && (cg as u16 + g as u16 == mx + mn)
                        && (cb as u16 + b as u16 == mx + mn);
                    if !(keeps && sum_ok && back == Value::Color(c.clone())) {
                        bad.push(c);
                    }
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 5832, "the grid is 18^3 colours");
        assert!(
            bad.is_empty(),
            "{} of {} colours break max + min - c; first: {:?}",
            bad.len(),
            checked,
            &bad[..bad.len().min(5)]
        );
    }

    #[test]
    fn func_mem() {
        let ctx = json!({"data": {"list": ["a", "b", "c"]}});
        assert_eq!(eval("mem(\"b\", data.list)", &ctx), Value::Bool(true));
        assert_eq!(eval("mem(\"x\", data.list)", &ctx), Value::Bool(false));
    }

    #[test]
    fn index_access_dynamic() {
        let ctx = json!({
            "state": {"key": "b"},
            "data": {"map": {"a": 1, "b": 2, "c": 3}}
        });
        let result = eval("data.map[state.key]", &ctx);
        assert_eq!(result, Value::Number(2.0));
    }

    #[test]
    fn empty_input() {
        assert_eq!(eval("", &json!({})), Value::Null);
    }

    #[test]
    fn dot_access_length_on_string() {
        let ctx = json!({"state": {"name": "hello"}});
        assert_eq!(eval("state.name.length", &ctx), Value::Number(5.0));
    }

    #[test]
    fn cmyk_functions() {
        let ctx = json!({"state": {"c": "#000000"}});
        assert_eq!(eval("cmyk_k(state.c)", &ctx), Value::Number(100.0));
        assert_eq!(eval("cmyk_c(state.c)", &ctx), Value::Number(0.0));
    }

    #[test]
    fn func_hsb_construct() {
        let result = eval("hsb(0, 100, 100)", &json!({}));
        assert_eq!(result, Value::Color("#ff0000".to_string()));
    }

    #[test]
    fn panel_mode_visibility() {
        let ctx = json!({"state": {}, "panel": {"mode": "hsb"}});
        let r = eval(r#"panel.mode == "hsb""#, &ctx);
        assert_eq!(r, Value::Bool(true));
        assert!(r.to_bool());
        let r2 = eval(r#"panel.mode == "rgb""#, &ctx);
        assert_eq!(r2, Value::Bool(false));
        assert!(!r2.to_bool());
    }

    // -- Arithmetic tests ----

    #[test]
    fn arithmetic_add() {
        assert_eq!(eval("3 + 4", &json!({})), Value::Number(7.0));
    }

    #[test]
    fn arithmetic_sub() {
        assert_eq!(eval("10 - 3", &json!({})), Value::Number(7.0));
    }

    #[test]
    fn arithmetic_mul() {
        assert_eq!(eval("3 * 4", &json!({})), Value::Number(12.0));
    }

    #[test]
    fn arithmetic_div() {
        assert_eq!(eval("10 / 4", &json!({})), Value::Number(2.5));
    }

    #[test]
    fn arithmetic_div_by_zero() {
        assert_eq!(eval("10 / 0", &json!({})), Value::Null);
    }

    #[test]
    fn arithmetic_precedence() {
        // 2 + 3 * 4 = 14
        assert_eq!(eval("2 + 3 * 4", &json!({})), Value::Number(14.0));
    }

    #[test]
    fn string_concatenation() {
        assert_eq!(
            eval("\"hello\" + \" \" + \"world\"", &json!({})),
            Value::Str("hello world".to_string())
        );
    }

    // -- Lambda / Let / Sequence tests ----

    #[test]
    fn lambda_identity() {
        let result = eval("(fun x -> x)(42)", &json!({}));
        assert_eq!(result, Value::Number(42.0));
    }

    #[test]
    fn lambda_add() {
        let result = eval("(fun (a, b) -> a + b)(3, 4)", &json!({}));
        assert_eq!(result, Value::Number(7.0));
    }

    #[test]
    fn let_binding() {
        let result = eval("let x = 5 in x + 1", &json!({}));
        assert_eq!(result, Value::Number(6.0));
    }

    #[test]
    fn let_nested() {
        let result = eval("let x = 2 in let y = 3 in x * y", &json!({}));
        assert_eq!(result, Value::Number(6.0));
    }

    #[test]
    fn sequence_returns_last() {
        let result = eval("1; 2; 3", &json!({}));
        assert_eq!(result, Value::Number(3.0));
    }

    #[test]
    fn list_literal() {
        let result = eval("[1, 2, 3]", &json!({}));
        assert_eq!(
            result,
            Value::List(vec![
                serde_json::json!(1.0),
                serde_json::json!(2.0),
                serde_json::json!(3.0),
            ])
        );
    }

    #[test]
    fn list_literal_empty() {
        let result = eval("[]", &json!({}));
        assert_eq!(result, Value::List(vec![]));
    }

    #[test]
    fn let_with_lambda() {
        // let double = fun x -> x * 2 in double(5)
        let result = eval("let double = fun x -> x * 2 in double(5)", &json!({}));
        assert_eq!(result, Value::Number(10.0));
    }

    #[test]
    fn lambda_closure_capture() {
        // let a = 10 in let f = fun x -> x + a in f(5)
        let result = eval("let a = 10 in let f = fun x -> x + a in f(5)", &json!({}));
        assert_eq!(result, Value::Number(15.0));
    }

    #[test]
    fn mem_with_list_literal() {
        assert_eq!(eval("mem(2, [1, 2, 3])", &json!({})), Value::Bool(true));
        assert_eq!(eval("mem(5, [1, 2, 3])", &json!({})), Value::Bool(false));
    }

    #[test]
    fn unary_minus_in_expression() {
        // -(3 + 4)
        assert_eq!(eval("-(3 + 4)", &json!({})), Value::Number(-7.0));
    }

    #[test]
    fn assign_with_store() {
        use std::sync::{Arc, Mutex};
        let stored = Arc::new(Mutex::new(Vec::new()));
        let stored_clone = stored.clone();
        let store_cb: StoreCb = Box::new(move |name: &str, val: &Value| {
            stored_clone.lock().unwrap().push((name.to_string(), val.clone()));
        });
        let ast = parse("x <- 42").unwrap();
        let result = eval_node_with_store(&ast, &json!({}), Some(&store_cb));
        assert_eq!(result, Value::Number(42.0));
        let entries = stored.lock().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "x");
        assert_eq!(entries[0].1, Value::Number(42.0));
    }

    // ── Phase 3: HOFs ─────────────────────────────────────────

    /// Row 580: a function written in the call is applied without a copy of the
    /// context, at any depth and for any number of items; one held by a name
    /// takes one copy to be made and one to be applied, whatever the list's length.
    #[test]
    fn a_function_over_a_list_does_not_copy_the_context() {
        let copies = |src: &str, n: usize| {
            let rows: Vec<serde_json::Value> = (0..n).map(|i| json!({"path": [i], "depth": i % 3})).collect();
            let before = COPIES.with(|c| c.get());
            let v = eval(src, &json!({"active_document": {"rows": rows}, "panel": {"depth": 1}}));
            assert!(!matches!(v, Value::Null), "{src}");
            COPIES.with(|c| c.get()) - before
        };
        for src in ["filter(active_document.rows, fun r -> r.depth == panel.depth)", "map(active_document.rows, fun r -> r.depth)",
                    "any(active_document.rows, fun r -> all(active_document.rows, fun q -> q.depth == r.depth))",
                    "fold(active_document.rows, 0, fun (a, r) -> a + r.depth)"] {
            assert_eq!((copies(src, 3), copies(src, 12)), (0, 0), "{src}");
        }
        let held = "let f = fun r -> r.depth in map(active_document.rows, f)";
        assert_eq!((copies(held, 3), copies(held, 12)), (2, 2), "{held}");
    }

    /// A member or an item is the same read where it is held as of its value.
    #[test]
    fn what_is_held_is_what_its_value_has() {
        let values = [
            json!({"a": 1, "length": 9, "0": "zero", "b": {"a": [1, {"a": "#fff"}]}}), json!([5, {"a": 2}, [7, 8]]),
            json!({"__path__": [1, 2]}), json!({"__path__": [1, 2], "a": 3}), json!({"__path__": "x", "a": 4}),
            json!("text"), json!("{\"a\": 1}"), json!("#123456"), json!(3.5), json!(true), json!(null), json!([]), json!({}),
        ];
        let (mut held, mut not) = (0, 0);
        for v in &values {
            for k in ["a", "b", "0", "1", "2", "00", "-1", "length", "depth", "parent", "__path__", "", "x"] {
                for (by, at, of) in [("member", member_held(v, k), member_of(Value::from_json(v), k)),
                                     ("item", item_held(v, k), item_of(Value::from_json(v), k))] {
                    match at {
                        Some(at) => { held += 1; assert_eq!(Value::from_json(at), of, "{by} {k:?} of {v}"); }
                        None => not += 1,
                    }
                }
            }
        }
        assert_eq!((held, held + not), (15, 338), "what is read where it is held, of all that was asked");
        let ctx = json!({"v": values, "k": "b", "bound": [1, 9], "state": {"i": 1}});
        for (src, want) in [("v[0].a", json!(1.0)), ("v[0][k].a[state.i].a", json!("#ffffff")), ("v[1][2][1]", json!(8.0)), ("v[2].depth", json!(2.0)),
                            ("v[6].a", json!(1.0)), ("v[9]", json!(true)), ("v[0].b.a.length", json!(2.0)), ("v[0].nothing", json!(null)), ("v[99]", json!(null)),
                            ("let bound = [4, 5] in bound[1]", json!(5.0)), ("map([[6, 7]], fun bound -> bound[1])", json!([7.0])), ("nothing[0].a", json!(null))] {
            assert_eq!(value_to_json(&eval(src, &ctx)), want, "{src}");
        }
    }

    /// A function says the same written in the call as held by a name, with
    /// what is bound round it, what it shadows and what it is not given.
    #[test]
    fn a_function_written_in_the_call_is_the_one_held_by_a_name() {
        let ctx = json!({"xs": [1, 2, 3], "x": 7, "panel": {"k": 2}, "rows": [{"d": 1}, {"d": 2}]});
        for (call, f, want) in [
            ("map(xs, F)", "fun n -> n * panel.k + x", json!([9.0, 11.0, 13.0])),
            ("filter(rows, F)", "fun r -> r.d == panel.k", json!([{"d": 2}])),
            ("map(xs, F)", "fun x -> x + 1", json!([2.0, 3.0, 4.0])),
            ("let x = 5 in map(xs, F)", "fun n -> n + x", json!([6.0, 7.0, 8.0])),
            ("map(xs, F)", "fun (a, b) -> a", json!([null, null, null])),
            // The inner one sees what the outer one is given.
            ("filter(xs, F)", "fun n -> any(xs, fun m -> m == n + 2)", json!([1])),
            ("map(xs, F)", "fun n -> n", json!([1.0, 2.0, 3.0])),
            ("fold(xs, 10, F)", "fun (a, n) -> a * 2 - n", json!(69.0)),
            ("map(map(xs, F), F)", "fun n -> n * n", json!([1.0, 16.0, 81.0])),
        ] {
            let written = call.replace('F', f);
            let held = match call.strip_prefix("let x = 5 in ") {
                Some(rest) => format!("let x = 5 in let g = {f} in {}", rest.replace('F', "g")),
                None => format!("let g = {f} in {}", call.replace('F', "g")),
            };
            let (a, b) = (eval(&written, &ctx), eval(&held, &ctx));
            assert_eq!((value_to_json(&a), value_to_json(&b)), (want.clone(), want), "{written}\n{held}");
        }
    }

    #[test]
    fn hof_any_true() {
        assert_eq!(
            eval("any([1, 2, 3], fun n -> n > 2)", &json!({})),
            Value::Bool(true)
        );
    }

    #[test]
    fn hof_any_false() {
        assert_eq!(
            eval("any([1, 2, 3], fun n -> n > 10)", &json!({})),
            Value::Bool(false)
        );
    }

    #[test]
    fn hof_any_empty() {
        assert_eq!(
            eval("any([], fun n -> true)", &json!({})),
            Value::Bool(false)
        );
    }

    #[test]
    fn hof_all_true() {
        assert_eq!(
            eval("all([2, 4, 6], fun n -> n > 0)", &json!({})),
            Value::Bool(true)
        );
    }

    #[test]
    fn hof_all_false() {
        assert_eq!(
            eval("all([2, 4, 5], fun n -> n > 3)", &json!({})),
            Value::Bool(false)
        );
    }

    #[test]
    fn hof_all_empty() {
        assert_eq!(eval("all([], fun n -> false)", &json!({})), Value::Bool(true));
    }

    #[test]
    fn hof_map() {
        let r = eval("map([1, 2, 3], fun n -> n * 10)", &json!({}));
        match r {
            Value::List(items) => {
                assert_eq!(items.len(), 3);
                assert_eq!(items[0].as_f64(), Some(10.0));
                assert_eq!(items[1].as_f64(), Some(20.0));
                assert_eq!(items[2].as_f64(), Some(30.0));
            }
            _ => panic!("expected list, got {:?}", r),
        }
    }

    #[test]
    fn hof_filter() {
        let r = eval("filter([1, 2, 3, 4, 5], fun n -> n > 2)", &json!({}));
        match r {
            Value::List(items) => {
                assert_eq!(items.len(), 3);
                assert_eq!(items[0].as_f64(), Some(3.0));
                assert_eq!(items[2].as_f64(), Some(5.0));
            }
            _ => panic!("expected list, got {:?}", r),
        }
    }

    #[test]
    fn hof_with_captured_variable() {
        let r = eval(
            "filter([1, 2, 3, 4], fun n -> n > threshold)",
            &json!({"threshold": 2}),
        );
        match r {
            Value::List(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].as_f64(), Some(3.0));
                assert_eq!(items[1].as_f64(), Some(4.0));
            }
            _ => panic!("expected list"),
        }
    }

    // ── Phase 3: path type ─────────────────────────────────────

    #[test]
    fn path_constructor() {
        assert_eq!(eval("path(0, 2, 1)", &json!({})), Value::Path(vec![0, 2, 1]));
    }

    #[test]
    fn path_empty() {
        assert_eq!(eval("path()", &json!({})), Value::Path(vec![]));
    }

    #[test]
    fn path_depth() {
        assert_eq!(eval("path(0, 2, 1).depth", &json!({})), Value::Number(3.0));
        assert_eq!(eval("path().depth", &json!({})), Value::Number(0.0));
    }

    #[test]
    fn path_parent() {
        assert_eq!(eval("path(0, 2, 1).parent", &json!({})), Value::Path(vec![0, 2]));
        assert_eq!(eval("path().parent", &json!({})), Value::Null);
    }

    #[test]
    fn path_id() {
        assert_eq!(eval("path(0, 2, 1).id", &json!({})), Value::Str("0.2.1".to_string()));
        assert_eq!(eval("path().id", &json!({})), Value::Str("".to_string()));
    }

    #[test]
    fn path_indices() {
        let r = eval("path(0, 2, 1).indices", &json!({}));
        match r {
            Value::List(items) => {
                assert_eq!(items.len(), 3);
                assert_eq!(items[0].as_u64(), Some(0));
                assert_eq!(items[1].as_u64(), Some(2));
                assert_eq!(items[2].as_u64(), Some(1));
            }
            _ => panic!("expected list"),
        }
    }

    #[test]
    fn path_equality() {
        assert_eq!(eval("path(0, 2) == path(0, 2)", &json!({})), Value::Bool(true));
        assert_eq!(eval("path(0, 2) == path(0, 3)", &json!({})), Value::Bool(false));
        // Path vs List — distinct types
        assert_eq!(eval("path(0, 2) == [0, 2]", &json!({})), Value::Bool(false));
    }

    #[test]
    fn path_child_fn() {
        assert_eq!(
            eval("path_child(path(0, 2), 5)", &json!({})),
            Value::Path(vec![0, 2, 5])
        );
    }

    #[test]
    fn path_from_id_fn() {
        assert_eq!(eval("path_from_id('0.2.1')", &json!({})), Value::Path(vec![0, 2, 1]));
        assert_eq!(eval("path_from_id('')", &json!({})), Value::Path(vec![]));
        assert_eq!(eval("path_from_id('not-a-path')", &json!({})), Value::Null);
    }

    // ── Phase 3: lexical scoping — closure captures shadowed binding
    //    (PHASE3.md §4.4)

    #[test]
    fn closure_captures_shadowed_binding() {
        // After shadowing x, the closure f must still see the originally
        // captured x (=1), not the new x (=2).
        let r = eval(
            "let x = 1 in let f = fun _ -> x in let x = 2 in f(null)",
            &json!({}),
        );
        assert_eq!(r, Value::Number(1.0));
    }

    #[test]
    fn closure_namespace_refreshed_at_call() {
        // The closure is defined with state.x=5. Caller's ctx has state.x=9
        // at call time. The closure should see 9 (runtime namespace is fresh)
        // even though its captured_ctx had 5.
        // Hard to test fully without a runtime context switch; at least
        // verify that state reads through the closure hit the current ctx.
        let r = eval(
            "let f = fun _ -> state.x in f(null)",
            &json!({"state": {"x": 42}}),
        );
        assert_eq!(r, Value::Number(42.0));
    }

    #[test]
    fn closure_does_not_leak_caller_binding() {
        // `x` is bound only in the CALLER's scope, never captured by `f`.
        // Lexical scoping => x is unbound in f's body => Null. A dynamic-scope
        // leak (the caller's let-binding reaching the closure via the JSON ctx
        // merge) would wrongly resolve x to 99.
        let r = eval("let f = fun _ -> x in let x = 99 in f(null)", &json!({}));
        assert_eq!(r, Value::Null);
    }

    // ── brush_type_of(slug) ── Blob Brush dialog gating helper.

    fn brush_libs_ctx() -> serde_json::Value {
        json!({
            "brush_libraries": {
                "mylib": {
                    "brushes": [
                        {"slug": "cal_1", "name": "Cal 1", "type": "calligraphic", "size": 5.0},
                        {"slug": "art_1", "name": "Art 1", "type": "art"},
                    ]
                },
                "other": {
                    "brushes": [
                        {"slug": "scat_1", "name": "Scat 1", "type": "scatter"},
                    ]
                }
            }
        })
    }

    #[test]
    fn brush_type_of_calligraphic() {
        let r = eval("brush_type_of(\"mylib/cal_1\")", &brush_libs_ctx());
        assert_eq!(r, Value::Str("calligraphic".to_string()));
    }

    #[test]
    fn brush_type_of_art() {
        let r = eval("brush_type_of(\"mylib/art_1\")", &brush_libs_ctx());
        assert_eq!(r, Value::Str("art".to_string()));
    }

    #[test]
    fn brush_type_of_other_library() {
        let r = eval("brush_type_of(\"other/scat_1\")", &brush_libs_ctx());
        assert_eq!(r, Value::Str("scatter".to_string()));
    }

    #[test]
    fn brush_type_of_unknown_slug_returns_null() {
        let r = eval("brush_type_of(\"mylib/missing\")", &brush_libs_ctx());
        assert_eq!(r, Value::Null);
    }

    #[test]
    fn brush_type_of_missing_library_returns_null() {
        let r = eval("brush_type_of(\"nowhere/cal_1\")", &brush_libs_ctx());
        assert_eq!(r, Value::Null);
    }

    #[test]
    fn brush_type_of_malformed_slug_returns_null() {
        // Missing slash
        let r = eval("brush_type_of(\"just_a_slug\")", &brush_libs_ctx());
        assert_eq!(r, Value::Null);
    }

    #[test]
    fn range_cap_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "expressions/range_cap.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid range_cap.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 10);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let r = eval(c["expr"].as_str().unwrap(), &json!({}));
            if c.get("expect_null").and_then(|v| v.as_bool()) == Some(true) {
                assert_eq!(r, Value::Null, "{name}: expected Null");
            } else if let Some(want) = c.get("expect_list").and_then(|v| v.as_array()) {
                match r {
                    Value::List(items) => {
                        let got: Vec<f64> = items.iter().filter_map(|v| v.as_f64()).collect();
                        let exp: Vec<f64> = want.iter().filter_map(|v| v.as_f64()).collect();
                        assert_eq!(got, exp, "{name}");
                    }
                    other => panic!("{name}: expected List, got {other:?}"),
                }
            } else if let Some(want_len) = c.get("expect_len").and_then(|v| v.as_u64()) {
                match r {
                    Value::List(items) => assert_eq!(items.len() as u64, want_len, "{name}"),
                    other => panic!("{name}: expected List, got {other:?}"),
                }
            }
        }
    }

    #[test]
    fn brush_type_of_null_when_no_brush_libraries() {
        let r = eval("brush_type_of(\"mylib/cal_1\")", &json!({}));
        assert_eq!(r, Value::Null);
    }
}

/// A PATH value, a list of non-negative integer indices, or a path marker (which
/// `Value::from_json` already reads as a PATH) as indices; `None` for anything
/// else. `as_path` and `tree_row_range` read their paths through it.
fn index_path(v: &Value) -> Option<Vec<usize>> {
    match v {
        Value::Path(p) => Some(p.clone()),
        Value::List(items) => items.iter()
            .map(|i| i.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0).map(|n| n as usize))
            .collect(),
        _ => None,
    }
}
