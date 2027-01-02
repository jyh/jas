//! Shared canonical panel widget-layout pass (Path B).
//!
//! Rust port of `workspace_interpreter/panel_layout.py`.  A pure,
//! integer-arithmetic layout of a compiled panel node into widget rects,
//! byte-identical across all five apps.  The full contract is
//! PATH_B_DESIGN.md (Appendix A + Appendix B for foreach).
//!
//! All arithmetic is integer (no float anywhere), so the four native
//! implementations are byte-identical and the corpus
//! (`test_fixtures/algorithms/panel_layout.json`) needs no tolerance.  Text
//! `content` / `label` is first resolved through `eval_text` against the data
//! scope `ctx` (a bound `"{{sym.name}}"` is measured at its resolved value; a
//! literal passes through unchanged), then measured with the deterministic
//! stub `codepoint_count(text) * CHAR_WIDTH` (CHAR_WIDTH = 10).  Columns use
//! the Bootstrap-12 rule `cell_w = (2*inner_w*N + 12) / 24` (round-half-up,
//! exact).  `foreach` containers expand their `do` template once per item of
//! `eval(foreach.source, ctx)`; a column distributes `avail_h` leftover to
//! `flex`-weighted children (vertical flex).

use serde_json::{json, Value};

use super::expr::eval_text;
use super::shared_scope::Scope;

pub const CHAR_WIDTH: i64 = 10;

const CONTAINER_TYPES: [&str; 5] = ["container", "row", "col", "panel", "grid"];

struct MItem {
    // Read by both projections: `layout_panel` (the byte-gate) and
    // `render_plan`, whose leaves carry it so a consumer can join the plan to
    // `bind_values` rows without re-walking the tree.
    path: Vec<i64>,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    // Path B render projection: the node this item renders and the (child)
    // data scope to render it with (a foreach expansion carries its per-row
    // scope), shared and not copied ([`Scope`] says what a copy cost).
    // `layout_panel` ignores these (it projects rects only, keeping the
    // cross-app byte-gate unchanged); `render_plan` consumes them.
    node: Value,
    ctx: Scope,
}

/// A renderable leaf from `render_plan`: where to draw (`rect` as `(x,y,w,h)`),
/// what to draw (`node`), and the scope to evaluate it with (`ctx` — the child
/// scope, so a foreach-expanded leaf carries its per-row data).
///
/// `path` is the SAME path `layout_panel` emits for this item (root = `[]`, the
/// i-th declared child = `[i]`, a foreach's i-th expansion = `[..., i]`). It is
/// what lets a consumer join a leaf to its `bind_values` rows by path; a join
/// on `id` would be wrong, because a foreach template repeats its ids.
pub struct RenderLeaf {
    pub path: Vec<i64>,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    pub node: Value,
    pub ctx: Scope,
}

/// Render-side projection of the layout pass: the canonical panel content
/// `height`, the `chrome` entries (layout-only containers that carry a
/// border/background to draw BEHIND the leaves, e.g. a selected-row highlight),
/// and one `leaves` entry per renderable widget. Layout-only containers without
/// chrome are omitted. The cross-app byte-gate consumes `layout_panel` (rects
/// only); the render swaps consume this. One traversal, two projections.
pub struct RenderPlan {
    pub height: i64,
    pub chrome: Vec<RenderLeaf>,
    pub leaves: Vec<RenderLeaf>,
    /// Each foreach this plan expands, in walk order (row 290; Swift's
    /// `RenderPlanResult.repeats`, row 281). Iteration k's leaves sit under
    /// `path + [k]`, so [`iteration_chain`] names a leaf's iteration layers
    /// from its path alone.
    pub repeats: Vec<RenderRepeat>,
}

/// One foreach a render plan expands (row 290): its own path in the plan's
/// one scheme, and its `id` (`None` when it has none). It is the path and id
/// of an entry of the panel plan's `repeats` key (`panel_plan.rs`
/// `repeats_of`), the two fields a renderer needs to draw each iteration in
/// a container named `<id>#<k>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderRepeat {
    pub path: Vec<i64>,
    pub id: Option<String>,
}

/// The identified iteration layers a leaf at `leaf_path` is drawn in,
/// outermost first: `<foreach id>#<k>` for each repeat whose `path + [k]` is
/// a component-wise prefix of the leaf's path (Swift's `iterationChain`,
/// row 281). A repeat with no id contributes no layer, so a level-2 driver
/// refuses `at` there by name rather than guess by layout; the repeat node
/// itself is in no layer of its own.
pub fn iteration_chain(leaf_path: &[i64], repeats: &[RenderRepeat]) -> Vec<String> {
    let mut chain: Vec<(usize, String)> = repeats
        .iter()
        .filter(|r| leaf_path.len() > r.path.len() && leaf_path.starts_with(&r.path))
        .filter_map(|r| {
            let id = r.id.as_deref().filter(|id| !id.is_empty())?;
            Some((r.path.len(), format!("{id}#{}", leaf_path[r.path.len()])))
        })
        .collect();
    chain.sort_by_key(|(depth, _)| *depth);
    chain.into_iter().map(|(_, name)| name).collect()
}

/// A leaf (by its index in the plan's `leaves`) or an identified iteration
/// layer holding the leaves and layers drawn in it ([`iteration_layers`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IterationLayer {
    Leaf(usize),
    Iteration(String, Vec<IterationLayer>),
}

/// The leaves grouped into their iteration layers (row 290), given each
/// leaf's [`iteration_chain`] in plan order. A leaf in no further layer
/// stays where it is; a run of consecutive leaves sharing their next layer
/// becomes one [`IterationLayer::Iteration`], grouped again one level down.
/// The leaves keep their plan order (and so their paint order), and since
/// an iteration's leaves are one contiguous run of the pre-order walk, each
/// layer occurs once. With no identified repeat the result is exactly the
/// flat leaves, in order.
pub fn iteration_layers(chains: &[Vec<String>]) -> Vec<IterationLayer> {
    fn group(chains: &[Vec<String>], idx: &[usize], depth: usize) -> Vec<IterationLayer> {
        let mut out = vec![];
        let mut i = 0;
        while i < idx.len() {
            let chain = &chains[idx[i]];
            if chain.len() <= depth {
                out.push(IterationLayer::Leaf(idx[i]));
                i += 1;
                continue;
            }
            let key = &chain[depth];
            let mut j = i;
            while j < idx.len() && chains[idx[j]].len() > depth && &chains[idx[j]][depth] == key {
                j += 1;
            }
            out.push(IterationLayer::Iteration(key.clone(), group(chains, &idx[i..j], depth + 1)));
            i = j;
        }
        out
    }
    let idx: Vec<usize> = (0..chains.len()).collect();
    group(chains, &idx, 0)
}

/// The foreach repeats under `node`, as the panel plan's `repeats_of` walks
/// them: a hidden node (static or dynamic, [`hidden`]) places nothing and
/// lists nothing; a foreach lists itself and walks its template once per row
/// in that row's scope, at `path + [k]`; any other node walks its children.
fn repeats_of(node: &Value, scope: &Value, path: &mut Vec<i64>, out: &mut Vec<RenderRepeat>) {
    if hidden(node, scope) {
        return;
    }
    if let Some(rows) = crate::interpreter::foreach::row_scopes(node, scope) {
        out.push(RenderRepeat {
            path: path.clone(),
            id: node.get("id").and_then(Value::as_str).map(str::to_string),
        });
        for (k, r) in rows.iter().enumerate() {
            path.push(k as i64);
            repeats_of(&node["do"], r, path, out);
            path.pop();
        }
        return;
    }
    if let Some(Value::Array(children)) = node.get("children") {
        for (i, c) in children.iter().enumerate() {
            path.push(i as i64);
            repeats_of(c, scope, path, out);
            path.pop();
        }
    }
}

/// Layout-only node types: they position their children but draw no widget of
/// their own in the absolute render (their children are the rendered leaves).
const LAYOUT_CONTAINER_TYPES: [&str; 6] =
    ["container", "row", "col", "grid", "panel", "disclosure"];

/// A layout-only node, which the render plan never sends as a leaf: the
/// container types, and a `tree_view` laid out as its foreach expansion
/// (STATUS-jas item 38; flask §603 measured the shell drawing a `tree_view`
/// placeholder behind the rows when this test read the type alone).
fn is_layout_only(n: &Value) -> bool {
    if node_type(n) == "tree_view" {
        return is_container(n);
    }
    LAYOUT_CONTAINER_TYPES.contains(&node_type(n))
}

/// Lay out a compiled panel node (`{"type":"panel","content":<root>}`) into a
/// JSON array of `{"path":[..],"rect":{x,y,w,h}}`, pre-order, panel-relative.
///
/// `ctx` is the data scope used to evaluate `foreach` sources and text
/// bindings (defaults to empty/literals-only at call sites that pass `{}`).
/// `avail_h` drives vertical flex; 0 means content-height (no vertical flex).
//
// The cross-app byte-gate (`cross_language_test::algorithm_panel_layout_vectors`)
// is the sole caller in the web build — the render swap consumes `render_plan`
// instead — so it reads as dead under `--features web` without the test cfg.
#[allow(dead_code)]
pub fn layout_panel(panel_node: &Value, avail_w: i64, avail_h: i64, ctx: &Value) -> Value {
    let root = match panel_node.get("content") {
        Some(r) if r.is_object() => r,
        _ => return json!([]),
    };
    let (_w, _h, items) = measure(root, &[], avail_w, avail_h, &ctx.clone().into());
    Value::Array(
        items
            .into_iter()
            .map(|it| json!({
                "path": it.path,
                "rect": {"x": it.x, "y": it.y, "w": it.w, "h": it.h},
            }))
            .collect(),
    )
}

/// Render-side projection of the same layout pass (see [`RenderPlan`]). Returns
/// the canonical panel content `height` (the root item's height, incl. padding),
/// the `chrome` entries (layout-only containers carrying a border/background to
/// draw behind the leaves), and one leaf per renderable widget — each carrying
/// the rect, the node to render, and the (child) scope to render it with, so a
/// foreach-expanded leaf carries its per-row scope, which a `node_at_path`
/// lookup over `children` cannot resolve. Layout-only nodes (container / row /
/// col / grid / panel / disclosure) go to `chrome` if they have chrome, else are
/// omitted; everything else goes to `leaves`.
pub fn render_plan(panel_node: &Value, avail_w: i64, avail_h: i64, ctx: &Value) -> RenderPlan {
    render_plan_with_omitted(panel_node, avail_w, avail_h, ctx).0
}

/// [`render_plan`], plus the layout-only containers it OMITS (no chrome), in
/// pre-order, from the same traversal.
///
/// Rust-only, and `render_plan`'s own output is unchanged by it (it still
/// matches `panel_layout.py` and `PanelLayout.swift`). It exists for the
/// engine's panel plan: an omitted container draws nothing, but it can still
/// carry a bound value the shell must apply — a dynamic `visible` that hides
/// its subtree, or a disclosure's header label and collapsed state. Measured
/// on the compiled workspace, those are the only bind rows a `render_plan`
/// item cannot carry.
pub fn render_plan_with_omitted(
    panel_node: &Value,
    avail_w: i64,
    avail_h: i64,
    ctx: &Value,
) -> (RenderPlan, Vec<RenderLeaf>) {
    let root = match panel_node.get("content") {
        Some(r) if r.is_object() => r,
        _ => return (RenderPlan { height: 0, chrome: vec![], leaves: vec![], repeats: vec![] }, vec![]),
    };
    let (_w, _h, items) = measure(root, &[], avail_w, avail_h, &ctx.clone().into());
    let height = items.first().map_or(0, |it| it.h);
    let mut chrome = vec![];
    let mut leaves = vec![];
    let mut omitted = vec![];
    for it in items {
        if !it.node.is_object() {
            continue;
        }
        let leaf = RenderLeaf {
            path: it.path,
            x: it.x,
            y: it.y,
            w: it.w,
            h: it.h,
            node: it.node,
            ctx: it.ctx,
        };
        if is_layout_only(&leaf.node) {
            // Layout-only container: draw it (behind the leaves) only if it
            // carries a border/background; otherwise it produces no widget.
            if has_chrome(&leaf.node) {
                chrome.push(leaf);
            } else {
                omitted.push(leaf);
            }
        } else {
            leaves.push(leaf);
        }
    }
    let mut repeats = vec![];
    repeats_of(root, ctx, &mut vec![], &mut repeats);
    (RenderPlan { height, chrome, leaves, repeats }, omitted)
}

/// A layout-only container still worth drawing — it carries a border /
/// background (static `style.border` / `style.background` / `style.bg`, or a
/// dynamic `bind.background`, e.g. a selected-row highlight).
fn has_chrome(node: &Value) -> bool {
    let st = style(node);
    if st.is_object()
        && (st.get("border").is_some()
            || st.get("background").is_some()
            || st.get("bg").is_some())
    {
        return true;
    }
    node.get("bind")
        .map_or(false, |b| b.is_object() && b.get("background").is_some())
}

// ── internals ─────────────────────────────────────────────────────────

fn node_type(n: &Value) -> &str {
    n.get("type").and_then(|v| v.as_str()).unwrap_or("")
}

fn style(n: &Value) -> &Value {
    n.get("style").unwrap_or(&Value::Null)
}

pub(crate) fn style_i(n: &Value, key: &str) -> Option<i64> {
    style(n)
        .get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
}

/// An integer from a JSON number, truncating a float as the reference's `int()` does.
fn num_i(v: Option<&Value>) -> Option<i64> {
    v.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
}

/// B.7: a 2-D grid's column count, at least 1.
fn grid_cols(n: &Value) -> i64 {
    num_i(n.get("cols")).map_or(1, |c| c.max(1))
}

fn is_container(n: &Value) -> bool {
    // A `tree_view` that declares a `foreach` + `do` (the Layers tree,
    // STATUS-jas item 38) is laid out as its expansion, like any foreach
    // container; one without them stays a fixed leaf.
    if node_type(n) == "tree_view" {
        return st_foreach(n).is_some() && n.get("do").map_or(false, |v| !v.is_null());
    }
    CONTAINER_TYPES.contains(&node_type(n))
}

fn has_col(n: &Value) -> bool {
    n.get("col").map_or(false, |v| !v.is_null())
}

fn resolved_layout(n: &Value) -> &'static str {
    match n.get("layout").and_then(|v| v.as_str()) {
        Some("row") => "row",
        Some("column") => "column",
        _ => {
            if node_type(n) == "row" {
                "row"
            } else {
                "column"
            }
        }
    }
}

/// Resolved text width: `eval_text(node[key], ctx)` codepoint count * CHAR_WIDTH.
/// A non-string (or missing) value measures as 0; a literal (no `{{`) passes
/// through `eval_text` unchanged, so non-bound panels stay byte-identical.
fn text_w(n: &Value, key: &str, ctx: &Value) -> i64 {
    match n.get(key).and_then(|v| v.as_str()) {
        Some(raw) => eval_text(raw, ctx).chars().count() as i64 * CHAR_WIDTH,
        None => 0,
    }
}

/// A button's label as it draws: `bind.label` evaluated as an expression when
/// that yields a string, else the static `label` (`renderer::render_button`).
/// Measuring the static key alone planned a bound label at 0 (flask STATUS
/// §569, finding L). The reference's `_button_label_w`.
fn button_label_w(n: &Value, ctx: &Value) -> i64 {
    if let Some(expr) = n.get("bind").and_then(|b| b.get("label")).and_then(Value::as_str) {
        if let super::expr_types::Value::Str(s) = super::expr::eval(expr, ctx) {
            return s.chars().count() as i64 * CHAR_WIDTH;
        }
    }
    text_w(n, "label", ctx)
}

/// A `radio_group`'s options in a row: each a 16 indicator plus, when it has
/// a label, a 4 gap and the label; options 6 apart. Computed options (an
/// expression) have no declared rows, so the width is 0.
fn radio_group_w(n: &Value, ctx: &Value) -> i64 {
    let Some(options) = n.get("options").and_then(Value::as_array) else { return 0 };
    let widths: Vec<i64> = options.iter().filter(|o| o.is_object())
        .map(|o| {
            let labelled = o.get("label").and_then(Value::as_str).is_some_and(|l| !l.is_empty());
            16 + if labelled { 4 + text_w(o, "label", ctx) } else { 0 }
        })
        .collect();
    widths.iter().sum::<i64>() + 6 * (widths.len() as i64 - 1).max(0)
}

fn is_fill(kind: &str) -> bool {
    matches!(
        kind,
        "select" | "number_input" | "text_input" | "length_input" | "slider"
            | "placeholder" | "separator" | "combo_box" | "icon_select" | "spacer"
            // composite / data-driven widgets: placed as a fixed box (fill width)
            | "color_bar" | "gradient_slider" | "gradient_tile"
            | "dropdown" | "tree_view"
    )
}

fn kind_height(kind: &str) -> i64 {
    match kind {
        "text" => 20,
        "button" => 24,
        "checkbox" => 20,
        "icon_button" => 24,
        "icon" => 20,
        "select" => 20,
        "number_input" => 20,
        "text_input" => 20,
        "length_input" => 20,
        "slider" => 12,
        "placeholder" => 40,
        "separator" => 1,
        "combo_box" => 20,
        "icon_select" => 20,
        "spacer" => 0,
        "color_swatch" => 16,
        "toggle" => 20,
        // composite box heights (provisional)
        "color_bar" => 24,
        "gradient_slider" => 24,
        "gradient_tile" => 24,
        "dropdown" => 20,
        "tree_view" => 200,
        "reference_point_widget" => 28,
        _ => 20,
    }
}

fn kind_fallback_w(kind: &str) -> i64 {
    match kind {
        "select" => 80,
        "number_input" => 45,
        "text_input" => 80,
        "length_input" => 80,
        "slider" => 100,
        "placeholder" => 60,
        "combo_box" => 80,
        "icon_select" => 80,
        "gradient_tile" => 32,
        "dropdown" => 80,
        _ => 0,
    }
}

/// Resolve a style dimension to integer px, or None to ignore. Numbers truncate
/// toward zero; `"N%"` is `(avail*N)/100` (ignored when avail <= 0); a bare numeric
/// string is that int; anything else (`"auto"`, junk) is ignored.
/// A style dimension as written, with a template (`"{{node.depth * 16}}"`, the
/// Layers row's indent, STATUS-jas item 38; a brush tile's width and height, which
/// follow its menu, row 648) evaluated in the node's scope first,
/// as a bound text is; `resolve_dim` then reads the number. A template that does
/// not yield a number resolves to None, as any unparsable dimension does.
fn dim(v: Option<&Value>, ctx: &Value) -> Value {
    match v {
        Some(Value::String(s)) if s.contains("{{") => Value::String(eval_text(s, ctx)),
        Some(v) => v.clone(),
        None => Value::Null,
    }
}

fn resolve_dim(v: &Value, avail: i64) -> Option<i64> {
    if v.is_null() {
        return None;
    }
    if let Some(n) = v.as_i64() {
        return Some(n);
    }
    if let Some(f) = v.as_f64() {
        return Some(f as i64);
    }
    if let Some(s) = v.as_str() {
        let s = s.trim();
        if let Some(num) = s.strip_suffix('%') {
            let num = num.trim();
            let p = num
                .parse::<i64>()
                .ok()
                .or_else(|| num.parse::<f64>().ok().map(|f| f as i64))?;
            return if avail > 0 { Some((avail * p) / 100) } else { None };
        }
        return s
            .parse::<i64>()
            .ok()
            .or_else(|| s.parse::<f64>().ok().map(|f| f as i64));
    }
    None
}

/// CSS 1/2/4-value shorthand -> (top, right, bottom, left), ints.
pub(crate) fn parse_padding(v: &Value) -> (i64, i64, i64, i64) {
    if v.is_null() {
        return (0, 0, 0, 0);
    }
    if let Some(n) = v.as_i64() {
        return (n, n, n, n);
    }
    if let Some(f) = v.as_f64() {
        let n = f as i64;
        return (n, n, n, n);
    }
    let parts: Vec<i64> = if let Some(s) = v.as_str() {
        s.split_whitespace().filter_map(|p| p.parse::<i64>().ok()).collect()
    } else if let Some(a) = v.as_array() {
        a.iter()
            .filter_map(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
            .collect()
    } else {
        return (0, 0, 0, 0);
    };
    match parts.len() {
        1 => {
            let n = parts[0];
            (n, n, n, n)
        }
        2 => (parts[0], parts[1], parts[0], parts[1]),
        n if n >= 4 => (parts[0], parts[1], parts[2], parts[3]),
        _ => (0, 0, 0, 0),
    }
}

/// True when a node draws nothing, so it takes no space (CSS `display:
/// none`): a static `visible: false`, or a dynamic `visible: <expr>` /
/// `bind.visible` that evaluates false in the node's scope (reference
/// `_hidden`). A bound-hidden child that kept its width over-subscribed its
/// row (the Layers rename field squeezed the indent, flask STATUS §617).
fn hidden(n: &Value, ctx: &Value) -> bool {
    let v = n.get("visible");
    if v.map_or(false, |v| v.as_bool() == Some(false)) {
        return true;
    }
    let bound = n.get("bind").and_then(|b| b.get("visible"));
    [v, bound]
        .into_iter()
        .flatten()
        .filter_map(|e| e.as_str())
        .any(|e| !super::expr::eval(e, ctx).to_bool())
}

/// True for a `disclosure` whose `bind.collapsed` is true in its scope: its
/// children are not drawn and take no space (reference `_folded`). One that
/// says nothing is open.
pub(crate) fn folded(n: &Value, ctx: &Value) -> bool {
    if node_type(n) != "disclosure" {
        return false;
    }
    match n.get("bind").and_then(|b| b.get("collapsed")) {
        Some(Value::String(e)) => super::expr::eval(e, ctx).to_bool(),
        said => said == Some(&Value::Bool(true)),
    }
}

fn visible_children<'a>(n: &'a Value, ctx: &Value) -> Vec<(i64, &'a Value)> {
    let mut out = vec![];
    if folded(n, ctx) {
        return out;
    }
    if let Some(ch) = n.get("children").and_then(|v| v.as_array()) {
        for (i, c) in ch.iter().enumerate() {
            if !c.is_object() || hidden(c, ctx) {
                continue;
            }
            out.push((i as i64, c));
        }
    }
    out
}

fn col_span(n: &Value) -> i64 {
    // Mirror Python `int(c.get("col") or 1)`: 0 / null both become 1.
    let raw = n
        .get("col")
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(0);
    if raw != 0 {
        raw
    } else {
        1
    }
}

/// Vertical/horizontal flex weight: `style.flex` (int), with an implicit
/// weight of 1 for a `spacer` that declares neither a flex nor a width (the
/// Layers indent is `width: depth * 16` and must not grow on a short row).
fn flex(n: &Value) -> i64 {
    let w = style_i(n, "flex").unwrap_or(0);
    if w == 0 && node_type(n) == "spacer" && style(n).get("width").is_none() {
        1
    } else {
        w
    }
}

/// A leaf's width: its declared `size` (B.9), else its kind's, then a
/// declared `width`, then floored by `min_width`. Its height is
/// [`leaf_h`]'s, at the width the caller settles.
fn leaf_size(n: &Value, avail_w: i64, ctx: &Value) -> i64 {
    let t = node_type(n);
    let st = style(n);
    // B.9: a declared size is the leaf's width and height.
    let size = size_i(n, ctx);
    let mut w = if let Some(sz) = size {
        sz
    } else if is_fill(t) {
        if avail_w > 0 {
            avail_w
        } else {
            kind_fallback_w(t)
        }
    } else {
        match t {
            "text" => text_w(n, "content", ctx),
            "button" => button_label_w(n, ctx) + 16,
            "checkbox" | "toggle" | "radio" => 16 + 4 + text_w(n, "label", ctx),
            "radio_group" => radio_group_w(n, ctx),
            "reference_point_widget" => 28, // the web's repeat(3, 8px), gap 2px
            "icon_button_group" => {
                let k = n.get("options").and_then(Value::as_array).map_or(0, |o| o.len() as i64);
                24 * k + 4 * (k - 1).max(0)
            }
            "color_swatch" => 16,
            "icon_button" => 24,
            "icon" => 20,
            _ => 0,
        }
    };
    if let Some(x) = resolve_dim(&dim(st.get("width"), ctx), avail_w) {
        w = x;
    }
    if let Some(m) = resolve_dim(&dim(st.get("min_width"), ctx), avail_w) {
        w = w.max(m);
    }
    w
}

/// A leaf's height at its FINAL width `w` (row 62, STATUS-flask §703; the
/// reference's `_leaf_h`): a declared `height` (or B.9's `size`) is the
/// height; else an `aspect_ratio` (width / height) gives `w / r`, rounded half
/// away from zero; else the kind's height. Then `min_height` floors it (B.6
/// for a leaf, `min_width`'s twin).
fn leaf_h(n: &Value, w: i64, ctx: &Value) -> i64 {
    let st = style(n);
    let h = resolve_dim(&dim(st.get("height"), ctx), 0)
        .or_else(|| size_i(n, ctx))
        .unwrap_or_else(|| match aspect_ratio(n) {
            Some(r) => (w as f64 / r).round() as i64,
            None => kind_height(node_type(n)),
        });
    // The declared height is the picture's place; its two buttons stand under it.
    let h = if node_type(n) == "page_preview" { h + 28 } else { h };
    match resolve_dim(&dim(st.get("min_height"), ctx), 0) {
        Some(floor) => h.max(floor),
        None => h,
    }
}

/// Row 62: a leaf's `style.aspect_ratio` (width / height), a positive number;
/// else `None`. A bool is not a number here (serde agrees).
fn aspect_ratio(n: &Value) -> Option<f64> {
    style(n).get("aspect_ratio").and_then(Value::as_f64).filter(|r| *r > 0.0)
}

/// B.9: a tile's `size` by its name, in points, read in the node's scope as a
/// bound text is; `None` when it declares none that is known. The one reader:
/// the plan's, and the web's tile and swatch. The two list views are drawn as
/// thumbnails until their rows are (GRADIENT.md).
pub fn named_size(n: &Value, ctx: &Value) -> Option<i64> {
    let raw = n.get("size").and_then(Value::as_str)?;
    let name = if raw.contains("{{") { eval_text(raw, ctx) } else { raw.to_string() };
    match name.as_str() {
        "small" | "small_list" => Some(16),
        "medium" => Some(32),
        "large" | "large_list" => Some(64),
        _ => None,
    }
}

/// B.9: a tile's [`named_size`]; else a leaf's `style.size` (a number),
/// truncated; else `None`.
fn size_i(n: &Value, ctx: &Value) -> Option<i64> {
    named_size(n, ctx).or_else(|| style(n).get("size").and_then(Value::as_f64).map(|f| f as i64))
}

/// B.8: a child's `style.position` as integer `(x, y)` when it is two numbers;
/// else `None`, and the child stays in its parent's flow.
fn position_i(n: &Value) -> Option<(i64, i64)> {
    let pos = style(n).get("position")?;
    let x = pos.get("x").and_then(Value::as_f64)?;
    let y = pos.get("y").and_then(Value::as_f64)?;
    Some((x as i64, y as i64))
}

/// `(flow, positioned)`: B.8 takes a positioned child out of the flow.
#[allow(clippy::type_complexity)]
fn split_positioned<'a>(children: Vec<(i64, &'a Value)>) -> (Vec<(i64, &'a Value)>, Vec<(i64, &'a Value)>) {
    children.into_iter().partition(|&(_, c)| position_i(c).is_none())
}

/// B.8: each positioned child at its own point, measured at the width to the
/// parent's right edge. Returns its items and the lowest bottom.
fn positioned(placed: &[(i64, &Value)], path: &[i64], inner_w: i64, ctx: &Scope) -> (Vec<MItem>, i64) {
    let mut items = vec![];
    let mut bottom = 0i64;
    for &(i, c) in placed {
        let (x, y) = position_i(c).expect("split_positioned keeps only positioned children");
        let mut p = path.to_vec();
        p.push(i);
        let (_cw, ch, cit) = measure(c, &p, (inner_w - x).max(0), 0, ctx);
        for mut it in cit {
            it.x += x;
            it.y += y;
            items.push(it);
        }
        bottom = bottom.max(y + ch);
    }
    (items, bottom)
}

/// Group `(i, node)` children into Bootstrap-12 rows by their `col` span.
fn grid_lines<'a>(children: &[(i64, &'a Value)]) -> Vec<Vec<(i64, &'a Value, i64)>> {
    let mut lines: Vec<Vec<(i64, &Value, i64)>> = vec![];
    let mut cur: Vec<(i64, &Value, i64)> = vec![];
    let mut cur_span = 0i64;
    for &(i, c) in children {
        let span = col_span(c);
        if !cur.is_empty() && cur_span + span > 12 {
            lines.push(std::mem::take(&mut cur));
            cur_span = 0;
        }
        cur.push((i, c, span));
        cur_span += span;
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Min-content width a node wants, ignoring the width available to it.
///
/// A leaf reports its own intrinsic width; a container reports its declared
/// `style.width` when it has one (B.5), else the width its content needs (row = sum of children + gaps, column = widest child, grid =
/// widest 12-col line). Used so a row can grow cells / columns to fit nested
/// content and shrink-to-fit deterministically when over-subscribed, instead of
/// letting a wide label or input overrun its neighbour.
fn natural_w(n: &Value, ctx: &Value) -> i64 {
    if !(is_container(n) || node_type(n) == "disclosure") {
        return leaf_size(n, -1, ctx);
    }
    let st = style(n);
    // B.5: a declared width is the container's natural width. A percentage has
    // nothing to resolve against here and is ignored, as a leaf's is.
    if let Some(declared) = resolve_dim(&dim(st.get("width"), ctx), -1) {
        return declared;
    }
    let (_pt, pr, _pb, pl) = parse_padding(st.get("padding").unwrap_or(&Value::Null));
    let gap = style_i(n, "gap").unwrap_or(0);
    if node_type(n) == "disclosure" {
        let kids = visible_children(n, ctx);
        let inner = kids.iter().map(|&(_, c)| natural_w(c, ctx)).max().unwrap_or(0);
        return inner + pl + pr;
    }
    let has_foreach = st_foreach(n).is_some() && n.get("do").map_or(false, |v| !v.is_null());
    if has_foreach {
        let template = n.get("do").unwrap_or(&Value::Null);
        return natural_w(template, ctx) + pl + pr;
    }
    let (kids, placed) = split_positioned(visible_children(n, ctx));
    // B.8: the natural width reaches the rightmost positioned child.
    let reach = placed
        .iter()
        .map(|&(_, c)| position_i(c).map_or(0, |(x, _)| x) + natural_w(c, ctx))
        .max()
        .unwrap_or(0);
    (flow_natural_w(n, &kids, gap, ctx) + pl + pr).max(reach + pl)
}

/// The natural width of a container's FLOW children (B.8: positioned children
/// are not in it), without padding.
fn flow_natural_w(n: &Value, kids: &[(i64, &Value)], gap: i64, ctx: &Value) -> i64 {
    let lay = resolved_layout(n);
    if lay == "row" && kids.iter().any(|&(_, c)| has_col(c)) {
        let mut best = 0i64;
        for line in grid_lines(kids) {
            let m = line.len() as i64;
            let line_w: i64 = line.iter().map(|&(_, c, _span)| natural_w(c, ctx)).sum::<i64>()
                + if m > 0 { gap * (m - 1) } else { 0 };
            best = best.max(line_w);
        }
        return best;
    }
    if lay == "row" {
        let nk = kids.len() as i64;
        return kids.iter().map(|&(_, c)| natural_w(c, ctx)).sum::<i64>()
            + if nk > 0 { gap * (nk - 1) } else { 0 };
    }
    kids.iter().map(|&(_, c)| natural_w(c, ctx)).max().unwrap_or(0)
}

/// A dialog's `n`, with room for each sentence of a column that is wider than
/// the column: a dialog is read, and the web breaks its sentences into lines.
/// A panel's words stay on their one line, as [`measure`] lays them.
pub(crate) fn with_room_for_sentences(n: &mut Value, avail_w: i64, ctx: &Value) {
    let (_, right, _, left) = parse_padding(style(n).get("padding").unwrap_or(&Value::Null));
    let column = is_container(n) && resolved_layout(n) == "column";
    let inner_w = resolve_dim(&dim(style(n).get("width"), ctx), avail_w).unwrap_or(avail_w).min(avail_w) - left - right;
    if let Some(content) = n.get_mut("content").filter(|c| c.is_object()) {
        with_room_for_sentences(content, avail_w, ctx);
    }
    if !column || inner_w <= 0 { return; }
    for child in n.get_mut("children").and_then(Value::as_array_mut).into_iter().flatten() {
        if node_type(child) != "text" {
            with_room_for_sentences(child, inner_w, ctx);
            continue;
        }
        let raw = child.get("content").and_then(Value::as_str).unwrap_or("");
        let size = style(child).get("font_size").and_then(Value::as_f64).unwrap_or(12.0);
        // A letter is a little over half as wide as it is high, and a line ends
        // at a word, so it holds less than its width.
        let words = eval_text(raw, ctx).chars().count() as f64 * size * 0.55;
        let lines = (words / (inner_w as f64 * 0.9)).ceil();
        if lines < 2.0 { continue; }
        let height = (lines * size * 1.4).ceil() as i64;
        if !child["style"].is_object() { child["style"] = serde_json::json!({}); }
        child["style"]["min_height"] = height.into();
    }
}

/// Returns (w, h, items) with item coords RELATIVE to this node's origin.
fn measure(
    n: &Value,
    path: &[i64],
    avail_w: i64,
    avail_h: i64,
    ctx: &Scope,
) -> (i64, i64, Vec<MItem>) {
    let st = style(n);
    let (pt, pr, pb, pl) = parse_padding(st.get("padding").unwrap_or(&Value::Null));
    let gap = node_gap(n);
    // B.5: a container's declared width is honoured as its height is (B.4),
    // clamped to the width it is given; its children are laid out in it.
    let mut avail_w = avail_w;
    if is_container(n) || node_type(n) == "disclosure" {
        if let Some(declared) = resolve_dim(&dim(st.get("width"), ctx), avail_w) {
            avail_w = if avail_w > 0 { declared.min(avail_w) } else { declared };
        }
    }
    let inner_w = avail_w - pl - pr;
    let inner_h = if avail_h > 0 { avail_h - pt - pb } else { 0 };

    if is_container(n) || node_type(n) == "disclosure" {
        let has_foreach = st_foreach(n).is_some() && n.get("do").map_or(false, |v| !v.is_null());
        let (ch_items, content_h) = if node_type(n) == "disclosure" {
            disclosure(n, path, inner_w, gap, ctx)
        } else if has_foreach {
            foreach(n, path, inner_w, gap, ctx)
        } else if node_type(n) == "grid" {
            grid_2d(&visible_children(n, ctx), path, inner_w, gap, grid_cols(n), ctx)
        } else {
            let (children, placed) = split_positioned(visible_children(n, ctx));
            let lay = resolved_layout(n);
            let (mut items, mut content_h) = if lay == "row" && children.iter().any(|&(_, c)| has_col(c)) {
                grid(&children, path, inner_w, gap, ctx)
            } else if lay == "row" {
                flow(&children, path, inner_w, gap, ctx, stretch_h(n, pt, pb, ctx))
            } else {
                column(&children, path, inner_w, gap, inner_h, ctx)
            };
            if !placed.is_empty() {
                let (p_items, p_bottom) = positioned(&placed, path, inner_w, ctx);
                content_h = content_h.max(p_bottom);
                // Pre-order in child-index order: each child's items are
                // contiguous and lead with the child's own path (a stable sort).
                items.extend(p_items);
                let depth = path.len();
                items.sort_by_key(|it| it.path[depth]);
            }
            (items, content_h)
        };
        let exp_h = resolve_dim(&dim(st.get("height"), ctx), 0);
        // Fill the width given; with no constraint (avail_w <= 0) report the
        // container's natural content width so a parent row can size it.
        let w = if avail_w > 0 { avail_w } else { natural_w(n, ctx) };
        let mut h = exp_h.unwrap_or(content_h + pt + pb);
        // B.6: a declared min_height floors the height, declared or content.
        if let Some(m) = resolve_dim(&dim(st.get("min_height"), ctx), 0) {
            h = h.max(m);
        }
        let mut items = vec![MItem {
            path: path.to_vec(),
            x: 0,
            y: 0,
            w,
            h,
            node: n.clone(),
            ctx: ctx.clone(),
        }];
        for mut it in ch_items {
            it.x += pl;
            it.y += pt;
            items.push(it);
        }
        (w, h, items)
    } else {
        let mut w = leaf_size(n, avail_w, ctx);
        // A leaf renders at its own width regardless of its slot; clamp it to
        // the width available so it cannot overrun a neighbour (text may clip).
        if avail_w > 0 && w > avail_w {
            w = avail_w;
        }
        let h = leaf_h(n, w, ctx);
        (
            w,
            h,
            vec![MItem {
                path: path.to_vec(),
                x: 0,
                y: 0,
                w,
                h,
                node: n.clone(),
                ctx: ctx.clone(),
            }],
        )
    }
}

/// The `foreach` spec object on a container, if present.
fn st_foreach(n: &Value) -> Option<&Value> {
    n.get("foreach").filter(|v| v.is_object())
}

fn column(
    children: &[(i64, &Value)],
    path: &[i64],
    inner_w: i64,
    gap: i64,
    avail_h: i64,
    ctx: &Scope,
) -> (Vec<MItem>, i64) {
    // Measure each child at its natural height (avail_h = 0).
    let mut measured: Vec<(&Value, i64, Vec<MItem>)> = vec![];
    for &(i, c) in children {
        let mut cp = path.to_vec();
        cp.push(i);
        let (_cw, ch, cit) = measure(c, &cp, inner_w, 0, ctx);
        measured.push((c, ch, cit));
    }
    let n = measured.len();
    let natural: i64 =
        measured.iter().map(|m| m.1).sum::<i64>() + if n > 0 { gap * (n as i64 - 1) } else { 0 };
    let mut extra = vec![0i64; n];
    if avail_h > 0 {
        let leftover = avail_h - natural;
        if leftover > 0 {
            let weights: Vec<i64> = measured.iter().map(|m| flex(m.0)).collect();
            let sumw: i64 = weights.iter().sum();
            if sumw > 0 {
                let mut base: Vec<i64> =
                    (0..n).map(|k| leftover * weights[k] / sumw).collect();
                let mut rem = leftover - base.iter().sum::<i64>();
                for k in 0..n {
                    if rem <= 0 {
                        break;
                    }
                    if weights[k] > 0 {
                        base[k] += 1;
                        rem -= 1;
                    }
                }
                extra = base;
            }
        }
    }
    let mut items = vec![];
    let mut cy = 0;
    for (k, (_c, ch, mut cit)) in measured.into_iter().enumerate() {
        let hk = ch + extra[k];
        for it in cit.iter_mut() {
            it.y += cy;
        }
        if extra[k] != 0 && !cit.is_empty() {
            cit[0].h = hk;
        }
        items.append(&mut cit);
        cy += hk + gap;
    }
    (items, if n > 0 { cy - gap } else { 0 })
}

/// A node's gap: `style.gap`, or (B.7) a 2-D grid's gap on the node itself,
/// the toolbar's form; truncated as the reference's `int()` does.
fn node_gap(n: &Value) -> i64 {
    style_i(n, "gap")
        .or_else(|| (node_type(n) == "grid").then(|| num_i(n.get("gap"))).flatten())
        .unwrap_or(0)
}

/// STATUS-flask 705 (1b), the reference's `_floor_w`: the least width a row
/// may shrink `n` to, as CSS `min-width` beats `flex-shrink`. A leaf's floor
/// is its declared `min_width` (a percentage has nothing to resolve against
/// and is ignored). A container's is its content's, as a flex item's
/// automatic minimum is: a row sums its cells' floors and gaps, any other
/// container takes its widest child's, both plus padding. A node with no
/// floor anywhere inside it has 0 and shrinks as before.
fn floor_w(n: &Value, ctx: &Value) -> i64 {
    if !(is_container(n) || node_type(n) == "disclosure") {
        return resolve_dim(&dim(style(n).get("min_width"), ctx), -1).filter(|f| *f > 0).unwrap_or(0);
    }
    if st_foreach(n).is_some() {
        return 0;
    }
    let (kids, _placed) = split_positioned(visible_children(n, ctx));
    let floors: Vec<i64> = kids.iter().map(|&(_, c)| floor_w(c, ctx)).collect();
    if floors.iter().all(|f| *f == 0) {
        return 0;
    }
    let (_pt, pr, _pb, pl) = parse_padding(style(n).get("padding").unwrap_or(&Value::Null));
    let inner = if node_type(n) != "disclosure"
        && resolved_layout(n) == "row"
        && !kids.iter().any(|&(_, c)| has_col(c))
    {
        floors.iter().sum::<i64>() + node_gap(n) * (kids.len() as i64 - 1)
    } else {
        floors.iter().copied().max().unwrap_or(0)
    };
    inner + pl + pr
}

/// STATUS-flask 705 (2), the reference's `_stretch_h`: a row's cross-axis
/// rule, CSS `align-items: stretch`. `None` when the row declares an
/// alignment other than `stretch`: its leaves are centred, as before.
/// Otherwise the height its heightless leaves take: its declared height less
/// its padding, or 0 for "its tallest child".
fn stretch_h(n: &Value, pt: i64, pb: i64, ctx: &Value) -> Option<i64> {
    match style(n).get("alignment") {
        None | Some(Value::Null) => {}
        Some(Value::String(a)) if a == "stretch" => {}
        Some(_) => return None,
    }
    let h = resolve_dim(&dim(style(n).get("height"), ctx), 0);
    Some(h.map_or(0, |h| (h - pt - pb).max(0)))
}

/// STATUS-flask 705 (2), the reference's `_stretches`: a leaf that declares
/// no `height`, `size` or `aspect_ratio`.
fn stretches(n: &Value, ctx: &Value) -> bool {
    if is_container(n) || node_type(n) == "disclosure" {
        return false;
    }
    resolve_dim(&dim(style(n).get("height"), ctx), 0).is_none()
        && size_i(n, ctx).is_none()
        && aspect_ratio(n).is_none()
}

/// STATUS-flask 705 (1b), the reference's `_shrink`: shrink `nat` to sum to
/// `avail`, each cell in proportion to its natural width but never below its
/// floor. A cell whose share would fall below its floor is frozen there and
/// the rest are re-shared, until none is; the rounding remainder then goes
/// one pixel at a time to the unfrozen cells in order (deterministic). When
/// the floors alone exceed `avail` they cannot all hold, and every cell
/// shrinks in proportion as it did before.
fn shrink(nat: &[i64], floors: &[i64], avail: i64) -> Vec<i64> {
    let n = nat.len();
    let mut floors: Vec<i64> = floors.iter().zip(nat).map(|(f, w)| (*f).min(*w)).collect();
    if floors.iter().sum::<i64>() > avail {
        floors = vec![0; n];
    }
    let mut widths = vec![0i64; n];
    let mut frozen = vec![false; n];
    loop {
        let free: Vec<usize> = (0..n).filter(|&k| !frozen[k]).collect();
        let space = avail - (0..n).filter(|&k| frozen[k]).map(|k| widths[k]).sum::<i64>();
        let total: i64 = free.iter().map(|&k| nat[k]).sum();
        let share = |k: usize| if total > 0 { nat[k] * space / total } else { 0 };
        let over: Vec<usize> = free.iter().copied().filter(|&k| share(k) < floors[k]).collect();
        if over.is_empty() {
            for &k in &free {
                widths[k] = share(k);
            }
            break;
        }
        for k in over {
            frozen[k] = true;
            widths[k] = floors[k];
        }
    }
    let mut rem = avail - widths.iter().sum::<i64>();
    let unfrozen: Vec<usize> = (0..n).filter(|&k| !frozen[k]).collect();
    let order: Vec<usize> = if unfrozen.is_empty() { (0..n).collect() } else { unfrozen };
    let mut j = 0usize;
    while rem > 0 && !order.is_empty() {
        widths[order[j]] += 1;
        rem -= 1;
        j = (j + 1) % order.len();
    }
    widths
}

fn flow(
    children: &[(i64, &Value)],
    path: &[i64],
    inner_w: i64,
    gap: i64,
    ctx: &Scope,
    stretch: Option<i64>,
) -> (Vec<MItem>, i64) {
    let n = children.len();
    let nat: Vec<i64> = children.iter().map(|&(_, c)| natural_w(c, ctx)).collect();
    let weights: Vec<i64> = children.iter().map(|&(_, c)| flex(c)).collect();
    let sumw: i64 = weights.iter().sum();
    let fixed: i64 =
        nat.iter().sum::<i64>() + if n > 0 { gap * (n as i64 - 1) } else { 0 };
    let mut widths: Vec<i64> = nat.clone();
    if inner_w > 0 && fixed > inner_w {
        // Over-subscribed: shrink every cell proportionally to fit the row,
        // never below a floor it declares (STATUS-flask 705 (1b)).
        let avail = inner_w - gap * (if n > 0 { n as i64 - 1 } else { 0 });
        let total: i64 = nat.iter().sum();
        if total > 0 && avail > 0 {
            let floors: Vec<i64> = children.iter().map(|&(_, c)| floor_w(c, ctx)).collect();
            widths = shrink(&nat, &floors, avail);
        }
    } else if inner_w > 0 && sumw > 0 {
        // Fits: distribute the leftover width to flex-weighted children.
        let leftover = inner_w - fixed;
        if leftover > 0 {
            let mut base: Vec<i64> = (0..n).map(|k| leftover * weights[k] / sumw).collect();
            let mut rem = leftover - base.iter().sum::<i64>();
            for k in 0..n {
                if rem <= 0 {
                    break;
                }
                if weights[k] > 0 {
                    base[k] += 1;
                    rem -= 1;
                }
            }
            widths = (0..n).map(|k| nat[k] + base[k]).collect();
        }
    }
    // Lay each child out at its final width; a leaf already clamps itself to the
    // width it is given (see `measure`), so nothing overruns the next cell.
    let mut placed: Vec<(Vec<MItem>, i64)> = vec![];
    let mut row_h = 0i64;
    for (k, &(i, c)) in children.iter().enumerate() {
        let mut cp = path.to_vec();
        cp.push(i);
        let (_cw, ch, mut cit) = measure(c, &cp, widths[k], 0, ctx);
        if !cit.is_empty() && cit[0].w > widths[k] {
            cit[0].w = widths[k];
        }
        placed.push((cit, ch));
        row_h = row_h.max(ch);
    }
    // STATUS-flask 705 (2), CSS's align-items: stretch. A heightless leaf
    // takes the row's inner height (its declared one, else its tallest
    // child), floored by the leaf's own min_height, and sits at the top.
    let stretched: Vec<bool> = children
        .iter()
        .enumerate()
        .map(|(k, &(_, c))| stretch.is_some() && !placed[k].0.is_empty() && stretches(c, ctx))
        .collect();
    if stretched.iter().any(|s| *s) {
        let line_h = match stretch {
            Some(h) if h > 0 => h,
            _ => row_h,
        };
        for (k, &(_, c)) in children.iter().enumerate() {
            if stretched[k] {
                let floor = resolve_dim(&dim(style(c).get("min_height"), ctx), 0);
                let sh = floor.map_or(line_h, |f| line_h.max(f));
                placed[k].0[0].h = sh;
                placed[k].1 = sh;
                row_h = row_h.max(sh);
            }
        }
    }
    let mut items = vec![];
    let mut cx = 0;
    for (k, (mut cit, ch)) in placed.into_iter().enumerate() {
        let dy = if stretched[k] { 0 } else { (row_h - ch) / 2 };
        for it in cit.iter_mut() {
            it.x += cx;
            it.y += dy;
        }
        items.append(&mut cit);
        cx += widths[k] + gap;
    }
    (items, row_h)
}

fn grid(
    children: &[(i64, &Value)],
    path: &[i64],
    inner_w: i64,
    gap: i64,
    ctx: &Scope,
) -> (Vec<MItem>, i64) {
    // Wrap into lines so each line's column span sums to <= 12.
    let lines = grid_lines(children);

    let mut items = vec![];
    let mut line_y = 0;
    for line in &lines {
        let n = line.len();
        // Each cell wants at least its Bootstrap-12 share, grown to fit its
        // content's intrinsic width: a leaf renders at its own width regardless
        // of how narrow its column is, so a wide label / icon must not overrun
        // its neighbour. Layout containers fill their cell, contributing no
        // intrinsic minimum (they shrink/grow with the cell).
        let desired: Vec<i64> = line
            .iter()
            .map(|&(_, c, span)| {
                let bw = (2 * inner_w * span + 12) / 24; // round-half-up, exact
                bw.max(natural_w(c, ctx))
            })
            .collect();
        let avail = inner_w - gap * (n as i64 - 1);
        let total: i64 = desired.iter().sum();
        let widths: Vec<i64> = if total <= avail || total <= 0 {
            desired
        } else if avail > 0 {
            // Over-subscribed row: shrink cells in proportion, never below a
            // floor a cell declares, as `flow` does (STATUS-jas row 68). With
            // no floor this is the proportional rule below, remainder order
            // included.
            let floors: Vec<i64> = line.iter().map(|&(_, c, _)| floor_w(c, ctx)).collect();
            shrink(&desired, &floors, avail)
        } else {
            // Over-subscribed row: shrink cells proportionally to fit, then hand
            // the rounding remainder out one pixel at a time (deterministic so
            // every app produces byte-identical rects).
            let mut widths: Vec<i64> = desired.iter().map(|&d| d * avail / total).collect();
            let mut rem = avail - widths.iter().sum::<i64>();
            let mut k = 0usize;
            while rem > 0 {
                widths[k] += 1;
                rem -= 1;
                k = (k + 1) % n;
            }
            widths
        };
        let mut cx = 0;
        let mut line_h = 0;
        let mut cells: Vec<(Vec<MItem>, i64, i64)> = vec![];
        for (idx, &(i, c, _span)) in line.iter().enumerate() {
            let cell_w = widths[idx];
            let mut cp = path.to_vec();
            cp.push(i);
            let (_cw, ch, mut cit) = measure(c, &cp, cell_w, 0, ctx);
            // Clamp the child to its cell so it cannot overrun the next column.
            if !cit.is_empty() && cit[0].w > cell_w {
                cit[0].w = cell_w;
            }
            cells.push((cit, ch, cx));
            if ch > line_h {
                line_h = ch;
            }
            cx += cell_w + gap;
        }
        for (mut cit, ch, cell_x) in cells {
            let dy = (line_h - ch) / 2;
            for it in cit.iter_mut() {
                it.x += cell_x;
                it.y += line_y + dy;
            }
            items.append(&mut cit);
        }
        line_y += line_h + gap;
    }
    (items, if !lines.is_empty() { line_y - gap } else { 0 })
}

/// Canonical disclosure header bar height (the widget draws the header; we emit
/// no separate rect for it).
pub(crate) const DISCLOSURE_HEADER_H: i64 = 24;

/// B.7: a 2-D `type: grid` -- `cols` columns, `gap` between cells. The
/// reference's `_grid2d`, line for line: cell width
/// `(inner_w - gap*(cols-1)) / cols`; the cell at column `c` starts at
/// `c * (cw + gap)`; a child's cell is its `grid: {row, col}`, else the next
/// cell in reading order after the previous child's; a row is as tall as its
/// tallest child; rows are `gap` apart.
fn grid_2d(
    children: &[(i64, &Value)],
    path: &[i64],
    inner_w: i64,
    gap: i64,
    cols: i64,
    ctx: &Scope,
) -> (Vec<MItem>, i64) {
    let cw = if inner_w > 0 { ((inner_w - gap * (cols - 1)).div_euclid(cols)).max(0) } else { 0 };
    let mut placed = vec![];
    let mut next = 0i64;
    for &(i, c) in children {
        let cell = c.get("grid").filter(|g| g.is_object()).and_then(|g| {
            Some((g.get("row")?.as_i64()?, g.get("col")?.as_i64()?))
        });
        let (r, k) = match cell {
            Some((r, k)) => (r, k.clamp(0, cols - 1)),
            None => (next.div_euclid(cols), next.rem_euclid(cols)),
        };
        next = r * cols + k + 1;
        placed.push((r, k, i, c));
    }
    let mut measured = vec![];
    for (r, k, i, c) in placed {
        let mut p = path.to_vec();
        p.push(i);
        let (_w, h, items) = measure(c, &p, cw, 0, ctx);
        measured.push((r, k, h, items));
    }
    let mut rows: Vec<i64> = measured.iter().map(|m| m.0).collect();
    rows.sort_unstable();
    rows.dedup();
    let mut row_y = std::collections::HashMap::new();
    let mut y = 0;
    for &r in &rows {
        row_y.insert(r, y);
        let h = measured.iter().filter(|m| m.0 == r).map(|m| m.2).max().unwrap_or(0);
        y += h + gap;
    }
    let content_h = if rows.is_empty() { 0 } else { y - gap };
    let mut out = vec![];
    for (r, k, _h, items) in measured {
        for mut it in items {
            it.x += k * (cw + gap);
            it.y += row_y[&r];
            out.push(it);
        }
    }
    (out, content_h)
}

/// A disclosure is a header bar (the bound label) + a body. The body (children,
/// column) is laid out below a fixed-height header; the header is drawn by the
/// widget itself (no separate rect). Folded, it is its header alone
/// ([`folded`]). The body's inner foreach (swatch / brush grids) expands
/// through the normal recursion.
fn disclosure(
    n: &Value,
    path: &[i64],
    inner_w: i64,
    gap: i64,
    ctx: &Scope,
) -> (Vec<MItem>, i64) {
    let children = visible_children(n, ctx);
    let (mut ch_items, body_h) = column(&children, path, inner_w, gap, 0, ctx);
    for it in ch_items.iter_mut() {
        it.y += DISCLOSURE_HEADER_H;
    }
    (ch_items, DISCLOSURE_HEADER_H + body_h)
}

/// Expand a foreach container's `do` template once per item of
/// `eval(foreach.source, ctx)`, laid out per the container's `layout`:
/// `column` (vertical stack, default), `row` (horizontal, single line), or
/// `wrap` (horizontal, wrapping at `inner_w`). Each item is bound as
/// `foreach.as` (plus `_index`) in a child scope.
///
/// Row/wrap items are measured at intrinsic width (avail = -1); `item_w` is the
/// subtree's actual extent (max of rect.x + rect.w over the item's produced
/// rects), and the item's own (root) rect width is corrected to that extent so
/// a container item carries its content width, not the unbounded sentinel.
fn foreach(
    n: &Value,
    path: &[i64],
    inner_w: i64,
    gap: i64,
    ctx: &Scope,
) -> (Vec<MItem>, i64) {
    let template = n.get("do").cloned().unwrap_or(Value::Null);
    // Dispatch on the raw `layout` field (not resolved_layout): default column.
    let lay = n.get("layout").and_then(|v| v.as_str()).unwrap_or("column");
    // The rows, bound by the ONE expansion the engine's path resolver also uses.
    let rows = crate::interpreter::foreach::row_scopes(n, ctx).unwrap_or_default();

    // Measure every expansion (column fills inner_w; row/wrap are intrinsic).
    let avail = if lay == "column" { inner_w } else { -1 };
    let mut measured: Vec<(i64, i64, Vec<MItem>)> = vec![]; // (item_w, item_h, items)
    for (i, child_ctx) in rows.into_iter().map(Scope::from).enumerate() {
        let mut cp = path.to_vec();
        cp.push(i as i64);
        let (mut w, h, mut cit) = measure(&template, &cp, avail, 0, &child_ctx);
        if lay != "column" {
            let iw = cit.iter().map(|it| it.x + it.w).max().unwrap_or(0);
            if !cit.is_empty() {
                cit[0].w = iw;
            }
            w = iw;
        }
        measured.push((w, h, cit));
    }

    let mut out: Vec<MItem> = vec![];
    if lay == "row" {
        let row_h = measured.iter().map(|m| m.1).max().unwrap_or(0);
        let mut cx = 0;
        for (w, h, mut cit) in measured {
            let dy = (row_h - h) / 2;
            for it in cit.iter_mut() {
                it.x += cx;
                it.y += dy;
            }
            out.append(&mut cit);
            cx += w + gap;
        }
        return (out, row_h);
    }
    if lay == "wrap" {
        let mut cx = 0;
        let mut line_y = 0;
        let mut line_h = 0;
        let empty = measured.is_empty();
        for (w, h, mut cit) in measured {
            if cx > 0 && cx + w > inner_w {
                line_y += line_h + gap;
                cx = 0;
                line_h = 0;
            }
            for it in cit.iter_mut() {
                it.x += cx;
                it.y += line_y;
            }
            out.append(&mut cit);
            cx += w + gap;
            line_h = line_h.max(h);
        }
        return (out, if empty { 0 } else { line_y + line_h });
    }
    // column
    let mut cy = 0;
    let empty = measured.is_empty();
    for (_w, h, mut cit) in measured {
        for it in cit.iter_mut() {
            it.y += cy;
        }
        out.append(&mut cit);
        cy += h + gap;
    }
    (out, if empty { 0 } else { cy - gap })
}

/// PATH_B_DESIGN B.5, the reference's synthetic arms
/// (`test_panel_layout_container_width.py`), one for one: the shipped panels
/// the corpus replays never clamp, take a percentage, or size a container in a
/// row, so only these witness those shapes here.
#[cfg(test)]
mod container_width_tests {
    use super::layout_panel;
    use serde_json::{json, Value};

    /// (x, w, h) of the rect at `path`, laid out at width 200.
    fn rect(content: Value, path: Value) -> (i64, i64, i64) {
        let rects = layout_panel(&json!({"content": content}), 200, 0, &json!({}));
        let r = rects.as_array().unwrap().iter().find(|r| r["path"] == path)
            .unwrap_or_else(|| panic!("no rect at {path}: {rects}"));
        let n = |k: &str| r["rect"][k].as_i64().unwrap();
        (n("x"), n("w"), n("h"))
    }

    fn col(child: Value) -> Value {
        json!({"type": "container", "children": [child]})
    }

    fn boxed(style: Value) -> Value {
        json!({"type": "container", "style": style, "children": [{"type": "separator"}]})
    }

    #[test]
    fn a_containers_declared_width_is_honoured_row_for_row_with_the_reference() {
        let plain = json!({"type": "container", "children": [{"type": "separator"}]});
        assert_eq!(rect(col(plain), json!([0])).1, 200, "the control: no width fills");
        assert_eq!(rect(col(boxed(json!({"width": 40}))), json!([0])).1, 40);
        assert_eq!(rect(col(boxed(json!({"width": 40, "padding": 4}))), json!([0, 0])).1, 32,
                   "children are laid out in the declared width");
        assert_eq!(rect(col(boxed(json!({"width": 500}))), json!([0])).1, 200, "clamped");
        assert_eq!(rect(col(boxed(json!({"width": "25%"}))), json!([0])).1, 50);
        assert_eq!(rect(col(boxed(json!({"width": "auto"}))), json!([0])).1, 200, "unreadable is ignored");
        let row = json!({"type": "container", "layout": "row",
                         "children": [boxed(json!({"width": 30})), {"type": "text", "content": "ab"}]});
        assert_eq!(rect(row.clone(), json!([0])).1, 30);
        assert_eq!(rect(row, json!([1])).0, 30, "the next cell starts after the declared width");
        let r = rect(col(boxed(json!({"width": 40, "height": 24}))), json!([0]));
        assert_eq!((r.1, r.2), (40, 24), "the height rule is unchanged");
    }
}

/// Row 648, the reference's `test_panel_layout_height_template.py` row for row: a
/// `height` and a `min_height` may be a template wherever they are read, as a
/// `width` may, so a tile's size can follow its menu.
#[cfg(test)]
mod height_template_tests {
    use super::*;
    use serde_json::json;

    const T: &str = "{{if panel.big then 32 else 16}}";

    fn h(child: Value, path: Value) -> i64 {
        let panel = json!({"content": {"type": "container", "layout": "column", "style": {"alignment": "stretch"}, "children": [child]}});
        let rects = serde_json::to_value(layout_panel(&panel, 100, 0, &json!({"panel": {"big": true, "h": 32}}))).unwrap();
        rects.as_array().unwrap().iter().find(|r| r["path"] == path).expect("the node")["rect"]["h"].as_i64().unwrap()
    }
    fn leaf(style: Value) -> Value { json!({"type": "brush_preview", "style": style}) }
    fn boxed(style: Value) -> Value {
        json!({"type": "container", "style": style, "children": [leaf(json!({"width": 10, "height": 4}))]})
    }
    fn row(style: Value, kids: Value) -> Value {
        json!({"type": "container", "layout": "row", "style": style, "children": kids})
    }

    #[test]
    fn a_height_may_be_a_template() {
        assert_eq!(h(leaf(json!({"height": T})), json!([0])), 32);
        assert_eq!(h(leaf(json!({"height": "{{panel.h / 2}}"})), json!([0])), 16);
        assert_eq!(h(leaf(json!({"height": 4, "min_height": T})), json!([0])), 32);
        assert_eq!(h(boxed(json!({"height": T})), json!([0])), 32);
        assert_eq!(h(boxed(json!({"min_height": T})), json!([0])), 32);
        assert_eq!(h(boxed(json!({"height": "{{panel.none}}"})), json!([0])), 4, "no number is no declaration");
    }

    #[test]
    fn a_row_and_its_stretched_leaves_read_one_too() {
        assert_eq!(h(row(json!({"height": T}), json!([leaf(json!({"width": 10}))])), json!([0, 0])), 32);
        assert_eq!(h(row(json!({"height": 60}), json!([leaf(json!({"width": 10, "height": T}))])), json!([0, 0])), 32);
        assert_eq!(h(row(json!({}), json!([leaf(json!({"width": 10, "min_height": T})), leaf(json!({"width": 10, "height": 20}))])),
                     json!([0, 0])), 32);
        // In a row that says its own height the floor is all that holds the leaf up.
        assert_eq!(h(row(json!({"height": 20}), json!([leaf(json!({"width": 10, "min_height": T}))])), json!([0, 0])), 32);
    }
}

/// PATH_B_DESIGN B.6, the reference's synthetic arms
/// (`test_panel_layout_container_min_height.py`), one for one: a container's
/// `style.min_height` floors its height, declared or content. The shipped case
/// (Color's fill/stroke container) is pinned by the `panel_layout.json` golden.
#[cfg(test)]
mod container_min_height_tests {
    use super::layout_panel;
    use serde_json::{json, Value};

    /// (y, h) of the rect at `path`, laid out at width 200.
    fn yh(content: Value, path: Value) -> (i64, i64) {
        let rects = layout_panel(&json!({"content": content}), 200, 0, &json!({}));
        let r = rects.as_array().unwrap().iter().find(|r| r["path"] == path)
            .unwrap_or_else(|| panic!("no rect at {path}: {rects}"));
        (r["rect"]["y"].as_i64().unwrap(), r["rect"]["h"].as_i64().unwrap())
    }

    fn boxed(style: Value) -> Value {
        json!({"type": "container", "style": style, "children": [{"type": "text", "content": "x"}]})
    }

    fn col(children: Value) -> Value {
        json!({"type": "container", "style": {"gap": 0}, "children": children})
    }

    #[test]
    fn a_containers_min_height_floors_its_height_row_for_row_with_the_reference() {
        let content_h = yh(col(json!([boxed(json!({}))])), json!([0])).1;
        assert!(content_h > 0, "the control");
        assert!(60 > content_h);
        assert_eq!(yh(col(json!([boxed(json!({"min_height": 60}))])), json!([0])).1, 60);
        assert_eq!(yh(col(json!([boxed(json!({"min_height": 1}))])), json!([0])).1, content_h,
                   "a floor, never a size");
        assert_eq!(yh(col(json!([boxed(json!({"height": 59.52, "min_height": 60}))])), json!([0])).1, 60,
                   "the shipped shape: a truncated 59 is floored to 60");
        assert_eq!(yh(col(json!([boxed(json!({"height": 80, "min_height": 60}))])), json!([0])).1, 80);
        let (y0, _) = yh(col(json!([boxed(json!({"min_height": 60})), boxed(json!({}))])), json!([0]));
        let (y1, _) = yh(col(json!([boxed(json!({"min_height": 60})), boxed(json!({}))])), json!([1]));
        assert_eq!(y1, y0 + 60, "the next sibling starts below the floor");
        for v in ["50%", "auto"] {
            assert_eq!(yh(col(json!([boxed(json!({"min_height": v}))])), json!([0])).1, content_h, "{v}");
        }
    }
}

/// PATH_B_DESIGN B.7, the reference's synthetic arms
/// (`test_panel_layout_grid.py`), one for one: the 2-D `type: grid` (`cols`,
/// `gap`, a `grid: {row, col}` per child). The toolbar's tool grid is the
/// shipped case; its golden lands with the Swift port.
#[cfg(test)]
mod grid_2d_tests {
    use super::layout_panel;
    use serde_json::{json, Value};

    fn rects(content: Value, avail_w: i64) -> std::collections::HashMap<Vec<i64>, (i64, i64, i64, i64)> {
        let out = layout_panel(&json!({"content": content}), avail_w, 0, &json!({}));
        out.as_array().unwrap().iter().map(|r| {
            let p: Vec<i64> = r["path"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            let n = |k: &str| r["rect"][k].as_i64().unwrap();
            (p, (n("x"), n("y"), n("w"), n("h")))
        }).collect()
    }

    fn btn(cell: Option<(i64, i64)>) -> Value {
        let mut b = json!({"type": "icon_button", "icon": "x"});
        if let Some((row, col)) = cell {
            b["grid"] = json!({"row": row, "col": col});
        }
        b
    }

    fn grid(children: Vec<Value>, style: Option<Value>) -> Value {
        let mut g = json!({"type": "grid", "cols": 2, "gap": 2, "children": children});
        if let Some(s) = style {
            g["style"] = s;
        }
        g
    }

    #[test]
    fn a_grids_children_are_laid_out() {
        let r = rects(grid(vec![btn(Some((0, 0))), btn(Some((0, 1)))], None), 72);
        assert!(r.contains_key(&vec![0]) && r.contains_key(&vec![1]), "{r:?}");
    }

    #[test]
    fn cells_are_columns_of_the_inner_width_gap_apart() {
        let r = rects(grid(vec![btn(Some((0, 0))), btn(Some((0, 1)))], None), 72);
        assert_eq!((r[&vec![0]].0, r[&vec![1]].0), (0, 37));
        assert_eq!((r[&vec![0]].1, r[&vec![1]].1), (0, 0));
    }

    #[test]
    fn a_fixed_size_leaf_keeps_its_size_in_its_cell() {
        let r = rects(grid(vec![btn(Some((0, 0)))], None), 72);
        assert_eq!((r[&vec![0]].2, r[&vec![0]].3), (24, 24));
    }

    #[test]
    fn rows_are_the_tallest_child_tall_and_gap_apart() {
        let tall = json!({"type": "icon_button", "icon": "x", "style": {"height": 30}, "grid": {"row": 0, "col": 1}});
        let r = rects(grid(vec![btn(Some((0, 0))), tall, btn(Some((1, 0)))], None), 72);
        assert_eq!(r[&vec![2]].1, 30 + 2);
    }

    #[test]
    fn a_child_without_a_cell_takes_the_next_in_reading_order() {
        let r = rects(grid(vec![btn(None), btn(None), btn(None)], None), 72);
        assert_eq!((r[&vec![0]].0, r[&vec![0]].1), (0, 0));
        assert_eq!((r[&vec![1]].0, r[&vec![1]].1), (37, 0));
        assert_eq!((r[&vec![2]].0, r[&vec![2]].1), (0, 24 + 2));
    }

    #[test]
    fn the_grid_is_as_tall_as_its_rows_plus_padding() {
        let r = rects(grid(vec![btn(Some((0, 0))), btn(Some((1, 1)))], Some(json!({"padding": 4}))), 72);
        assert_eq!(r[&vec![]].3, 24 + 2 + 24 + 8);
        assert_eq!(r[&vec![1]].0, 4 + (64 - 2) / 2 + 2);
    }

    #[test]
    fn a_hidden_child_takes_no_cell() {
        let hidden = json!({"type": "icon_button", "icon": "x", "visible": false});
        let r = rects(grid(vec![hidden, btn(None)], None), 72);
        assert!(r.contains_key(&vec![1]) && !r.contains_key(&vec![0]));
        assert_eq!((r[&vec![1]].0, r[&vec![1]].1), (0, 0));
    }

    #[test]
    fn a_row_number_no_child_uses_takes_no_space() {
        let r = rects(grid(vec![btn(Some((0, 0))), btn(Some((2, 0)))], None), 72);
        assert_eq!(r[&vec![1]].1, 24 + 2);
    }

    #[test]
    fn a_float_cell_falls_back_to_reading_order() {
        let floaty = json!({"type": "icon_button", "icon": "x", "grid": {"row": 1.0, "col": 1.0}});
        let r = rects(grid(vec![btn(Some((0, 0))), floaty], None), 72);
        assert_eq!((r[&vec![1]].0, r[&vec![1]].1), (37, 0));
    }
}

/// PATH_B_DESIGN B.8 (a child's `style.position`) and B.9 (a leaf's
/// `style.size`): the reference's synthetic arms
/// (`workspace_interpreter/tests/test_panel_layout_position.py`), one for one.
#[cfg(test)]
mod position_and_size_tests {
    use super::layout_panel;
    use serde_json::{json, Value};
    use std::collections::HashMap;

    fn rects(content: Value, avail_w: i64) -> HashMap<Vec<i64>, (i64, i64, i64, i64)> {
        let out = layout_panel(&json!({"content": content}), avail_w, 0, &json!({}));
        out.as_array().unwrap().iter().map(|r| {
            let p: Vec<i64> = r["path"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            let q = &r["rect"];
            (p, (q["x"].as_i64().unwrap(), q["y"].as_i64().unwrap(), q["w"].as_i64().unwrap(), q["h"].as_i64().unwrap()))
        }).collect()
    }

    fn btn(style: Value) -> Value {
        json!({"type": "icon_button", "style": style})
    }

    fn at(x: Value, y: Value, mut node: Value) -> Value {
        let st = node.as_object_mut().unwrap().entry("style").or_insert(json!({}));
        st["position"] = json!({"x": x, "y": y});
        node
    }

    fn col(children: Value) -> Value {
        json!({"type": "container", "children": children})
    }

    #[test]
    fn a_leaf_without_a_size_keeps_its_kind_size() {
        let r = rects(col(json!([btn(json!({}))])), 200);
        assert_eq!((r[&vec![0]].2, r[&vec![0]].3), (24, 24));
    }

    #[test]
    fn a_leafs_size_is_its_width_and_height() {
        let r = rects(col(json!([btn(json!({"size": 14.4}))])), 200);
        assert_eq!((r[&vec![0]].2, r[&vec![0]].3), (14, 14));
    }

    #[test]
    fn a_declared_width_and_height_still_apply_after_size() {
        let r = rects(col(json!([btn(json!({"size": 14, "width": 30, "height": 9}))])), 200);
        assert_eq!((r[&vec![0]].2, r[&vec![0]].3), (30, 9));
    }

    /// The one tile's `(w, h)` in a container, in `ctx`.
    fn tile_rect(node: Value, ctx: Value) -> (i64, i64) {
        let out = layout_panel(&json!({"content": col(json!([node]))}), 200, 0, &ctx);
        let r = out.as_array().unwrap().iter().find(|r| r["path"] == json!([0])).unwrap()["rect"].clone();
        (r["w"].as_i64().unwrap(), r["h"].as_i64().unwrap())
    }

    fn tile(kind: &str, size: Value, style: Value) -> Value {
        json!({"type": kind, "size": size, "style": style})
    }

    #[test]
    fn a_named_size_is_a_tiles_width_and_height() {
        for kind in ["gradient_tile", "color_swatch"] {
            for (name, px) in [("small", 16), ("medium", 32), ("large", 64), ("small_list", 16), ("large_list", 64)] {
                assert_eq!(tile_rect(tile(kind, json!(name), json!({})), json!({})), (px, px), "{kind} {name}");
            }
        }
    }

    #[test]
    fn a_named_size_is_read_in_the_tiles_own_scope() {
        for (name, px) in [("small", 16), ("medium", 32), ("large", 64)] {
            let node = tile("gradient_tile", json!("{{panel.thumbnail_size}}"), json!({}));
            assert_eq!(tile_rect(node, json!({"panel": {"thumbnail_size": name}})), (px, px), "{name}");
        }
    }

    #[test]
    fn a_size_nobody_names_is_no_size() {
        for size in [json!("huge"), json!(""), json!("{{panel.thumbnail_size}}"), json!(40), Value::Null] {
            assert_eq!(tile_rect(tile("color_swatch", size.clone(), json!({})), json!({})), (16, 16), "{size}");
            assert_eq!(tile_rect(tile("gradient_tile", size.clone(), json!({})), json!({})), (200, 24), "{size}");
        }
    }

    #[test]
    fn a_named_size_goes_before_the_styles_and_a_width_after_it() {
        let t = |size: &str, style: Value| tile_rect(tile("color_swatch", json!(size), style), json!({}));
        assert_eq!(t("medium", json!({"size": 20})), (32, 32));
        assert_eq!(t("huge", json!({"size": 20})), (20, 20));
        assert_eq!(t("medium", json!({"width": 50, "height": 9})), (50, 9));
    }

    #[test]
    fn tiles_wrap_by_their_named_size() {
        let out = layout_panel(&json!({"content": {"type": "container", "layout": "wrap", "style": {"gap": 2},
                                                   "foreach": {"source": "data.tiles", "as": "g"},
                                                   "do": tile("gradient_tile", json!("{{panel.thumbnail_size}}"), json!({}))}}),
                               200, 0, &json!({"panel": {"thumbnail_size": "large"}, "data": {"tiles": [{}, {}, {}, {}]}}));
        let at = |i: i64| {
            let r = out.as_array().unwrap().iter().find(|r| r["path"] == json!([i])).unwrap()["rect"].clone();
            (r["x"].as_i64().unwrap(), r["y"].as_i64().unwrap())
        };
        assert_eq!([at(0), at(1), at(2), at(3)], [(0, 0), (66, 0), (132, 0), (0, 66)]);
    }

    /// ROW 62 (STATUS-flask §703), the reference's
    /// `test_panel_layout_leaf_min_height.py` row for row: a leaf's height is
    /// its declared `height` (or `size`); else `w / aspect_ratio` from its
    /// FINAL width, rounded half away from zero; else its kind's; then its
    /// `min_height` floors it.
    #[test]
    fn a_leafs_min_height_and_aspect_ratio_set_its_height() {
        let h = |style: Value, avail: i64| {
            let r = rects(col(json!([{"type": "color_gradient", "style": style}])), avail);
            (r[&vec![0]].2, r[&vec![0]].3)
        };
        assert_eq!(h(json!({}), 400).1, 20, "CONTROL: the kind's height");
        assert_eq!(h(json!({"min_height": 100}), 400).1, 100, "min_height floors the kind's height");
        assert_eq!(h(json!({"height": 50, "min_height": 60}), 400).1, 60, "and a declared height");
        assert_eq!(h(json!({"height": 80, "min_height": 60}), 400).1, 80, "never lowering it");
        assert_eq!(h(json!({"width": 120, "aspect_ratio": 2}), 400).1, 60, "aspect sets an undeclared height");
        assert_eq!(h(json!({"min_width": 180, "aspect_ratio": 1}), 400), (180, 180), "the picker's field");
        assert_eq!(h(json!({"width": 181, "aspect_ratio": 2}), 400).1, 91, "90.5 rounds half away");
        assert_eq!(h(json!({"width": 120, "aspect_ratio": 2, "height": 40}), 400).1, 40, "a declared height wins");
        assert_eq!(h(json!({"width": 100, "aspect_ratio": 2, "min_height": 60}), 400).1, 60, "min_height floors aspect");
        assert_eq!(h(json!({"min_width": 180, "aspect_ratio": 1}), 150), (150, 150), "the width after the clamp");
        for bad in [json!(0), json!(-1), json!("1"), json!(true)] {
            assert_eq!(h(json!({"width": 120, "aspect_ratio": bad.clone()}), 400).1, 20, "{bad} is ignored");
        }
    }

    #[test]
    fn a_size_moves_a_flow_rows_next_cell() {
        let r = rects(json!({"type": "row", "style": {"gap": 2},
                             "children": [btn(json!({"size": 11.52})), btn(json!({"size": 11.52}))]}), 200);
        assert_eq!(r[&vec![1]].0, 11 + 2);
    }

    #[test]
    fn a_positioned_child_is_placed_at_its_point_inside_the_padding() {
        let r = rects(json!({"type": "container", "style": {"padding": 5},
                             "children": [at(json!(4.32), json!(15.84), btn(json!({"size": 10})))]}), 200);
        assert_eq!((r[&vec![0]].0, r[&vec![0]].1), (5 + 4, 5 + 15));
    }

    #[test]
    fn a_positioned_child_takes_no_space_in_a_column() {
        let r = rects(json!({"type": "container", "style": {"gap": 3},
                             "children": [at(json!(0), json!(30), btn(json!({"size": 10}))), btn(json!({"size": 10}))]}), 200);
        assert_eq!(r[&vec![1]].1, 0);
    }

    #[test]
    fn a_positioned_child_takes_no_space_in_a_row() {
        let r = rects(json!({"type": "row", "style": {"gap": 3},
                             "children": [at(json!(50), json!(0), btn(json!({"size": 10}))), btn(json!({"size": 10}))]}), 200);
        assert_eq!(r[&vec![1]].0, 0);
    }

    #[test]
    fn positioned_children_may_overlap_each_other() {
        let r = rects(col(json!([at(json!(4), json!(4), btn(json!({"size": 26}))),
                                 at(json!(15), json!(15), btn(json!({"size": 26})))])), 200);
        assert_eq!((r[&vec![0]].0, r[&vec![1]].0, r[&vec![0]].1, r[&vec![1]].1), (4, 15, 4, 15));
    }

    #[test]
    fn the_parents_height_reaches_its_lowest_positioned_child() {
        let r = rects(col(json!([
            col(json!([btn(json!({"size": 10})), at(json!(0), json!(40), btn(json!({"size": 12})))])),
            btn(json!({"size": 10})),
        ])), 200);
        assert_eq!(r[&vec![0]].3, 40 + 12);
        assert_eq!(r[&vec![1]].1, 40 + 12, "the next row starts after the positioned child");
    }

    #[test]
    fn a_declared_height_still_decides() {
        let r = rects(col(json!([{"type": "container", "style": {"height": 20},
                                  "children": [at(json!(0), json!(40), btn(json!({"size": 12})))]}])), 200);
        assert_eq!(r[&vec![0]].3, 20);
    }

    #[test]
    fn a_positioned_fill_leaf_reaches_the_parents_right_edge() {
        let r = rects(col(json!([at(json!(30), json!(0), json!({"type": "separator"}))])), 100);
        assert_eq!((r[&vec![0]].0, r[&vec![0]].2), (30, 70));
    }

    #[test]
    fn a_rows_natural_width_reaches_its_rightmost_positioned_child() {
        let inner = col(json!([at(json!(30), json!(0), btn(json!({"size": 10})))]));
        let r = rects(json!({"type": "row", "children": [inner, btn(json!({"size": 10}))]}), 400);
        assert!(r[&vec![1]].0 >= 30 + 10, "{r:?}");
    }

    #[test]
    fn output_is_pre_order_in_child_index_order() {
        let out = layout_panel(&json!({"content": col(json!([
            btn(json!({"size": 10})),
            at(json!(0), json!(40), json!({"type": "row", "children": [btn(json!({"size": 5}))]})),
            btn(json!({"size": 10})),
        ]))}), 200, 0, &json!({}));
        let paths: Vec<Value> = out.as_array().unwrap().iter().map(|r| r["path"].clone()).collect();
        assert_eq!(paths, vec![json!([]), json!([0]), json!([1]), json!([1, 0]), json!([2])]);
    }

    #[test]
    fn a_position_that_is_not_two_numbers_is_not_honoured() {
        let r = rects(col(json!([btn(json!({"size": 10})), at(json!("50%"), json!(7), btn(json!({"size": 10})))])), 200);
        assert_eq!(r[&vec![1]].1, 10, "laid out in the flow, after its sibling");
    }
}

/// The two radio kinds have a width, as the reference's
/// `test_panel_layout_radio_width.py` pins, arm for arm. No shipped PANEL holds
/// a radio, so the panel goldens do not witness it.
#[cfg(test)]
mod radio_width_tests {
    use super::{layout_panel, CHAR_WIDTH};
    use serde_json::{json, Value};

    fn w(leaf: Value) -> i64 {
        let rects = layout_panel(&json!({"content": {"type": "row", "children": [leaf]}}), 400, 0, &json!({}));
        rects.as_array().unwrap().iter().find(|r| r["path"] == json!([0]))
            .and_then(|r| r["rect"]["w"].as_i64()).expect("a rect at [0]")
    }

    /// A bound label is measured as it draws (flask §569, finding L): the
    /// reference's test_panel_layout_bound_label.py, one for one.
    #[test]
    fn a_bound_label_is_measured_as_it_draws() {
        let wc = |leaf: Value, ctx: Value| -> i64 {
            let rects = layout_panel(&json!({"content": {"type": "row", "children": [leaf]}}), 400, 0, &ctx);
            rects.as_array().unwrap().iter().find(|r| r["path"] == json!([0]))
                .and_then(|r| r["rect"]["w"].as_i64()).expect("a rect at [0]")
        };
        let mask = json!({"type": "button", "bind": {"label": "if selection_has_mask then \"Release\" else \"Make Mask\""}});
        assert_eq!(wc(mask.clone(), json!({"selection_has_mask": false})), 9 * CHAR_WIDTH + 16);
        assert_eq!(wc(mask, json!({"selection_has_mask": true})), 7 * CHAR_WIDTH + 16, "the other arm");
        assert_eq!(wc(json!({"type": "button", "bind": {"label": "op.label"}}), json!({"op": {"label": "Add Side"}})),
                   8 * CHAR_WIDTH + 16, "a foreach row's label");
        let both = json!({"type": "button", "label": "Static", "bind": {"label": "op.label"}});
        assert_eq!(wc(both.clone(), json!({"op": {"label": "Bound label"}})), 11 * CHAR_WIDTH + 16);
        assert_eq!(wc(both, json!({})), 6 * CHAR_WIDTH + 16, "a non-string result: the static label");
        assert_eq!(w(json!({"type": "button", "label": "Static"})), 6 * CHAR_WIDTH + 16, "no bind: unchanged");
    }

    #[test]
    fn a_radio_is_sized_as_a_checkbox() {
        assert_eq!(w(json!({"type": "radio", "label": "Vertical"})), 16 + 4 + 8 * CHAR_WIDTH);
        assert_eq!(w(json!({"type": "checkbox", "label": "Vertical"})), 16 + 4 + 8 * CHAR_WIDTH, "the control");
    }

    #[test]
    fn a_radio_group_is_its_options_in_a_row_six_apart() {
        assert_eq!(w(json!({"type": "radio_group", "options": [{"id": "h", "label": ""}]})), 16);
        let opts = json!([{"id": "a", "label": "Ab"}, {"id": "b"}, {"id": "c", "label": "C"}]);
        assert_eq!(w(json!({"type": "radio_group", "options": opts})),
                   (16 + 4 + 2 * CHAR_WIDTH) + 6 + 16 + 6 + (16 + 4 + CHAR_WIDTH));
        assert_eq!(w(json!({"type": "radio_group"})), 0);
        let pair = json!([{"icon": "orientation_portrait", "value": "portrait"},
                          {"icon": "orientation_landscape", "value": "landscape"}]);
        assert_eq!(w(json!({"type": "icon_button_group", "options": pair})), 24 + 4 + 24);
        assert_eq!(w(json!({"type": "icon_button_group"})), 0);
        let rects = layout_panel(&json!({"content": {"type": "row", "children": [
            {"type": "reference_point_widget"}]}}), 400, 0, &json!({}));
        let r = &rects.as_array().unwrap().iter().find(|r| r["path"] == json!([0])).expect("a rect at [0]")["rect"];
        assert_eq!((r["w"].as_i64(), r["h"].as_i64()), (Some(28), Some(28)), "the 3x3 grid: {rects}");
        assert_eq!(w(json!({"type": "radio_group", "options": "dialog.list"})), 0);
    }
}

/// STATUS-flask 705 (1b) and (2), ruled 2026-10-31 (708), the reference's
/// `test_panel_layout_row_min_width_stretch.py` row for row. (1b): an
/// over-subscribed row never shrinks a cell below its floor (a leaf's
/// `min_width`; a container's is its content's, CSS's automatic minimum).
/// (2): in a row with no `alignment` (or `stretch`), a leaf with no declared
/// `height`, `size` or `aspect_ratio` takes the row's inner height, floored by
/// its `min_height`, at the top.
#[cfg(test)]
mod row_floor_stretch_tests {
    use super::layout_panel;
    use serde_json::{json, Value};
    use std::collections::HashMap;

    type Rects = HashMap<Vec<i64>, (i64, i64, i64, i64)>;

    fn plan(content: &Value, avail_w: i64) -> Rects {
        let out = layout_panel(&json!({"content": content}), avail_w, 0, &json!({}));
        out.as_array().unwrap().iter().map(|r| {
            let p: Vec<i64> = r["path"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            let n = |k: &str| r["rect"][k].as_i64().unwrap();
            (p, (n("x"), n("y"), n("w"), n("h")))
        }).collect()
    }

    fn row(children: Value, avail_w: i64, style: Value) -> Rects {
        plan(&json!({"type": "container", "layout": "row", "style": style, "children": children}), avail_w)
    }

    fn leaf(style: Value) -> Value {
        json!({"type": "color_gradient", "style": style})
    }

    fn w(r: &Rects, p: &[i64]) -> i64 { r[&p.to_vec()].2 }
    fn h(r: &Rects, p: &[i64]) -> i64 { r[&p.to_vec()].3 }

    // (1b) the floor

    #[test]
    fn an_over_subscribed_row_without_floors_shrinks_every_cell_in_proportion() {
        let r = row(json!([leaf(json!({"width": 100})), leaf(json!({"width": 300}))]), 200, json!({}));
        assert_eq!((w(&r, &[0]), w(&r, &[1])), (50, 150), "CONTROL");
    }

    #[test]
    fn a_row_never_shrinks_a_leaf_below_its_min_width() {
        let r = row(json!([leaf(json!({"width": 100, "min_width": 90})), leaf(json!({"width": 300}))]), 200, json!({}));
        assert_eq!((w(&r, &[0]), w(&r, &[1])), (90, 110));
    }

    #[test]
    fn the_other_cells_share_what_is_left_in_proportion() {
        let r = row(json!([leaf(json!({"min_width": 100})), leaf(json!({"width": 100})), leaf(json!({"width": 300}))]),
                    300, json!({}));
        assert_eq!((w(&r, &[0]), w(&r, &[1]), w(&r, &[2])), (100, 50, 150));
    }

    #[test]
    fn the_floor_carries_up_through_a_container() {
        let col = json!({"type": "container", "layout": "column", "children": [leaf(json!({"width": 100, "min_width": 90}))]});
        let r = row(json!([col, leaf(json!({"width": 300}))]), 200, json!({}));
        assert_eq!((w(&r, &[0]), w(&r, &[0, 0]), w(&r, &[1])), (90, 90, 110));
    }

    #[test]
    fn a_nested_rows_floor_is_the_sum_of_its_cells_floors_and_gaps() {
        let inner = json!({"type": "container", "layout": "row", "style": {"gap": 4},
                           "children": [leaf(json!({"min_width": 60})), leaf(json!({"min_width": 30})), leaf(json!({"width": 50}))]});
        let r = row(json!([inner, leaf(json!({"width": 400}))]), 200, json!({}));
        // 60 + 30 + 0, and two gaps of 4: the floorless cell shrinks to 0, its gap stays.
        assert_eq!(w(&r, &[0]), 98);
        assert_eq!((w(&r, &[0, 0]), w(&r, &[0, 1]), w(&r, &[0, 2])), (60, 30, 0));
    }

    #[test]
    fn when_the_floors_do_not_fit_the_row_shrinks_as_before() {
        let r = row(json!([leaf(json!({"width": 150, "min_width": 150})), leaf(json!({"width": 150, "min_width": 150}))]),
                    200, json!({}));
        assert_eq!((w(&r, &[0]), w(&r, &[1])), (100, 100));
    }

    #[test]
    fn a_row_that_fits_is_unchanged_by_a_floor() {
        let r = row(json!([leaf(json!({"width": 100, "min_width": 90})), leaf(json!({"width": 50}))]), 400, json!({}));
        assert_eq!((w(&r, &[0]), w(&r, &[1])), (100, 50));
    }

    // STATUS-jas row 68: a `col` grid line honours its cells' floors, the
    // reference's `test_panel_layout_grid_floor.py` row for row.

    fn grid_line(left: Value, right: Value) -> (i64, i64) {
        let cell = |span: i64, c: Value| json!({"type": "container", "col": span, "children": [c]});
        let r = row(json!([cell(5, left), cell(7, right)]), 200, json!({"gap": 6}));
        (w(&r, &[0]), w(&r, &[1]))
    }

    #[test]
    fn a_floor_in_a_col_cell_holds_when_the_line_is_over_subscribed() {
        assert_eq!(grid_line(leaf(json!({"width": 150, "min_width": 105})), leaf(json!({"width": 149}))), (105, 89));
    }

    #[test]
    fn a_col_lines_floor_freezes_only_the_cell_that_needs_it() {
        assert_eq!(grid_line(leaf(json!({"width": 150, "min_width": 105})),
                             leaf(json!({"width": 149, "min_width": 80}))), (105, 89));
    }

    #[test]
    fn a_col_line_without_floors_shrinks_in_proportion_as_before() {
        assert_eq!(grid_line(leaf(json!({"width": 150})), leaf(json!({"width": 149}))), (98, 96), "CONTROL");
    }

    #[test]
    fn a_col_lines_floors_that_cannot_all_hold_are_dropped() {
        assert_eq!(grid_line(leaf(json!({"width": 150, "min_width": 120})),
                             leaf(json!({"width": 149, "min_width": 100}))), (98, 96));
    }

    // (2) the stretch

    #[test]
    fn a_heightless_leaf_takes_the_rows_height() {
        let r = row(json!([leaf(json!({"width": 10, "height": 60})), leaf(json!({"width": 10}))]), 400, json!({}));
        assert_eq!((h(&r, &[1]), r[&vec![1]].1), (60, 0));
    }

    #[test]
    fn a_row_that_declares_another_alignment_centres_as_before() {
        let r = row(json!([leaf(json!({"width": 10, "height": 60})), leaf(json!({"width": 10}))]), 400,
                    json!({"alignment": "center"}));
        assert_eq!((h(&r, &[1]), r[&vec![1]].1), (20, 20), "CONTROL");
    }

    #[test]
    fn alignment_stretch_is_the_default_spelled_out() {
        let r = row(json!([leaf(json!({"width": 10, "height": 60})), leaf(json!({"width": 10}))]), 400,
                    json!({"alignment": "stretch"}));
        assert_eq!(h(&r, &[1]), 60);
    }

    #[test]
    fn a_declared_height_size_or_aspect_ratio_is_not_stretched() {
        let r = row(json!([leaf(json!({"width": 10, "height": 60})), leaf(json!({"width": 10, "height": 30})),
                           {"type": "color_swatch", "style": {"size": 16}}, leaf(json!({"width": 40, "aspect_ratio": 2}))]),
                    400, json!({}));
        assert_eq!((h(&r, &[1]), h(&r, &[2]), h(&r, &[3])), (30, 16, 20));
    }

    #[test]
    fn a_container_child_is_not_stretched() {
        let col = json!({"type": "container", "layout": "column", "children": [leaf(json!({"width": 10}))]});
        let r = row(json!([leaf(json!({"width": 10, "height": 60})), col]), 400, json!({}));
        assert_eq!(h(&r, &[1]), 20);
    }

    #[test]
    fn the_rows_declared_height_less_its_padding_is_the_inner_height() {
        let r = row(json!([leaf(json!({"width": 10}))]), 400, json!({"height": 50, "padding": "5 0 5 0"}));
        assert_eq!(h(&r, &[0]), 40);
    }

    #[test]
    fn a_stretched_leaf_is_floored_by_its_min_height() {
        let r = row(json!([leaf(json!({"width": 10, "min_height": 70}))]), 400, json!({"height": 50}));
        assert_eq!(h(&r, &[0]), 70);
    }

    // At the object: the shipped dialogs, their numbers read from the YAML.

    fn dialog(id: &str) -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../workspace/workspace.json");
        let ws: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        ws["dialogs"][id].clone()
    }

    fn find(n: &Value, id: &str, p: Vec<i64>) -> Option<(Value, Vec<i64>)> {
        if n.get("id").and_then(Value::as_str) == Some(id) {
            return Some((n.clone(), p));
        }
        for (i, c) in n.get("children").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let mut q = p.clone();
            q.push(i as i64);
            if let Some(hit) = find(c, id, q) {
                return Some(hit);
            }
        }
        None
    }

    #[test]
    fn the_color_pickers_field_and_strip_at_its_declared_width() {
        let d = dialog("color_picker");
        let r = plan(&d["content"], d["width"].as_i64().unwrap());
        let (field, fp) = find(&d["content"], "cp_gradient", vec![]).unwrap();
        let (strip, sp) = find(&d["content"], "cp_colorbar", vec![]).unwrap();
        let side = field["style"]["min_width"].as_i64().unwrap();
        assert_eq!((w(&r, &fp), h(&r, &fp)), (side, side), "the field is its min_width square");
        assert_eq!(h(&r, &sp), h(&r, &fp), "the strip is the field's height");
        assert_eq!(strip["style"]["min_width"], strip["style"]["width"]);
        assert_eq!(w(&r, &sp), strip["style"]["width"].as_i64().unwrap(), "the strip keeps its width");
    }

    #[test]
    fn layer_options_dim_percentage_keeps_its_min_width() {
        let d = dialog("layer_options");
        let r = plan(&d["content"], d["width"].as_i64().unwrap());
        let (input, ip) = find(&d["content"], "lo_dim_percentage", vec![]).unwrap();
        assert_eq!(w(&r, &ip), input["style"]["min_width"].as_i64().unwrap());
    }

    #[test]
    fn a_shipped_center_aligned_row_does_not_stretch_its_leaves() {
        let d = dialog("swatch_options");
        let r = plan(&d["content"], d["width"].as_i64().unwrap());
        let (_t, tp) = find(&d["content"], "so_preview", vec![]).unwrap();
        let rowp = tp[..tp.len() - 1].to_vec();
        let (toggle, rowr) = (r[&tp], r[&rowp]);
        assert_eq!(toggle.3, super::kind_height("toggle"), "{toggle:?}");
        assert_eq!(toggle.1 - rowr.1, (rowr.3 - toggle.3) / 2, "centred: {toggle:?} in {rowr:?}");
    }
}

/// Row 290: the web draws Path B panels (the Artboards list among them) as flat
/// absolutely placed leaves, so iteration k of an identified foreach has no
/// container a level-2 driver can scope a step's `at` to. The render plan now
/// names each repeat it expands, and each leaf's chain of `<foreach id>#<k>`
/// layers comes from its path, as Swift's Path B builds them (row 281,
/// `RenderPlanRepeatsTests.swift`). The repeat case is Rust's panel plan's
/// `the_plan_names_each_repeat_it_expands_with_its_row_count` (`panel_plan.rs`),
/// so the plan, Swift and the web pin one scheme.
#[cfg(test)]
mod iteration_layer_tests {
    use super::{iteration_chain, iteration_layers, render_plan, IterationLayer, RenderRepeat};
    use serde_json::{json, Value};

    fn panel() -> Value {
        json!({"content": {"type": "col", "children": [
            {"type": "text", "id": "head", "content": "x"},
            {"type": "col", "id": "list", "foreach": {"source": "items", "as": "it"},
             "do": {"type": "row", "children": [{"type": "text", "id": "name", "content": "{{it.name}}"}]}},
            {"type": "col", "id": "tree", "foreach": {"source": "els", "as": "e"},
             "do": {"type": "text", "id": "el", "content": "{{e.name}}"}},
            {"type": "col", "id": "gone", "visible": false, "foreach": {"source": "items", "as": "g"},
             "do": {"type": "text", "id": "g", "content": "{{g.name}}"}},
        ]}})
    }

    fn ctx() -> Value {
        json!({"items": [{"name": "a"}, {"name": "b"}],
               "els": [{"name": "p", "path": [0]}, {"name": "q", "path": [1]}, {"name": "r", "path": [1, 0]}]})
    }

    fn rep(path: &[i64], id: Option<&str>) -> RenderRepeat {
        RenderRepeat { path: path.to_vec(), id: id.map(str::to_string) }
    }

    #[test]
    fn the_render_plan_names_each_repeat_it_expands() {
        let plan = render_plan(&panel(), 228, 0, &ctx());
        assert_eq!(plan.repeats, vec![rep(&[1], Some("list")), rep(&[2], Some("tree"))]);
        let names: Vec<&Vec<i64>> = plan.leaves.iter().filter(|l| l.node["id"] == "name").map(|l| &l.path).collect();
        assert_eq!(names.len(), 2, "two iterations, two name leaves: {names:?}");
        for (k, p) in names.iter().enumerate() {
            assert!(p.starts_with(&[1, k as i64]), "iteration {k}'s leaf {p:?} sits under repeat [1] + [{k}]");
        }
    }

    #[test]
    fn a_plan_that_expands_no_repeat_lists_none_and_an_empty_one_is_still_named() {
        let flat = json!({"content": {"type": "col", "children": [{"type": "text", "id": "head", "content": "x"}]}});
        assert!(render_plan(&flat, 228, 0, &ctx()).repeats.is_empty());
        let empty = render_plan(&panel(), 228, 0, &json!({"items": [], "els": []}));
        assert_eq!(empty.repeats, vec![rep(&[1], Some("list")), rep(&[2], Some("tree"))]);
    }

    #[test]
    fn a_dynamically_hidden_repeat_is_not_listed() {
        let p = json!({"content": {"type": "col", "children": [
            {"type": "col", "id": "maybe", "bind": {"visible": "show"}, "foreach": {"source": "items", "as": "it"},
             "do": {"type": "text", "id": "n", "content": "{{it.name}}"}},
        ]}});
        let mut c = ctx();
        c["show"] = json!(false);
        assert!(render_plan(&p, 228, 0, &c).repeats.is_empty(), "hidden: places nothing, lists nothing");
        c["show"] = json!(true);
        assert_eq!(render_plan(&p, 228, 0, &c).repeats, vec![rep(&[0], Some("maybe"))], "the control: shown, listed");
    }

    fn reps() -> Vec<RenderRepeat> {
        vec![rep(&[0], Some("outer")), rep(&[0, 1, 2], Some("inner")), rep(&[1], None)]
    }

    #[test]
    fn a_leafs_chain_names_its_identified_iterations_outermost_first() {
        let r = reps();
        assert_eq!(iteration_chain(&[2, 0], &r), Vec::<String>::new(), "outside every repeat");
        assert_eq!(iteration_chain(&[0, 1, 0], &r), vec!["outer#1"]);
        assert_eq!(iteration_chain(&[0, 1, 2, 2, 0], &r), vec!["outer#1", "inner#2"], "nested, outermost first");
        assert_eq!(iteration_chain(&[0, 0], &r), vec!["outer#0"], "a template that is itself a leaf sits at path + [k]");
        assert_eq!(iteration_chain(&[1, 1, 0], &r), Vec::<String>::new(), "a repeat with no id contributes no layer");
        assert_eq!(iteration_chain(&[0], &r), Vec::<String>::new(), "the repeat node itself is in no layer of its own");
        let a = vec![rep(&[0, 1], Some("a"))];
        assert_eq!(iteration_chain(&[0, 12, 0], &a), Vec::<String>::new(), "components, never a text prefix");
        // Order is by depth, whatever order the repeats are listed in.
        let rev: Vec<RenderRepeat> = r.into_iter().rev().collect();
        assert_eq!(iteration_chain(&[0, 1, 2, 2, 0], &rev), vec!["outer#1", "inner#2"]);
    }

    fn show(layers: &[IterationLayer]) -> String {
        layers.iter().map(|l| match l {
            IterationLayer::Leaf(i) => i.to_string(),
            IterationLayer::Iteration(id, kids) => format!("{id}[{}]", show(kids)),
        }).collect::<Vec<_>>().join(" ")
    }

    fn chains(cs: &[&[&str]]) -> Vec<Vec<String>> {
        cs.iter().map(|c| c.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn iteration_layers_group_each_iteration_once_and_keep_the_leaves_in_plan_order() {
        // head, list#0's two leaves, list#1's two leaves, a footer: paint order unchanged.
        let c = chains(&[&[], &["list#0"], &["list#0"], &["list#1"], &["list#1"], &[]]);
        assert_eq!(show(&iteration_layers(&c)), "0 list#0[1 2] list#1[3 4] 5");
        // Nested: outer#0 holds inner#0 and inner#1, then a leaf of outer#0's own.
        let n = chains(&[&["o#0", "i#0"], &["o#0", "i#1"], &["o#0"], &["o#1", "i#0"]]);
        assert_eq!(show(&iteration_layers(&n)), "o#0[i#0[0] i#1[1] 2] o#1[i#0[3]]");
        assert_eq!(show(&iteration_layers(&chains(&[&[], &[]]))), "0 1", "no repeat: exactly the flat leaves");
        assert_eq!(show(&iteration_layers(&[])), "");
    }

    /// The live subject: the shipped Artboards panel at two artboards gives one
    /// `ap_list#<k>` layer per artboard, each holding that row's leaves, and
    /// every layer id occurs exactly once (two copies would make the driver's
    /// count refuse, and a copy is a split run).
    #[test]
    fn the_artboards_panel_draws_one_layer_per_artboard() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        let content = ws.panel("artboards_panel_content").expect("the Artboards panel").clone();
        let node = if content.get("content").is_some() { content } else { json!({"content": content}) };
        let c = json!({"active_document": {"artboards": [
            {"id": "a1", "name": "Artboard 1", "number": 1},
            {"id": "a2", "name": "Artboard 2", "number": 2},
        ], "artboards_panel_selection_ids": []}, "theme": {"colors": {"selection": "#3a6ea5"}}, "panel": {}, "state": {}});
        let plan = render_plan(&node, 228, 0, &c);
        let ap: Vec<&RenderRepeat> = plan.repeats.iter().filter(|r| r.id.as_deref() == Some("ap_list")).collect();
        assert_eq!(ap.len(), 1, "the panel expands ap_list once: {:?}", plan.repeats);
        let cs: Vec<Vec<String>> = plan.leaves.iter().map(|l| iteration_chain(&l.path, &plan.repeats)).collect();
        let layers = iteration_layers(&cs);
        fn ids(ls: &[IterationLayer], out: &mut Vec<String>) {
            for l in ls {
                if let IterationLayer::Iteration(id, kids) = l {
                    out.push(id.clone());
                    ids(kids, out);
                }
            }
        }
        let mut all = vec![];
        ids(&layers, &mut all);
        let ap_ids: Vec<&String> = all.iter().filter(|s| s.starts_with("ap_list#")).collect();
        assert_eq!(ap_ids, vec!["ap_list#0", "ap_list#1"], "one layer per artboard, in order: {all:?}");
        let mut sorted = all.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len(), "every layer id occurs once: {all:?}");
    }
}
