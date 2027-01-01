"""Tree-walking evaluator for the expression language AST."""

from __future__ import annotations

from workspace_interpreter.expr_types import Value, ValueType

RANGE_CAP = 1_000_000
from workspace_interpreter.expr_parser import (
    Literal, Path, FuncCall, IndexAccess, DotAccess,
    BinaryOp, UnaryOp, Ternary, LogicalOp,
    Lambda, Let, Assign, Sequence,
)
from workspace_interpreter import color_util
from workspace_interpreter.rounding import whole


def _index_path(v: Value):
    """A PATH value, a list of non-negative integers, or a ``__path__`` marker
    as a tuple of indices; ``None`` for anything else (``as_path``)."""
    if v.type == ValueType.PATH:
        return tuple(v.value)
    items = v.value
    if v.type == ValueType.STRING and isinstance(items, dict):
        items = items.get("__path__") if len(items) == 1 else None
    elif v.type != ValueType.LIST:
        items = None
    if not isinstance(items, (list, tuple)):
        return None
    out = []
    for i in items:
        if isinstance(i, bool) or not isinstance(i, (int, float)) or i < 0 or i != int(i):
            return None
        out.append(int(i))
    return tuple(out)


def eval_node(node, ctx: dict) -> Value:
    """Evaluate an AST node against a context dict of namespaces.

    ctx is a dict like {"state": {...}, "panel": {...}, "theme": {...}, ...}.
    """
    if node is None:
        return Value.null()

    if isinstance(node, Literal):
        return _eval_literal(node, ctx)

    if isinstance(node, Path):
        return _eval_path(node.segments, ctx)

    if isinstance(node, FuncCall):
        return _eval_func(node, ctx)

    if isinstance(node, DotAccess):
        return _eval_dot_access(node, ctx)

    if isinstance(node, IndexAccess):
        return _eval_index_access(node, ctx)

    if isinstance(node, BinaryOp):
        return _eval_binary(node, ctx)

    if isinstance(node, UnaryOp):
        return _eval_unary(node, ctx)

    if isinstance(node, Ternary):
        return _eval_ternary(node, ctx)

    if isinstance(node, LogicalOp):
        return _eval_logical(node, ctx)

    if isinstance(node, Lambda):
        # Capture the current context as the closure's scope
        return Value(ValueType.CLOSURE, (node.params, node.body, dict(ctx)))

    if isinstance(node, Let):
        val = eval_node(node.value, ctx)
        child_ctx = dict(ctx)
        child_ctx[node.name] = val.value if val.type != ValueType.CLOSURE else val
        return eval_node(node.body, child_ctx)

    if isinstance(node, Assign):
        val = eval_node(node.value, ctx)
        # Write to the mutable store callback if provided
        store_cb = ctx.get("__store_cb__")
        if store_cb:
            store_cb(node.target, val)
        return val

    if isinstance(node, Sequence):
        eval_node(node.left, ctx)
        return eval_node(node.right, ctx)

    return Value.null()


# ── Literals ─────────────────────────────────────────────────


def _eval_literal(node: Literal, ctx: dict = None) -> Value:
    if node.kind == "number":
        return Value.number(node.value)
    if node.kind == "string":
        return Value.string(node.value)
    if node.kind == "color":
        return Value.color(node.value)
    if node.kind == "bool":
        return Value.bool_(node.value)
    if node.kind == "list":
        # List literal: items are AST nodes that need evaluation.
        # PATH values must retain their Value wrapper so they round-trip
        # through foreach/list-literal transit (Phase 3 §6.2).
        items = []
        for item in node.value:
            v = eval_node(item, ctx or {})
            if v.type == ValueType.PATH:
                items.append(v)
            else:
                items.append(v.value)
        return Value.list_(items)
    return Value.null()


# ── Path resolution ──────────────────────────────────────────


def _path_member(indices: tuple, member: str) -> Value:
    """A PATH's computed property (Phase 3 §6.2): ``depth``, ``parent``,
    ``id`` and ``indices``; null for any other name. One copy for both
    readers: a dot access on a computed value, and a dotted name whose head
    is a PATH (a lambda parameter, STATUS-jas row 143)."""
    if member == "depth":
        return Value.number(len(indices))
    if member == "parent":
        if len(indices) == 0:
            return Value.null()
        return Value.path(indices[:-1])
    if member == "id":
        return Value.string(".".join(str(i) for i in indices))
    if member == "indices":
        return Value.list_(list(indices))
    return Value.null()


def _eval_path(segments: list[str], ctx: dict) -> Value:
    if not segments:
        return Value.null()

    namespace = segments[0]
    obj = ctx.get(namespace)
    if obj is None:
        return Value.null()

    for i, seg in enumerate(segments[1:]):
        if isinstance(obj, Value) and obj.type == ValueType.PATH:
            # A typed PATH (a lambda parameter): its member, then nothing more.
            return _path_member(obj.value, seg) if i == len(segments) - 2 else Value.null()
        if isinstance(obj, dict):
            if seg in obj:
                obj = obj[seg]
            else:
                return Value.null()
        elif isinstance(obj, list):
            try:
                idx = int(seg)
                if 0 <= idx < len(obj):
                    obj = obj[idx]
                else:
                    return Value.null()
            except (ValueError, TypeError):
                # Check for list methods
                if seg == "length":
                    return Value.number(len(obj))
                return Value.null()
        elif isinstance(obj, str):
            if seg == "length":
                return Value.number(len(obj))
            return Value.null()
        else:
            return Value.null()

    return Value.from_python(obj)


# ── Dot access on computed values ────────────────────────────


def _eval_dot_access(node: DotAccess, ctx: dict) -> Value:
    obj_val = eval_node(node.obj, ctx)

    # Path computed properties (Phase 3 §6.2)
    if obj_val.type == ValueType.PATH:
        return _path_member(obj_val.value, node.member)

    # List methods
    if obj_val.type == ValueType.LIST and node.member == "length":
        return Value.number(len(obj_val.value))

    # String methods
    if obj_val.type == ValueType.STRING and node.member == "length":
        return Value.number(len(obj_val.value))

    # Dict property access
    if obj_val.value is not None and isinstance(obj_val.value, dict):
        val = obj_val.value.get(node.member)
        if val is not None:
            return Value.from_python(val)

    # List numeric index
    if obj_val.type == ValueType.LIST:
        try:
            idx = int(node.member)
            if 0 <= idx < len(obj_val.value):
                return Value.from_python(obj_val.value[idx])
        except (ValueError, TypeError):
            pass

    return Value.null()


# ── Index access ─────────────────────────────────────────────


def _eval_index_access(node: IndexAccess, ctx: dict) -> Value:
    obj_val = eval_node(node.obj, ctx)
    idx_val = eval_node(node.index, ctx)

    key = idx_val.to_string()

    if obj_val.value is not None and isinstance(obj_val.value, dict):
        val = obj_val.value.get(key)
        if val is not None:
            return Value.from_python(val)

    if obj_val.type == ValueType.LIST:
        try:
            idx = int(key)
            if 0 <= idx < len(obj_val.value):
                return Value.from_python(obj_val.value[idx])
        except (ValueError, TypeError):
            pass

    return Value.null()


# ── Function calls ───────────────────────────────────────────


def _color_arg(val: Value) -> str:
    """Extract a hex color string from a Value for color functions."""
    if val.type == ValueType.COLOR:
        return val.value
    if val.type == ValueType.NULL:
        return "#000000"
    if val.type == ValueType.STRING:
        return val.value
    return "#000000"


# Keys in ctx that are runtime-context namespaces, not user bindings.
# When a closure is applied, these are refreshed from the caller's ctx
# so that state/panel reads see current values; user bindings stay
# lexically captured.
_NAMESPACE_KEYS = frozenset({
    "state", "panel", "theme", "dialog", "param", "event", "node", "prop",
    "active_document", "workspace", "data",
})


def _apply_closure(closure: Value, args: list[Value], caller_ctx: dict) -> Value:
    """Invoke a closure with proper lexical scoping.

    Start from the captured env, refresh runtime-context namespaces from
    the caller (so state/panel reads are current), then bind parameters.
    """
    params, body, captured_ctx = closure.value
    if len(args) != len(params):
        return Value.null()
    call_ctx = dict(captured_ctx)
    for k in _NAMESPACE_KEYS:
        if k in caller_ctx:
            call_ctx[k] = caller_ctx[k]
    for p, a in zip(params, args):
        # A CLOSURE and a PATH stay typed. A PATH's bare value is a tuple, which
        # reads back as the string "(0,)", so `.depth` and `as_path` of a lambda
        # parameter were null (STATUS-jas row 143).
        call_ctx[p] = a if a.type in (ValueType.CLOSURE, ValueType.PATH) else a.value
    return eval_node(body, call_ctx)


# Unicode's White_Space property, whole. `str.strip()` alone would take
# U+001C to U+001F as well, which Rust's `trim` and Swift's leave.
_WHITE_SPACE = (
    "\t\n\v\f\r \x85\xa0\u1680"
    "\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a"
    "\u2028\u2029\u202f\u205f\u3000"
)

_COLOR_DECOMPOSE = {
    "hsb_h": lambda r, g, b: color_util.rgb_to_hsb(r, g, b)[0],
    "hsb_s": lambda r, g, b: color_util.rgb_to_hsb(r, g, b)[1],
    "hsb_b": lambda r, g, b: color_util.rgb_to_hsb(r, g, b)[2],
    "rgb_r": lambda r, g, b: r,
    "rgb_g": lambda r, g, b: g,
    "rgb_b": lambda r, g, b: b,
    "cmyk_c": lambda r, g, b: color_util.rgb_to_cmyk(r, g, b)[0],
    "cmyk_m": lambda r, g, b: color_util.rgb_to_cmyk(r, g, b)[1],
    "cmyk_y": lambda r, g, b: color_util.rgb_to_cmyk(r, g, b)[2],
    "cmyk_k": lambda r, g, b: color_util.rgb_to_cmyk(r, g, b)[3],
}


#: The Gradient panel menu's stop transforms: builtin name → gradient_law function.
_GRADIENT_TRANSFORMS = {
    "gradient_reversed": "reverse_stops",
    "gradient_distributed": "distribute_stops",
    "gradient_midpoints_reset": "reset_midpoints",
}


def _hold_45(dx: float, dy: float) -> tuple[float, float]:
    """(dx, dy) held to steps of 45 degrees: the point nearest to it on the
    nearest of the eight directions. Exactly between two steps the level or the
    upright one wins. Rust ``hold_45``, Swift ``hold45``."""
    a, b = abs(dx), abs(dy)
    half_step = 2 ** 0.5 - 1  # the tangent of 22.5 degrees
    if b <= a * half_step:
        return dx, 0.0
    if a <= b * half_step:
        return 0.0, dy
    m = (a + b) / 2
    return (-m if dx < 0 else m), (-m if dy < 0 else m)


def _eval_func(node: FuncCall, ctx: dict) -> Value:
    name = node.name

    # __apply__: first arg is the callee expression result
    if name == "__apply__" and len(node.args) >= 1:
        callee = eval_node(node.args[0], ctx)
        if callee.type == ValueType.CLOSURE:
            args = [eval_node(a, ctx) for a in node.args[1:]]
            return _apply_closure(callee, args, ctx)
        return Value.null()

    # Check if name resolves to a closure in scope
    closure_val = ctx.get(name)
    if isinstance(closure_val, Value) and closure_val.type == ValueType.CLOSURE:
        args = [eval_node(a, ctx) for a in node.args]
        return _apply_closure(closure_val, args, ctx)

    # Color decomposition: single color argument → number
    if name in _COLOR_DECOMPOSE:
        if len(node.args) != 1:
            return Value.number(0)
        arg = eval_node(node.args[0], ctx)
        c = _color_arg(arg)
        r, g, b = color_util.parse_hex(c)
        return Value.number(_COLOR_DECOMPOSE[name](r, g, b))

    # hex: color → string
    if name == "hex":
        if len(node.args) != 1:
            return Value.string("")
        arg = eval_node(node.args[0], ctx)
        c = _color_arg(arg)
        r, g, b = color_util.parse_hex(c)
        return Value.string(f"{r:02x}{g:02x}{b:02x}")

    # typed_hex: (text, web_safe) → color | null (shared typed_hex law, row 692)
    if name == "typed_hex":
        if len(node.args) != 2:
            return Value.null()
        text_val = eval_node(node.args[0], ctx)
        ws_val = eval_node(node.args[1], ctx)
        if text_val.type not in (ValueType.STRING, ValueType.COLOR):
            return Value.null()
        rgb = color_util.typed_hex(str(text_val.value), ws_val.to_bool())
        if rgb is None:
            return Value.null()
        return Value.color(color_util.rgb_to_hex(*rgb))

    # trim, lower: one text → the text without its outer whitespace, or with
    # A to Z made small. A text that reads as a colour ("#abc") is a COLOR from
    # the moment it enters, so it is taken too, and the answer is read again as
    # any text is; anything else, and a wrong arity, is "".
    if name in ("trim", "lower"):
        if len(node.args) != 1:
            return Value.string("")
        arg = eval_node(node.args[0], ctx)
        if arg.type not in (ValueType.STRING, ValueType.COLOR):
            return Value.string("")
        text = arg.to_string()
        if name == "trim":
            return Value.from_python(text.strip(_WHITE_SPACE))
        return Value.from_python(
            "".join(chr(ord(c) + 32) if "A" <= c <= "Z" else c for c in text)
        )

    # rgb: (r, g, b) → color
    if name == "rgb":
        if len(node.args) != 3:
            return Value.null()
        args = [eval_node(a, ctx) for a in node.args]
        # saturate_u8, not int(): a channel outside i64 (or non-finite) makes
        # int() raise here and traps Swift's UInt8(_:), where Rust's `as u8`
        # saturates. Route all three through the one rule (risk R9).
        def _u8(a):
            return (
                color_util.saturate_u8(float(a.value))
                if a.type == ValueType.NUMBER
                else 0
            )

        r, g, b = _u8(args[0]), _u8(args[1]), _u8(args[2])
        return Value.color(color_util.rgb_to_hex(r, g, b))

    # hsb: (h, s, b) → color
    if name == "hsb":
        if len(node.args) != 3:
            return Value.null()
        args = [eval_node(a, ctx) for a in node.args]
        h = float(args[0].value) if args[0].type == ValueType.NUMBER else 0
        s = float(args[1].value) if args[1].type == ValueType.NUMBER else 0
        bv = float(args[2].value) if args[2].type == ValueType.NUMBER else 0
        r, g, b = color_util.hsb_to_rgb(h, s, bv)
        return Value.color(color_util.rgb_to_hex(r, g, b))

    # cmyk: (c, m, y, k) → color
    if name == "cmyk":
        if len(node.args) != 4:
            return Value.null()
        args = [eval_node(a, ctx) for a in node.args]
        # Each channel is clamped to its documented 0-100 range BEFORE the
        # arithmetic -- see color_util.clamp_channel for why input-clamping and
        # not output-saturation (risk R9).
        def _ch(a):
            v = float(a.value) if a.type == ValueType.NUMBER else 0.0
            return color_util.clamp_channel(v, 0.0, 100.0) / 100.0

        cv, mv, yv, kv = _ch(args[0]), _ch(args[1]), _ch(args[2]), _ch(args[3])
        r = whole((1 - cv) * (1 - kv) * 255)
        g = whole((1 - mv) * (1 - kv) * 255)
        b = whole((1 - yv) * (1 - kv) * 255)
        return Value.color(color_util.rgb_to_hex(r, g, b))

    # grayscale: (k) → color  (k is 0-100, 0=white, 100=black)
    if name == "grayscale":
        if len(node.args) != 1:
            return Value.null()
        arg = eval_node(node.args[0], ctx)
        kv = float(arg.value) if arg.type == ValueType.NUMBER else 0
        kv = color_util.clamp_channel(kv, 0.0, 100.0)
        v = whole((1 - kv / 100) * 255)
        return Value.color(color_util.rgb_to_hex(v, v, v))

    # invert: color → color
    if name == "invert":
        if len(node.args) != 1:
            return Value.null()
        arg = eval_node(node.args[0], ctx)
        c = _color_arg(arg)
        r, g, b = color_util.parse_hex(c)
        return Value.color(color_util.rgb_to_hex(255 - r, 255 - g, 255 - b))

    # complement: color → color
    if name == "complement":
        if len(node.args) != 1:
            return Value.null()
        arg = eval_node(node.args[0], ctx)
        c = _color_arg(arg)
        r, g, b = color_util.parse_hex(c)
        # Exact form (row 401): each channel becomes max + min - c, which keeps
        # max and min (so S and B, as the spec promises) and turns the hue by 180
        # degrees; a gray (max == min) comes back unchanged. Rounding H, S and B
        # to whole numbers first lost a step (#c86432 gave #3295c7, not #3296c8).
        s = max(r, g, b) + min(r, g, b)
        return Value.color(color_util.rgb_to_hex(s - r, s - g, s - b))

    # ── Higher-order functions (Phase 3 §6.1) ─────────────
    if name in ("any", "all", "map", "filter"):
        if len(node.args) != 2:
            return Value.null()
        lst = eval_node(node.args[0], ctx)
        callable_val = eval_node(node.args[1], ctx)
        if lst.type != ValueType.LIST or callable_val.type != ValueType.CLOSURE:
            return Value.null()
        # Apply the closure to each item; _apply_closure handles arity checks
        results = [_apply_closure(callable_val, [Value.from_python(item)], ctx)
                   for item in lst.value]
        if name == "any":
            return Value.bool_(any(r.to_bool() for r in results))
        if name == "all":
            return Value.bool_(all(r.to_bool() for r in results))
        if name == "map":
            return Value.list_([r.value if r.type != ValueType.CLOSURE else r for r in results])
        if name == "filter":
            kept = [lst.value[i] for i, r in enumerate(results) if r.to_bool()]
            return Value.list_(kept)

    # ── Path functions (Phase 3 §6.2) ─────────────────────
    if name == "path":
        indices = []
        for a in node.args:
            v = eval_node(a, ctx)
            if v.type != ValueType.NUMBER:
                return Value.null()
            indices.append(int(v.value))
        return Value.path(tuple(indices))

    if name == "as_path":
        # A list of child indices, or a path marker, as a PATH value; null for
        # anything else (STATUS-jas item 38 step 3c: an effect writing paths
        # from a row's `node.path`, which is a list).
        if len(node.args) != 1:
            return Value.null()
        p = _index_path(eval_node(node.args[0], ctx))
        return Value.null() if p is None else Value.path(p)

    if name == "tree_row_range":
        # The rows' paths from one row to another, inclusive, in row order, as
        # path markers; [] when either end is not a row (STATUS-jas item 38
        # step 3c: a Shift-click on a Layers row). An end is a path, a list or
        # a marker, as `as_path` reads one. An optional fourth argument is the
        # element tree's full row list: a row in the range marked `collapsed`
        # then brings every row under it from that list, right after it, in its
        # order ("selecting a collapsed group includes all its descendants").
        if len(node.args) not in (3, 4):
            return Value.null()
        rows = eval_node(node.args[0], ctx)
        if rows.type != ValueType.LIST:
            return Value.null()
        paths = [_index_path(Value.from_python(r.get("path"))) if isinstance(r, dict) else None
                 for r in rows.value]
        ends = [_index_path(eval_node(a, ctx)) for a in node.args[1:3]]
        if None in ends or ends[0] not in paths or ends[1] not in paths:
            return Value.list_([])
        lo, hi = sorted((paths.index(ends[0]), paths.index(ends[1])))
        every = []
        if len(node.args) == 4:
            full = eval_node(node.args[3], ctx)
            if full.type == ValueType.LIST:
                every = [_index_path(Value.from_python(r.get("path"))) if isinstance(r, dict) else None
                         for r in full.value]
        out = []
        for k in range(lo, hi + 1):
            out.append(paths[k])
            row = rows.value[k]
            if every and isinstance(row, dict) and row.get("collapsed") is True:
                n = len(paths[k])
                out.extend(q for q in every
                           if q is not None and len(q) > n and q[:n] == paths[k])
        return Value.list_([{"__path__": list(p)} for p in out])

    if name == "path_child":
        if len(node.args) != 2:
            return Value.null()
        p = eval_node(node.args[0], ctx)
        i = eval_node(node.args[1], ctx)
        if p.type != ValueType.PATH or i.type != ValueType.NUMBER:
            return Value.null()
        return Value.path(p.value + (int(i.value),))

    if name == "tree_visible_rows":
        # The Layers tree's rows to draw (STATUS-jas item 38): `layers.yaml`
        # `lp_tree`'s foreach source. Paths arrive as lists or path markers.
        from workspace_interpreter.state_store import tree_visible_rows
        if len(node.args) != 4:
            return Value.null()
        rows, collapsed, psel, ren = (eval_node(a, ctx) for a in node.args)

        def as_path(v):
            if isinstance(v, Value):
                v = v.value
            if isinstance(v, dict) and "__path__" in v:
                v = v["__path__"]
            return tuple(v) if isinstance(v, (list, tuple)) else None

        def paths(v):
            return [p for p in (as_path(x) for x in (v.value if v.type == ValueType.LIST else [])) if p is not None]

        if rows.type != ValueType.LIST:
            return Value.null()
        return Value.list_(tree_visible_rows(rows.value, paths(collapsed), paths(psel), as_path(ren)))

    if name == "tree_reveal":
        # The Layers reveal (row 78, layers.yaml "When an element is selected
        # on the canvas ..."): `scroll_to_selected`'s value for collapsed_paths.
        # The collapsed entries that are NOT a strict ancestor of a selected
        # path, in stored order and stored form; a selected container itself
        # stays collapsed, and an entry that is not a path is kept. Paths
        # arrive as path values, lists or markers (`as_path`'s reading).
        if len(node.args) != 2:
            return Value.null()
        collapsed, selection = (eval_node(a, ctx) for a in node.args)
        if collapsed.type != ValueType.LIST or selection.type != ValueType.LIST:
            return Value.null()
        selected = [p for p in (_index_path(Value.from_python(x) if not isinstance(x, Value) else x)
                                for x in selection.value) if p is not None]

        def opens(entry):
            c = _index_path(Value.from_python(entry) if not isinstance(entry, Value) else entry)
            return c is not None and any(len(c) < len(q) and q[:len(c)] == c for q in selected)

        return Value.list_([e for e in collapsed.value if not opens(e)])

    if name == "tree_rows_at":
        # The rows of `element_tree` at the given paths, IN THE ORDER OF THE
        # PATHS; a path with no row is skipped (row 72(a): `layers.yaml`
        # `lp_breadcrumb`'s foreach source, over `panel.isolation_stack`).
        # Paths arrive as lists or path markers.
        if len(node.args) != 2:
            return Value.null()
        rows, ps = (eval_node(a, ctx) for a in node.args)
        if rows.type != ValueType.LIST:
            return Value.null()

        def as_path(v):
            if isinstance(v, Value):
                v = v.value
            if isinstance(v, dict) and "__path__" in v:
                v = v["__path__"]
            return tuple(v) if isinstance(v, (list, tuple)) else None

        by_path = {}
        for r in rows.value:
            p = as_path(r.get("path")) if isinstance(r, dict) else None
            if p is not None and p not in by_path:
                by_path[p] = r
        wanted = (as_path(x) for x in (ps.value if ps.type == ValueType.LIST else []))
        return Value.list_([by_path[p] for p in wanted if p in by_path])

    if name == "path_from_id":
        if len(node.args) != 1:
            return Value.null()
        s = eval_node(node.args[0], ctx)
        if s.type != ValueType.STRING:
            return Value.null()
        if s.value == "":
            return Value.path(())
        try:
            parts = [int(p) for p in s.value.split(".")]
            if any(p < 0 for p in parts):
                return Value.null()
            return Value.path(tuple(parts))
        except ValueError:
            return Value.null()

    # element_at(path) — resolve a path against the active document's
    # layer tree and return the element as a value (object/dict).
    # Returns null for invalid paths, non-path args, or when no active
    # document is present. Phase 4: used by open_layer_options to read
    # the target layer's current state for dialog init.
    if name == "element_at":
        if len(node.args) != 1:
            return Value.null()
        p = eval_node(node.args[0], ctx)
        if p.type != ValueType.PATH:
            return Value.null()
        indices = p.value
        if len(indices) == 0:
            return Value.null()
        ad = ctx.get("active_document") if isinstance(ctx, dict) else None
        if not isinstance(ad, dict):
            return Value.null()
        top = ad.get("top_level_layers")
        if not isinstance(top, list):
            return Value.null()
        first = indices[0]
        if not (0 <= first < len(top)):
            return Value.null()
        cur = top[first]
        for idx in indices[1:]:
            children = cur.get("children") if isinstance(cur, dict) else None
            if not isinstance(children, list) or not (0 <= idx < len(children)):
                return Value.null()
            cur = children[idx]
        return Value.from_python(cur)

    # keys: map → list of strings, sorted by Unicode code point (no locale
    # collation). The order is defined because Rust's serde_json map and
    # Swift's Dictionary keep no insertion order. A non-map gives [].
    # (A dict rides as a STRING-typed Value holding the dict; see from_python.)
    if name == "keys":
        if len(node.args) != 1:
            return Value.list_([])
        arg = eval_node(node.args[0], ctx)
        if not isinstance(arg.value, dict):
            return Value.list_([])
        return Value.list_(sorted(str(k) for k in arg.value))

    # gradient_reversed / gradient_distributed / gradient_midpoints_reset:
    # stops → stops — the Gradient panel menu's three transforms
    # (GRADIENT.md §Panel menu; the law is gradient_law, pinned by
    # test_fixtures/gradient_stop/menu_transform.json). null when refused.
    if name in ("gradient_reversed", "gradient_distributed", "gradient_midpoints_reset"):
        if len(node.args) != 1:
            return Value.null()
        from workspace_interpreter import gradient_law
        arg = eval_node(node.args[0], ctx)
        out = getattr(gradient_law, _GRADIENT_TRANSFORMS[name])(arg.value)
        return Value.null() if out is None else Value.list_(out)

    # reverse: list → list — reverses a list (useful for foreach over
    # index-sensitive paths where deletion order matters)
    if name == "reverse":
        if len(node.args) != 1:
            return Value.null()
        arg = eval_node(node.args[0], ctx)
        if arg.type != ValueType.LIST:
            return Value.null()
        return Value.list_(list(reversed(arg.value)))

    # anchor_offset_x / anchor_offset_y: (anchor, size) → number
    # — ARTBOARDS.md §Coordinates and units
    # Reference-point anchor (9 positions) to x/y offset from top-left
    # corner. Used by the Artboard Options Dialogue to convert between
    # top-left storage and reference-point-relative display.
    if name == "anchor_offset_x":
        if len(node.args) != 2:
            return Value.null()
        anchor_val = eval_node(node.args[0], ctx)
        size_val = eval_node(node.args[1], ctx)
        if anchor_val.type != ValueType.STRING or size_val.type != ValueType.NUMBER:
            return Value.null()
        anchor = anchor_val.value
        size = size_val.value
        if anchor in ("top_left", "middle_left", "bottom_left"):
            return Value.number(0.0)
        if anchor in ("top_center", "center", "bottom_center"):
            return Value.number(size / 2.0)
        if anchor in ("top_right", "middle_right", "bottom_right"):
            return Value.number(float(size))
        return Value.number(0.0)

    if name == "anchor_offset_y":
        if len(node.args) != 2:
            return Value.null()
        anchor_val = eval_node(node.args[0], ctx)
        size_val = eval_node(node.args[1], ctx)
        if anchor_val.type != ValueType.STRING or size_val.type != ValueType.NUMBER:
            return Value.null()
        anchor = anchor_val.value
        size = size_val.value
        if anchor in ("top_left", "top_center", "top_right"):
            return Value.number(0.0)
        if anchor in ("middle_left", "center", "middle_right"):
            return Value.number(size / 2.0)
        if anchor in ("bottom_left", "bottom_center", "bottom_right"):
            return Value.number(float(size))
        return Value.number(0.0)

    # mem: (element, list) → bool — list membership
    if name == "mem":
        if len(node.args) != 2:
            return Value.bool_(False)
        elem = eval_node(node.args[0], ctx)
        lst = eval_node(node.args[1], ctx)
        if lst.type != ValueType.LIST:
            return Value.bool_(False)
        for item in lst.value:
            if _strict_eq(elem, Value.from_python(item)):
                return Value.bool_(True)
        return Value.bool_(False)

    # ── Math primitives ───────────────────────────────────────

    if name == "min":
        if not node.args:
            return Value.null()
        vals = [eval_node(a, ctx) for a in node.args]
        nums = [v.value for v in vals if v.type == ValueType.NUMBER]
        if not nums:
            return Value.null()
        return Value.number(min(nums))

    if name == "max":
        if not node.args:
            return Value.null()
        vals = [eval_node(a, ctx) for a in node.args]
        nums = [v.value for v in vals if v.type == ValueType.NUMBER]
        if not nums:
            return Value.null()
        return Value.number(max(nums))

    if name == "abs":
        if len(node.args) != 1:
            return Value.null()
        a = eval_node(node.args[0], ctx)
        if a.type != ValueType.NUMBER:
            return Value.null()
        return Value.number(abs(a.value))

    if name == "sqrt":
        if len(node.args) != 1:
            return Value.null()
        a = eval_node(node.args[0], ctx)
        if a.type != ValueType.NUMBER or a.value < 0:
            return Value.null()
        import math
        return Value.number(math.sqrt(a.value))

    if name == "hypot":
        if len(node.args) != 2:
            return Value.null()
        va = eval_node(node.args[0], ctx)
        vb = eval_node(node.args[1], ctx)
        if va.type != ValueType.NUMBER or vb.type != ValueType.NUMBER:
            return Value.null()
        import math
        return Value.number(math.hypot(va.value, vb.value))

    if name in ("hold_45_x", "hold_45_y"):
        if len(node.args) != 2:
            return Value.null()
        va = eval_node(node.args[0], ctx)
        vb = eval_node(node.args[1], ctx)
        if va.type != ValueType.NUMBER or vb.type != ValueType.NUMBER:
            return Value.null()
        return Value.number(_hold_45(va.value, vb.value)[0 if name == "hold_45_x" else 1])

    # ── Geometry generators (trig in DEGREES, pow, range, fold) ──

    if name in ("sin", "cos", "tan"):
        if len(node.args) != 1:
            return Value.null()
        a = eval_node(node.args[0], ctx)
        if a.type != ValueType.NUMBER:
            return Value.null()
        import math
        rad = math.radians(a.value)  # angles are degrees, matching the UI
        fn = {"sin": math.sin, "cos": math.cos, "tan": math.tan}[name]
        return Value.number(fn(rad))

    if name == "atan2":
        # Inverse tangent of y/x returning DEGREES (the dual of sin/cos; used by
        # concept fitters to recover a placement angle). Args are (y, x).
        if len(node.args) != 2:
            return Value.null()
        vy = eval_node(node.args[0], ctx)
        vx = eval_node(node.args[1], ctx)
        if vy.type != ValueType.NUMBER or vx.type != ValueType.NUMBER:
            return Value.null()
        import math
        return Value.number(math.degrees(math.atan2(vy.value, vx.value)))

    if name == "pow":
        if len(node.args) != 2:
            return Value.null()
        base = eval_node(node.args[0], ctx)
        exp = eval_node(node.args[1], ctx)
        if base.type != ValueType.NUMBER or exp.type != ValueType.NUMBER:
            return Value.null()
        import math
        try:
            return Value.number(math.pow(base.value, exp.value))
        except (ValueError, OverflowError):
            return Value.null()

    if name == "range":
        # range(start, end) or range(start, end, step); end-exclusive.
        # Caps cardinality at RANGE_CAP (1,000,000) and guards float ULP stalls (Item 272).
        if len(node.args) not in (2, 3):
            return Value.null()
        vals = [eval_node(a, ctx) for a in node.args]
        if any(v.type != ValueType.NUMBER for v in vals):
            return Value.null()
        start = float(vals[0].value)
        end = float(vals[1].value)
        step = float(vals[2].value) if len(node.args) == 3 else 1.0
        import math
        if not (math.isfinite(start) and math.isfinite(end) and math.isfinite(step)) or step == 0.0:
            return Value.null()
        if (step > 0.0 and start >= end) or (step < 0.0 and start <= end):
            return Value.list_([])
        span = (end - start) / step
        if not math.isfinite(span) or span > RANGE_CAP:
            return Value.null()
        out = []
        n = start
        if step > 0.0:
            while n < end:
                if len(out) >= RANGE_CAP:
                    return Value.null()
                out.append(n)
                nxt = n + step
                if nxt == n:
                    return Value.null()
                n = nxt
        else:
            while n > end:
                if len(out) >= RANGE_CAP:
                    return Value.null()
                out.append(n)
                nxt = n + step
                if nxt == n:
                    return Value.null()
                n = nxt
        return Value.list_(out)

    if name == "fold":
        # fold(list, init, fn) — left fold; fn is called as fn(acc, item).
        if len(node.args) != 3:
            return Value.null()
        lst = eval_node(node.args[0], ctx)
        acc = eval_node(node.args[1], ctx)
        fn = eval_node(node.args[2], ctx)
        if lst.type != ValueType.LIST or fn.type != ValueType.CLOSURE:
            return Value.null()
        for item in lst.value:
            acc = _apply_closure(fn, [acc, Value.from_python(item)], ctx)
        return acc

    if name == "floor":
        if len(node.args) != 1:
            return Value.null()
        a = eval_node(node.args[0], ctx)
        if a.type != ValueType.NUMBER:
            return Value.null()
        import math
        return Value.number(float(math.floor(a.value)))

    if name == "mod":
        # Floored modulo: a - b * floor(a / b) (result takes the sign of b).
        # Defined explicitly so every interpreter agrees regardless of its
        # native %% sign convention. null on b == 0.
        if len(node.args) != 2:
            return Value.null()
        va = eval_node(node.args[0], ctx)
        vb = eval_node(node.args[1], ctx)
        if va.type != ValueType.NUMBER or vb.type != ValueType.NUMBER:
            return Value.null()
        if vb.value == 0:
            return Value.null()
        import math
        return Value.number(va.value - vb.value * math.floor(va.value / vb.value))

    # brush_type_of(slug) -- look up a brush in brush_libraries by
    # "lib_id/brush_slug" and return its `type` field as a string.
    # Returns Value.null() if the slug does not resolve. Consumed by
    # BLOB_BRUSH_TOOL.md Runtime tip resolution to gate the dialog's
    # Size/Angle/Roundness rows on the active brush being Calligraphic.
    if name == "brush_type_of":
        if len(node.args) != 1:
            return Value.null()
        arg = eval_node(node.args[0], ctx)
        if arg.type != ValueType.STRING:
            return Value.null()
        slug = arg.value
        if "/" not in slug:
            return Value.null()
        lib_id, _, brush_slug = slug.partition("/")
        libs = ctx.get("brush_libraries")
        if not isinstance(libs, dict):
            return Value.null()
        lib = libs.get(lib_id)
        if not isinstance(lib, dict):
            return Value.null()
        brushes = lib.get("brushes")
        if not isinstance(brushes, list):
            return Value.null()
        for b in brushes:
            if isinstance(b, dict) and b.get("slug") == brush_slug:
                t = b.get("type")
                return Value.string(t) if isinstance(t, str) else Value.null()
        return Value.null()

    # ── Doc-aware primitives ──────────────────────────────────

    # hit_test(x, y[, root]) — a third argument, the isolation root (G11,
    # STATUS-jas row 73), scopes the scan to that container's children: null
    # (or an empty path) is the plain top-level scan; anything that is not a
    # path reads as null, as a bad coordinate does.
    if name == "hit_test":
        if len(node.args) not in (2, 3):
            return Value.null()
        from workspace_interpreter import doc_primitives
        vx = eval_node(node.args[0], ctx)
        vy = eval_node(node.args[1], ctx)
        if vx.type != ValueType.NUMBER or vy.type != ValueType.NUMBER:
            return Value.null()
        root = None
        if len(node.args) == 3:
            vr = eval_node(node.args[2], ctx)
            if vr.type != ValueType.NULL:
                root = _index_path(vr)
                if root is None:
                    return Value.null()
        path = doc_primitives.hit_test(vx.value, vy.value, list(root) if root else None)
        return Value.path(path) if path is not None else Value.null()

    if name == "hit_test_deep":
        if len(node.args) not in (2, 3):
            return Value.null()
        from workspace_interpreter import doc_primitives
        vx = eval_node(node.args[0], ctx)
        vy = eval_node(node.args[1], ctx)
        if vx.type != ValueType.NUMBER or vy.type != ValueType.NUMBER:
            return Value.null()
        include_locked = False
        if len(node.args) == 3:
            vl = eval_node(node.args[2], ctx)
            if vl.type == ValueType.BOOL:
                include_locked = bool(vl.value)
            elif vl.type != ValueType.NULL:
                return Value.null()
        path = doc_primitives.hit_test_deep(
            vx.value, vy.value, include_locked=include_locked,
        )
        return Value.path(path) if path is not None else Value.null()

    # is_group(path) — true iff the registered document resolves the path to a
    # Group (G11: the selection tool's double-click enters only a group).
    # False for a non-path, no document, or a path that does not resolve.
    if name == "is_group":
        if len(node.args) != 1:
            return Value.bool_(False)
        from workspace_interpreter import doc_primitives
        v = eval_node(node.args[0], ctx)
        if v.type != ValueType.PATH:
            return Value.bool_(False)
        return Value.bool_(doc_primitives.is_group(v.value))

    if name == "selection_contains":
        if len(node.args) != 1:
            return Value.bool_(False)
        from workspace_interpreter import doc_primitives
        v = eval_node(node.args[0], ctx)
        if v.type != ValueType.PATH:
            return Value.bool_(False)
        return Value.bool_(doc_primitives.selection_contains(v.value))

    if name == "selection_empty":
        from workspace_interpreter import doc_primitives
        return Value.bool_(doc_primitives.selection_empty())

    # ── Buffer primitives ────────────────────────────────────

    if name == "buffer_length":
        if len(node.args) != 1:
            return Value.number(0)
        from workspace_interpreter import point_buffers
        v = eval_node(node.args[0], ctx)
        if v.type != ValueType.STRING:
            return Value.number(0)
        return Value.number(point_buffers.length(v.value))

    if name == "anchor_buffer_length":
        if len(node.args) != 1:
            return Value.number(0)
        from workspace_interpreter import anchor_buffers
        v = eval_node(node.args[0], ctx)
        if v.type != ValueType.STRING:
            return Value.number(0)
        return Value.number(anchor_buffers.length(v.value))

    if name == "anchor_buffer_hit":
        if len(node.args) != 4:
            return Value.bool_(False)
        from workspace_interpreter import anchor_buffers
        vn, *numbers = (eval_node(a, ctx) for a in node.args)
        if vn.type != ValueType.STRING or any(v.type != ValueType.NUMBER for v in numbers):
            return Value.bool_(False)
        return Value.bool_(anchor_buffers.hit(vn.value, *(v.value for v in numbers)))

    if name == "anchor_buffer_close_hit":
        if len(node.args) != 4:
            return Value.bool_(False)
        from workspace_interpreter import anchor_buffers
        vn = eval_node(node.args[0], ctx)
        vx = eval_node(node.args[1], ctx)
        vy = eval_node(node.args[2], ctx)
        vr = eval_node(node.args[3], ctx)
        if (vn.type != ValueType.STRING
                or vx.type != ValueType.NUMBER
                or vy.type != ValueType.NUMBER
                or vr.type != ValueType.NUMBER):
            return Value.bool_(False)
        return Value.bool_(anchor_buffers.close_hit(
            vn.value, vx.value, vy.value, vr.value))

    # Unknown function
    return Value.null()


# ── Binary operators ─────────────────────────────────────────


def _eval_binary(node: BinaryOp, ctx: dict) -> Value:
    left = eval_node(node.left, ctx)
    right = eval_node(node.right, ctx)

    if node.op == "==":
        return Value.bool_(_strict_eq(left, right))
    if node.op == "!=":
        return Value.bool_(not _strict_eq(left, right))
    if node.op == "<":
        return _numeric_cmp(left, right, lambda a, b: a < b)
    if node.op == ">":
        return _numeric_cmp(left, right, lambda a, b: a > b)
    if node.op == "<=":
        return _numeric_cmp(left, right, lambda a, b: a <= b)
    if node.op == ">=":
        return _numeric_cmp(left, right, lambda a, b: a >= b)
    # Arithmetic
    if node.op == "+":
        if left.type == ValueType.NUMBER and right.type == ValueType.NUMBER:
            return Value.number(left.value + right.value)
        # String concatenation
        return Value.string(left.to_string() + right.to_string())
    if node.op == "-":
        if left.type == ValueType.NUMBER and right.type == ValueType.NUMBER:
            return Value.number(left.value - right.value)
        return Value.null()
    if node.op == "*":
        if left.type == ValueType.NUMBER and right.type == ValueType.NUMBER:
            return Value.number(left.value * right.value)
        return Value.null()
    if node.op == "/":
        if left.type == ValueType.NUMBER and right.type == ValueType.NUMBER:
            if right.value == 0:
                return Value.null()
            return Value.number(left.value / right.value)
        return Value.null()

    return Value.null()


def _strict_eq(left: Value, right: Value) -> bool:
    """Strict typed equality. Different types → false."""
    if left.type != right.type:
        return False
    if left.type == ValueType.NULL:
        return True
    if left.type == ValueType.COLOR:
        # Normalize both to 6-digit lowercase for comparison
        return _normalize_color(left.value) == _normalize_color(right.value)
    return left.value == right.value


def _normalize_color(c: str) -> str:
    c = c.lower()
    if len(c) == 4:
        return "#" + c[1]*2 + c[2]*2 + c[3]*2
    return c


def _numeric_cmp(left: Value, right: Value, op) -> Value:
    if left.type != ValueType.NUMBER or right.type != ValueType.NUMBER:
        return Value.bool_(False)
    return Value.bool_(op(left.value, right.value))


# ── Unary operators ──────────────────────────────────────────


def _eval_unary(node: UnaryOp, ctx: dict) -> Value:
    if node.op == "not":
        val = eval_node(node.operand, ctx)
        return Value.bool_(not val.to_bool())
    if node.op == "-":
        val = eval_node(node.operand, ctx)
        if val.type == ValueType.NUMBER:
            return Value.number(-val.value)
        return Value.null()
    return Value.null()


# ── Ternary ──────────────────────────────────────────────────


def _eval_ternary(node: Ternary, ctx: dict) -> Value:
    cond = eval_node(node.condition, ctx)
    if cond.to_bool():
        return eval_node(node.true_expr, ctx)
    return eval_node(node.false_expr, ctx)


# ── Logical operators ────────────────────────────────────────


def _eval_logical(node: LogicalOp, ctx: dict) -> Value:
    left = eval_node(node.left, ctx)
    if node.op == "and":
        if not left.to_bool():
            return left
        return eval_node(node.right, ctx)
    if node.op == "or":
        if left.to_bool():
            return left
        return eval_node(node.right, ctx)
    return Value.null()
