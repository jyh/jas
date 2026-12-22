"""Shared canonical panel widget-layout pass (Path B).

A pure, integer-arithmetic layout of a compiled panel node into widget
rects, byte-identical across all five apps.  This is the language-neutral
"layout truth": every app consumes these rects rather than delegating
intra-panel layout to its own GUI framework (Qt / GTK / AppKit / Dioxus /
CSS), which is the cross-app drift surface Path B exists to kill.

The full contract is PATH_B_DESIGN.md (Appendix A + Appendix B for foreach).
Key invariants:

  - ALL arithmetic is integer; there is no float anywhere, so the four
    native implementations are byte-identical and the corpus
    (test_fixtures/algorithms/panel_layout.json) needs no tolerance.
  - text / intrinsic widths use the deterministic stub measure
    ``len(text) * CHAR_WIDTH`` (CHAR_WIDTH = 10) instead of real font
    metrics, so rects are portable.  Text ``content`` / ``label`` is first
    resolved through ``evaluate_text`` against the data scope ``ctx`` so a
    bound ``"{{sym.name}}"`` is measured at its resolved value (a literal
    passes through unchanged).
  - columns use the Bootstrap-12 rule ``cell_w = round_half_up(inner_w *
    N / 12)`` implemented as the exact integer ``(2*inner_w*N + 12) // 24``.
  - ``foreach`` containers expand their ``do`` template once per item of
    ``evaluate(foreach.source, ctx)`` (each item bound as ``foreach.as``).
  - a column distributes ``avail_h`` leftover to ``flex``-weighted children
    (vertical flex), so a ``foreach`` list grows to fill the dock height.

Output is a pre-order (parent before children) list of
``{"path": [int, ...], "rect": {"x","y","w","h": int}}`` where ``path`` is
the element's tree path relative to the panel content root (root = ``[]``,
its i-th child = ``[i]``, a foreach's i-th expansion = ``[..., i]``).
"""
from __future__ import annotations

import math

from typing import Any

from .expr import evaluate, evaluate_text

CHAR_WIDTH = 10  # stub glyph advance; integer so text widths are exact

_CONTAINER_TYPES = ("container", "row", "col", "panel", "grid")

_FILL_KINDS = frozenset({
    "select", "number_input", "text_input", "length_input",
    "slider", "placeholder", "separator",
    "combo_box", "icon_select", "spacer",
    "color_bar", "fill_stroke_widget", "gradient_slider", "gradient_tile",
    "dropdown", "tree_view",
})

_KIND_HEIGHT = {
    "text": 20, "button": 24, "checkbox": 20, "icon_button": 24, "icon": 20,
    "select": 20, "number_input": 20, "text_input": 20, "length_input": 20,
    "slider": 12, "placeholder": 40, "separator": 1,
    "combo_box": 20, "icon_select": 20, "spacer": 0, "color_swatch": 16,
    "toggle": 20,
    "color_bar": 24, "fill_stroke_widget": 44, "gradient_slider": 24,
    "gradient_tile": 24, "dropdown": 20, "tree_view": 200,
    "reference_point_widget": 28,
}

_KIND_FALLBACK_W = {
    "select": 80, "number_input": 45, "text_input": 80, "length_input": 80,
    "slider": 100, "placeholder": 60, "separator": 0,
    "combo_box": 80, "icon_select": 80, "spacer": 0,
    "color_bar": 0, "fill_stroke_widget": 50, "gradient_slider": 0,
    "gradient_tile": 32, "dropdown": 80, "tree_view": 0,
}


# B.9: a tile's named size, in points (SWATCHES.md, LIBRARY_SWATCH_TILE). The two
# list views are drawn as thumbnails until their rows are (GRADIENT.md).
_NAMED_SIZE = {"small": 16, "medium": 32, "large": 64, "small_list": 16, "large_list": 64}


def layout_panel(panel_node: dict, avail_w: int, avail_h: int = 0,
                 ctx: dict | None = None) -> list[dict]:
    """Lay out a compiled panel node into widget rects.

    ``ctx`` is the data scope (``state`` / ``panel`` / ``data`` /
    ``active_document`` namespaces) used to evaluate ``foreach`` sources and
    text bindings; defaults to empty (literals only). ``avail_h`` drives
    vertical flex; 0 means content-height (no vertical flex).
    """
    root = panel_node.get("content")
    if not isinstance(root, dict):
        return []
    _w, _h, items = _measure(root, [], int(avail_w), int(avail_h), ctx or {})
    return [
        {"path": it["path"], "rect": {"x": it["x"], "y": it["y"], "w": it["w"], "h": it["h"]}}
        for it in items
    ]


# Layout-only node types: they position their children but draw no widget of
# their own in the absolute render (their children are the rendered leaves).
_LAYOUT_CONTAINER_TYPES = frozenset({
    "container", "row", "col", "grid", "panel", "disclosure",
})


def _is_layout_only(node: dict) -> bool:
    """A layout-only node, which the render plan never sends as a leaf: the
    container types, and a `tree_view` laid out as its foreach expansion
    (STATUS-jas item 38; flask §603 measured the shell drawing a `tree_view`
    placeholder behind the rows when this test read the type alone)."""
    if node.get("type") == "tree_view":
        return _is_container(node)
    return node.get("type") in _LAYOUT_CONTAINER_TYPES


def _has_chrome(node: dict) -> bool:
    """A layout-only container still worth drawing — it carries a border /
    background (static or a `bind.background`, e.g. a selected-row highlight)."""
    st = _style(node)
    if isinstance(st, dict) and ("border" in st or "background" in st or "bg" in st):
        return True
    b = node.get("bind")
    return isinstance(b, dict) and "background" in b


def render_plan(panel_node: dict, avail_w: int, avail_h: int = 0,
                ctx: dict | None = None) -> dict:
    """Render-side projection of the same layout pass. Returns
    ``{"height", "chrome": [...], "leaves": [...]}`` where each entry is
    ``{"rect", "node", "ctx"}``: ``leaves`` are renderable widgets (each with the
    per-row child scope, so foreach rows resolve) and ``chrome`` are layout-only
    containers that carry a border/background to draw BEHIND the leaves (e.g. a
    selected-row highlight). ``height`` is the canonical panel content height.
    Layout-only containers without chrome are omitted. ``layout_panel`` is
    unchanged (rects only) so the cross-app byte-gate stays byte-exact — one
    traversal, two projections.
    """
    root = panel_node.get("content")
    if not isinstance(root, dict):
        return {"height": 0, "chrome": [], "leaves": []}
    _w, _h, items = _measure(root, [], int(avail_w), int(avail_h), ctx or {})
    height = items[0]["h"] if items else 0
    chrome = []
    leaves = []
    for it in items:
        node = it.get("node")
        if not isinstance(node, dict):
            continue
        entry = {
            "rect": {"x": it["x"], "y": it["y"], "w": it["w"], "h": it["h"]},
            "node": node,
            "ctx": it.get("ctx") or {},
        }
        if _is_layout_only(node):
            if _has_chrome(node):
                chrome.append(entry)
        else:
            leaves.append(entry)
    return {"height": height, "chrome": chrome, "leaves": leaves}


# ── internals ────────────────────────────────────────────────────────

def _style(node: dict) -> dict:
    s = node.get("style")
    return s if isinstance(s, dict) else {}


def _is_container(node: dict) -> bool:
    # A `tree_view` that declares a `foreach` + `do` (the Layers tree,
    # STATUS-jas item 38) is laid out as its expansion, like any foreach
    # container; one without them stays a fixed leaf.
    if node.get("type") == "tree_view":
        return isinstance(node.get("foreach"), dict) and bool(node.get("do"))
    return node.get("type") in _CONTAINER_TYPES


def _resolved_layout(node: dict) -> str:
    lay = node.get("layout")
    if lay in ("row", "column"):
        return lay
    return "row" if node.get("type") == "row" else "column"


def _has_col(node: dict) -> bool:
    return node.get("col") is not None


def _text_w(node: dict, key: str, ctx: dict) -> int:
    """Resolved text width: evaluate_text(node[key], ctx) length * CHAR_WIDTH."""
    raw = node.get(key)
    if not isinstance(raw, str):
        return 0
    try:
        resolved = evaluate_text(raw, ctx)
    except Exception:
        resolved = raw
    return len(resolved) * CHAR_WIDTH


def _button_label_w(node: dict, ctx: dict) -> int:
    """A button's label as it draws: ``bind.label`` evaluated as an
    expression when that yields a string, else the static ``label`` (Rust
    ``render_button``). Measuring the static key alone planned a bound label
    at 0 (flask STATUS §569, finding L)."""
    bind = node.get("bind")
    expr = bind.get("label") if isinstance(bind, dict) else None
    if isinstance(expr, str):
        try:
            value = evaluate(expr, ctx).value
        except Exception:
            value = None
        if isinstance(value, str):
            return len(value) * CHAR_WIDTH
    return _text_w(node, "label", ctx)


def _radio_group_w(node: dict, ctx: dict) -> int:
    """A ``radio_group``'s options in a row: each a 16 indicator plus, when it
    has a label, a 4 gap and the label; options 6 apart. Computed options (an
    expression) have no declared rows, so the width is 0."""
    options = node.get("options")
    if not isinstance(options, list):
        return 0
    widths = [16 + (4 + _text_w(o, "label", ctx) if o.get("label") else 0)
              for o in options if isinstance(o, dict)]
    return sum(widths) + 6 * max(len(widths) - 1, 0)


def _resolve_dim(v: Any, avail: int) -> int | None:
    if v is None:
        return None
    if isinstance(v, (int, float)):
        return int(v)
    if isinstance(v, str):
        s = v.strip()
        if s.endswith("%"):
            num = s[:-1]
            try:
                p = int(num)
            except ValueError:
                try:
                    p = int(float(num))
                except ValueError:
                    return None
            return (avail * p) // 100 if avail > 0 else None
        try:
            return int(float(s))
        except ValueError:
            return None
    return None


def _dim(v: Any, ctx: dict) -> Any:
    """A style dimension as written, with a template (``"{{node.depth * 16}}"``,
    the Layers row's indent, STATUS-jas item 38; a brush tile's width and height,
    which follow its menu, row 648) evaluated in the node's scope first, as a
    bound text is; ``_resolve_dim`` then reads the number. A
    template that does not yield a number resolves to None, as any unparsable
    dimension does."""
    if isinstance(v, str) and "{{" in v:
        return evaluate_text(v, ctx)
    return v


def _parse_padding(v: Any) -> tuple[int, int, int, int]:
    if v is None:
        return (0, 0, 0, 0)
    if isinstance(v, (int, float)):
        n = int(v)
        return (n, n, n, n)
    if isinstance(v, str):
        parts = [int(p) for p in v.split()]
    elif isinstance(v, (list, tuple)):
        parts = [int(p) for p in v]
    else:
        return (0, 0, 0, 0)
    if len(parts) == 1:
        n = parts[0]
        return (n, n, n, n)
    if len(parts) == 2:
        vv, hh = parts
        return (vv, hh, vv, hh)
    if len(parts) >= 4:
        return (parts[0], parts[1], parts[2], parts[3])
    return (0, 0, 0, 0)


def _hidden(node: dict, ctx: dict) -> bool:
    """True when a node draws nothing, so it takes no space (CSS
    ``display: none``): a static ``visible: false``, or a dynamic
    ``visible: <expr>`` / ``bind.visible`` that evaluates false in the node's
    scope. A bound-hidden child that kept its width over-subscribed its row
    (the Layers rename field beside every row's name squeezed the indent,
    flask STATUS §603/§617). An expression that cannot be evaluated keeps
    the child, as the renderers show it."""
    v = node.get("visible")
    if v is False:
        return True
    exprs = [v] if isinstance(v, str) else []
    bind = node.get("bind")
    if isinstance(bind, dict) and isinstance(bind.get("visible"), str):
        exprs.append(bind["visible"])
    for expr in exprs:
        try:
            if not evaluate(expr, ctx).to_bool():
                return True
        except Exception:
            continue
    return False


def _folded(node: dict, ctx: dict) -> bool:
    """True for a ``disclosure`` whose ``bind.collapsed`` is true in its scope:
    its children are not drawn and take no space. One that says nothing, or
    says what cannot be evaluated, is open."""
    bind = node.get("bind")
    if node.get("type") != "disclosure" or not isinstance(bind, dict):
        return False
    said = bind.get("collapsed")
    if not isinstance(said, str):
        return said is True
    try:
        return evaluate(said, ctx).to_bool()
    except Exception:
        return False


def _visible_children(node: dict, ctx: dict) -> list[tuple[int, dict]]:
    if _folded(node, ctx):
        return []
    out = []
    for i, c in enumerate(node.get("children") or []):
        if isinstance(c, dict) and not _hidden(c, ctx):
            out.append((i, c))
    return out


def _gap(node: dict) -> int:
    g = _style(node).get("gap")
    # B.7: a 2-D grid may carry its gap on the node itself (the toolbar's form).
    if g is None and node.get("type") == "grid":
        g = node.get("gap")
    return int(g) if isinstance(g, (int, float)) else 0


def _grid_cols(node: dict) -> int:
    c = node.get("cols")
    return max(int(c), 1) if isinstance(c, (int, float)) else 1


def _flex(node: dict) -> int:
    f = _style(node).get("flex")
    w = int(f) if isinstance(f, (int, float)) else 0
    # A spacer fills the leftover (flex 1) unless it declares its width: the
    # Layers indent is `width: depth * 16` and must not grow on a short row.
    if w == 0 and node.get("type") == "spacer" and "width" not in _style(node):
        w = 1
    return w


def _leaf_size(node: dict, avail_w: int, ctx: dict) -> int:
    """Return width for a leaf widget (height handled by the caller)."""
    t = node.get("type")
    st = _style(node)
    if t in _FILL_KINDS:
        w = avail_w if avail_w > 0 else _KIND_FALLBACK_W.get(t, 0)
    elif t == "text":
        w = _text_w(node, "content", ctx)
    elif t == "button":
        w = _button_label_w(node, ctx) + 16
    elif t in ("checkbox", "toggle", "radio"):
        w = 16 + 4 + _text_w(node, "label", ctx)
    elif t == "radio_group":
        w = _radio_group_w(node, ctx)
    elif t == "reference_point_widget":
        w = 28  # the web's repeat(3, 8px) tracks, gap 2px
    elif t == "icon_button_group":
        n = len(node["options"]) if isinstance(node.get("options"), list) else 0
        w = 24 * n + 4 * max(n - 1, 0)
    elif t == "color_swatch":
        w = 16
    elif t == "icon_button":
        w = 24
    elif t == "icon":
        w = 20
    else:
        w = 0
    # B.9: a declared size is the leaf's width and height.
    size = _size(node, ctx)
    if size is not None:
        w = size
    rw = _resolve_dim(_dim(st.get("width"), ctx), avail_w)
    if rw is not None:
        w = rw
    rmw = _resolve_dim(_dim(st.get("min_width"), ctx), avail_w)
    if rmw is not None:
        w = max(w, rmw)
    return w


def _leaf_h(node: dict, w: int, ctx: dict) -> int:
    """A leaf's height at its FINAL width ``w``. A declared ``height`` (or
    B.9's ``size``) is the height; else an ``aspect_ratio`` (width / height)
    gives ``w / r``, rounded half away from zero; else the kind's height.
    Then ``min_height`` floors it (row 62, STATUS-flask §703: B.6 for a leaf,
    ``min_width``'s twin)."""
    st = _style(node)
    h = _resolve_dim(_dim(st.get("height"), ctx), 0)
    if h is None:
        h = _size(node, ctx)
    if h is None:
        ar = _aspect(node)
        h = math.floor(w / ar + 0.5) if ar is not None else _KIND_HEIGHT.get(node.get("type"), 20)
    floor = _resolve_dim(_dim(st.get("min_height"), ctx), 0)
    return max(h, floor) if floor is not None else h


def _aspect(node: dict) -> float | None:
    """Row 62: a leaf's ``style.aspect_ratio`` (width / height), a positive
    number; else None."""
    v = _style(node).get("aspect_ratio")
    if isinstance(v, (int, float)) and not isinstance(v, bool) and v > 0:
        return float(v)
    return None


def _size(node: dict, ctx: dict) -> int | None:
    """B.9: a tile's named ``size`` (``small``, ``medium``, ``large``), read in the
    node's scope as a bound text is; else a leaf's ``style.size`` (a number),
    truncated; else None."""
    named = node.get("size")
    if isinstance(named, str):
        px = _NAMED_SIZE.get(evaluate_text(named, ctx) if "{{" in named else named)
        if px is not None:
            return px
    v = _style(node).get("size")
    if isinstance(v, (int, float)) and not isinstance(v, bool):
        return int(v)
    return None


def _position(node: dict) -> tuple[int, int] | None:
    """B.8: a child's ``style.position`` as integer ``(x, y)`` when it is two
    numbers; else None, and the child stays in its parent's flow."""
    pos = _style(node).get("position")
    if not isinstance(pos, dict):
        return None
    x, y = pos.get("x"), pos.get("y")
    for v in (x, y):
        if not isinstance(v, (int, float)) or isinstance(v, bool):
            return None
    return (int(x), int(y))


def _split_positioned(children: list) -> tuple[list, list]:
    """``(flow, positioned)``: B.8 takes a positioned child out of the flow."""
    flow, placed = [], []
    for i, c in children:
        (placed if _position(c) is not None else flow).append((i, c))
    return flow, placed


def _grid_lines(children: list) -> list[list]:
    """Group ``(i, node)`` children into Bootstrap-12 rows by their ``col`` span."""
    lines: list[list] = []
    cur: list = []
    cur_span = 0
    for i, c in children:
        span = int(c.get("col") or 1)
        if cur and cur_span + span > 12:
            lines.append(cur)
            cur = []
            cur_span = 0
        cur.append((i, c, span))
        cur_span += span
    if cur:
        lines.append(cur)
    return lines


def _natural_w(node: dict, ctx: dict) -> int:
    """Min-content width a node wants, ignoring the width available to it.

    A leaf reports its own intrinsic width; a container reports its declared
    ``style.width`` when it has one (B.5), else the width its content needs (row = sum of children + gaps, column = widest child, grid =
    widest 12-col line). Used so a row can grow cells / columns to fit nested
    content and shrink-to-fit deterministically when over-subscribed, instead
    of letting a wide label or input overrun its neighbour.
    """
    if not (_is_container(node) or node.get("type") == "disclosure"):
        return _leaf_size(node, -1, ctx)
    st = _style(node)
    # B.5: a declared width is the container's natural width. A percentage has
    # nothing to resolve against here and is ignored, as a leaf's is.
    declared = _resolve_dim(_dim(st.get("width"), ctx), -1)
    if declared is not None:
        return declared
    _pt, pr, _pb, pl = _parse_padding(st.get("padding"))
    gap = _gap(node)
    if node.get("type") == "disclosure":
        kids = _visible_children(node, ctx)
        inner = max((_natural_w(c, ctx) for _, c in kids), default=0)
        return inner + pl + pr
    if isinstance(node.get("foreach"), dict) and node.get("do"):
        return _natural_w(node["do"], ctx) + pl + pr
    kids, placed = _split_positioned(_visible_children(node, ctx))
    # B.8: the natural width reaches the rightmost positioned child.
    reach = max((_position(c)[0] + _natural_w(c, ctx) for _, c in placed), default=0)
    return max(_flow_natural_w(node, kids, gap, ctx) + pl + pr, reach + pl)


def _flow_natural_w(node: dict, kids: list, gap: int, ctx: dict) -> int:
    """The natural width of a container's FLOW children (B.8: positioned
    children are not in it), without padding."""
    lay = _resolved_layout(node)
    if lay == "row" and any(_has_col(c) for _, c in kids):
        best = 0
        for line in _grid_lines(kids):
            m = len(line)
            line_w = sum(_natural_w(c, ctx) for _, c, _span in line) + gap * (m - 1 if m else 0)
            best = max(best, line_w)
        return best
    if lay == "row":
        n = len(kids)
        return sum(_natural_w(c, ctx) for _, c in kids) + (gap * (n - 1) if n else 0)
    return max((_natural_w(c, ctx) for _, c in kids), default=0)


def _measure(node: dict, path: list[int], avail_w: int, avail_h: int,
             ctx: dict) -> tuple[int, int, list[dict]]:
    """Measure a node; return (w, h, items) with item coords relative to it."""
    st = _style(node)
    pt, pr, pb, pl = _parse_padding(st.get("padding"))
    gap = _gap(node)
    if _is_container(node) or node.get("type") == "disclosure":
        # B.5: a container's declared width is honoured as its height is (B.4),
        # clamped to the width it is given; its children are laid out in it.
        declared = _resolve_dim(_dim(st.get("width"), ctx), avail_w)
        if declared is not None:
            avail_w = min(declared, avail_w) if avail_w > 0 else declared
    inner_w = avail_w - pl - pr
    inner_h = (avail_h - pt - pb) if avail_h > 0 else 0

    if _is_container(node) or node.get("type") == "disclosure":
        if node.get("type") == "disclosure":
            ch_items, content_h = _disclosure(node, path, inner_w, gap, ctx)
        elif isinstance(node.get("foreach"), dict) and node.get("do"):
            ch_items, content_h = _foreach(node, path, inner_w, gap, ctx)
        elif node.get("type") == "grid":
            ch_items, content_h = _grid2d(_visible_children(node, ctx), path, inner_w,
                                          gap, _grid_cols(node), ctx)
        else:
            children, placed = _split_positioned(_visible_children(node, ctx))
            lay = _resolved_layout(node)
            if lay == "row" and any(_has_col(c) for _, c in children):
                ch_items, content_h = _grid(children, path, inner_w, gap, ctx)
            elif lay == "row":
                ch_items, content_h = _flow(children, path, inner_w, gap, ctx,
                                            _stretch_h(node, pt, pb, ctx))
            else:
                ch_items, content_h = _column(children, path, inner_w, gap, inner_h, ctx)
            if placed:
                p_items, p_bottom = _positioned(placed, path, inner_w, ctx)
                content_h = max(content_h, p_bottom)
                # Pre-order in child-index order: each child's items are
                # contiguous and lead with the child's own path.
                depth = len(path)
                ch_items = sorted(ch_items + p_items, key=lambda it: it["path"][depth])
        exp_h = _resolve_dim(_dim(st.get("height"), ctx), 0)
        # Fill the width given; with no constraint (avail_w <= 0) report the
        # container's natural content width so a parent row can size it.
        w = avail_w if avail_w > 0 else _natural_w(node, ctx)
        h = exp_h if exp_h is not None else content_h + pt + pb
        # B.6: a declared min_height floors the height, declared or content.
        min_h = _resolve_dim(_dim(st.get("min_height"), ctx), 0)
        if min_h is not None:
            h = max(h, min_h)
        items = [{"path": list(path), "x": 0, "y": 0, "w": w, "h": h, "node": node, "ctx": ctx}]
        for it in ch_items:
            it["x"] += pl
            it["y"] += pt
            items.append(it)
        return (w, h, items)

    w = _leaf_size(node, avail_w, ctx)
    # A leaf renders at its own width regardless of its slot; clamp it to the
    # width available so it cannot overrun a neighbour (text/labels may clip).
    if avail_w > 0 and w > avail_w:
        w = avail_w
    h = _leaf_h(node, w, ctx)
    return (w, h, [{"path": list(path), "x": 0, "y": 0, "w": w, "h": h, "node": node, "ctx": ctx}])


def _positioned(placed, path, inner_w, ctx) -> tuple[list[dict], int]:
    """B.8: each positioned child at its own point, measured at the width to
    the parent's right edge. Returns its items and the lowest bottom."""
    items: list[dict] = []
    bottom = 0
    for i, c in placed:
        x, y = _position(c)
        _cw, ch, cit = _measure(c, path + [i], max(inner_w - x, 0), 0, ctx)
        for it in cit:
            it["x"] += x
            it["y"] += y
        items.extend(cit)
        bottom = max(bottom, y + ch)
    return items, bottom


def _column(children, path, inner_w, gap, avail_h, ctx) -> tuple[list[dict], int]:
    measured = []  # (node, height, items)
    for i, c in children:
        _cw, ch, cit = _measure(c, path + [i], inner_w, 0, ctx)
        measured.append((c, ch, cit))
    n = len(measured)
    natural = sum(m[1] for m in measured) + (gap * (n - 1) if n else 0)
    extra = [0] * n
    if avail_h > 0:
        leftover = avail_h - natural
        if leftover > 0:
            weights = [_flex(m[0]) for m in measured]
            sumw = sum(weights)
            if sumw > 0:
                base = [leftover * weights[k] // sumw for k in range(n)]
                rem = leftover - sum(base)
                for k in range(n):
                    if rem <= 0:
                        break
                    if weights[k] > 0:
                        base[k] += 1
                        rem -= 1
                extra = base
    items: list[dict] = []
    cy = 0
    for k, (_c, ch, cit) in enumerate(measured):
        hk = ch + extra[k]
        for it in cit:
            it["y"] += cy
        if extra[k] and cit:
            cit[0]["h"] = hk
        items.extend(cit)
        cy += hk + gap
    return items, (cy - gap if n else 0)


def _floor_w(node: dict, ctx: dict) -> int:
    """The least width a row may shrink ``node`` to (STATUS-flask 705 (1b)):
    CSS ``min-width`` beats ``flex-shrink``. A leaf's floor is its declared
    ``min_width`` (a percentage has nothing to resolve against and is
    ignored, as in ``_natural_w``). A container's is its content's, as a flex
    item's automatic minimum is: a row sums its cells' floors and gaps, any
    other container takes its widest child's, both plus padding. A node with
    no floor anywhere inside it has 0 and shrinks as before."""
    if not (_is_container(node) or node.get("type") == "disclosure"):
        f = _resolve_dim(_dim(_style(node).get("min_width"), ctx), -1)
        return f if f is not None and f > 0 else 0
    if isinstance(node.get("foreach"), dict):
        return 0
    kids, _placed = _split_positioned(_visible_children(node, ctx))
    floors = [_floor_w(c, ctx) for _, c in kids]
    if not any(floors):
        return 0
    _pt, pr, _pb, pl = _parse_padding(_style(node).get("padding"))
    if (node.get("type") != "disclosure" and _resolved_layout(node) == "row"
            and not any(_has_col(c) for _, c in kids)):
        inner = sum(floors) + _gap(node) * (len(kids) - 1)
    else:
        inner = max(floors)
    return inner + pl + pr


def _stretch_h(node: dict, pt: int, pb: int, ctx: dict) -> int | None:
    """A row's cross-axis rule (STATUS-flask 705 (2), CSS ``align-items:
    stretch``). ``None`` when the row declares an alignment other than
    ``stretch``: its leaves are centred, as before. Otherwise the height its
    heightless leaves take: its declared height less its padding, or 0 for
    "its tallest child"."""
    if _style(node).get("alignment") not in (None, "stretch"):
        return None
    h = _resolve_dim(_dim(_style(node).get("height"), ctx), 0)
    return max(h - pt - pb, 0) if h is not None else 0


def _stretches(node: dict, ctx: dict) -> bool:
    """A leaf that declares no ``height``, ``size`` or ``aspect_ratio``."""
    if _is_container(node) or node.get("type") == "disclosure":
        return False
    return (_resolve_dim(_dim(_style(node).get("height"), ctx), 0) is None
            and _size(node, ctx) is None and _aspect(node) is None)


def _shrink(nat: list[int], floors: list[int], avail: int) -> list[int]:
    """Shrink ``nat`` to sum to ``avail``, each cell in proportion to its
    natural width but never below its floor (STATUS-flask 705 (1b)). A cell
    whose share would fall below its floor is frozen there and the rest are
    re-shared, until none is; the rounding remainder then goes one pixel at a
    time to the unfrozen cells in order (deterministic). When the floors
    alone exceed ``avail`` they cannot all hold, and every cell shrinks in
    proportion as it did before."""
    n = len(nat)
    floors = [min(f, w) for f, w in zip(floors, nat)]
    if sum(floors) > avail:
        floors = [0] * n
    widths = [0] * n
    frozen = [False] * n
    while True:
        free = [k for k in range(n) if not frozen[k]]
        space = avail - sum(widths[k] for k in range(n) if frozen[k])
        total = sum(nat[k] for k in free)
        share = {k: (nat[k] * space // total if total > 0 else 0) for k in free}
        over = [k for k in free if share[k] < floors[k]]
        if not over:
            for k in free:
                widths[k] = share[k]
            break
        for k in over:
            frozen[k] = True
            widths[k] = floors[k]
    rem = avail - sum(widths)
    order = [k for k in range(n) if not frozen[k]] or list(range(n))
    j = 0
    while rem > 0:
        widths[order[j]] += 1
        rem -= 1
        j = (j + 1) % len(order)
    return widths


def _flow(children, path, inner_w, gap, ctx, stretch_h=None) -> tuple[list[dict], int]:
    n = len(children)
    nat = [_natural_w(c, ctx) for _i, c in children]
    weights = [_flex(c) for _i, c in children]
    sumw = sum(weights)
    fixed = sum(nat) + (gap * (n - 1) if n else 0)
    widths = list(nat)
    if inner_w > 0 and fixed > inner_w:
        # Over-subscribed: shrink every cell proportionally to fit the row,
        # never below a floor it declares (STATUS-flask 705 (1b)).
        avail = inner_w - gap * (n - 1 if n else 0)
        total = sum(nat)
        if total > 0 and avail > 0:
            widths = _shrink(nat, [_floor_w(c, ctx) for _i, c in children], avail)
    elif inner_w > 0 and sumw > 0:
        # Fits: distribute the leftover width to flex-weighted children.
        leftover = inner_w - fixed
        if leftover > 0:
            base = [leftover * weights[k] // sumw for k in range(n)]
            rem = leftover - sum(base)
            for k in range(n):
                if rem <= 0:
                    break
                if weights[k] > 0:
                    base[k] += 1
                    rem -= 1
            widths = [nat[k] + base[k] for k in range(n)]
    # Lay each child out at its final width; a leaf already clamps itself to the
    # width it is given (see _measure), so nothing overruns the next cell.
    placed = []
    row_h = 0
    for k, (i, c) in enumerate(children):
        _cw, ch, cit = _measure(c, path + [i], widths[k], 0, ctx)
        if cit and cit[0]["w"] > widths[k]:
            cit[0]["w"] = widths[k]
        placed.append((cit, ch))
        row_h = max(row_h, ch)
    # STATUS-flask 705 (2), CSS's align-items: stretch. A heightless leaf
    # takes the row's inner height (its declared one, else its tallest
    # child), floored by the leaf's own min_height, and sits at the top.
    stretched = [stretch_h is not None and bool(placed[k][0]) and _stretches(c, ctx)
                 for k, (_i, c) in enumerate(children)]
    if any(stretched):
        line_h = stretch_h if stretch_h else row_h
        for k, (_i, c) in enumerate(children):
            if stretched[k]:
                cit, _ch = placed[k]
                floor = _resolve_dim(_dim(_style(c).get("min_height"), ctx), 0)
                sh = max(line_h, floor) if floor is not None else line_h
                cit[0]["h"] = sh
                placed[k] = (cit, sh)
                row_h = max(row_h, sh)
    items: list[dict] = []
    cx = 0
    for k, (cit, ch) in enumerate(placed):
        dy = 0 if stretched[k] else (row_h - ch) // 2
        for it in cit:
            it["x"] += cx
            it["y"] += dy
        items.extend(cit)
        cx += widths[k] + gap
    return items, row_h


def _grid(children, path, inner_w, gap, ctx) -> tuple[list[dict], int]:
    lines: list[list[tuple[int, dict, int]]] = []
    cur: list[tuple[int, dict, int]] = []
    cur_span = 0
    for i, c in children:
        span = int(c.get("col") or 1)
        if cur and cur_span + span > 12:
            lines.append(cur)
            cur = []
            cur_span = 0
        cur.append((i, c, span))
        cur_span += span
    if cur:
        lines.append(cur)

    items: list[dict] = []
    line_y = 0
    for line in lines:
        n = len(line)
        # Each cell wants at least its Bootstrap-12 share, grown to fit its
        # content's intrinsic width: a leaf renders at its own width regardless
        # of how narrow its column is, so a wide label / icon must not overrun
        # its neighbour. Layout containers fill their cell, so they contribute
        # no intrinsic minimum (they shrink/grow with the cell).
        desired = []
        for i, c, span in line:
            bw = (2 * inner_w * span + 12) // 24
            desired.append(max(bw, _natural_w(c, ctx)))
        avail = inner_w - gap * (n - 1)
        total = sum(desired)
        if total <= avail or total <= 0:
            widths = desired
        elif avail > 0:
            # Over-subscribed row: shrink cells in proportion, never below a
            # floor a cell declares, as _flow does (STATUS-jas row 68). With
            # no floor this is the proportional rule below, remainder order
            # included.
            widths = _shrink(desired, [_floor_w(c, ctx) for _i, c, _s in line], avail)
        else:
            # Over-subscribed row: shrink cells proportionally to fit, then
            # hand the rounding remainder out one pixel at a time (deterministic
            # so every app produces byte-identical rects).
            widths = [d * avail // total for d in desired]
            rem = avail - sum(widths)
            k = 0
            while rem > 0:
                widths[k] += 1
                rem -= 1
                k = (k + 1) % n
        cx = 0
        line_h = 0
        cells = []
        for (i, c, span), cell_w in zip(line, widths):
            _cw, ch, cit = _measure(c, path + [i], cell_w, 0, ctx)
            # Clamp the child to its cell so it cannot overrun the next column.
            if cit and cit[0]["w"] > cell_w:
                cit[0]["w"] = cell_w
            cells.append((cit, ch, cx))
            line_h = max(line_h, ch)
            cx += cell_w + gap
        for cit, ch, cell_x in cells:
            dy = (line_h - ch) // 2
            for it in cit:
                it["x"] += cell_x
                it["y"] += line_y + dy
            items.extend(cit)
        line_y += line_h + gap
    return items, (line_y - gap if lines else 0)


_DISCLOSURE_HEADER_H = 24  # canonical disclosure header bar height


def _grid2d(children, path, inner_w, gap, cols, ctx) -> tuple[list[dict], int]:
    """B.7: a 2-D ``type: grid`` -- ``cols`` columns, ``gap`` between cells.

    Cell width ``(inner_w - gap*(cols-1)) // cols``; the cell at column ``c``
    starts at ``c * (cw + gap)``. A child's cell is its ``grid: {row, col}``,
    else the next cell in reading order after the previous child's. A row is as
    tall as its tallest child; rows are ``gap`` apart.
    """
    cw = max((inner_w - gap * (cols - 1)) // cols, 0) if inner_w > 0 else 0
    placed = []  # (row, col, i, child)
    nxt = 0
    for i, c in children:
        g = c.get("grid")
        if isinstance(g, dict) and isinstance(g.get("row"), int) and isinstance(g.get("col"), int):
            r, k = g["row"], min(max(g["col"], 0), cols - 1)
        else:
            r, k = divmod(nxt, cols)
        nxt = r * cols + k + 1
        placed.append((r, k, i, c))
    measured = []  # (row, col, h, items)
    for r, k, i, c in placed:
        _w, h, cit = _measure(c, path + [i], cw, 0, ctx)
        measured.append((r, k, h, cit))
    rows = sorted({m[0] for m in measured})
    row_h = {r: max(m[2] for m in measured if m[0] == r) for r in rows}
    row_y = {}
    y = 0
    for r in rows:
        row_y[r] = y
        y += row_h[r] + gap
    content_h = y - gap if rows else 0
    items: list[dict] = []
    for r, k, _h, cit in measured:
        for it in cit:
            it["x"] += k * (cw + gap)
            it["y"] += row_y[r]
            items.append(it)
    return items, content_h


def _disclosure(node, path, inner_w, gap, ctx) -> tuple[list[dict], int]:
    """A disclosure is a header bar (the bound label) + a body. The body
    (children, column) is laid out below a fixed-height header; the header is
    drawn by the widget itself (no separate rect). Folded, it has no visible
    children (``_visible_children``) and is its header alone. The body's inner
    foreach (swatch / brush grids) expands through the normal recursion.
    """
    children = _visible_children(node, ctx)
    ch_items, body_h = _column(children, path, inner_w, gap, 0, ctx)
    for it in ch_items:
        it["y"] += _DISCLOSURE_HEADER_H
    return ch_items, _DISCLOSURE_HEADER_H + body_h


def _foreach(node, path, inner_w, gap, ctx) -> tuple[list[dict], int]:
    """Expand a foreach container's `do` template once per item, laid out per
    the container's `layout`: ``column`` (vertical stack), ``row`` (horizontal,
    single line), or ``wrap`` (horizontal, wrapping at ``inner_w``).

    Each item is bound as ``foreach.as`` (plus ``_index``) in a child scope.
    Row/wrap items are measured at intrinsic width; ``item_w`` is the subtree's
    actual extent (so a container item gets its content width, not the unbounded
    sentinel), and the item's own rect width is corrected to that extent.
    """
    spec = node.get("foreach") or {}
    src = spec.get("source", "")
    var = spec.get("as", "item")
    template = node.get("do") or {}
    lay = node.get("layout") or "column"
    try:
        res = evaluate(src, ctx)
        items = res.value if hasattr(res, "value") else res
    except Exception:
        items = []
    if not isinstance(items, list):
        items = []

    # Measure every expansion (column fills inner_w; row/wrap are intrinsic).
    avail = inner_w if lay == "column" else -1
    measured = []  # (item_w, item_h, items)
    for i, item in enumerate(items):
        item_data = dict(item) if isinstance(item, dict) else {"_value": item}
        item_data["_index"] = i
        child_ctx = dict(ctx)
        child_ctx[var] = item_data
        w, h, cit = _measure(template, path + [i], avail, 0, child_ctx)
        if lay != "column":
            iw = max((it["x"] + it["w"] for it in cit), default=0)
            if cit:
                cit[0]["w"] = iw
            w = iw
        measured.append((w, h, cit))

    out: list[dict] = []
    if lay == "row":
        row_h = max((m[1] for m in measured), default=0)
        cx = 0
        for w, h, cit in measured:
            dy = (row_h - h) // 2
            for it in cit:
                it["x"] += cx
                it["y"] += dy
            out.extend(cit)
            cx += w + gap
        return out, row_h
    if lay == "wrap":
        cx = 0
        line_y = 0
        line_h = 0
        for w, h, cit in measured:
            if cx > 0 and cx + w > inner_w:
                line_y += line_h + gap
                cx = 0
                line_h = 0
            for it in cit:
                it["x"] += cx
                it["y"] += line_y
            out.extend(cit)
            cx += w + gap
            line_h = max(line_h, h)
        return out, (line_y + line_h if measured else 0)
    # column
    cy = 0
    for w, h, cit in measured:
        for it in cit:
            it["y"] += cy
        out.extend(cit)
        cy += h + gap
    return out, (cy - gap if measured else 0)
