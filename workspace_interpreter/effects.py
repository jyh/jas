"""Effects interpreter for the workspace YAML schema.

Executes effect lists from actions and behaviors. Each effect is a
dict with a single key identifying the effect type. Pure Python,
no Qt dependency.
"""

from __future__ import annotations

import math

from workspace_interpreter.align_law import ALIGN_OPS
from workspace_interpreter.boolean_law import (
    BOOLEAN_KEYS,
    make_compound_shape_on_store,
    release_compound_shape_on_store,
    repeat_boolean_operation_on_store,
    run_boolean_on_store,
)
from workspace_interpreter.expr import evaluate
from workspace_interpreter.rounding import nearest
from workspace_interpreter.state_store import StateStore, _native_view
from workspace_interpreter.stroke_law import DASH_DEFAULT

# The eight Document Setup / Print field effects and the op-layer op each
# writes (STATUS-jas row 383), as Rust's `effects::PRINT_FIELD_EFFECTS`.
_PRINT_FIELD_EFFECTS = {
    "doc.set_print_preferences_field": "set_print_preferences_field",
    "doc.set_marks_and_bleed_field": "set_marks_and_bleed_field",
    "doc.set_output_field": "set_output_field",
    "doc.set_output_ink_field": "set_output_ink_field",
    "doc.set_graphics_field": "set_graphics_field",
    "doc.set_color_management_field": "set_color_management_field",
    "doc.set_document_setup_field": "set_document_setup_field",
    "doc.set_advanced_field": "set_advanced_field",
}


def _set_by_scoped_target(store: StateStore, raw_target: str, value) -> None:
    """Route a scope-qualified ``set:`` target to the right section
    of the StateStore.

    Target shapes (leading ``$`` stripped):
        ``tool.<id>.<key>``   -> ``store.set_tool``
        ``panel.<key>``       -> active panel's scope
        ``dialog.<key>``      -> open dialog's scope (no-op if none open)
        ``state.<key>``       -> global state (explicit)
        anything else         -> global state (bare, legacy)

    Matches the Rust/Swift/OCaml set_by_scoped_target dispatchers.
    """
    target = raw_target[1:] if raw_target.startswith("$") else raw_target
    if "." not in target:
        store.set(target, value)
        return
    head, rest = target.split(".", 1)
    if head == "tool":
        if "." not in rest:
            # tool.<id> without field — malformed, drop silently.
            return
        tool_id, key = rest.split(".", 1)
        store.set_tool(tool_id, key, value)
    elif head == "panel":
        panel_id = store.get_active_panel_id()
        if panel_id is not None:
            store.set_panel(panel_id, rest, value)
    elif head == "dialog":
        # Dialog-scope write (e.g. a radio's on_check `set: { dialog.mode }`).
        # set_dialog no-ops when no dialog is open; these targets only occur
        # in dialog content so that is the correct guard. Without this arm the
        # write fell through to a bogus global key "dialog.<key>" that nothing
        # reads back (eval resolves `dialog.*` from the dialog scope).
        store.set_dialog(rest, value)
    elif head == "state":
        store.set(rest, value)
    else:
        store.set(target, value)


def run_dialog_on_change(ctx: dict, store: StateStore,
                         actions: dict | None = None,
                         platform_effects: dict | None = None,
                         dialogs: dict | None = None,
                         schema=None,
                         diagnostics: list | None = None,
                         **_ignored) -> None:
    """Dialog on_change post-batch hook. Fires the action declared on
    the open dialog's on_change field whenever the batch mutated
    dialog state. Per-batch debounced (one fire per UI tick batch).
    Re-entrancy guarded so the action's effects do not re-fire.
    See SCALE_TOOL.md §Preview. ``run_effects`` runs it after every
    batch, and a widget event after its bind write (``widget_event``),
    which is a batch of its own that may run no effects at all."""
    if not store.is_firing_on_change() and store.take_dialog_dirty():
        on_change_action = store.get_dialog_on_change()
        if on_change_action:
            store.set_firing_on_change(True)
            try:
                _run_one({"dispatch": on_change_action}, ctx, store, actions,
                         platform_effects, dialogs, schema, diagnostics)
            finally:
                store.set_firing_on_change(False)


def run_effects(effects: list, ctx: dict, store: StateStore,
                actions: dict | None = None,
                platform_effects: dict | None = None,
                dialogs: dict | None = None,
                schema=None,
                diagnostics: list | None = None,
                model=None,
                action_name: str | None = None):
    """Execute a list of effects.

    Args:
        effects: List of effect dicts.
        ctx: Additional evaluation context (params, event, etc.).
        store: The state store to read from and mutate.
        actions: The actions catalog for dispatch effects.
        platform_effects: Registry of platform-specific effect handlers
            keyed by effect name. Each handler receives (effect_data, ctx, store).
        dialogs: Dialog definitions dict for open_dialog effects.
        schema: Optional SchemaTable for schema-driven set: coercion.
            When None, set: uses the legacy untyped path.
        diagnostics: Mutable list to which diagnostic dicts are appended.
            Each dict has {level, key, reason}. Ignored when schema is None.
        model: Optional document Model for transaction ownership (OP_LOG.md §9,
            Increment 3b-B). When supplied, this run_effects call OWNS the undo
            transaction iff none was open when it started — so a reentrant nested
            run_effects (dispatch / on_change / let-in / if-then) does NOT commit
            the outer's transaction. The owner commits once at the end, spanning
            every effect in this batch into a single undo step. ``model`` carries
            no platform-specific dependency here: the doc.* mutations reach the
            document through the ``platform_effects`` closures; this thread is
            ONLY for the begin/name/commit bracket the batch owner must run.
            Nested run_effects calls pass model=None (the inner batch is not the
            owner). When None (the Flask path and all non-doc callers), the
            bracket is skipped and behavior is byte-unchanged.
        action_name: Optional action/event verb naming the owning transaction
            (OP_LOG.md §9). Stamped via ``model.name_txn`` just before commit, so
            the journal's name-legibility hole is closed for the doc.* batch.
    """
    if not effects and model is None:
        return
    # OP_LOG.md §9, Increment 3b-B: this batch OWNS the transaction only if none
    # was open when it started. ``begin_txn`` (lazily opened by op_apply for the
    # mutating verbs) and ``commit_txn`` are no-ops when nothing opened one, so a
    # no-edit gesture stays anonymous and commits nothing.
    owns_txn = model is not None and not model.in_txn
    # A transaction opened inside this batch by any bracket (``edit_document``,
    # ``with_txn``, or direct ``begin_txn``) takes the action's name at
    # ``begin_txn`` (row 415).
    set_batch_name = owns_txn and action_name is not None
    prior_batch_name = model.batch_action_name if set_batch_name else None
    if set_batch_name:
        model.batch_action_name = action_name
    try:
        if not effects:
            # An empty batch with a model still respects ownership semantics (the
            # bracket below is a clean no-op), so fall through to the owner commit.
            effects = []
        # Thread ctx through the list: each `let:` produces a new ctx visible
        # to subsequent effects in this list only. Inner lists (then/else/do)
        # get their own threading in recursive calls.
        for effect in effects:
            # Bare-string effects (e.g. `- snapshot` in YAML) normalize to
            # a single-key mapping with null value.
            if isinstance(effect, str):
                effect = {effect: None}
            if isinstance(effect, dict):
                # Extract optional `as: <name>` return-binding (PHASE3 §5.5)
                as_name = effect.get("as") if isinstance(effect.get("as"), str) else None
                result = _run_one(effect, ctx, store, actions, platform_effects, dialogs,
                                  schema, diagnostics)
                # _run_one may return a new_ctx (from let:) OR a (new_ctx, return_value)
                # tuple. Normalize.
                new_ctx = None
                return_value = None
                if isinstance(result, tuple):
                    new_ctx, return_value = result
                else:
                    new_ctx = result
                if new_ctx is not None:
                    ctx = new_ctx
                if as_name is not None and return_value is not None:
                    ctx = {**ctx, as_name: return_value}

        run_dialog_on_change(ctx, store, actions, platform_effects, dialogs,
                             schema, diagnostics)

        # OP_LOG.md §9, Increment 3b-B: commit the transaction this batch opened (if
        # any), making the whole action one undo step. Name it with the action/event
        # verb so the journal's name-legibility hole is closed. name_txn/commit_txn
        # are no-ops when nothing opened one or when this call is nested (owns_txn is
        # False). Set the name just before commit, once this batch's lazily-opened
        # transaction (if any) is live.
        if owns_txn and model is not None:
            if action_name is not None:
                model.name_txn(action_name)
            model.commit_txn()
    finally:
        if set_batch_name:
            model.batch_action_name = prior_batch_name


def _eval(expr, store: StateStore, ctx: dict):
    """Evaluate an expression against the store's current state + ctx."""
    eval_ctx = store.eval_context(ctx)
    result = evaluate(str(expr) if expr is not None else "", eval_ctx)
    return result.value


def _dispatch_param(v, store: StateStore, ctx: dict):
    """A dispatch parameter's value, by the rule both apps apply (Rust's
    `dispatch_param_value`, Swift's dispatch). A YAML literal that is not a
    string (`copy: true`, `index: 2`) is that value; `str(True)` would
    evaluate the unknown identifier "True" to null. A string is an
    expression, except that a BARE identifier evaluating to null is its own
    name: `params: {target: artboard}` means the string "artboard". A null
    from a path (`state.absent`) stays null. A PATH value is encoded as its
    `__path__` marker (matching Rust's `value_to_json`) so the callee reads
    it back as a PATH rather than a stringified tuple."""
    if not isinstance(v, str):
        return v
    from workspace_interpreter.expr_types import ValueType
    result = evaluate(v, store.eval_context(ctx))
    if result.type == ValueType.NULL and v and all(c.isalnum() or c == "_" for c in v):
        return v
    if result.type == ValueType.CLOSURE:
        return None
    return _stored(result)


def _stored(v):
    """A value as the store holds it: a PATH (alone, or as an element of a list
    literal such as ``[as_path(param.path)]``) is the ``__path__`` marker, as
    ``list_toggle`` writes it and as Rust's ``value_to_json`` and Swift's
    ``valueToAny`` do (STATUS-jas item 38 step 3c)."""
    from workspace_interpreter.expr_types import Value, ValueType
    if isinstance(v, Value):
        return {"__path__": list(v.value)} if v.type == ValueType.PATH else _stored(v.value)
    if isinstance(v, tuple):
        return {"__path__": list(v)}
    if isinstance(v, list):
        return [_stored(e) for e in v]
    return v


def _brush_library_slug(name: str) -> str:
    """Save Brush Library's slug: lower-case ASCII letters and digits kept,
    every other run of characters one `_`, the ends trimmed, `library` when
    nothing is left (`brush.save_library`)."""
    import re
    # ASCII-only lower-casing: str.lower() is Unicode-wide (the Kelvin sign
    # U+212A becomes "k"), and the ports must not depend on that table.
    ascii_lower = name.translate({c: c + 32 for c in range(ord("A"), ord("Z") + 1)})
    return re.sub(r"[^a-z0-9]+", "_", ascii_lower).strip("_") or "library"



def _save_library(store, kind, panel, lib, name):
    """Save library `lib` of `<kind>_libraries` under `name` (the
    `brush.save_library` / `swatch.save_library` law, above)."""
    import copy
    libs = store.get_data_path(f"{kind}_libraries")
    if (not isinstance(lib, str) or not isinstance(name, str) or not name
            or not isinstance(libs, dict) or not isinstance(libs.get(lib), dict)):
        return
    slug = _brush_library_slug(name)
    if slug != lib and slug in libs:
        n = 2
        while f"{slug}_{n}" in libs:
            n += 1
        slug = f"{slug}_{n}"
    saved = copy.deepcopy(libs[lib])
    saved["name"] = name
    store.set_data_path(f"{kind}_libraries.{slug}", saved)
    if slug != lib and kind == "gradient":
        store.set_panel(panel, "active_library_id", slug)
    elif slug != lib:
        store.list_toggle(panel, "open_libraries", slug,
                          key_field="id", insert={"collapsed": False})
        store.set_panel(panel, "selected_library", slug)
    store.pending_writes.append(
        {"kind": f"{kind}_library", "slug": slug, "manifest": copy.deepcopy(saved)})

def _doc_op_args(spec: dict, eval_ctx: dict) -> dict:
    """A `doc.op` spec as the op layer reads it: `op` verbatim, every other
    string field evaluated as an expression in the action's scope, other
    values verbatim. A PATH value passes as its index list (the op layer's
    `parse_path` form, not the store's `__path__` marker); a closure as null.
    Rust `doc_op_args` and Swift `docOpArgs` are the same."""
    from workspace_interpreter.expr_types import ValueType
    op = {}
    for key, v in spec.items():
        if key == "op" or not isinstance(v, str):
            op[key] = v
            continue
        result = evaluate(v, eval_ctx)
        if result.type == ValueType.PATH:
            op[key] = list(result.value)
        elif result.type == ValueType.CLOSURE:
            op[key] = None
        else:
            op[key] = result.value
    return op


def _named_reference_point(spec: dict, eval_ctx: dict):
    """The point a transform apply names, or None for the middle of the
    selection: ``about_x`` / ``about_y`` where the caller gives them (the options
    dialog, which gives null when no point was clicked for it), else the tool's
    ``state.transform_reference_point``. Rust ``named_reference_point``."""
    from workspace_interpreter.expr_types import ValueType
    if "about_x" in spec:
        point = [evaluate("null" if spec.get(k) is None else str(spec[k]), eval_ctx) for k in ("about_x", "about_y")]
        return [v.value for v in point] if all(v.type == ValueType.NUMBER for v in point) else None
    held = evaluate("state.transform_reference_point", eval_ctx)
    return held.value if held.type == ValueType.LIST else None


def _eval_number(raw, eval_ctx: dict) -> float:
    """Evaluate a numeric effect argument as Rust's ``eval_number`` does:
    a number as itself; a string evaluated as an expression in ``eval_ctx``
    and kept only if it is a number; a bool, null, anything else, or an
    absent key as 0.0."""
    from workspace_interpreter.expr_types import ValueType
    if isinstance(raw, bool) or raw is None:
        return 0.0
    if isinstance(raw, (int, float)):
        return float(raw)
    if isinstance(raw, str):
        result = evaluate(raw, eval_ctx)
        if result.type == ValueType.NUMBER and not isinstance(result.value, bool):
            return float(result.value)
    return 0.0


def _eval_bool(raw, eval_ctx: dict) -> bool:
    """Evaluate a boolean effect argument as Rust's ``eval_bool`` does:
    a bool as itself; a string evaluated as an expression in ``eval_ctx``
    and read by ``Value.to_bool()``; anything else as ``False``."""
    if isinstance(raw, bool):
        return raw
    if isinstance(raw, str):
        return evaluate(raw, eval_ctx).to_bool()
    return False


def _eval_string(raw, eval_ctx: dict) -> str:
    """Evaluate a string effect argument as Rust's ``eval_string`` does:
    a string evaluated as an expression in ``eval_ctx`` and kept only if
    the result is a string; anything else as ``""``."""
    from workspace_interpreter.expr_types import ValueType
    if isinstance(raw, str):
        result = evaluate(raw, eval_ctx)
        if result.type == ValueType.STRING and isinstance(result.value, str):
            return result.value
    return ""


def _used_stroke_brushes(document: dict | None) -> set[str]:
    """Every non-empty ``stroke_brush`` id on any element of the document, at
    any depth (layers and groups nest through ``children``), selected or not.
    The brush.select_unused arm reads it."""
    used: set[str] = set()

    def walk(node):
        if isinstance(node, dict):
            brush = node.get("stroke_brush")
            if isinstance(brush, str) and brush:
                used.add(brush)
            for child in node.get("children") or []:
                walk(child)

    for layer in (document or {}).get("layers") or []:
        walk(layer)
    return used


def _brush_options_confirm(store) -> None:
    """Brush Options confirm (`brush.options_confirm`): per-mode dispatch
    mirroring Rust's `brush_options_confirm_dispatch` (`effects.rs`).

    Reads `mode`, `library`, and `brush_slug` from the dialog's params and
    `brush_name`, `brush_type`, `angle`, `roundness`, `size`, and the flat
    `*_variation_mode` / `*_variation_min` / `*_variation_max` fields from
    the dialog's state (assembling each stored `{mode, min?, max?}` object).
    No-op when there is no document or no brush library.
    """
    if store._document is None:
        return
    import copy
    import json

    raw_params = store.get_dialog_params()
    params = raw_params if isinstance(raw_params, dict) else {}
    state = store.get_dialog_state()

    def _str_field(mapping: dict, key: str, default: str) -> str:
        val = mapping.get(key)
        return val if isinstance(val, str) else default

    def _f64_field(mapping: dict, key: str, default: float) -> float:
        val = mapping.get(key)
        if isinstance(val, (int, float)) and not isinstance(val, bool):
            return float(val)
        return default

    def _opt_f64_field(mapping: dict, key: str) -> float | None:
        val = mapping.get(key)
        if isinstance(val, (int, float)) and not isinstance(val, bool):
            return float(val)
        return None

    def _variation_field(mapping: dict, prefix: str) -> dict:
        mode = mapping.get(f"{prefix}_variation_mode")
        var: dict = {"mode": "fixed" if mode is None else copy.deepcopy(mode)}
        lo = _opt_f64_field(mapping, f"{prefix}_variation_min")
        if lo is not None:
            var["min"] = lo
        hi = _opt_f64_field(mapping, f"{prefix}_variation_max")
        if hi is not None:
            var["max"] = hi
        return var

    mode = _str_field(params, "mode", "create")
    library = _str_field(params, "library", "")
    brush_slug = _str_field(params, "brush_slug", "")

    name = _str_field(state, "brush_name", "Brush")
    brush_type = _str_field(state, "brush_type", "calligraphic")
    angle = _f64_field(state, "angle", 0.0)
    roundness = _f64_field(state, "roundness", 100.0)
    size = _f64_field(state, "size", 5.0)
    angle_var = _variation_field(state, "angle")
    roundness_var = _variation_field(state, "roundness")
    size_var = _variation_field(state, "size")

    if library:
        lib_key = library
    else:
        libs = store.get_data_path("brush_libraries")
        if isinstance(libs, dict) and libs:
            lib_key = sorted(libs.keys())[0]
        else:
            lib_key = ""
    if not lib_key:
        return

    if mode == "create":
        raw = "".join(
            c.lower() if ("a" <= c <= "z" or "A" <= c <= "Z" or "0" <= c <= "9") else "_"
            for c in name
        )
        path = f"brush_libraries.{lib_key}.brushes"
        cur = store.get_data_path(path)
        existing = {
            b["slug"]
            for b in (cur if isinstance(cur, list) else [])
            if isinstance(b, dict) and isinstance(b.get("slug"), str)
        }
        slug = raw
        n = 2
        while slug in existing:
            slug = f"{raw}_{n}"
            n += 1
        brush: dict = {"name": name, "slug": slug, "type": brush_type}
        if brush_type == "calligraphic":
            brush["angle"] = angle
            brush["roundness"] = roundness
            brush["size"] = size
            brush["angle_variation"] = angle_var
            brush["roundness_variation"] = roundness_var
            brush["size_variation"] = size_var
        brushes = list(cur) if isinstance(cur, list) else []
        brushes.append(brush)
        store.set_data_path(path, brushes)
        store.set_panel("brushes", "selected_library", lib_key)
        store.set_panel("brushes", "selected_brushes", [slug])

    elif mode == "library_edit" and brush_slug:
        path = f"brush_libraries.{lib_key}.brushes"
        cur = store.get_data_path(path)
        if not isinstance(cur, list):
            return
        patch: dict = {"name": name}
        if brush_type == "calligraphic":
            patch["angle"] = angle
            patch["roundness"] = roundness
            patch["size"] = size
            patch["angle_variation"] = angle_var
            patch["roundness_variation"] = roundness_var
            patch["size_variation"] = size_var
        brushes = list(cur)
        for i, b in enumerate(brushes):
            if isinstance(b, dict) and b.get("slug") == brush_slug:
                updated = dict(b)
                updated.update(patch)
                brushes[i] = updated
                break
        store.set_data_path(path, brushes)

    elif mode == "instance_edit":
        overrides = {"angle": angle, "roundness": roundness, "size": size}
        s = json.dumps(overrides, separators=(",", ":"))
        store.apply_op({
            "op": "set_attr_on_selection",
            "attr": "stroke_brush_overrides",
            "value": s,
        })


def _colour_hex(colour) -> str | None:
    """A colour as lower-case 6-digit hex without the ``#``, as the ports'
    ``Color::to_hex`` gives it: a hex string as written, or a structured colour
    (``space`` rgb / hsb / cmyk, components in 0..1, hue in degrees) converted
    to RGB and rounded half away from zero (Rust's ``f64::round``, not Python's
    half-to-even ``round``). ``None`` for anything else."""
    if isinstance(colour, str):
        return colour.lstrip("#").lower()
    if not isinstance(colour, dict):
        return None
    space = colour.get("space", "rgb")
    num = lambda k: float(colour.get(k) or 0.0)
    if space == "rgb":
        r, g, b = num("r"), num("g"), num("b")
    elif space == "cmyk":
        c, m, y, k = num("c"), num("m"), num("y"), num("k")
        r, g, b = (1 - c) * (1 - k), (1 - m) * (1 - k), (1 - y) * (1 - k)
    elif space == "hsb":
        h, s, v = num("h") % 360.0, num("s"), num("b")
        cc = v * s
        x = cc * (1 - abs((h / 60.0) % 2 - 1))
        m = v - cc
        r, g, b = [(cc, x, 0), (x, cc, 0), (0, cc, x), (0, x, cc), (x, 0, cc), (cc, 0, x)][int(h // 60) % 6]
        r, g, b = r + m, g + m, b + m
    else:
        return None
    to = lambda v: max(0, min(255, int(math.floor(v * 255.0 + 0.5))))
    return f"{to(r):02x}{to(g):02x}{to(b):02x}"


def _new_container(kind: str, name: str | None, children: list) -> dict:
    """A new Layer (``kind`` "layer") or Group holding ``children``, in the
    form the store holds its document: the op bridge's test JSON, written by
    the op layer's own codec rather than typed here. The children are already
    in that form (clones of the store's own elements). A native-form element
    inserted into a store that has run an op left it holding two forms, and its
    next op raised (STATUS-jas item 34)."""
    import json
    from document.document import Document
    from geometry.element import Group, Layer
    from geometry.test_json import document_to_test_json
    inner = Layer(name=name) if kind == "layer" else Group()
    doc = Document(layers=(inner,) if kind == "layer" else (Layer(children=(inner,)),))
    top = json.loads(document_to_test_json(doc))["layers"][0]
    elem = top if kind == "layer" else top["children"][0]
    elem["children"] = children
    return elem


def _document_colours(document: dict | None) -> set[str]:
    """Every fill and stroke colour of every element of the document, at any
    depth (layers and groups nest through ``children``), as ``_colour_hex``
    gives it. The swatch.select_unused and swatch.add_used_colors arms read it."""
    used: set[str] = set()

    def walk(node):
        if isinstance(node, dict):
            for slot in ("fill", "stroke"):
                paint = node.get(slot)
                if isinstance(paint, dict):
                    h = _colour_hex(paint.get("color"))
                    if h is not None:
                        used.add(h)
            for child in node.get("children") or []:
                walk(child)

    for layer in (document or {}).get("layers") or []:
        walk(layer)
    return used


def apply_set_schemadriven(
    set_map: dict,
    store: StateStore,
    schema,
    diagnostics: list,
    active_panel: str | None = None,
) -> None:
    """Apply a schema-driven set: effect from already-evaluated values.

    set_map values are Python native types (the result of expression evaluation,
    or raw YAML values from test fixtures).  Coercion and scope resolution happen
    here; expression evaluation is the caller's responsibility.
    """
    from workspace_interpreter.schema import coerce_value

    pending: list[tuple[str, str, object]] = []

    for key, value in set_map.items():
        resolved = schema.resolve(key, active_panel)

        if resolved is None:
            diagnostics.append({"level": "warning", "key": key, "reason": "unknown_key"})
            continue
        if resolved == "ambiguous":
            diagnostics.append({"level": "error", "key": key, "reason": "ambiguous_key"})
            continue

        scope, field_name, entry = resolved

        if not entry.writable:
            diagnostics.append({"level": "warning", "key": key, "reason": "field_not_writable"})
            continue

        coerced, error = coerce_value(value, entry)
        if error:
            diagnostics.append({"level": "error", "key": key, "reason": error})
            continue

        pending.append((scope, field_name, coerced))

    # Apply all successful writes as a batch
    for scope, field_name, value in pending:
        if scope == "state":
            store.set(field_name, value)
        else:
            panel_id = scope[len("panel:"):]
            store.set_panel(panel_id, field_name, value)


def _run_one(effect: dict, ctx: dict, store: StateStore,
             actions: dict | None, platform_effects: dict | None,
             dialogs: dict | None, schema=None, diagnostics: list | None = None):
    """Execute one effect. Returns a new ctx if the effect introduces a
    binding (let:), else None. Callers in run_effects use the returned
    ctx for subsequent effects in the same list."""

    # Platform-specific handlers take priority over built-ins so apps
    # can override snapshot/doc.set with Model-based versions. The
    # handler's return value is propagated as the effect's return value
    # (bound via `as:` when present).
    if platform_effects:
        for key in effect:
            if key == "as":
                continue
            handler = platform_effects.get(key)
            if handler:
                result = handler(effect[key], ctx, store)
                return None, result

    # let: { name: expr, ... } — PHASE3 §5.1
    # Two shapes: sibling-threading (no `in:`) and scoped (`let: {...}
    # in: [...]` runs the nested list with bindings, then drops them).
    # Tool YAMLs (e.g. selection) use the scoped form.
    if "let" in effect:
        from workspace_interpreter.expr_types import ValueType
        bindings = effect["let"]
        new_ctx = dict(ctx)
        for name, expr in bindings.items():
            eval_ctx = store.eval_context(new_ctx)
            result = evaluate(str(expr) if expr is not None else "", eval_ctx)
            # Preserve Value wrapper for types that can't round-trip
            # through their .value (CLOSURE, PATH). Other types unwrap.
            if result.type in (ValueType.CLOSURE, ValueType.PATH):
                new_ctx[name] = result
            else:
                new_ctx[name] = result.value
        if "in" in effect and isinstance(effect["in"], list):
            run_effects(
                effect["in"], new_ctx, store,
                actions, platform_effects, dialogs,
                schema, diagnostics,
            )
            return None
        return new_ctx

    # snapshot — PHASE3 §5.2 — push undo checkpoint on active document
    if "snapshot" in effect:
        store.snapshot()
        return None

    # doc.snapshot -- the same checkpoint (STATUS-jas row 383): 27 shipped
    # effect lists open theirs this way (nudge, the transform applies), and
    # Rust's engine runs it as it runs `snapshot` (`begin_txn`). Until row 383
    # the reference had no arm, so each ran one checkpoint short, silently.
    if "doc.snapshot" in effect:
        store.snapshot()
        return None

    # doc.create_layer: { name } — PHASE3 sub-tollgate 2
    # Factory returning a Layer element dict with sane defaults. Bind
    # via `as:` and then insert with doc.insert_at / doc.insert_after.
    if "doc.create_layer" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.create_layer"]
        if not isinstance(spec, dict):
            return None, None
        name_expr = spec.get("name", "'Layer'")
        eval_ctx = store.eval_context(ctx)
        name_val = evaluate(str(name_expr), eval_ctx)
        name = name_val.value if name_val.type == ValueType.STRING else "Layer"
        return None, _new_container("layer", name, [])

    # doc.create_artboard: { [field]: expr, ... } — ARTBOARDS.md §Menu — New Artboard
    # Factory-and-insert: mints a fresh 8-char base36 id, picks the
    # next unused "Artboard N" name unless overridden, appends to
    # document.artboards, and returns the new artboard for `as:`.
    if "doc.create_artboard" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.create_artboard"]
        overrides: dict = {}
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            for k, v in spec.items():
                if isinstance(v, str):
                    val = evaluate(v, eval_ctx)
                    overrides[k] = val.value if val.type != ValueType.CLOSURE else None
                else:
                    overrides[k] = v
        artboard = store.create_artboard(overrides)
        return None, artboard

    # doc.delete_artboard_by_id: id_expr — ARTBOARDS.md §Menu — Delete Artboards
    # Removes the artboard with the given id from document.artboards.
    # Returns the deleted artboard for `as:` binding, or None.
    if "doc.delete_artboard_by_id" in effect:
        from workspace_interpreter.expr_types import ValueType
        id_expr = effect["doc.delete_artboard_by_id"]
        eval_ctx = store.eval_context(ctx)
        val = evaluate(str(id_expr) if id_expr is not None else "", eval_ctx)
        if val.type != ValueType.STRING:
            return None, None
        deleted = store.delete_artboard_by_id(val.value)
        return None, deleted

    # doc.duplicate_artboard: { id, offset_x?, offset_y?, among? }
    # — ARTBOARDS.md §Menu — Duplicate Artboards
    # Deep-copies the artboard with the given id and appends it with
    # a fresh id, next-unused name, offset position. Returns the new
    # artboard.
    if "doc.duplicate_artboard" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.duplicate_artboard"]
        if isinstance(spec, str):
            spec = {"id": spec}
        if not isinstance(spec, dict):
            return None, None
        eval_ctx = store.eval_context(ctx)
        id_val = evaluate(str(spec.get("id", "")), eval_ctx)
        if id_val.type != ValueType.STRING:
            return None, None
        ox = 20
        oy = 20
        if "offset_x" in spec:
            v = evaluate(str(spec["offset_x"]), eval_ctx)
            if v.type == ValueType.NUMBER:
                ox = v.value
        if "offset_y" in spec:
            v = evaluate(str(spec["offset_y"]), eval_ctx)
            if v.type == ValueType.NUMBER:
                oy = v.value
        among = []
        if "among" in spec:
            v = evaluate(str(spec["among"]), eval_ctx)
            if v.type == ValueType.LIST:
                among = v.value
        dup = store.duplicate_artboard(id_val.value, ox, oy, among)
        return None, dup

    # doc.move_artboards_up: ids_expr — ARTBOARDS.md §Reordering
    # Applies the swap-with-neighbor-skipping-selected rule to the
    # given list of artboard ids.
    if "doc.move_artboards_up" in effect:
        from workspace_interpreter.expr_types import ValueType
        ids_expr = effect["doc.move_artboards_up"]
        eval_ctx = store.eval_context(ctx)
        val = evaluate(str(ids_expr) if ids_expr is not None else "", eval_ctx)
        if val.type != ValueType.LIST:
            return None
        store.move_artboards_up(val.value)
        return None

    # doc.move_artboards_down: ids_expr — ARTBOARDS.md §Reordering
    if "doc.move_artboards_down" in effect:
        from workspace_interpreter.expr_types import ValueType
        ids_expr = effect["doc.move_artboards_down"]
        eval_ctx = store.eval_context(ctx)
        val = evaluate(str(ids_expr) if ids_expr is not None else "", eval_ctx)
        if val.type != ValueType.LIST:
            return None
        store.move_artboards_down(val.value)
        return None

    # preferences.toggle_member: { key, value } — STATUS-jas item 37
    # Toggles `value` (an expression) in the LIST preference at `key` (a
    # literal dotted path), as a user override over the bundle's default.
    if "preferences.toggle_member" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["preferences.toggle_member"]
        if not isinstance(spec, dict) or not isinstance(spec.get("key"), str):
            return None
        value_result = evaluate(str(spec.get("value")), store.eval_context(ctx))
        if value_result.type in (ValueType.NULL, ValueType.CLOSURE):
            return None
        store.toggle_preference_member(spec["key"], value_result.value)
        return None

    # doc.set_artboard_options_field: { field, value }
    # — ARTBOARDS.md §Artboard Options Dialogue — Global section
    # Writes a document-wide artboard option
    # (fade_region_outside_artboard / update_while_dragging).
    if "doc.set_artboard_options_field" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.set_artboard_options_field"]
        if not isinstance(spec, dict):
            return None
        field = spec.get("field")
        if not isinstance(field, str):
            return None
        value_expr = spec.get("value")
        eval_ctx = store.eval_context(ctx)
        if isinstance(value_expr, str):
            value_result = evaluate(value_expr, eval_ctx)
            value = value_result.value if value_result.type != ValueType.CLOSURE else None
        else:
            value = value_expr
        store.set_artboard_options_field(field, value)
        return None

    # doc.set_artboard_field: { id, field, value, max_length? }
    # — ARTBOARDS.md §Rename, §Artboard Options Dialogue
    # Writes value to the named field on the artboard with the given id.
    if "doc.set_artboard_field" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.set_artboard_field"]
        if not isinstance(spec, dict):
            return None
        eval_ctx = store.eval_context(ctx)
        id_val = evaluate(str(spec.get("id", "")), eval_ctx)
        if id_val.type != ValueType.STRING:
            return None
        field = spec.get("field")
        if not isinstance(field, str):
            return None
        value_expr = spec.get("value")
        if isinstance(value_expr, str):
            value_result = evaluate(value_expr, eval_ctx)
            value = value_result.value if value_result.type != ValueType.CLOSURE else None
        else:
            value = value_expr
        # A text is cut after so many characters.
        if isinstance(value, str) and isinstance(spec.get("max_length"), int):
            value = value[:spec["max_length"]]
        store.set_artboard_field(id_val.value, field, value)
        return None

    # doc.op: { op: <name>, ...fields } — one journaled op by name, through
    # the op layer every port has (the model verbs: unlock_all, show_all).
    # Applied to the store's document (StateStore.apply_op). Every field but
    # `op` is an expression in the action's scope, so a row action names its
    # row (`path: param.path`, STATUS-jas item 38); see _doc_op_args.
    if "doc.op" in effect:
        spec = effect["doc.op"]
        if isinstance(spec, dict) and isinstance(spec.get("op"), str):
            store.apply_op(_doc_op_args(spec, store.eval_context(ctx)))
        return None

    # doc.translate_selection: { dx, dy } — translate the current selection
    # through the op layer's `move_selection` op, as Rust's `effects.rs` does.
    if "doc.translate_selection" in effect:
        spec = effect["doc.translate_selection"]
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            dx = _eval_number(spec.get("dx"), eval_ctx)
            dy = _eval_number(spec.get("dy"), eval_ctx)
            if dx != 0 or dy != 0:
                store.apply_op({"op": "move_selection", "dx": dx, "dy": dy})
        return None

    # doc.preview.{capture,restore,clear} — out-of-band document snapshot for
    # transform dialog Preview flows, mirroring Rust's `effects.rs`.
    if "doc.preview.capture" in effect:
        store.document_preview("capture")
        return None
    if "doc.preview.restore" in effect:
        store.document_preview("restore")
        return None
    # doc.paragraph_dialog.preview: <dialog id> — what OK in the open
    # Justification or Hyphenation dialog would write, shown and not recorded.
    if "doc.paragraph_dialog.preview" in effect:
        store.preview_paragraph_dialog(effect["doc.paragraph_dialog.preview"])
        return None
    if "doc.preview.clear" in effect:
        store.document_preview("clear")
        return None

    # doc.scale.apply — Scale Options dialog and Scale tool drag release,
    # mirroring Rust's `effects.rs`.
    if "doc.scale.apply" in effect:
        spec = effect["doc.scale.apply"]
        if isinstance(spec, dict):
            from workspace_interpreter.expr_types import ValueType
            from workspace_interpreter.transform_law import drag_to_scale_factors
            eval_ctx = store.eval_context(ctx)
            ref_point = _named_reference_point(spec, eval_ctx)
            copy = _eval_bool(spec.get("copy"), eval_ctx)
            if "sx" in spec:
                sx = _eval_number(spec.get("sx"), eval_ctx)
                sy = _eval_number(spec.get("sy"), eval_ctx)
            else:
                rx, ry = store.transform_reference_point(ref_point)
                px = _eval_number(spec.get("press_x"), eval_ctx)
                py = _eval_number(spec.get("press_y"), eval_ctx)
                cx = _eval_number(spec.get("cursor_x"), eval_ctx)
                cy = _eval_number(spec.get("cursor_y"), eval_ctx)
                shift = _eval_bool(spec.get("shift"), eval_ctx)
                sx, sy = drag_to_scale_factors(px, py, cx, cy, rx, ry, shift)
            if "scale_strokes" in spec:
                scale_strokes = _eval_bool(spec.get("scale_strokes"), eval_ctx)
            else:
                st = evaluate("state.scale_strokes", eval_ctx)
                scale_strokes = st.value if st.type == ValueType.BOOL else True
            if "scale_corners" in spec:
                scale_corners = _eval_bool(spec.get("scale_corners"), eval_ctx)
            else:
                sc = evaluate("state.scale_corners", eval_ctx)
                scale_corners = sc.value if sc.type == ValueType.BOOL else False
            wrap = _eval_bool(spec.get("wrap"), eval_ctx)
            journal = _eval_bool(spec.get("journal"), eval_ctx)
            store.apply_scale(
                sx, sy, copy, scale_strokes, scale_corners, wrap, journal, ref_point,
            )
        return None

    # doc.rotate.apply — Rotate Options dialog and Rotate tool drag release,
    # mirroring Rust's `effects.rs`.
    if "doc.rotate.apply" in effect:
        spec = effect["doc.rotate.apply"]
        if isinstance(spec, dict):
            from workspace_interpreter.expr_types import ValueType
            from workspace_interpreter.transform_law import drag_to_rotate_angle
            eval_ctx = store.eval_context(ctx)
            ref_point = _named_reference_point(spec, eval_ctx)
            copy = _eval_bool(spec.get("copy"), eval_ctx)
            if "angle" in spec:
                angle = _eval_number(spec.get("angle"), eval_ctx)
            else:
                rx, ry = store.transform_reference_point(ref_point)
                px = _eval_number(spec.get("press_x"), eval_ctx)
                py = _eval_number(spec.get("press_y"), eval_ctx)
                cx = _eval_number(spec.get("cursor_x"), eval_ctx)
                cy = _eval_number(spec.get("cursor_y"), eval_ctx)
                shift = _eval_bool(spec.get("shift"), eval_ctx)
                angle = drag_to_rotate_angle(px, py, cx, cy, rx, ry, shift)
            journal = _eval_bool(spec.get("journal"), eval_ctx)
            store.apply_transform("rotate", angle, "", 0.0, copy, journal, ref_point)
        return None

    # doc.shear.apply — Shear Options dialog and Shear tool drag release,
    # mirroring Rust's `effects.rs`.
    if "doc.shear.apply" in effect:
        spec = effect["doc.shear.apply"]
        if isinstance(spec, dict):
            from workspace_interpreter.expr_types import ValueType
            from workspace_interpreter.transform_law import drag_to_shear_params
            eval_ctx = store.eval_context(ctx)
            ref_point = _named_reference_point(spec, eval_ctx)
            copy = _eval_bool(spec.get("copy"), eval_ctx)
            if "angle" in spec and "axis" in spec:
                angle = _eval_number(spec.get("angle"), eval_ctx)
                axis = _eval_string(spec.get("axis"), eval_ctx)
                axis_angle = _eval_number(spec.get("axis_angle"), eval_ctx)
            else:
                rx, ry = store.transform_reference_point(ref_point)
                px = _eval_number(spec.get("press_x"), eval_ctx)
                py = _eval_number(spec.get("press_y"), eval_ctx)
                cx = _eval_number(spec.get("cursor_x"), eval_ctx)
                cy = _eval_number(spec.get("cursor_y"), eval_ctx)
                shift = _eval_bool(spec.get("shift"), eval_ctx)
                angle, axis, axis_angle = drag_to_shear_params(
                    px, py, cx, cy, rx, ry, shift,
                )
            journal = _eval_bool(spec.get("journal"), eval_ctx)
            store.apply_transform("shear", angle, axis, axis_angle, copy, journal, ref_point)
        return None

    # doc.zoom.{apply,set,fit_rect,fit_elements,fit_selection,fit_all_artboards} — viewport
    # zoom and fit effects, mirroring Rust's `effects.rs` on the held Model.
    if "doc.zoom.apply" in effect:
        spec = effect["doc.zoom.apply"]
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            store.apply_view("doc.zoom.apply", {
                "factor": _eval_number(spec.get("factor"), eval_ctx),
                "anchor_x": _eval_number(spec.get("anchor_x"), eval_ctx),
                "anchor_y": _eval_number(spec.get("anchor_y"), eval_ctx),
            })
        return None

    if "doc.zoom.set" in effect:
        spec = effect["doc.zoom.set"]
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            store.apply_view("doc.zoom.set", {
                "level": _eval_number(spec.get("level"), eval_ctx),
            })
        return None

    if "doc.zoom.fit_rect" in effect:
        spec = effect["doc.zoom.fit_rect"]
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            store.apply_view("doc.zoom.fit_rect", {
                "rect_x": _eval_number(spec.get("rect_x"), eval_ctx),
                "rect_y": _eval_number(spec.get("rect_y"), eval_ctx),
                "rect_w": _eval_number(spec.get("rect_w"), eval_ctx),
                "rect_h": _eval_number(spec.get("rect_h"), eval_ctx),
                "padding": _eval_number(spec.get("padding"), eval_ctx),
            })
        return None

    if "doc.zoom.fit_elements" in effect:
        spec = effect["doc.zoom.fit_elements"]
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            store.apply_view("doc.zoom.fit_elements", {
                "padding": _eval_number(spec.get("padding"), eval_ctx),
            })
        return None

    if "doc.zoom.fit_selection" in effect:
        spec = effect["doc.zoom.fit_selection"]
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            store.apply_view("doc.zoom.fit_selection", {
                "padding": _eval_number(spec.get("padding"), eval_ctx),
            })
        return None

    if "doc.zoom.fit_all_artboards" in effect:
        spec = effect["doc.zoom.fit_all_artboards"]
        if isinstance(spec, dict):
            eval_ctx = store.eval_context(ctx)
            store.apply_view("doc.zoom.fit_all_artboards", {
                "padding": _eval_number(spec.get("padding"), eval_ctx),
            })
        return None

    # release_transform — Object > Release Transform (replaces every selected
    # TransformedElem in place with its released child). Operand is ignored.
    if "release_transform" in effect:
        store.release_transform()
        return None

    # The fourteen Align panel operations (`align_left` ...
    # `distribute_horizontal_spacing`), mirroring Rust's `align_host`.
    for key in ALIGN_OPS:
        if key in effect:
            store.apply_align_operation(key)
            return None

    # The fourteen Boolean panel operations (9 destructive, 4 compound-creating,
    # and expand_compound_shape), mirroring Rust's `boolean_host::run`, plus the
    # three panel-menu verbs (`make_compound_shape`, `release_compound_shape`,
    # `repeat_boolean_operation`), mirroring Rust's `panel_behavior.rs`.
    for key in BOOLEAN_KEYS:
        if key in effect:
            run_boolean_on_store(store, key)
            return None

    if "make_compound_shape" in effect:
        make_compound_shape_on_store(store)
        return None

    if "release_compound_shape" in effect:
        release_compound_shape_on_store(store)
        return None

    if "repeat_boolean_operation" in effect:
        repeat_boolean_operation_on_store(store)
        return None

    # doc.make_instance: { offset: <number> } — Object > Make Instance, an
    # offset by-id reference to the one selected element; its two ids are
    # minted before the ops (value-in-op). StateStore.make_instance.
    if "doc.make_instance" in effect:
        spec = effect["doc.make_instance"]
        if isinstance(spec, dict) and isinstance(spec.get("offset"), (int, float)):
            store.make_instance(float(spec["offset"]))
        return None

    # doc.copy_selection_to_clipboard — Edit > Copy (and Cut's orphan OK): the
    # selection's payload, recorded for the shell's system clipboard
    # (StateStore.copy_selection_to_clipboard). Edits nothing.
    if "doc.copy_selection_to_clipboard" in effect:
        store.copy_selection_to_clipboard()
        return None

    # doc.delete_selection — the reference-aware delete's OK path
    # (`delete_orphan_confirm_ok`, `cut_orphan_confirm_ok`): delete every
    # selected element through the op layer's `delete_selection` op, as the
    # engine does (`effects.rs`). The selection survives the confirm dialog, so
    # this deletes exactly what the person was about to delete. The operand is
    # ignored. Until row 378 the reference had no arm here, so the confirm's OK
    # closed the dialog having deleted nothing.
    if "doc.delete_selection" in effect:
        store.apply_op({"op": "delete_selection"})
        return None

    # reset_boolean_panel -- the Boolean panel's Reset Panel (STATUS-jas row
    # 383): its transient state is the last operation, which Repeat replays,
    # so it is forgotten, as Rust's engine does. The operand is ignored.
    if "reset_boolean_panel" in effect:
        store.set("last_boolean_op", None)
        return None

    # toggle_paragraph_field: <field> and reset_paragraph_panel -- the
    # Paragraph panel menu's Hanging Punctuation and Reset Panel, mirroring
    # Rust `effects.rs` and Swift `Effects.swift`. Without a document there is
    # no selection to write, and both do nothing. Otherwise the panel base is
    # derived from the selection (`panel_from_document`), the field is flipped
    # (or the panel reset to defaults), and the whole panel is applied to the
    # selected paragraphs. An unknown toggle field is named unknown under
    # Rust/Swift's key (`toggle_paragraph_field:<field>`).
    if "toggle_paragraph_field" in effect:
        if store._document is None:
            return None
        field = effect["toggle_paragraph_field"]
        if not isinstance(field, str) or field not in ("hyphenate", "hanging_punctuation"):
            if diagnostics is not None:
                diagnostics.append({
                    "level": "warning",
                    "key": f"toggle_paragraph_field:{field}",
                    "reason": "unknown_effect",
                })
            return None
        from workspace_interpreter.paragraph_law import (
            PARAGRAPH_PANEL, panel_from_document,
        )
        model = store._held_model()
        pp = panel_from_document(model.document)
        new_val = not getattr(pp, field)
        store.set_panel(PARAGRAPH_PANEL, field, new_val)
        store.apply_paragraph_field(field, new_val)
        return None

    # reset_character_panel: true -- the Character panel menu's Reset Panel.
    if "reset_character_panel" in effect:
        if store._document is None:
            return None
        store.reset_character_panel()
        return None

    if "reset_paragraph_panel" in effect:
        if store._document is None:
            return None
        from workspace_interpreter.paragraph_law import (
            PARAGRAPH_PANEL, PARAGRAPH_PANEL_FIELDS, ParagraphPanelState,
        )
        for field, default in PARAGRAPH_PANEL_FIELDS.items():
            store.set_panel(PARAGRAPH_PANEL, field, default)
        store.apply_paragraph_panel(ParagraphPanelState())
        return None

    # doc.set_<section>_field: { field, value[, index] } -- Document Setup and
    # Print write their fields this way (STATUS-jas row 383; 149 shipped uses).
    # One op-layer op each, as Rust's engine builds it (`print_field_op`): the
    # key's op verb, the `field`, the `value` EVALUATED to a literal (a string
    # is an expression in the action's scope), and `index` for an ink. Until
    # row 383 the reference had no arm, so all eight ran as nothing.
    for key, verb in _PRINT_FIELD_EFFECTS.items():
        if key in effect:
            spec = effect[key]
            if isinstance(spec, dict) and isinstance(spec.get("field"), str) and "value" in spec:
                raw = spec["value"]
                value = (evaluate(raw, store.eval_context(ctx)).value
                         if isinstance(raw, str) else raw)
                op = {"op": verb, "field": spec["field"], "value": value}
                if verb == "set_output_ink_field":
                    if not isinstance(spec.get("index"), int):
                        return None
                    op["index"] = spec["index"]
                store.apply_op(op)
            return None

    # doc.paste: { text: <expr>, offset: <number>, preserve_layers: <bool> } —
    # the paste actions: the clipboard text the expression names (the shell's
    # read, `param.clipboard`; null when the read failed) through the op
    # layer's one paste law, as the `paste` op (the run, the SVG-or-text rule,
    # the locked-layer refusal). `offset` is the run's base step.
    # Row 862: when nothing landed because the payload announced itself as SVG
    # yet is not well-formed XML, open `open_refused_notice` with clipboard
    # wording instead of staying silent.
    if "doc.paste" in effect:
        spec = effect["doc.paste"]
        if isinstance(spec, dict) and isinstance(spec.get("offset"), (int, float)):
            text = evaluate(str(spec.get("text", "")), store.eval_context(ctx)).value
            clip = text if isinstance(text, str) else None
            before = store._document
            store.apply_op({"op": "paste", "text": clip,
                            "offset": float(spec["offset"]),
                            "preserve_layers": spec.get("preserve_layers") is True})
            if store._document is before and clip:
                from document.op_apply import paste_refused_notice_params
                notice = paste_refused_notice_params(clip)
                if notice is not None:
                    _dialogs = dialogs
                    if not _dialogs or "open_refused_notice" not in _dialogs:
                        import os
                        from workspace_interpreter.loader import load_workspace
                        _ws_dir = os.path.join(os.path.dirname(__file__), "..", "workspace")
                        _dialogs = load_workspace(_ws_dir).get("dialogs", {})
                    _run_one(
                        {"open_dialog": {
                            "id": "open_refused_notice",
                            "params": {
                                k: ("true" if v is True else "false" if v is False else repr(v))
                                for k, v in notice.items()
                            },
                        }},
                        ctx, store, actions, platform_effects, _dialogs,
                        schema, diagnostics,
                    )
        return None

    # doc.place_instance: { master: <expr>, offset } — the Symbols panel's
    # Place Instance: a minted by-id reference to the master the expression
    # names (`panel.selected_symbol`), appended, selected and moved by offset. StateStore.place_instance.
    if "doc.place_instance" in effect:
        spec = effect["doc.place_instance"]
        if isinstance(spec, dict) and isinstance(spec.get("offset"), (int, float)):
            master = evaluate(str(spec.get("master", "")), store.eval_context(ctx))
            store.place_instance(master.value if isinstance(master.value, str) else None, float(spec["offset"]))
        return None

    # doc.place_concept_instance: { concept: <expr> } — the Concepts panel's
    # Place Instance: a generated instance of the concept the expression names
    # (`panel.selected_concept`), with its declared defaults and a minted id,
    # appended and selected. StateStore.place_concept_instance.
    if "doc.place_concept_instance" in effect:
        spec = effect["doc.place_concept_instance"]
        if isinstance(spec, dict):
            concept = evaluate(str(spec.get("concept", "")), store.eval_context(ctx))
            store.place_concept_instance(concept.value if isinstance(concept.value, str) else None)
        return None

    # doc.promote_to_gradient: { fill_on_top: <expr> } — the fill/stroke
    # widget's Gradient button: the active attribute of every selected member
    # without a gradient is promoted from its own seed. StateStore.promote_to_gradient.
    if "doc.promote_to_gradient" in effect:
        spec = effect["doc.promote_to_gradient"]
        if isinstance(spec, dict):
            fill_on_top = evaluate(str(spec.get("fill_on_top", "")), store.eval_context(ctx)).value
            if isinstance(fill_on_top, bool):
                store.promote_to_gradient(fill_on_top)
        return None

    # doc.demote_to_solid: { fill_on_top: <expr> } — the fill/stroke widget's
    # Color button: the active attribute of every selected member holding a
    # gradient becomes its first stop. StateStore.demote_to_solid.
    if "doc.demote_to_solid" in effect:
        spec = effect["doc.demote_to_solid"]
        if isinstance(spec, dict):
            fill_on_top = evaluate(str(spec.get("fill_on_top", "")), store.eval_context(ctx)).value
            if isinstance(fill_on_top, bool):
                store.demote_to_solid(fill_on_top)
        return None

    # doc.promote_to_concept: {} — Object > Promote to Concept: the one
    # selected shape a concept's fitter matches becomes a Generated instance
    # at its path. StateStore.promote_to_concept.
    if "doc.promote_to_concept" in effect:
        store.promote_to_concept()
        return None

    # doc.new_symbol: {} — Make Symbol: the one wholly selected element becomes
    # a master; returns the master's id (read after the op) for `as:`.
    # StateStore.new_symbol.
    if "doc.new_symbol" in effect:
        return None, store.new_symbol()

    # doc.delete_symbol: { master: <expr> } — Delete Symbol: the master the
    # expression names leaves the store. StateStore.delete_symbol.
    if "doc.delete_symbol" in effect:
        spec = effect["doc.delete_symbol"]
        if isinstance(spec, dict):
            store.delete_symbol(evaluate(str(spec.get("master", "")), store.eval_context(ctx)).value)
        return None

    # doc.duplicate_symbol, doc.redefine_symbol: { master: <expr> } and
    # doc.detach_instances: {} — the Symbols panel's three; Duplicate returns
    # the copy's id for `as:`. The StateStore methods of the same names.
    for key, run in (("doc.duplicate_symbol", store.duplicate_symbol), ("doc.redefine_symbol", store.redefine_symbol)):
        if key in effect:
            spec = effect[key]
            if not isinstance(spec, dict):
                return None
            return None, run(evaluate(str(spec.get("master", "")), store.eval_context(ctx)).value)
    if "doc.detach_instances" in effect:
        store.detach_instances()
        return None

    # doc.apply_concept_operation: { op_id: <expr> } — a Concepts-panel
    # operation button: the operation's `set:` resolved over the one selected
    # generated instance's params. StateStore.apply_concept_operation.
    if "doc.apply_concept_operation" in effect:
        spec = effect["doc.apply_concept_operation"]
        if isinstance(spec, dict):
            op_id = evaluate(str(spec.get("op_id", "")), store.eval_context(ctx)).value
            store.apply_concept_operation(op_id)
        return None

    # doc.set_concept_param: { name: <expr>, value: <expr> } — a Concepts-panel
    # parameter field's commit: params[name] = value on the one selected
    # generated instance. StateStore.set_concept_param.
    if "doc.set_concept_param" in effect:
        spec = effect["doc.set_concept_param"]
        if isinstance(spec, dict):
            ectx = store.eval_context(ctx)
            name = evaluate(str(spec.get("name", "")), ectx).value
            value = evaluate(str(spec.get("value", "")), ectx).value
            store.set_concept_param(name, value)
        return None

    # doc.delete_at: path_expr — PHASE3 §5.5
    # Deletes the element at the given path. Returns the deleted
    # element (native form) for binding via `as:`.
    if "doc.delete_at" in effect:
        from workspace_interpreter.expr_types import ValueType
        path_expr = effect["doc.delete_at"]
        eval_ctx = store.eval_context(ctx)
        path_val = evaluate(str(path_expr) if path_expr is not None else "", eval_ctx)
        if path_val.type != ValueType.PATH:
            return None, None
        deleted = store.delete_element_at(path_val.value)
        return None, deleted

    # doc.clone_at: path_expr — PHASE3 §5.5
    # Deep-copies the element at path. Returns the clone for `as:`.
    if "doc.clone_at" in effect:
        from workspace_interpreter.expr_types import ValueType
        path_expr = effect["doc.clone_at"]
        eval_ctx = store.eval_context(ctx)
        path_val = evaluate(str(path_expr) if path_expr is not None else "", eval_ctx)
        if path_val.type != ValueType.PATH:
            return None, None
        clone = store.clone_element_at(path_val.value)
        return None, clone

    # doc.insert_after: { path, element } — PHASE3 §5.5
    # Inserts element immediately after the element at path.
    if "doc.insert_after" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.insert_after"]
        if not isinstance(spec, dict):
            return None
        path_expr = spec.get("path", "")
        elem_expr = spec.get("element")
        eval_ctx = store.eval_context(ctx)
        path_val = evaluate(str(path_expr), eval_ctx)
        if path_val.type != ValueType.PATH:
            return None
        # Element: if a string, treat as expression; else raw dict
        if isinstance(elem_expr, str):
            elem_val = evaluate(elem_expr, eval_ctx)
            element = elem_val.value if elem_val.type != ValueType.CLOSURE else None
        else:
            element = elem_expr
        if element is None:
            return None
        store.insert_after(path_val.value, element)
        return None

    # doc.wrap_in_group: { paths } — PHASE3 sub-tollgate 3
    # Wraps a set of elements in a new Group at the position of the
    # topmost source path, in that one's container. Children are ordered
    # by their document position (not selection order).
    if "doc.wrap_in_group" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.wrap_in_group"]
        if not isinstance(spec, dict):
            return None
        eval_ctx = store.eval_context(ctx)
        paths_expr = spec.get("paths", "[]")
        if isinstance(paths_expr, list):
            # Raw list of path-ish items (from YAML literal)
            raw_paths = paths_expr
        else:
            val = evaluate(str(paths_expr), eval_ctx)
            if val.type != ValueType.LIST:
                return None
            raw_paths = val.value
        # Normalize paths: accept tuples, Value.PATH wrappers, or
        # __path__-marker dicts.
        normalized: list[tuple[int, ...]] = []
        for p in raw_paths:
            if hasattr(p, "type") and p.type == ValueType.PATH:
                normalized.append(tuple(p.value))
            elif isinstance(p, dict) and "__path__" in p:
                normalized.append(tuple(p["__path__"]))
            elif isinstance(p, (list, tuple)):
                normalized.append(tuple(p))
        if not normalized:
            return None
        # Sort by document order (ascending) for children. The group goes
        # where the topmost stood: each component of its path less the
        # deletions earlier in that same container.
        sorted_paths = sorted(normalized)
        front = sorted_paths[-1]
        place = [at - sum(1 for d in set(sorted_paths) if len(d) == k + 1 and d[:k] == front[:k] and d[k] < at)
                 for k, at in enumerate(front)]
        insert_path_parent = tuple(place[:-1])
        insert_index = place[-1] if place else 0
        # Collect element clones in document order
        children = []
        import copy
        for p in sorted_paths:
            elem = store.get_element(p)
            if elem is not None:
                children.append(copy.deepcopy(elem))
        if not children:
            return None
        # Delete in reverse order so indices stay valid
        for p in reversed(sorted_paths):
            store.delete_element_at(p)
        # Construct the group element
        group = _new_container("group", None, children)
        # Insert at the topmost-source position under the shared parent
        store.insert_at(insert_path_parent, insert_index, group)
        return None

    # doc.unpack_group_at: path_expr — PHASE3 sub-tollgate 3
    # Replace a Group at the given path with its children in place.
    # Non-Group targets are no-ops. Used by flatten_artwork.
    if "doc.unpack_group_at" in effect:
        from workspace_interpreter.expr_types import ValueType
        path_expr = effect["doc.unpack_group_at"]
        eval_ctx = store.eval_context(ctx)
        path_val = evaluate(str(path_expr) if path_expr is not None else "", eval_ctx)
        if path_val.type != ValueType.PATH:
            return None
        path = path_val.value
        if len(path) == 0:
            return None
        # Fetch the element to check it's a Group
        elem = store.get_element(path)
        if not isinstance(elem, dict) or _native_view(elem).get("kind") != "Group":
            return None
        children = elem.get("children", [])
        # Remove the group at path
        store.delete_element_at(path)
        # Insert children at the vacated position (in order). Each
        # insert shifts subsequent siblings; insert_at with increasing
        # index places them consecutively.
        parent_path = path[:-1]
        base_index = path[-1]
        for i, child in enumerate(children):
            store.insert_at(parent_path, base_index + i, child)
        return None

    # doc.wrap_in_layer: { paths, name } — PHASE3 sub-tollgate 3
    # Same as wrap_in_group but always produces a top-level Layer
    # with the given name. Selected elements are removed and become
    # the new layer's children (in document order).
    if "doc.wrap_in_layer" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.wrap_in_layer"]
        if not isinstance(spec, dict):
            return None
        eval_ctx = store.eval_context(ctx)
        paths_expr = spec.get("paths", "[]")
        if isinstance(paths_expr, list):
            raw_paths = paths_expr
        else:
            val = evaluate(str(paths_expr), eval_ctx)
            if val.type != ValueType.LIST:
                return None
            raw_paths = val.value
        # Normalize paths
        normalized: list[tuple[int, ...]] = []
        for p in raw_paths:
            if hasattr(p, "type") and p.type == ValueType.PATH:
                normalized.append(tuple(p.value))
            elif isinstance(p, dict) and "__path__" in p:
                normalized.append(tuple(p["__path__"]))
            elif isinstance(p, (list, tuple)):
                normalized.append(tuple(p))
        if not normalized:
            return None
        sorted_paths = sorted(normalized)
        # Layer name
        name_expr = spec.get("name", "'Layer'")
        name_val = evaluate(str(name_expr), eval_ctx)
        name = name_val.value if name_val.type == ValueType.STRING else "Layer"
        # Collect deep clones
        import copy
        children = []
        for p in sorted_paths:
            elem = store.get_element(p)
            if elem is not None:
                children.append(copy.deepcopy(elem))
        if not children:
            return None
        # Delete in reverse (keeps indices valid during deletion)
        for p in reversed(sorted_paths):
            store.delete_element_at(p)
        new_layer = _new_container("layer", name, children)
        # Append at end — collect_in_new_layer semantics: "above all
        # existing layers" = highest index (visually topmost).
        if store.document() is not None:
            layers = store.document().setdefault("layers", [])
            if isinstance(layers, list):
                layers.append(new_layer)
        return None

    # doc.insert_at: { parent_path, index, element } — PHASE3 §5.5
    if "doc.insert_at" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.insert_at"]
        if not isinstance(spec, dict):
            return None
        parent_expr = spec.get("parent_path", "path()")
        idx_expr = spec.get("index", 0)
        elem_expr = spec.get("element")
        eval_ctx = store.eval_context(ctx)
        parent_val = evaluate(str(parent_expr), eval_ctx)
        idx_val = evaluate(str(idx_expr), eval_ctx) if isinstance(idx_expr, str) else None
        idx = int(idx_val.value) if idx_val and idx_val.type == ValueType.NUMBER else (
            int(idx_expr) if isinstance(idx_expr, (int, float)) else 0)
        if parent_val.type != ValueType.PATH:
            return None
        if isinstance(elem_expr, str):
            elem_val = evaluate(elem_expr, eval_ctx)
            element = elem_val.value if elem_val.type != ValueType.CLOSURE else None
        else:
            element = elem_expr
        if element is None:
            return None
        store.insert_at(parent_val.value, idx, element)
        return None

    # doc.set: { path, fields } — PHASE3 §5.4
    # Schema-driven write on the element at `path`. Each field is a
    # dotted path relative to the element root. Expressions in fields
    # are evaluated in the current ctx before being written.
    if "doc.set" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.set"]
        path_expr = spec.get("path", "")
        fields = spec.get("fields", {}) or {}
        # Evaluate path expression; must resolve to a PATH value
        eval_ctx = store.eval_context(ctx)
        path_val = evaluate(str(path_expr) if path_expr is not None else "", eval_ctx)
        if path_val.type != ValueType.PATH:
            return None
        # Evaluate each field's value expression and write
        for dotted_field, expr in fields.items():
            val_result = evaluate(str(expr) if expr is not None else "", eval_ctx)
            value = val_result.value if val_result.type != ValueType.CLOSURE else val_result
            store.set_element_field(path_val.value, dotted_field, value)
        return None

    # doc.set_attr_on_selection: { attr, value } — BRUSHES.md §Apply /
    # the BRUSHAPPLY value-form law. Writes ONE attribute to EVERY
    # canvas-selected element. The `value` is a PURE EXPRESSION in the
    # purpose-built language — evaluated with `evaluate`, exactly like
    # every sibling doc.* value, and NOT {{}}-text-interpolated (the
    # moustache form is reserved for display text and constructed toggle
    # keys). A brush id is therefore composed by string concatenation,
    # e.g. `param.library + "/" + param.brush_slug`. A non-empty string
    # result SETS the attribute; an empty string / null / non-string
    # result CLEARS it (writes None) — mirroring the active ports'
    # empty-string => clear rule. Phase 1 supports the two brush
    # attributes only (stroke_brush, stroke_brush_overrides); an unknown
    # attr, or a missing `value` key, is a hard skip (records nothing).
    # The write is the op `set_attr_on_selection`, as in both ports; the
    # accompanying doc.snapshot effect (first in the action) provides the
    # single undo step.
    if "doc.set_attr_on_selection" in effect:
        from workspace_interpreter.expr_types import ValueType
        spec = effect["doc.set_attr_on_selection"]
        if not isinstance(spec, dict):
            return None
        attr = spec.get("attr")
        if attr not in ("stroke_brush", "stroke_brush_overrides"):
            return None
        if "value" not in spec:
            return None
        value_expr = spec.get("value")
        eval_ctx = store.eval_context(ctx)
        result = evaluate(str(value_expr) if value_expr is not None else "", eval_ctx)
        resolved = (
            result.value
            if result.type == ValueType.STRING and result.value
            else None
        )
        store.apply_op({"op": "set_attr_on_selection", "attr": attr, "value": resolved or ""})
        return None

    if "brush.options_confirm" in effect:
        _brush_options_confirm(store)
        return None

    # brush.delete_selected / brush.duplicate_selected: { library, slugs } —
    # BRUSHES.md § Panel menu. Both operands are EXPRESSIONS (the actions pass
    # panel.selected_library and panel.selected_brushes). Delete removes every
    # brush whose slug is in `slugs` from that one library; duplicate inserts
    # each copy right after its original, named "<name> copy" with the first
    # free slug of <slug>_copy, <slug>_copy_2, ... . Either one then sets
    # the panel's brush selection: empty after a delete, the copies after a
    # duplicate. A missing library, or no slugs, is a no-op. Mirrors the
    # jas_dioxus and JasSwift arms (W2b-18: before it this reference had none,
    # and the actions passed `{}`, which both active ports' arms ignore).
    for key in ("brush.delete_selected", "brush.duplicate_selected"):
        if key in effect:
            spec = effect[key] if isinstance(effect[key], dict) else {}
            lib = _eval(spec.get("library"), store, ctx)
            slugs = _eval(spec.get("slugs"), store, ctx)
            if not isinstance(lib, str) or not lib or not isinstance(slugs, list) or not slugs:
                return None
            wanted = {s for s in slugs if isinstance(s, str)}
            path = f"brush_libraries.{lib}.brushes"
            brushes = store.get_data_path(path)
            if not isinstance(brushes, list):
                return None
            if key == "brush.delete_selected":
                store.set_data_path(path, [b for b in brushes
                                           if not (isinstance(b, dict) and b.get("slug") in wanted)])
                store.set_panel("brushes", "selected_brushes", [])
                # A brush for new strokes that is deleted is one no longer.
                if store.get("stroke_brush") in {f"{lib}/{s}" for s in wanted}:
                    store.set("stroke_brush", None)
                    store.set("stroke_brush_overrides", None)
                return None
            taken = {b.get("slug") for b in brushes if isinstance(b, dict)}
            out, copies = [], []
            for b in brushes:
                out.append(b)
                if not (isinstance(b, dict) and b.get("slug") in wanted):
                    continue
                slug = b["slug"]
                new, n = f"{slug}_copy", 2
                while new in taken:
                    new, n = f"{slug}_copy_{n}", n + 1
                taken.add(new)
                out.append({**b, "slug": new, "name": f"{b.get('name', 'Brush')} copy"})
                copies.append(new)
            store.set_data_path(path, out)
            store.set_panel("brushes", "selected_brushes", copies)
            return None

    # brush.sort_by_name / brush.select_unused: { library } — BRUSHES.md
    # § Panel menu. `library` is an EXPRESSION (the actions pass
    # panel.selected_library). Sort reorders that library's brushes by name,
    # stable, by code point (Python's str order; the ports must match it, not
    # a locale or canonical-equivalence order); a missing name is "". Select
    # Unused replaces the panel's brush selection with every slug of that
    # library, in library order, that no element in the document carries as
    # `stroke_brush == "<library>/<slug>"`. A missing library is a no-op.
    for key in ("brush.sort_by_name", "brush.select_unused"):
        if key in effect:
            spec = effect[key] if isinstance(effect[key], dict) else {}
            lib = _eval(spec.get("library"), store, ctx)
            if not isinstance(lib, str) or not lib:
                return None
            path = f"brush_libraries.{lib}.brushes"
            brushes = store.get_data_path(path)
            if not isinstance(brushes, list):
                return None
            if key == "brush.sort_by_name":
                def name(b):
                    n = b.get("name") if isinstance(b, dict) else None
                    return n if isinstance(n, str) else ""
                store.set_data_path(path, sorted(brushes, key=name))
                return None
            used = _used_stroke_brushes(store.document())
            store.set_panel("brushes", "selected_brushes", [
                b["slug"] for b in brushes
                if isinstance(b, dict) and isinstance(b.get("slug"), str)
                and f"{lib}/{b['slug']}" not in used
            ])
            return None

    # brush.save_library: { library, name } -- Save Brush Library's confirm
    # (the 2026-10-28 jas brush-library design, B.2). Both operands are
    # EXPRESSIONS. The slug keeps lower-case ASCII letters and digits, turns
    # every other run into one `_`, trims the ends, and is `library` when
    # nothing is left. The source's own slug saves IN PLACE; another existing
    # slug takes the first free `_2`, `_3`, ... . The library written is a
    # deep copy of the source with `name` set; a NEW one opens expanded and
    # becomes the selected library (the brush selection is kept, slugs being
    # copied unchanged). One `{kind, slug, manifest}` request goes on the
    # store's `pending_writes` for the host. An empty name or a missing source
    # is a no-op.
    # swatch.save_library: { library, name } -- the same law over
    # data.swatch_libraries and the Swatches panel (design §3.4), queuing a
    # `swatch_library` write. One implementation: `_save_library`.
    # gradient.save_library: the same law, but the Gradient panel shows ONE
    # library, so a new one becomes panel.active_library_id (design
    # 2026-11-17 gradient-library tier, §2).
    for key, kind, panel in (("brush.save_library", "brush", "brushes"),
                             ("swatch.save_library", "swatch", "swatches"),
                             ("gradient.save_library", "gradient", "gradient")):
        if key in effect:
            spec = effect[key] if isinstance(effect[key], dict) else {}
            _save_library(store, kind, panel, _eval(spec.get("library"), store, ctx),
                          _eval(spec.get("name"), store, ctx))
            return None

    # swatch.duplicate_selected / swatch.delete_selected: { library, indices }
    # and swatch.sort_by_name / swatch.select_unused / swatch.add_used_colors:
    # { library } — the Swatches panel's five library verbs (swatches.yaml
    # § menu). Both operands are EXPRESSIONS (the actions pass
    # panel.selected_library and panel.selected_swatches, which holds INDICES
    # into that library). The swatches are data.swatch_libraries.<library>
    # .swatches; a missing library, or one with no swatch list, is a no-op.
    # * duplicate: indices ascending, negative or out-of-range skipped; each
    #   copy goes right after its original (a running offset tracks the
    #   inserts), named "<name> copy", and the copies become the selection.
    # * delete: indices descending, negative or out-of-range skipped; the
    #   selection is cleared.
    # * sort: by name, STABLE, by code point (Python's str order; a missing
    #   name is ""); the selection is cleared, since indices move.
    # * select unused: every index whose colour (lower-case hex, no "#") is
    #   no element's fill or stroke colour, at any depth.
    # * add used colours: each document colour the library lacks, sorted by
    #   hex, appended as {"name": "R=r G=g B=b", "color": "#hex",
    #   "color_mode": "rgb", "color_type": "process", "global": false}.
    for key in ("swatch.duplicate_selected", "swatch.delete_selected", "swatch.sort_by_name",
                "swatch.select_unused", "swatch.add_used_colors"):
        if key in effect:
            spec = effect[key] if isinstance(effect[key], dict) else {}
            lib = _eval(spec.get("library"), store, ctx)
            if not isinstance(lib, str) or not lib:
                return None
            path = f"swatch_libraries.{lib}.swatches"
            swatches = store.get_data_path(path)
            if not isinstance(swatches, list):
                return None
            swatches = list(swatches)
            if key in ("swatch.duplicate_selected", "swatch.delete_selected"):
                raw = _eval(spec.get("indices"), store, ctx)
                indices = [i for i in (raw if isinstance(raw, list) else [])
                           if isinstance(i, (int, float)) and not isinstance(i, bool) and i >= 0]
                indices = [int(i) for i in indices]
                if key == "swatch.delete_selected":
                    for i in sorted(indices, reverse=True):
                        if i < len(swatches):
                            del swatches[i]
                    store.set_data_path(path, swatches)
                    store.set_panel("swatches", "selected_swatches", [])
                    return None
                offset, picked = 0, []
                for i in sorted(indices):
                    pos = i + offset
                    if pos >= len(swatches):
                        continue
                    original = swatches[pos]
                    copy = dict(original) if isinstance(original, dict) else {}
                    name = copy.get("name") if isinstance(copy.get("name"), str) else ""
                    copy["name"] = f"{name} copy"
                    swatches.insert(pos + 1, copy)
                    picked.append(pos + 1)
                    offset += 1
                store.set_data_path(path, swatches)
                store.set_panel("swatches", "selected_swatches", picked)
                return None
            if key == "swatch.sort_by_name":
                def name(s):
                    n = s.get("name") if isinstance(s, dict) else None
                    return n if isinstance(n, str) else ""
                store.set_data_path(path, sorted(swatches, key=name))
                store.set_panel("swatches", "selected_swatches", [])
                return None
            used = _document_colours(store.document())
            def hex_of(s):
                c = s.get("color") if isinstance(s, dict) else None
                return c.lstrip("#").lower() if isinstance(c, str) else ""
            if key == "swatch.select_unused":
                store.set_panel("swatches", "selected_swatches",
                                [i for i, s in enumerate(swatches) if hex_of(s) not in used])
                return None
            have = {hex_of(s) for s in swatches}
            for h in sorted(used):
                if h in have or len(h) != 6:
                    continue
                r, g, b = int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)
                swatches.append({"name": f"R={r} G={g} B={b}", "color": f"#{h}",
                                 "color_mode": "rgb", "color_type": "process", "global": False})
            store.set_data_path(path, swatches)
            return None

    # swatch.store: { mode, library, index, name, color, color_mode } — Swatch
    # Options' OK (swatch_options_confirm). Every operand is an EXPRESSION.
    # The swatch is {name, color, color_mode, color_type: "process", global:
    # false}, with `color` as "#rrggbb" lower-case. Edit REPLACES the swatch at
    # `index` (a non-integer, negative or out-of-range index is a no-op);
    # create appends. A missing library is a no-op.
    if "swatch.store" in effect:
        spec = effect["swatch.store"] if isinstance(effect["swatch.store"], dict) else {}
        lib = _eval(spec.get("library"), store, ctx)
        if not isinstance(lib, str) or not lib:
            return None
        path = f"swatch_libraries.{lib}.swatches"
        swatches = store.get_data_path(path)
        if not isinstance(swatches, list):
            return None
        name = _eval(spec.get("name"), store, ctx)
        colour = _colour_hex(_eval(spec.get("color"), store, ctx)) or "000000"
        mode = _eval(spec.get("color_mode"), store, ctx)
        swatch = {"name": name if isinstance(name, str) else "", "color": f"#{colour}",
                  "color_mode": mode if isinstance(mode, str) and mode else "rgb",
                  "color_type": "process", "global": False}
        swatches = list(swatches)
        if _eval(spec.get("mode"), store, ctx) == "edit":
            index = _eval(spec.get("index"), store, ctx)
            if (isinstance(index, (int, float)) and not isinstance(index, bool)
                    and index >= 0 and int(index) == index and int(index) < len(swatches)):
                swatches[int(index)] = swatch
            else:
                return None
        else:
            swatches.append(swatch)
        store.set_data_path(path, swatches)
        return None

    # foreach: { source, as } do: [...] — PHASE3 §5.3
    # Evaluates source once; each iteration runs do: in a fresh scope
    # with `as:` bound to the item. Bindings inside do: do not leak
    # across iterations or past the loop.
    if "foreach" in effect and "do" in effect:
        spec = effect["foreach"]
        source_expr = spec.get("source", "")
        var_name = spec.get("as", "item")
        body = effect["do"]
        items = _eval(source_expr, store, ctx)
        if not isinstance(items, list):
            return None
        for i, item in enumerate(items):
            iter_ctx = dict(ctx)
            iter_ctx[var_name] = item
            iter_ctx["_index"] = i
            run_effects(body, iter_ctx, store, actions, platform_effects, dialogs,
                        schema, diagnostics)
        return None

    # set: { key: expr_or_literal, ... }
    # A string is evaluated as an expression; any other YAML literal (bool,
    # number, null, list, dict) is kept as itself, matching Rust's runners
    # (without _dispatch_param's bare-identifier fallback).
    if "set" in effect:
        if schema is not None:
            evaluated = {
                k: (_eval(v, store, ctx) if isinstance(v, str) else v)
                for k, v in effect["set"].items()
            }
            apply_set_schemadriven(
                evaluated, store, schema,
                diagnostics if diagnostics is not None else [],
                active_panel=store.get_active_panel_id(),
            )
        else:
            # YAML authors target state scopes via dotted paths with
            # optional $ prefix: $tool.selection.mode, $state.fill_color,
            # $panel.mode. The non-schema branch dispatches through
            # _set_by_scoped_target. Unscoped keys continue to write
            # to the global state map (legacy behavior).
            for key, expr in effect["set"].items():
                value = _eval(expr, store, ctx) if isinstance(expr, str) else expr
                _set_by_scoped_target(store, key, value)
        return

    # toggle: state_key_name
    if "toggle" in effect:
        key = effect["toggle"]
        # Support text-context interpolation for constructed keys
        if "{{" in str(key):
            from workspace_interpreter.expr import evaluate_text
            key = evaluate_text(str(key), store.eval_context(ctx))
        store.set(key, not store.get(key))
        return

    # swap: [key_a, key_b]
    if "swap" in effect:
        keys = effect["swap"]
        if len(keys) == 2:
            a_val = store.get(keys[0])
            b_val = store.get(keys[1])
            store.set(keys[0], b_val)
            store.set(keys[1], a_val)
        return

    # increment: { key, by }
    if "increment" in effect:
        key = effect["increment"]["key"]
        by = effect["increment"].get("by", 1)
        store.set(key, (store.get(key) or 0) + by)
        return

    # decrement: { key, by }
    if "decrement" in effect:
        key = effect["decrement"]["key"]
        by = effect["decrement"].get("by", 1)
        store.set(key, (store.get(key) or 0) - by)
        return

    # reset: [keys]
    if "reset" in effect:
        # Would need access to original defaults — skip for now
        return

    # if: two supported shapes
    #   Flat (tool-YAML authoring):  if: "<expr>"  then: [...]  else: [...]
    #   Nested (legacy actions):      if: { condition: <expr>, then: [...], else: [...] }
    if "if" in effect:
        cond_val = effect["if"]
        if isinstance(cond_val, str):
            cond_expr = cond_val
            then_list = effect.get("then", [])
            else_list = effect.get("else", [])
        elif isinstance(cond_val, dict):
            cond_expr = cond_val.get("condition", "false")
            then_list = cond_val.get("then", [])
            else_list = cond_val.get("else", [])
        else:
            return
        eval_ctx = store.eval_context(ctx)
        result = evaluate(str(cond_expr), eval_ctx)
        if result.to_bool():
            if isinstance(then_list, list) and then_list:
                run_effects(then_list, ctx, store, actions, platform_effects,
                            dialogs, schema, diagnostics)
        else:
            if isinstance(else_list, list) and else_list:
                run_effects(else_list, ctx, store, actions, platform_effects,
                            dialogs, schema, diagnostics)
        return

    # set_panel_state: { key, value, panel? }
    # A string is evaluated as an expression; any other YAML literal (bool,
    # number, null, list, dict) is kept as itself, matching `set:` and the
    # web/Mac runners.
    if "set_panel_state" in effect:
        sps = effect["set_panel_state"]
        key = sps.get("key", "")
        raw = sps.get("value")
        value = _stored(_eval(raw, store, ctx)) if isinstance(raw, str) else raw
        panel_id = sps.get("panel") or store.get_active_panel_id()
        if panel_id:
            store.set_panel(panel_id, key, value)
        return

    # select: { target, list, scope, scope_value, mode } — generic
    # tile-selection effect. Plain click replaces panel.{list} with
    # [target] and resets panel.{scope} to scope_value. Mode "auto"
    # reads event.shift / event.ctrl / event.meta from ctx for
    # shift-extend / ctrl-toggle behaviors. Mirrors the Rust
    # apply_select_effect.
    if "select" in effect:
        spec = effect["select"]
        panel_id = store.get_active_panel_id()
        list_field = spec.get("list", "")
        if panel_id and list_field:
            scope_field = spec.get("scope", "")
            mode = spec.get("mode", "auto")
            target = _eval(spec.get("target", ""), store, ctx)
            scope_value = _eval(spec.get("scope_value", ""), store, ctx)
            event = ctx.get("event") if isinstance(ctx, dict) else None
            shift = bool((event or {}).get("shift", False))
            ctrl_or_meta = bool((event or {}).get("ctrl", False)) \
                or bool((event or {}).get("meta", False))
            effective_mode = mode
            if mode == "auto":
                effective_mode = "extend" if shift \
                    else "toggle" if ctrl_or_meta \
                    else "single"
            scope_changed = False
            if scope_field:
                cur_scope = store.get_panel(panel_id, scope_field)
                if cur_scope != scope_value:
                    store.set_panel(panel_id, scope_field, scope_value)
                    store.set_panel(panel_id, list_field, [target])
                    scope_changed = True
            if not scope_changed:
                cur_list = store.get_panel(panel_id, list_field) or []
                if not isinstance(cur_list, list):
                    cur_list = []
                if effective_mode == "toggle":
                    if target in cur_list:
                        new_list = [v for v in cur_list if v != target]
                    else:
                        new_list = list(cur_list) + [target]
                elif effective_mode == "extend":
                    if cur_list and isinstance(cur_list[0], int) and isinstance(target, int):
                        anchor = cur_list[0]
                        lo, hi = sorted([anchor, target])
                        new_list = list(range(lo, hi + 1))
                    else:
                        # The members in the order in which they are shown.
                        order = _eval(spec.get("order", ""), store, ctx)
                        order = order if isinstance(order, list) else []
                        if cur_list and cur_list[0] in order and target in order:
                            lo, hi = sorted([order.index(cur_list[0]), order.index(target)])
                            new_list = order[lo:hi + 1]
                        else:
                            new_list = [target]
                else:
                    new_list = [target]
                store.set_panel(panel_id, list_field, new_list)
        return

    # pop: panel.field_name  or  pop: global_field_name
    if "pop" in effect:
        target = effect["pop"]
        parts = str(target).split(".", 1)
        if len(parts) == 2 and parts[0] == "panel":
            panel_id = store.get_active_panel_id()
            if panel_id:
                lst = store.get_panel(panel_id, parts[1])
                if isinstance(lst, list) and lst:
                    store.set_panel(panel_id, parts[1], lst[:-1])
        else:
            lst = store.get(target)
            if isinstance(lst, list) and lst:
                store.set(target, lst[:-1])
        return

    # list_push: { target, value, unique, max_length }
    if "list_push" in effect:
        lp = effect["list_push"]
        target = lp.get("target", "")
        parts = target.split(".", 1)
        # Evaluate value, preserving Path as __path__ marker so it
        # round-trips through the panel state list (matches the shape
        # of layers_panel_selection entries).
        from workspace_interpreter.expr_types import Value as _V, ValueType
        eval_ctx = store.eval_context(ctx)
        result = evaluate(str(lp.get("value", "null")) if lp.get("value") is not None else "",
                          eval_ctx)
        if result.type == ValueType.PATH:
            value = {"__path__": list(result.value)}
        elif result.type == ValueType.CLOSURE:
            value = result
        else:
            value = result.value
        unique = lp.get("unique", False)
        max_length = lp.get("max_length")
        if len(parts) == 2 and parts[0] == "panel":
            panel_id = store.get_active_panel_id()
            if panel_id:
                store.list_push(panel_id, parts[1], value,
                               unique=unique, max_length=max_length)
        elif len(parts) == 2 and parts[0] == "active_document":
            # A per-document list (`state_store.DOCUMENT_LISTS`); any other
            # document property is read-only and the write is reported.
            if not store.document_list_push(parts[1], value, unique=unique,
                                            max_length=max_length):
                if diagnostics is not None:
                    diagnostics.append({"level": "warning", "key": target,
                                        "reason": "field_not_writable"})
        return

    # list_toggle: { target, value, panel?, key?, insert?, flip? } -- set membership,
    # the checkbox primitive; `panel.<key>` on the named panel when `panel` is
    # given (as set_panel_state), else the active one. With `key`, membership
    # is `item[key] == value` over a list of objects and the item added is
    # `{key: value}` beside the YAML-literal `insert` fields. With `flip` too,
    # the entry stays and that field of it is turned over (a library's section
    # folds); no entry, no change.
    if "list_toggle" in effect:
        lt = effect["list_toggle"]
        target = lt.get("target", "")
        parts = target.split(".", 1)
        from workspace_interpreter.expr_types import Value as _V, ValueType
        eval_ctx = store.eval_context(ctx)
        result = evaluate(
            str(lt.get("value", "null")) if lt.get("value") is not None else "",
            eval_ctx)
        if result.type == ValueType.PATH:
            value = {"__path__": list(result.value)}
        elif result.type == ValueType.CLOSURE:
            value = result
        else:
            value = result.value
        if len(parts) == 2 and parts[0] == "panel":
            panel_id = lt.get("panel") or store.get_active_panel_id()
            if panel_id:
                store.list_toggle(panel_id, parts[1], value,
                                  key_field=lt.get("key"), insert=lt.get("insert"),
                                  flip=lt.get("flip"))
        return

    # dispatch: action_name or { action, params }
    if "dispatch" in effect:
        d = effect["dispatch"]
        if isinstance(d, str):
            action_name = d
            params = {}
        else:
            action_name = d.get("action", "")
            params = d.get("params", {})
        if actions and action_name in actions:
            action_def = actions[action_name]
            action_effects = action_def.get("effects", [])
            dispatch_ctx = dict(ctx)
            if params:
                resolved_params = {}
                for k, v in params.items():
                    resolved_params[k] = _dispatch_param(v, store, ctx)
                dispatch_ctx["param"] = resolved_params
            run_effects(action_effects, dispatch_ctx, store, actions, platform_effects, dialogs,
                        schema, diagnostics)
        return

    # open_dialog: { id, params }
    # open_menu: { id } -- ask the host to pop up the declared menu item `id`'s
    # submenu (the 2026-10-28 jas brush-library design, A.3). The id is a
    # LITERAL, as open_dialog's is. It is recorded as the store's
    # `pending_menu`, the latest request winning; an empty or non-string id
    # records nothing.
    if "open_menu" in effect:
        om = effect["open_menu"]
        menu_id = om.get("id") if isinstance(om, dict) else om
        if isinstance(menu_id, str) and menu_id:
            store.pending_menu = menu_id
        return

    # app.close_window / app.save_all_then_close -- the two window requests the
    # HOST carries out (STATUS-jas row 374): close the application window, or
    # save every modified document and close only after every save succeeded.
    # Each is recorded on the store (`pending_close_window`,
    # `pending_save_all_then_close`); the operand is ignored. The second never
    # sets the first.
    if "app.close_window" in effect:
        store.pending_close_window = True
        return
    if "app.save_all_then_close" in effect:
        store.pending_save_all_then_close = True
        return

    # doc.revert -- File > Revert (STATUS-jas row 374): back to the version the
    # host holds (`StateStore.hold_saved_document`), as ONE undoable step, only
    # when the document is modified; otherwise nothing. The operand is ignored.
    if "doc.revert" in effect:
        store.revert_document()
        return

    if "open_dialog" in effect:
        od = effect["open_dialog"]
        dlg_id = od.get("id", "") if isinstance(od, dict) else str(od)
        if not dialogs or dlg_id not in dialogs:
            return
        dlg_def = dialogs[dlg_id]
        # Extract state defaults and property definitions (get/set)
        defaults = {}
        props = {}
        state_defs = dlg_def.get("state", {})
        if isinstance(state_defs, dict):
            for key, defn in state_defs.items():
                if isinstance(defn, dict):
                    # Extract get/set property definitions
                    has_get = "get" in defn
                    has_set = "set" in defn
                    if has_get or has_set:
                        prop = {}
                        if has_get:
                            prop["get"] = defn["get"]
                        if has_set:
                            prop["set"] = defn["set"]
                        props[key] = prop
                    # Only store default for plain variables (no get)
                    if not has_get:
                        defaults[key] = defn.get("default")
                else:
                    defaults[key] = defn
        # Resolve params
        resolved_params = {}
        raw_params = od.get("params", {}) if isinstance(od, dict) else {}
        for k, v in raw_params.items():
            resolved_params[k] = _eval(v, store, ctx)
        # `result_to`: a field of the dialog that is OPEN now, as
        # `dialog.<key>`. The new dialog is then pushed over it (a nested
        # dialog), and its `close_dialog: {result: ...}` writes that field
        # after returning. Anything else opens it in place of an open one.
        result_to = _eval(od["result_to"], store, ctx) if isinstance(od, dict) and "result_to" in od else None
        if (store.get_dialog_id() is not None and isinstance(result_to, str)
                and result_to.startswith("dialog.") and len(result_to) > len("dialog.")):
            store.push_dialog(result_to[len("dialog."):])
        elif (store.get_dialog_id() is not None and isinstance(od, dict)
                and od.get("nested") is True):
            # Row 324: `nested: true` pushes the new dialog over the open one
            # with NO result field: Cancel and a close return to the parent
            # unchanged (the Apply to Strokes confirm over Brush Options).
            store.push_dialog(None)
        # Init dialog state with defaults, params, and property definitions
        store.init_dialog(dlg_id, defaults,
                         params=resolved_params or None,
                         props=props or None)
        # Evaluate init expressions (order matters — later inits may reference earlier ones).
        # The dialog's own params must win over the outer action's: dialog
        # init expressions reference param.* expecting the dialog's params.
        # Drop the outer "param" key from the eval-ctx extras so
        # store.eval_context's own dialog-scoped param binding is preserved.
        init_ctx = {k: v for k, v in ctx.items() if k != "param"} if ctx else {}
        init_map = dlg_def.get("init", {})
        if isinstance(init_map, dict):
            for key, expr in init_map.items():
                value = _eval(expr, store, init_ctx)
                store.set_dialog(key, value)
        # Capture preview snapshot if the dialog declares preview_targets.
        # Restored on close_dialog unless first cleared by an OK action via
        # clear_dialog_snapshot.
        targets = dlg_def.get("preview_targets")
        if isinstance(targets, dict):
            store.capture_dialog_snapshot({
                k: v for k, v in targets.items() if isinstance(v, str)
            })
        # Document-level preview snapshot for transform-tool dialogs
        # (Scale Options / Rotate Options / Shear Options). See
        # SCALE_TOOL.md §Preview.
        if dlg_def.get("doc_preview") is True:
            store.document_preview("capture")
        # Wire the dialog's on_change action — fired by the post-run
        # hook in run_effects after any batch that mutated dialog
        # state.
        on_change = dlg_def.get("on_change")
        store.set_dialog_on_change(on_change if isinstance(on_change, str) else None)
        # Clear any leftover dirty flag from prior dialog sessions so
        # the very-first init does not immediately fire on_change.
        store.take_dialog_dirty()
        return

    # close_dialog: null or dialog_id
    if "close_dialog" in effect:
        # `close_dialog: {result: <expr>}` returns a value to the field the
        # opener named (`open_dialog`'s `result_to`), written into the
        # PARENT after the pop. It is evaluated now, in the closing dialog.
        cd = effect["close_dialog"]
        has_result = isinstance(cd, dict) and "result" in cd
        result = _eval(cd["result"], store, ctx) if has_result else None
        result_to = store.get_dialog_result_to()
        # Preview restore: if a snapshot survived (i.e., no OK action
        # cleared it), revert each target to its captured original
        # value. Phase 0 handles only top-level state keys.
        snapshot = store.get_dialog_snapshot()
        if snapshot is not None:
            for key, value in snapshot.items():
                if "." not in key:
                    store.set(key, value)
            store.clear_dialog_snapshot()
        # Document-level preview restore (Cancel path).
        store.document_preview("cancel")
        store.close_dialog()
        if has_result and result_to is not None and store.get_dialog_id() is not None:
            store.set_dialog(result_to, result)
        return

    # clear_dialog_snapshot: drop the preview snapshot so close_dialog
    # does not restore. OK actions emit this before close_dialog to commit.
    if "clear_dialog_snapshot" in effect:
        store.clear_dialog_snapshot()
        return

    # log: message (no-op in interpreter, just print for debug)
    if "log" in effect:
        return

    # Platform-specific effects — delegate to registered handlers
    # (kept for non-priority keys; priority keys handled at top of _run_one)
    if platform_effects:
        for key in effect:
            handler = platform_effects.get(key)
            if handler:
                handler(effect[key], ctx, store)
                return

    # No arm above ran this effect (STATUS-jas row 380): NAME it, never fall
    # through in silence. Until row 380 this returned None with no word, which
    # is how `doc.delete_selection` had no arm here while both orphan confirms'
    # OK ran it (row 378 found it). `as:` rides beside a verb and is not one.
    if diagnostics is not None:
        verbs = [k for k in effect if k != "as"]
        if verbs:
            diagnostics.append({"level": "warning", "key": verbs[0], "reason": "unknown_effect"})


def _stroke_to_attrs(stroke) -> dict:
    """A geometry ``Stroke`` as the law's flat attribute map
    (:mod:`workspace_interpreter.stroke_law`).

    The ``color`` entry is 6-char hex, which is LOSSY three ways at once:
    the colour space is flattened to RGB, the alpha is dropped, and the
    components are quantised to 8 bits. The law never reads or writes the
    colour on a panel edit, so a caller whose edit does not CHANGE the
    colour must carry the original ``Color`` object across and hand it back
    through ``_stroke_from_attrs(..., color=...)`` — never let it make the
    hex round trip.
    """
    return {
        "color": stroke.color.to_hex(),
        "width": float(stroke.width),
        "linecap": getattr(stroke.linecap, "value", "butt"),
        "linejoin": getattr(stroke.linejoin, "value", "miter"),
        "miter_limit": float(stroke.miter_limit),
        "align": getattr(stroke.align, "value", "center"),
        "dash": tuple(float(x) for x in (stroke.dash_pattern or ())),
        "dash_align_anchors": bool(stroke.dash_align_anchors),
        "start_arrow": getattr(stroke.start_arrow, "value", "none"),
        "end_arrow": getattr(stroke.end_arrow, "value", "none"),
        "start_arrow_scale": float(stroke.start_arrow_scale),
        "end_arrow_scale": float(stroke.end_arrow_scale),
        "arrow_align": getattr(stroke.arrow_align, "value", "tip_at_end"),
        "opacity": float(stroke.opacity),
    }


def _stroke_from_attrs(attrs: dict, color=None, dash_offset: float = 0.0):
    """The law's flat attribute map back as a geometry ``Stroke``.

    ``color`` is the colour OBJECT to install, bypassing ``attrs["color"]``
    entirely. Every caller whose edit leaves the colour alone passes the
    stroke's own colour here, so the space / alpha / full precision survive
    (see :func:`_stroke_to_attrs`). Only the colour ROUTE — where the new
    colour genuinely arrives as the hex a ``set: { stroke_color }`` effect
    wrote — leaves it unset.
    """
    from geometry.element import (
        Stroke, Color, LineCap, LineJoin, StrokeAlign, Arrowhead, ArrowAlign,
    )
    if color is None:
        color = Color.from_hex(attrs["color"]) or Color.BLACK
    cap_map = {"butt": LineCap.BUTT, "round": LineCap.ROUND,
               "square": LineCap.SQUARE}
    join_map = {"miter": LineJoin.MITER, "round": LineJoin.ROUND,
                "bevel": LineJoin.BEVEL}
    align_map = {"center": StrokeAlign.CENTER, "inside": StrokeAlign.INSIDE,
                 "outside": StrokeAlign.OUTSIDE}
    return Stroke(
        color=color,
        width=attrs["width"],
        linecap=cap_map.get(attrs["linecap"], LineCap.BUTT),
        linejoin=join_map.get(attrs["linejoin"], LineJoin.MITER),
        miter_limit=attrs["miter_limit"],
        align=align_map.get(attrs["align"], StrokeAlign.CENTER),
        dash_pattern=tuple(attrs["dash"]),
        dash_align_anchors=attrs["dash_align_anchors"],
        start_arrow=Arrowhead.from_string(attrs["start_arrow"]),
        end_arrow=Arrowhead.from_string(attrs["end_arrow"]),
        start_arrow_scale=attrs["start_arrow_scale"],
        end_arrow_scale=attrs["end_arrow_scale"],
        arrow_align=(ArrowAlign.CENTER_AT_END
                     if attrs["arrow_align"] == "center_at_end"
                     else ArrowAlign.TIP_AT_END),
        opacity=attrs["opacity"],
        dash_offset=dash_offset,
    )


#: Every Stroke-panel field the law can read, with the value it takes when
#: neither the panel scope nor the global scope holds one. Each fallback is
#: the field's declared workspace default (``workspace/panels/stroke.yaml``
#: ``state:`` block) — ``weight`` alone is a None sentinel, meaning "no
#: committed weight", which sends the width group to the default stroke.
#: The dash / gap pair reads 12.0 there, not 0.0, and both ports agreed with
#: the workspace while this table did not.
_STROKE_PANEL_FIELDS: dict = {
    "weight": None, "cap": "butt", "join": "miter", "miter_limit": 10.0,
    "align_stroke": "center", "dashed": False,
    "dash_1": DASH_DEFAULT, "gap_1": DASH_DEFAULT,
    "dash_2": None, "gap_2": None, "dash_3": None, "gap_3": None,
    "dash_align_anchors": False, "start_arrowhead": "none",
    "end_arrowhead": "none", "start_arrowhead_scale": 100.0,
    "end_arrowhead_scale": 100.0, "arrow_align": "tip_at_end",
    "profile": "uniform", "profile_flipped": False,
}


def stroke_panel_state(store: StateStore) -> dict:
    """The Stroke panel's fields as the law's panel map.

    PANEL scope first, the flat global ``stroke_<field>`` as fallback:
    panel-first because that is where every in-panel widget write-back
    lands, with the globals kept as the fallback for out-of-panel writers.
    The weight input is the asymmetric pair — its global is
    ``stroke_width`` while its panel field is ``weight``. ``align_stroke``
    is written to the global as ``stroke_align`` by the panel's ``init:``
    block but as ``stroke_align_stroke`` by its widgets, so both are
    accepted. Mirrors the Swift ``strokePanelField``.
    """
    out = {}
    for field, fallback in _STROKE_PANEL_FIELDS.items():
        val = store.get_panel("stroke_panel_content", field)
        if val is None:
            val = store.get("stroke_width" if field == "weight"
                            else f"stroke_{field}")
        if val is None and field == "align_stroke":
            val = store.get("stroke_align")
        out[field] = fallback if val is None else val
    return out


def character_panel_state(store: StateStore) -> dict:
    """The Character panel's fields as the law's panel map.

    PANEL scope only — unlike Stroke there is no flat-global spelling to fall
    back to, because every Character control binds ``panel.<field>``
    (``workspace/panels/character.yaml``). A field the store does not hold is
    left ABSENT so the law applies its own declared default
    (:data:`workspace_interpreter.character_law.CHARACTER_PANEL_FIELDS`),
    which is what keeps ``leading``'s "no committed leading" sentinel
    expressible. Mirrors the Swift ``characterPanelField``.
    """
    from workspace_interpreter.character_law import CHARACTER_PANEL_FIELDS
    out = {}
    for field in CHARACTER_PANEL_FIELDS:
        val = store.get_panel("character_panel_content", field)
        if val is not None:
            out[field] = val
    return out


#: The sixteen character attributes, in the order the law names them. Both
#: reference text element types declare all sixteen under these exact names,
#: so lifting and lowering is one loop rather than two hand-written maps.
_CHARACTER_ELEM_ATTRS: tuple[str, ...] = (
    "font_family", "font_size", "font_weight", "font_style",
    "text_decoration", "text_transform", "font_variant", "baseline_shift",
    "line_height", "letter_spacing", "xml_lang", "aa_mode", "rotate",
    "horizontal_scale", "vertical_scale", "kerning",
)


def _character_attrs_of(elem) -> dict | None:
    """``elem``'s character attributes as the law's flat map, or ``None`` when
    it is not a text element. ``text_decoration`` normalises CSS ``none`` to
    the law's empty identity."""
    from geometry.element import Text, TextPath
    if not isinstance(elem, (Text, TextPath)):
        return None
    out = {a: getattr(elem, a) for a in _CHARACTER_ELEM_ATTRS}
    if out["text_decoration"] == "none":
        out["text_decoration"] = ""
    from workspace_interpreter.character_law import every_letter_held
    out["no_break"] = every_letter_held(
        [{"content": t.content, "jas_no_break": t.jas_no_break}
         for t in elem.tspans])
    return out


def apply_character_panel_to_selection(
    store: StateStore, controller, edited: str,
) -> None:
    """Apply ONE Character-panel edit to the selected text element(s).

    ``edited`` is the panel field key the user just committed
    (``"tracking"``, ``"underline"``, ``"font_size"``, ...). Only that
    field's attribute group is taken from panel state; every other character
    attribute is preserved FROM THE ELEMENT BEING EDITED, per element — and
    for the three groups fed by more than one field, so are the SIBLING
    fields. See :mod:`workspace_interpreter.character_law` for the group
    table and the sibling rule, and ``transcripts/CHARACTER.md`` for the
    English law.

    A field that owns no element attribute (the seven ``snap_*`` flags, the
    section-visibility flags) writes NOTHING — not even an undo step.

    This bridge exists because the Stroke law's one reference-only divergence
    (a lossy colour round trip) hid at exactly this level: the law was right
    and the wiring around it was not. Everything here routes through
    :func:`~workspace_interpreter.character_law.character_with_field` rather
    than re-deriving any part of the mapping.
    """
    import dataclasses

    from geometry.tspan import merge
    from workspace_interpreter.character_law import (
        NO_BREAK, character_edit_group, character_with_field,
    )

    group = character_edit_group(edited)
    if group is None:
        return
    panel = character_panel_state(store)
    held = bool(panel.get("no_break")) or None

    def pressed(elem, base):
        if group == NO_BREAK:
            return {"tspans": tuple(merge(
                [dataclasses.replace(t, jas_no_break=held) if t.content else t
                 for t in elem.tspans]))}
        attrs = character_with_field(base, panel, edited)
        del attrs["no_break"]
        return attrs

    _write_on_selected_texts(controller, pressed)


def reset_character_panel(store: StateStore, controller) -> None:
    """The Character panel's Reset Panel: its fields at their defaults (but
    for the Snap to Glyph flags), and every selected text plain, one undo step
    for all, none when nothing changes."""
    import dataclasses

    from geometry.tspan import Tspan, merge
    from workspace_interpreter.character_law import (
        CHARACTER_DEFAULTS, CHARACTER_PANEL_FIELDS, PIECE_KEYS,
    )

    for field, default in CHARACTER_PANEL_FIELDS.items():
        # The YAML's leading is a number; the law's own None means Auto.
        store.set_panel("character_panel_content", field,
                        14.4 if field == "leading" else default)
    # The frozen app's piece, which this one borrows, has no scales.
    has = {f.name for f in dataclasses.fields(Tspan)}
    clear = {key: None for key in PIECE_KEYS.values() if key in has}
    plain = {k: v for k, v in CHARACTER_DEFAULTS.items() if k != "no_break"}
    _write_on_selected_texts(controller, lambda elem, _base: {
        **plain, "tspans": tuple(merge(
            [dataclasses.replace(t, **clear) for t in elem.tspans]))})


def _write_on_selected_texts(controller, attrs_for) -> None:
    """Every selected text with the attributes ``attrs_for(elem, its character
    attributes)`` gives it, as one undo step; none when all is as it was."""
    import dataclasses

    model = controller.model
    doc = model.document
    new_doc = doc
    for es in doc.selection:
        try:
            elem = new_doc.get_element(es.path)
        except Exception:
            continue
        base = _character_attrs_of(elem)
        if base is None:
            continue
        new = dataclasses.replace(elem, **attrs_for(elem, base))
        if new != elem:
            new_doc = new_doc.replace_element(es.path, new)
    if new_doc is not doc:
        model.edit_document(new_doc)


def paragraph_panel_state(store: StateStore):
    """The Paragraph panel's fields as a
    :class:`~workspace_interpreter.paragraph_law.ParagraphPanelState`.

    PANEL scope only (``paragraph_panel_content``), mirroring Rust
    ``ParagraphPanelState::from_store``.
    """
    from workspace_interpreter.paragraph_law import ParagraphPanelState
    return ParagraphPanelState.from_store(store)


def apply_paragraph_panel_to_selection(store: StateStore, controller) -> bool:
    """Apply the Paragraph panel state in ``store`` to every selected
    ``Text`` / ``TextPath`` in ``controller.model.document`` as ONE undo step.
    Returns whether any element changed.
    """
    from workspace_interpreter.paragraph_law import apply_to_document
    pp = paragraph_panel_state(store)
    model = controller.model
    new_doc, changed = apply_to_document(model.document, pp)
    if changed:
        model.edit_document(new_doc)
    return changed


def apply_paragraph_field(store: StateStore, controller, key: str) -> bool:
    """Apply a write to one Paragraph-panel ``key``, writing ONLY the
    attribute(s) owned by ``key`` so every other attribute on each selected
    text is preserved (mirrors Rust ``paragraph_host::apply_field``).
    Derived predicates (``text_selected``, ``area_text_selected``) are refused.
    """
    from workspace_interpreter.paragraph_law import (
        PARAGRAPH_PANEL, PARAGRAPH_PANEL_FIELDS, apply_field_to_document, is_field_key,
    )
    if not is_field_key(key):
        return False
    model = controller.model
    val = store.get_panel(PARAGRAPH_PANEL, key)
    if val is None:
        val = PARAGRAPH_PANEL_FIELDS[key]
    new_doc, changed = apply_field_to_document(model.document, key, val)
    if changed:
        model.edit_document(new_doc)
    return changed


def apply_stroke_panel_to_selection(
    store: StateStore, controller, edited: str,
) -> None:
    """Apply ONE Stroke-panel edit to the selected element(s).

    ``edited`` is the panel field key the user just committed (``"cap"``,
    ``"end_arrowhead"``, ``"weight"``, ...); the flat global form
    (``"stroke_cap"``) is accepted too, since that is what a YAML ``set:``
    effect writes. Only that field's attribute group is taken from panel
    state; every other stroke attribute is preserved FROM THE ELEMENT
    BEING EDITED, per element. See
    :mod:`workspace_interpreter.stroke_law` for the group table and
    ``transcripts/STROKE.md`` for the English law.

    This used to rebuild the WHOLE Stroke from panel state on every write
    to a render-affecting key, so touching any one control reset a
    selected 5pt dashed arrowheaded line to the panel's 1pt defaults
    (JYH, 2026-07-24). Unknown keys write nothing: the panel carries
    fields that own no element attribute.
    """
    from document.controller import _selection_effective_strokes
    from geometry.element import (
        element_stroke, map_element_strokes_opt,
        map_paintable, profile_to_width_points,
    )
    from workspace_interpreter.stroke_law import (
        DASH, PROFILE_REDERIVING_GROUPS, WIDTH, stroke_edit_group,
        stroke_with_group,
    )

    group = stroke_edit_group(edited)
    if group is None:
        return
    panel = stroke_panel_state(store)
    if group == DASH:
        panel = _dash_edit_state(store, edited, panel)
    model = controller.model
    doc = model.document

    default_stroke = getattr(model, "default_stroke", None)
    sel_stroke = None
    if doc.selection:
        try:
            first = doc.get_element(next(iter(doc.selection)).path)
        except Exception:
            first = None
        if first is not None:
            sel_stroke = element_stroke(first)
        if sel_stroke is None:
            strokes, _ = _selection_effective_strokes(doc)
            sel_stroke = next((s for s in strokes if s is not None), None)
    # Nothing to build on: no selected stroke and no default.
    fallback = sel_stroke or default_stroke
    if fallback is None:
        return
    fallback_attrs = _stroke_to_attrs(fallback)

    # The weight input's committed value. Read ONLY by the width group —
    # that is what stops an unrelated edit from resetting the element's
    # weight. Panel-committed value first, then the new-element default,
    # then the stroke we are building on.
    committed_width = panel.get("weight")
    if committed_width is None:
        committed_width = (default_stroke.width if default_stroke is not None
                           else fallback_attrs["width"])
    committed_width = float(committed_width)

    if doc.selection:
        def _edit_stroke(base):
            base_attrs = (_stroke_to_attrs(base) if base is not None
                          else fallback_attrs)
            new_attrs = stroke_with_group(
                base_attrs, panel, group, committed_width)
            # The edit owns ONE attribute group and the colour is never in
            # it, so the element's own colour object goes straight back —
            # the hex in base_attrs would demote its space, drop its alpha
            # and quantise it to 8 bits.
            return _stroke_from_attrs(
                new_attrs, color=(base or fallback).color,
                dash_offset=(base.dash_offset if base is not None else 0.0))

        def _edit_leaf(leaf):
            return map_element_strokes_opt(leaf, _edit_stroke, clear_none=False)

        new_doc = doc
        for es in doc.selection:
            try:
                elem = new_doc.get_element(es.path)
            except Exception:
                continue
            new_elem = map_paintable(elem, _edit_leaf)
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        if new_doc is not doc:
            model.edit_document(new_doc)
        # Width profiles are re-derived only when the edit can change
        # them: the profile shape / flip, or the weight they scale with.
        # A weight edit gives every leaf the committed width, so the profile
        # scales by it; any other edit leaves each leaf its own width, so
        # the profile scales by THAT (per leaf, in the setter).
        if group in PROFILE_REDERIVING_GROUPS:
            width_override = committed_width if group == WIDTH else None
            fallback_width = (
                sel_stroke.width if sel_stroke is not None
                else committed_width)
            profile = panel["profile"]
            flipped = bool(panel["profile_flipped"])

            def _points_for(leaf):
                if width_override is not None:
                    w = width_override
                else:
                    leaf_stroke = element_stroke(leaf)
                    w = (leaf_stroke.width if leaf_stroke is not None
                         else fallback_width)
                return profile_to_width_points(profile, w, flipped)

            controller.set_selection_width_profile(_points_for)

    # The new-element defaults take the SAME field-scoped edit, built on
    # the default stroke — never on the selected element, whose width /
    # colour must not leak into what the next element gets.
    # Its own colour object rides across untouched, same as the elements'.
    default_base = default_stroke if default_stroke is not None else fallback
    model.default_stroke = _stroke_from_attrs(
        stroke_with_group(
            _stroke_to_attrs(default_stroke) if default_stroke is not None
            else fallback_attrs,
            panel, group, committed_width),
        color=default_base.color,
        dash_offset=(default_stroke.dash_offset if default_stroke is not None else 0.0))


# Rendering-affecting stroke state keys. Mirrors OCaml's
# stroke_render_keys list — when any of these change in the global
# store, subscribe_stroke_panel fires apply_stroke_panel_to_selection.
STROKE_RENDER_KEYS: list[str] = [
    "stroke_cap", "stroke_join", "stroke_width", "stroke_miter_limit",
    "stroke_dashed", "stroke_dash_1", "stroke_gap_1",
    "stroke_dash_2", "stroke_gap_2", "stroke_dash_3", "stroke_gap_3",
    "stroke_dash_align_anchors",
    "stroke_align", "stroke_start_arrowhead", "stroke_end_arrowhead",
    "stroke_start_arrowhead_scale", "stroke_end_arrowhead_scale",
    "stroke_arrow_align", "stroke_profile", "stroke_profile_flipped",
]


def subscribe_stroke_panel(store: StateStore, controller_getter) -> None:
    """Wire ``apply_stroke_panel_to_selection`` to fire after any
    write into the global state for one of ``STROKE_RENDER_KEYS``.

    ``controller_getter`` is a zero-arg callable returning the live
    Controller (the app rotates models across tabs, so we can't
    capture a fixed reference). Mirrors OCaml's
    ``Effects.subscribe_stroke_panel``.

    The changed KEY is threaded through as the edit's field, which is what
    makes the apply field-scoped: the subscription already knows exactly
    which control the user touched, so no caller has to say.

    EVERY write counts, as in the apps: the box beside a dashed element shows
    a tick while its global holds none, so the first click writes the value
    the global has already.
    """
    keys_set = set(STROKE_RENDER_KEYS)

    def _on_change(key, _value):
        if key in keys_set:
            apply_stroke_panel_to_selection(store, controller_getter(), key)

    store.subscribe(STROKE_RENDER_KEYS, _on_change, every_write=True)


#: The Stroke panel's fields that show the selected stroke's value, each with
#: the global that holds the panel's own (:func:`sync_stroke_panel_from_selection`).
_STROKE_PANEL_OWN_FIELDS = {
    "weight": "stroke_width",
    "cap": "stroke_cap",
    "join": "stroke_join",
    "start_arrowhead": "stroke_start_arrowhead",
    "end_arrowhead": "stroke_end_arrowhead",
    "start_arrowhead_scale": "stroke_start_arrowhead_scale",
    "end_arrowhead_scale": "stroke_end_arrowhead_scale",
    "arrow_align": "stroke_arrow_align",
    "miter_limit": "stroke_miter_limit",
    "align_stroke": "stroke_align",
    "dashed": "stroke_dashed",
    "dash_1": "stroke_dash_1",
    "gap_1": "stroke_gap_1",
    "dash_2": "stroke_dash_2",
    "gap_2": "stroke_gap_2",
    "dash_3": "stroke_dash_3",
    "gap_3": "stroke_gap_3",
    "dash_align_anchors": "stroke_dash_align_anchors",
}

#: The dash fields in the order of the pattern. The last four may be empty.
_STROKE_PANEL_DASHES = ("dash_1", "gap_1", "dash_2", "gap_2", "dash_3", "gap_3")


def _dash_fields(pattern, own: dict) -> dict:
    """The six dash fields that show a dash pattern. An odd list goes round
    twice, as it is painted (``5 3 1`` is ``5 3 1 5 3 1``). A pair the pattern
    does not have is empty, but for what is typed and not painted yet: while
    the panel's ``own`` painted lengths ARE this pattern, its other lengths
    (half a pair, or a pair behind a blank one) stay shown."""
    from workspace_interpreter.stroke_law import _panel_dash

    lengths = [float(v) for v in pattern]
    if len(lengths) % 2:
        lengths *= 2
    lengths = lengths[:6]
    typed = [own.get(f) for f in _STROKE_PANEL_DASHES]
    rest = (typed if list(_panel_dash({**own, "dashed": True})) == lengths
            else [None] * 6)
    return dict(zip(_STROKE_PANEL_DASHES, lengths + rest[len(lengths):]))


def _shown_lengths(store: StateStore, pattern) -> dict:
    """The dash fields beside a selection with this dash pattern. Without
    dashes none changes: the panel's own stand."""
    if not pattern:
        return {}
    return _dash_fields(pattern, {
        f: store.get(_STROKE_PANEL_OWN_FIELDS[f]) for f in _STROKE_PANEL_DASHES})


def _dash_edit_state(store: StateStore, edited: str, panel: dict) -> dict:
    """The panel map of a dash edit made in the panel: its dash fields are the
    panel's own as SHOWN, a blank length blank (:func:`stroke_panel_state`
    would fill it from the global, a length nobody sees) but for the first
    pair, which is never blank (beside strokes that differ it is the panel's
    own then), and a blank box unticked, and they are the panel's own from here on. A write to the global
    alone leaves both as they are."""
    from workspace_interpreter.stroke_law import DASH, STROKE_EDIT_GROUPS, stroke_field_name

    held, field = store.get_panel_state("stroke_panel_content"), stroke_field_name(edited)
    if field not in held or (edited != field and store.get(edited) != held[field]):
        return panel
    family = {f: held[f] for f, g in STROKE_EDIT_GROUPS.items() if g == DASH and f in held}
    family["dashed"] = bool(family.get("dashed"))
    for f in _STROKE_PANEL_DASHES[:2]:
        if family.get(f, 0.0) is None:
            own = store.get(_STROKE_PANEL_OWN_FIELDS[f])
            family[f] = _STROKE_PANEL_FIELDS[f] if own is None else own
    store.adopt({_STROKE_PANEL_OWN_FIELDS[f]: v for f, v in family.items()})
    return {**panel, **family}


def sync_stroke_panel_from_selection(store: StateStore, model) -> None:
    """Mirror the SELECTED element's stroke into the Stroke panel's fields, so
    they show its effective (baked) width and the rest of it, not the YAML
    default. A field that the selected strokes do not share is blank
    (``selection_panel_strokes``); falls back to
    ``model.default_stroke``, in every field, when nothing is selected or
    no element has a stroke.

    Sets the PANEL state (``stroke_panel_content.weight``, the value the weight
    widget binds), NOT the global ``stroke_width`` — so this DISPLAY sync does
    NOT trigger the panel->selection apply (``subscribe_stroke_panel`` listens
    on the global key), avoiding a clobber of the selection's other stroke
    props. The panel->selection EDIT path stays the widget's on_change ->
    global ``stroke_width``. No-op until the Stroke panel state exists. The
    caller wires it on every document/selection change.
    """
    if model is None:
        return
    doc = model.document
    # What was selected before left these as ITS stroke has them. This store
    # lasts from one selection to the next (the ports build the panel anew
    # each time), so the panel's own values are put back first.
    for field, bound in _STROKE_PANEL_OWN_FIELDS.items():
        own = store.get(bound)
        if own is None and field not in _STROKE_PANEL_DASHES[2:]:
            # Nothing wrote the global. A text of two strokes may have
            # blanked the field, and then it is the declared default's.
            own = store.get_panel("stroke_panel_content", field)
            if own in (None, ""):
                own = _STROKE_PANEL_FIELDS[field]
        store.set_panel("stroke_panel_content", field, own)
    stroke = None
    if doc.selection:
        try:
            from document.controller import (
                selection_panel_strokes, selection_stroke_panel_summary,
            )
            strokes, differ = selection_panel_strokes(doc)
        except Exception:
            strokes, differ = None, False
        if differ:
            ps = selection_stroke_panel_summary(doc)
            store.set_panel("stroke_panel_content", "weight",
                            float(ps.width) if ps.width is not None else None)
            store.set_panel("stroke_panel_content", "cap",
                            getattr(ps.linecap, "value", "") if ps.linecap is not None else "")
            store.set_panel("stroke_panel_content", "join",
                            getattr(ps.linejoin, "value", "") if ps.linejoin is not None else "")
            store.set_panel("stroke_panel_content", "miter_limit",
                            float(ps.miter_limit) if ps.miter_limit is not None else None)
            store.set_panel("stroke_panel_content", "align_stroke",
                            getattr(ps.align, "value", "") if ps.align is not None else "")
            # The dash family: what the strokes share. A blank box starts an
            # edit as an unticked one does.
            store.set_panel("stroke_panel_content", "dashed", ps.dashed)
            store.set_panel("stroke_panel_content", "dash_align_anchors",
                            ps.dash_align_anchors)
            lengths = (dict(zip(_STROKE_PANEL_DASHES, ps.dash_lengths))
                       if ps.dash_pattern is None
                       else _shown_lengths(store, ps.dash_pattern))
            for field, value in lengths.items():
                store.set_panel("stroke_panel_content", field, value)
            store.set_panel("stroke_panel_content", "start_arrowhead",
                            getattr(ps.start_arrow, "value", "") if ps.start_arrow is not None else "")
            store.set_panel("stroke_panel_content", "end_arrowhead",
                            getattr(ps.end_arrow, "value", "") if ps.end_arrow is not None else "")
            store.set_panel("stroke_panel_content", "start_arrowhead_scale",
                            float(ps.start_arrow_scale) if ps.start_arrow_scale is not None else None)
            store.set_panel("stroke_panel_content", "end_arrowhead_scale",
                            float(ps.end_arrow_scale) if ps.end_arrow_scale is not None else None)
            store.set_panel("stroke_panel_content", "arrow_align",
                            getattr(ps.arrow_align, "value", "") if ps.arrow_align is not None else "")
            return
        if strokes:
            stroke = strokes[0]
        elif strokes is None:  # a document this reader does not know
            first = next(iter(doc.selection))
            try:
                elem = doc.get_element(first.path)
            except Exception:
                elem = None
            if elem is not None:
                stroke = getattr(elem, "stroke", None)
    # With no stroke to show, the panel shows the default one, which the next
    # line takes, by the same code and so in every field (row 783).
    if stroke is None:
        stroke = getattr(model, "default_stroke", None)
    # The miter limit, the alignment and the dash family are the stroke's
    # too (row 766). A dash edit writes the WHOLE pattern from these fields, so
    # one that showed the panel's own beside the edited one would erase the
    # element's. A stroke with no dashes keeps the panel's own lengths: they
    # are what ticking the box gives it.
    if stroke is not None:
        shown = {}
        if getattr(stroke, "miter_limit", None) is not None:
            shown["miter_limit"] = float(stroke.miter_limit)
        if getattr(stroke, "align", None) is not None:
            shown["align_stroke"] = getattr(stroke.align, "value", "center")
        pattern = getattr(stroke, "dash_pattern", None)
        if pattern is not None:
            shown["dashed"] = bool(pattern)
            shown["dash_align_anchors"] = bool(
                getattr(stroke, "dash_align_anchors", False))
            shown.update(_shown_lengths(store, pattern))
        for field, value in shown.items():
            store.set_panel("stroke_panel_content", field, value)
    if stroke is not None:
        store.set_panel("stroke_panel_content", "weight", float(stroke.width))
    elif store.get_panel("stroke_panel_content", "weight") is None:
        store.set_panel("stroke_panel_content", "weight", 1.0)
    # Also mirror the selection's cap / join so those widgets reflect it
    # (matches the Rust dock build_live_panel_overrides). Display-only,
    # like weight. snake_case enum value matches the stroke.yaml ids.
    if stroke is not None:
        cap = getattr(stroke, "linecap", None)
        join = getattr(stroke, "linejoin", None)
        if cap is not None:
            store.set_panel("stroke_panel_content", "cap",
                            getattr(cap, "value", "butt"))
        if join is not None:
            store.set_panel("stroke_panel_content", "join",
                            getattr(join, "value", "miter"))
        # Arrowheads reflect the selection too (ARROWSCALE; JYH 2026-07-25):
        # the shape, the scale and the alignment are rendered geometry the
        # user reads off the canvas, exactly like weight/cap/join. Without
        # this the Scale field showed its own default (100) while the element
        # carried another value, so the head rendered a size the panel never
        # displayed and committing the shown value silently jumped it. The
        # field-scoped apply (STROKE_EDIT_GROUPS) is unchanged. Guarded per
        # attribute so a duck-typed stroke (tests) without them is a no-op,
        # matching the cap/join style above.
        start_arrow = getattr(stroke, "start_arrow", None)
        end_arrow = getattr(stroke, "end_arrow", None)
        start_scale = getattr(stroke, "start_arrow_scale", None)
        end_scale = getattr(stroke, "end_arrow_scale", None)
        align = getattr(stroke, "arrow_align", None)
        if start_arrow is not None:
            store.set_panel("stroke_panel_content", "start_arrowhead",
                            getattr(start_arrow, "value", "none"))
        if end_arrow is not None:
            store.set_panel("stroke_panel_content", "end_arrowhead",
                            getattr(end_arrow, "value", "none"))
        if start_scale is not None:
            store.set_panel("stroke_panel_content", "start_arrowhead_scale",
                            float(start_scale))
        if end_scale is not None:
            store.set_panel("stroke_panel_content", "end_arrowhead_scale",
                            float(end_scale))
        if align is not None:
            store.set_panel("stroke_panel_content", "arrow_align",
                            getattr(align, "value", "tip_at_end"))


def _rings_bbox(rings):
    """Axis-aligned bounding box of a ring set, or ``None`` when it holds no
    points. Mirrors Rust ``geometry::live::rings_bbox``."""
    min_x = min_y = float("inf")
    max_x = max_y = float("-inf")
    found = False
    for ring in rings:
        for x, y in ring:
            if x < min_x:
                min_x = x
            if y < min_y:
                min_y = y
            if x > max_x:
                max_x = x
            if y > max_y:
                max_y = y
            found = True
    if not found:
        return None
    return (min_x, min_y, max_x - min_x, max_y - min_y)


def _is_resolver_live(node):
    """True for live elements whose evaluation accepts a resolver
    (``ReferenceElem``, ``RecordedElem``, ``GeneratedElem``,
    ``CompoundShape`` — since a compound shape's operands may hold a live
    copy). Duck-typed so stand-in callers need not have ``jas/`` importable."""
    return callable(getattr(node, "evaluate_with", None))


def _resolved_bounds_with(node, doc, resolver_box, leaf):
    """Resolve ``node``'s local bounding box using ``leaf`` (``"geometric_bounds"``
    or ``"bounds"``), or ``None`` when it occupies
    nothing (a dangling instance, or a group/layer with no occupied children).
    Mirrors Rust ``geometry::element::resolved_bounds_with``: a live copy
    answers with what it draws, any other resolver-backed live element with its resolved rings' box (only importing
    ``geometry.live`` when one is actually met); a container (``Group`` /
    ``Layer``) unions the children that occupy something; any other element
    answers with ``leaf``."""
    from geometry.element import ReferenceElem, TransformedElem, aabb_through
    if isinstance(node, ReferenceElem):
        from geometry.element import Within
        from geometry.live import resolver_from_document
        if resolver_box[0] is None:
            resolver_box[0] = resolver_from_document(doc)
        original = node.drawn(resolver_box[0])
        own = None if original is None else _resolved_bounds_with(original, doc, [Within(resolver_box[0], node.target)], leaf)
        return None if own is None else _box_in_parent(original, own)
    if isinstance(node, TransformedElem):
        own = _resolved_bounds_with(node.child, doc, resolver_box, leaf)
        return None if own is None else aabb_through(own, node.child_to_wrapper())
    if _is_resolver_live(node):
        from geometry.live import DEFAULT_PRECISION, resolver_from_document
        if resolver_box[0] is None:
            resolver_box[0] = resolver_from_document(doc)
        rings = node.evaluate_with(DEFAULT_PRECISION, resolver_box[0], set())
        return _rings_bbox(rings)
    children = getattr(node, "children", None)
    if children is not None:
        acc = None
        for child in children:
            cb = _resolved_bounds_with(child, doc, resolver_box, leaf)
            if cb is None:
                continue
            cx, cy, cw, ch = _box_in_parent(child, cb)
            if acc is None:
                acc = (cx, cy, cx + cw, cy + ch)
            else:
                acc = (
                    min(acc[0], cx),
                    min(acc[1], cy),
                    max(acc[2], cx + cw),
                    max(acc[3], cy + ch),
                )
        if acc is None:
            return None
        return (acc[0], acc[1], acc[2] - acc[0], acc[3] - acc[1])
    bounds_fn = getattr(node, leaf, None)
    if bounds_fn is None:
        return None
    return bounds_fn()


def _resolved_geometric_bounds(node, doc, resolver_box):
    """Resolve ``node``'s local geometric bounding box, or ``None`` when it
    occupies nothing (a dangling instance, or a group/layer with no occupied
    children). Mirrors Rust ``geometry::element::resolved_geometric_bounds``."""
    return _resolved_bounds_with(node, doc, resolver_box, "geometric_bounds")


def _box_in_parent(node, box):
    """``box`` through ``node``'s transform, boxed again. Mirrors Rust
    ``geometry::element::box_in_parent``."""
    t = getattr(node, "transform", None)
    if t is None:
        return box
    x, y, w, h = box
    corners = [t.apply_point(px, py)
               for px, py in ((x, y), (x + w, y), (x + w, y + h), (x, y + h))]
    xs, ys = [p[0] for p in corners], [p[1] for p in corners]
    return (min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys))


def _element_evaluated_bbox(doc, path, leaf="geometric_bounds", resolver_box=None):
    """Axis-aligned bounding box ``(x, y, w, h)`` of the element at ``path``
    in DOCUMENT space: the element's resolved geometric bbox corners mapped
    through its own transform and every ancestor (group / layer) transform,
    then axis-aligned. Mirrors the selection-highlight transform chain
    (``canvas.selection_handle_rects``) and Rust's ``element_evaluated_bbox``
    so the Properties panel numbers match the visible selection box. Returns
    ``None`` when ``path`` does not resolve. Duck-typed (no top-level geometry
    imports): a container exposes ``children``; every element exposes
    ``geometric_bounds`` and an optional ``transform`` with ``apply_point``;
    a resolver-backed live element exposes ``evaluate_with`` and resolves
    against ``doc`` on demand. ``leaf`` picks the measurement, as Align's Use
    Preview Bounds does; ``resolver_box`` shares one resolver between calls."""
    if not path:
        return None
    layers = getattr(doc, "layers", None)
    if layers is None:
        return None
    try:
        node = layers[path[0]]
    except (IndexError, TypeError):
        return None
    ancestors = []  # outermost (layer) first
    if len(path) > 1:
        ancestors.append(getattr(node, "transform", None))
        for idx in path[1:-1]:
            children = getattr(node, "children", None)
            if children is None:
                return None
            try:
                node = children[idx]
            except (IndexError, TypeError):
                return None
            ancestors.append(getattr(node, "transform", None))
        children = getattr(node, "children", None)
        if children is None:
            return None
        try:
            node = children[path[-1]]
        except (IndexError, TypeError):
            return None
    if (not _is_resolver_live(node)
            and getattr(node, "children", None) is None
            and getattr(node, "geometric_bounds", None) is None):
        return None
    resolved = _resolved_bounds_with(
        node, doc, [None] if resolver_box is None else resolver_box, leaf)
    if resolved is None:
        bx, by, bw, bh = 0.0, 0.0, 0.0, 0.0
    else:
        bx, by, bw, bh = resolved
    # Apply innermost-first: the element's own transform, then each ancestor
    # outward (layer last) — matching the painter's combined CTM.
    chain = [getattr(node, "transform", None)] + list(reversed(ancestors))
    xs, ys = [], []
    for (px, py) in ((bx, by), (bx + bw, by), (bx + bw, by + bh), (bx, by + bh)):
        for t in chain:
            if t is not None:
                px, py = t.apply_point(px, py)
        xs.append(px)
        ys.append(py)
    return (min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys))


def selection_evaluated_bounds(doc):
    """Union ``(x, y, w, h)`` of every selected element's evaluated geometric
    bbox (see :func:`_element_evaluated_bbox`) in DOCUMENT space — the
    post-transform values the Properties panel shows. ``(0, 0, 0, 0)`` when
    the selection is empty or nothing resolves."""
    boxes = []
    for es in getattr(doc, "selection", None) or []:
        bbox = _element_evaluated_bbox(doc, es.path)
        if bbox is not None:
            boxes.append(bbox)
    if not boxes:
        return (0.0, 0.0, 0.0, 0.0)
    min_x = min(b[0] for b in boxes)
    min_y = min(b[1] for b in boxes)
    max_x = max(b[0] + b[2] for b in boxes)
    max_y = max(b[1] + b[3] for b in boxes)
    return (min_x, min_y, max_x - min_x, max_y - min_y)


def _prop_rotation_deg(t) -> float:
    """Display rotation angle (degrees, 2 decimals) of ``t`` for Properties.

    Canonicalises ``-0.0`` to ``0.0`` and any half turn rounding to ``-180.0``
    to ``+180.0``, so ``rotate(180)``, two quarter turns, ``180`` and ``-180``
    all read ``180``."""
    import math
    r = nearest(float(-math.degrees(math.atan2(t.b, t.a))), 2)
    if r == 0.0:
        return 0.0
    if r == -180.0:
        return 180.0
    return r


def sync_properties_panel_from_selection(store: StateStore, model) -> None:
    """Mirror the selection's evaluated bounding box into the Properties
    panel's ``x`` / ``y`` / ``w`` / ``h`` fields (decision-5 Part B) — the
    values the X/Y/W/H widgets bind. Display-only (panel keys, never the
    selection). ``(0, 0, 0, 0)`` when nothing is selected. No-op until the
    Properties panel state exists. The caller wires it on every
    document/selection change."""
    if model is None:
        return
    import math
    doc = model.document
    x, y, w, h = selection_evaluated_bounds(doc)
    pid = "properties_panel_content"
    # The per-element attributes (Part B.3) are what the selected elements
    # share, each compared as shown; a field that differs is blank (ruled
    # 2026-12-29). Defaults when nothing is selected: 0 degrees, 100%, normal.
    own = []
    for es in doc.selection:
        try:
            elem = doc.get_element(es.path)
        except Exception:
            continue
        t = getattr(elem, "transform", None)
        bm = getattr(elem, "blend_mode", None)
        own.append((
            0.0 if t is None else _prop_rotation_deg(t),
            0.0 if t is None else nearest(float(_shear_angle_deg(
                (t.a, t.b, t.c, t.d, t.e, t.f))), 2),
            nearest(float(getattr(elem, "opacity", 1.0)) * 100.0, 2),
            getattr(bm, "value", "normal")))
    rotation, shear, opacity, blend = [
        held[0] if all(v == held[0] for v in held) else None
        for held in zip(*(own or [(0.0, 0.0, 100.0, "normal")]))]
    # Guard ALL EIGHT panel writes so subscribe_properties_panel does NOT
    # treat these sync pushes as user edits (Part B.2). Only genuine widget
    # edits (made while _PROPS_SYNCING is False) apply back to the selection.
    # The x / y / w / h pushes once sat outside the guard, so a sync moved the
    # selection to its own 2-decimal display value.
    # Keys are prop_-prefixed to avoid colliding with another panel's short
    # leaf keys in renderers that feed live values through one shared override
    # map (the Color panel uses y / h). See properties.yaml.
    global _PROPS_SYNCING
    _PROPS_SYNCING = True
    try:
        store.set_panel(pid, "prop_x", nearest(float(x), 2))
        store.set_panel(pid, "prop_y", nearest(float(y), 2))
        store.set_panel(pid, "prop_w", nearest(float(w), 2))
        store.set_panel(pid, "prop_h", nearest(float(h), 2))
        store.set_panel(pid, "prop_rotation", rotation)
        store.set_panel(pid, "prop_opacity", opacity)
        # A select has no null: its blank is the empty word.
        store.set_panel(pid, "prop_blend", "" if blend is None else blend)
        store.set_panel(pid, "prop_shear", shear)
    finally:
        _PROPS_SYNCING = False


# ── Part B.2: Properties panel field EDITING (apply to selection) ──────────
# Guards: _PROPS_SYNCING is True while the display sync pushes panel keys
# (so those writes are not mistaken for user edits); _PROPS_APPLYING is True
# while an apply runs (so the post-apply document-change re-sync cannot loop).
_PROPS_SYNCING = False
_PROPS_APPLYING = False

_PROP_IDENTITY = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)


def _mat_mul(a, b):
    """2x3 affine compose: result applies ``b`` first, then ``a``
    (``result.apply(p) == a.apply(b.apply(p))``). Tuples are
    ``(a, b, c, d, e, f)`` for the matrix ``[a c e; b d f]``."""
    a1, b1, c1, d1, e1, f1 = a
    a2, b2, c2, d2, e2, f2 = b
    return (a1 * a2 + c1 * b2,
            b1 * a2 + d1 * b2,
            a1 * c2 + c1 * d2,
            b1 * c2 + d1 * d2,
            a1 * e2 + c1 * f2 + e1,
            b1 * e2 + d1 * f2 + f1)


def _aabb_through(local_bbox, mat):
    """Axis-aligned bbox ``(x, y, w, h)`` of ``local_bbox``'s four corners
    mapped through the 2x3 matrix tuple ``mat``."""
    bx, by, bw, bh = local_bbox
    a, b, c, d, e, f = mat
    pts = [(a * px + c * py + e, b * px + d * py + f)
           for (px, py) in ((bx, by), (bx + bw, by),
                            (bx + bw, by + bh), (bx, by + bh))]
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return (min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys))


def _scaled_transform_tuple(mat, local_bbox, rx, ry):
    """New transform that scales the element's LOCAL axes by ``(rx, ry)``
    (post-multiply, preserving rotation — never shears) while keeping the
    evaluated bbox top-left fixed."""
    scaled = _mat_mul(mat, (rx, 0.0, 0.0, ry, 0.0, 0.0))
    old = _aabb_through(local_bbox, mat)
    new = _aabb_through(local_bbox, scaled)
    a, b, c, d, e, f = scaled
    return (a, b, c, d, e + (old[0] - new[0]), f + (old[1] - new[1]))


def _shear_angle_deg(mat):
    """Shear angle (degrees) of a 2x3 matrix tuple, from the
    M = R(theta) . ShearX(k) . Scale(sx, sy) decomposition: k = (a*c + b*d)
    / det, shear = -atan(k) so positive horizontal shear matches SHEAR_TOOL.md
    (c = -tan(angle), points above the ref slide RIGHT). 0 for any shear-free
    or degenerate matrix."""
    import math
    a, b, c, d, _, _ = mat
    sx = math.hypot(a, b)
    det = a * d - b * c
    if sx == 0.0 or det == 0.0:
        return 0.0
    k = (a * c + b * d) / det
    deg = -math.degrees(math.atan(k))
    return 0.0 if deg == 0.0 else deg


def _rotated_transform_tuple(mat, local_bbox, deg):
    """New transform with the element's rotation set to ``deg``, keeping the
    decomposed scale AND shear (M = R . ShearX . Scale), rotated about the
    evaluated bbox center so the object stays in place. For a shear-free input
    (k = 0) this reproduces the plain rotate-and-scale matrix."""
    import math
    a, b, c, d, e, f = mat
    sx = math.hypot(a, b)
    det = a * d - b * c
    sy = det / sx if sx != 0.0 else 0.0
    k = (a * c + b * d) / det if det != 0.0 else 0.0
    rad = math.radians(-deg)
    cos_a, sin_a = math.cos(rad), math.sin(rad)
    rotated = (sx * cos_a, sx * sin_a,
               sy * (k * cos_a - sin_a), sy * (k * sin_a + cos_a), e, f)
    old = _aabb_through(local_bbox, mat)
    new = _aabb_through(local_bbox, rotated)
    ocx, ocy = old[0] + old[2] / 2.0, old[1] + old[3] / 2.0
    ncx, ncy = new[0] + new[2] / 2.0, new[1] + new[3] / 2.0
    ra, rb, rc, rd, _, _ = rotated
    return (ra, rb, rc, rd, e + (ocx - ncx), f + (ocy - ncy))


def _sheared_transform_tuple(mat, local_bbox, deg):
    """New transform with the element's shear angle set to ``deg``, keeping the
    decomposed rotation and scale (M = R . ShearX . Scale), re-anchored about
    the evaluated bbox center so the object stays put."""
    import math
    a, b, c, d, e, f = mat
    sx = math.hypot(a, b)
    if sx == 0.0:
        return mat
    theta = math.atan2(b, a)
    det = a * d - b * c
    sy = det / sx
    k = -math.tan(math.radians(deg))
    cos_t, sin_t = math.cos(theta), math.sin(theta)
    sheared = (sx * cos_t, sx * sin_t,
               sy * (k * cos_t - sin_t), sy * (k * sin_t + cos_t), e, f)
    old = _aabb_through(local_bbox, mat)
    new = _aabb_through(local_bbox, sheared)
    ocx, ocy = old[0] + old[2] / 2.0, old[1] + old[3] / 2.0
    ncx, ncy = new[0] + new[2] / 2.0, new[1] + new[3] / 2.0
    sa, sb, sc, sd, _, _ = sheared
    return (sa, sb, sc, sd, e + (ocx - ncx), f + (ocy - ncy))


def _scale_about_pivot(sx, sy, px, py):
    """Document-space scale by (sx, sy) about the pivot (px, py), as a 2x3
    tuple. Used to scale a multi-selection as a group about its bbox anchor
    (pre-multiplied onto each element transform)."""
    return (sx, 0.0, 0.0, sy, px * (1.0 - sx), py * (1.0 - sy))


def _rotate_about_pivot(deg, px, py):
    """Document-space counter-clockwise rotation by ``deg`` about the pivot
    (px, py), as a 2x3 tuple. Matches ``rotate_matrix`` on a y-down document."""
    import math
    rad = math.radians(-deg)
    cos_a, sin_a = math.cos(rad), math.sin(rad)
    return (cos_a, sin_a, -sin_a, cos_a,
            px - cos_a * px + sin_a * py,
            py - sin_a * px - cos_a * py)


def _shear_about_pivot(deg, px, py):
    """Document-space horizontal shear by ``deg`` about the pivot (px, py), as
    a 2x3 tuple. Maps (x, y) -> (x + k*(y - py), y) with k = -tan(deg) so
    positive angles slide points above py RIGHT, matching ``shear_matrix``."""
    import math
    k = -math.tan(math.radians(deg))
    return (1.0, 0.0, k, 1.0, -k * py, 0.0)


def apply_properties_field(controller, field, value, constrain=False) -> None:
    """Apply a Properties-panel field edit to the selection (Part B.2).

    ``field`` in {x, y, w, h, rotation, shear, opacity, blend}:
      - x / y: move the selection so its bbox edge reaches the value
        (translation bakes into geometry, decision-3); any selection.
      - opacity / blend: set the attribute on every selected element.
      - w / h: scale the LOCAL axes by value/current-bbox (decision: scale
        local axes by ratio). When ``constrain`` is true the OTHER axis scales
        by the same ratio (proportions locked).
      - rotation: set the absolute rotation about the bbox center.
      - shear: set the absolute horizontal shear angle about the bbox center
        (keeping the decomposed rotation and scale).
      For w / h / rotation / shear a SINGLE selection transforms its own local
      frame; a MULTI selection transforms as a group about its evaluated bbox
      (W/H scale about the top-left, rotation/shear about the center by the
      delta from the first element's angle).
    """
    import dataclasses
    import math
    from geometry.element import Transform, BlendMode
    model = controller.model
    doc = model.document
    if not doc.selection:
        return
    bbox = selection_evaluated_bounds(doc)
    if field == "x":
        controller.move_selection(float(value) - bbox[0], 0.0)
        return
    if field == "y":
        controller.move_selection(0.0, float(value) - bbox[1])
        return
    if field == "opacity":
        op = max(0.0, min(100.0, float(value))) / 100.0
        new_doc = doc
        for es in doc.selection:
            elem = doc.get_element(es.path)
            new_doc = new_doc.replace_element(
                es.path, dataclasses.replace(elem, opacity=op))
        model.edit_document(new_doc)
        return
    if field == "blend":
        try:
            bm = BlendMode(str(value))
        except ValueError:
            return
        new_doc = doc
        for es in doc.selection:
            elem = doc.get_element(es.path)
            new_doc = new_doc.replace_element(
                es.path, dataclasses.replace(elem, blend_mode=bm))
        model.edit_document(new_doc)
        return
    # w / h / rotation / shear.
    if field not in ("w", "h", "rotation", "shear"):
        return
    if len(doc.selection) == 1:
        # SINGLE: local-axes scale / absolute rotation / absolute shear about
        # the element bbox center (the well-defined per-object semantics,
        # decision-5 Part B.2).
        es = next(iter(doc.selection))
        elem = doc.get_element(es.path)
        local = elem.geometric_bounds()
        t = getattr(elem, "transform", None)
        mat = (t.a, t.b, t.c, t.d, t.e, t.f) if t is not None else _PROP_IDENTITY
        if field == "w":
            if bbox[2] <= 0:
                return
            r = float(value) / bbox[2]
            mp = _scaled_transform_tuple(mat, local, r, r if constrain else 1.0)
        elif field == "h":
            if bbox[3] <= 0:
                return
            r = float(value) / bbox[3]
            mp = _scaled_transform_tuple(mat, local, r if constrain else 1.0, r)
        elif field == "rotation":
            mp = _rotated_transform_tuple(mat, local, float(value))
        else:  # shear
            mp = _sheared_transform_tuple(mat, local, float(value))
        new_t = Transform(a=mp[0], b=mp[1], c=mp[2], d=mp[3], e=mp[4], f=mp[5])
        model.edit_document(doc.replace_element(
            es.path, dataclasses.replace(elem, transform=new_t)))
        return
    # MULTI: transform the whole selection as a GROUP about its evaluated
    # bbox (doc-space, not per-element local axes — there is no single local
    # frame). W/H scale about the bbox top-left; rotation rotates rigidly
    # about the bbox center by the delta from the first element's angle (the
    # value the panel shows). Each element transform is pre-multiplied by the
    # group transform.
    if field == "w":
        if bbox[2] <= 0:
            return
        r = float(value) / bbox[2]
        group = _scale_about_pivot(r, r if constrain else 1.0, bbox[0], bbox[1])
    elif field == "h":
        if bbox[3] <= 0:
            return
        r = float(value) / bbox[3]
        group = _scale_about_pivot(r if constrain else 1.0, r, bbox[0], bbox[1])
    elif field == "rotation":
        first = next(iter(doc.selection))
        ft = getattr(doc.get_element(first.path), "transform", None)
        cur = -math.degrees(math.atan2(ft.b, ft.a)) if ft is not None else 0.0
        if cur == -180.0:
            cur = 180.0
        cx, cy = bbox[0] + bbox[2] / 2.0, bbox[1] + bbox[3] / 2.0
        group = _rotate_about_pivot(float(value) - cur, cx, cy)
    else:  # shear
        first = next(iter(doc.selection))
        ft = getattr(doc.get_element(first.path), "transform", None)
        cur = (_shear_angle_deg((ft.a, ft.b, ft.c, ft.d, ft.e, ft.f))
               if ft is not None else 0.0)
        cx, cy = bbox[0] + bbox[2] / 2.0, bbox[1] + bbox[3] / 2.0
        group = _shear_about_pivot(float(value) - cur, cx, cy)
    new_doc = doc
    for es in doc.selection:
        elem = doc.get_element(es.path)
        t = getattr(elem, "transform", None)
        old = (t.a, t.b, t.c, t.d, t.e, t.f) if t is not None else _PROP_IDENTITY
        nt = _mat_mul(group, old)
        new_t = Transform(a=nt[0], b=nt[1], c=nt[2], d=nt[3], e=nt[4], f=nt[5])
        new_doc = new_doc.replace_element(
            es.path, dataclasses.replace(elem, transform=new_t))
    model.edit_document(new_doc)


def subscribe_properties_panel(store: StateStore, model_getter) -> None:
    """Wire :func:`apply_properties_field` to fire after a genuine USER edit
    of a ``prop_*`` field (Part B.2). Skips the display sync's own pushes
    (``_PROPS_SYNCING``) and guards against the apply -> document-change ->
    re-sync loop (``_PROPS_APPLYING``)."""
    fields = {"x", "y", "w", "h", "rotation", "shear", "opacity", "blend"}

    def _on_change(key, value):
        global _PROPS_APPLYING
        if _PROPS_SYNCING or _PROPS_APPLYING:
            return
        field = key[len("prop_"):] if key.startswith("prop_") else key
        if field not in fields:
            return
        model = model_getter()
        if model is None:
            return
        from document.controller import Controller
        constrain = bool(store.get_panel("properties_panel_content",
                                         "prop_constrain"))
        _PROPS_APPLYING = True
        try:
            apply_properties_field(Controller(model), field, value, constrain)
        finally:
            _PROPS_APPLYING = False

    store.subscribe_panel("properties_panel_content", _on_change)


def subscribe_active_color(store: StateStore, controller_getter) -> None:
    """Wire a write-back to the canvas selection on every global
    write to ``fill_color`` or ``stroke_color``. The Color Panel
    updates the selection directly; the YAML route through
    ``set: { fill_color: ... }`` (used by the Swatches Panel's
    set_active_color action) needs this subscription so the
    selection follows the active-color change. Mirrors OCaml's
    ``Effects.subscribe_active_color``.

    A colour pick changes the COLOUR and nothing else. Both sides map the
    selection per element, preserving every other attribute: this used to
    build a bare ``Stroke(color, width)`` / ``Fill(color)`` and stamp it
    over the selection, which dropped the element's cap / join / dash /
    arrowheads / align / miter / opacity on a recolour (the same clobber
    STROKEWIDTH fixed in the panel apply). See
    :func:`workspace_interpreter.stroke_law.recolor_stroke`.
    """
    from geometry.element import (
        Color, Fill, element_fill, map_element_strokes_opt, map_paintable,
        with_fill,
    )
    from workspace_interpreter.stroke_law import recolor_fill, recolor_stroke

    def _recolor_selection(ctrl, hex_color: str, *, stroke_side: bool) -> None:
        """Map the selection, replacing only the colour on each paintable leaf."""
        doc = ctrl.model.document
        new_doc = doc
        if stroke_side:
            def _recolor_one(base):
                attrs = recolor_stroke(
                    _stroke_to_attrs(base) if base is not None else None,
                    hex_color)
                return _stroke_from_attrs(
                    attrs, dash_offset=(base.dash_offset if base is not None else 0.0))

            def _edit_leaf(leaf):
                return map_element_strokes_opt(leaf, _recolor_one, clear_none=True)
        else:
            def _edit_leaf(leaf):
                base = element_fill(leaf)
                attrs = recolor_fill(
                    {"opacity": base.opacity} if base is not None else None,
                    hex_color)
                return with_fill(leaf, Fill(
                    color=Color.from_hex(attrs["color"]) or Color.BLACK,
                    opacity=attrs["opacity"]))
        for es in doc.selection:
            try:
                elem = new_doc.get_element(es.path)
            except Exception:
                continue
            new_elem = map_paintable(elem, _edit_leaf)
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        if new_doc is not doc:
            ctrl.model.edit_document(new_doc)

    def _on_change(key, _value):
        if key not in ("fill_color", "stroke_color"):
            return
        ctrl = controller_getter()
        model = ctrl.model
        # Apply by KEY only, not gated on fill_on_top — explicit
        # writes to fill_color / stroke_color (Color panel toolbar
        # swap, reset_fill_stroke action, picker OK with target=
        # fill) should always land on the matching side regardless
        # of which swatch is currently "active" in the panel. Was
        # previously gated, which made reset_fill_stroke (sets
        # both keys in one effect) apply only one side per click.
        if key == "fill_color":
            raw = store.get("fill_color")
            if isinstance(raw, str):
                color = Color.from_hex(raw)
                if color is None:
                    return
                fill = Fill(color=color,
                            opacity=(model.default_fill.opacity
                                     if model.default_fill else 1.0))
            elif raw is None:
                fill = None
            else:
                return
            model.default_fill = fill
            if model.document.selection:
                if fill is None:
                    # Clearing the fill outright is not a recolour.
                    ctrl.set_selection_fill(None)
                else:
                    _recolor_selection(ctrl, raw, stroke_side=False)
        elif key == "stroke_color":
            raw = store.get("stroke_color")
            if isinstance(raw, str):
                if Color.from_hex(raw) is None:
                    return
                base = (_stroke_to_attrs(model.default_stroke)
                        if model.default_stroke is not None else None)
                stroke = _stroke_from_attrs(
                    recolor_stroke(base, raw),
                    dash_offset=(model.default_stroke.dash_offset
                                 if model.default_stroke is not None else 0.0))
            elif raw is None:
                stroke = None
            else:
                return
            model.default_stroke = stroke
            if model.document.selection:
                if stroke is None:
                    # Clearing the stroke outright is not a recolour.
                    ctrl.set_selection_stroke(None)
                else:
                    _recolor_selection(ctrl, raw, stroke_side=True)

    store.subscribe(["fill_color", "stroke_color"], _on_change)
