"""Reactive state store for the workspace interpreter.

Pure Python, no Qt dependency. Uses callback-based notifications.
Platform-specific bindings (Qt signals, Dioxus signals, etc.) connect
to the subscribe mechanism.
"""

from __future__ import annotations
import copy
import functools
import logging
from typing import Callable

# ── Artboard invariants (ARTBOARDS.md §At-least-one-artboard invariant) ──

_ARTBOARD_ID_ALPHABET = "0123456789abcdefghijklmnopqrstuvwxyz"
_ARTBOARD_ID_LENGTH = 8


def _generate_artboard_id(rng=None) -> str:
    """Mint an 8-char base36 id. Pass a seeded ``random.Random`` for
    deterministic tests; default is cryptographically random."""
    import random
    import secrets
    if rng is None:
        rng = random.Random(secrets.randbits(128))
    return "".join(rng.choices(_ARTBOARD_ID_ALPHABET, k=_ARTBOARD_ID_LENGTH))


def _default_artboard(artboard_id: str, name: str = "Artboard 1") -> dict:
    """Return the canonical default artboard: Letter 612x792 at origin,
    transparent fill, all display toggles off."""
    return {
        "id": artboard_id,
        "name": name,
        "x": 0,
        "y": 0,
        "width": 612,
        "height": 792,
        "fill": "transparent",
        "show_center_mark": False,
        "show_cross_hairs": False,
        "show_video_safe_areas": False,
        "video_ruler_pixel_aspect_ratio": 1.0,
    }


def next_artboard_name(artboards: list) -> str:
    """Pick ``Artboard N`` with the smallest N not currently used as a
    default-pattern name. Case-sensitive match on ``^Artboard \\d+$``
    with exactly one space (ARTBOARDS.md §Numbering and naming)."""
    import re
    used: set[int] = set()
    for a in artboards:
        if not isinstance(a, dict):
            continue
        name = a.get("name", "")
        if isinstance(name, str):
            m = re.match(r'^Artboard (\d+)$', name)
            if m:
                used.add(int(m.group(1)))
    n = 1
    while n in used:
        n += 1
    return f"Artboard {n}"


def ensure_artboards_invariant(document: dict, id_generator=None) -> bool:
    """Mutate ``document`` in-place to enforce ``artboards.length >= 1``
    and populate ``artboard_options`` defaults. Returns True when a
    default artboard was inserted — callers emit the log line.

    ``id_generator`` is a zero-arg callable returning a fresh id string;
    tests pass a seeded generator for determinism."""
    gen = id_generator if id_generator is not None else _generate_artboard_id
    repaired = False
    artboards = document.get("artboards")
    if not isinstance(artboards, list) or len(artboards) == 0:
        document["artboards"] = [_default_artboard(gen())]
        repaired = True
    options = document.get("artboard_options")
    if not isinstance(options, dict):
        options = {}
        document["artboard_options"] = options
    options.setdefault("fade_region_outside_artboard", True)
    options.setdefault("update_while_dragging", True)
    return repaired


PANEL_CONTENT_SUFFIX = "_panel_content"


def panel_content_id(raw: str) -> str:
    """The panel CONTENT id a ``panel:`` reference names.

    The workspace YAML names a panel's state scope by its SHORT kind at every
    effect site (``set_panel_state: { panel: brushes, … }``) while every panel
    map in the compiled bundle — and so ``panel_state_defaults`` and the
    ``panel.<key>`` reads a panel's own widgets make — is keyed by the content
    id (``brushes_panel_content``). Appending the suffix when it is absent, and
    passing an id that already carries it through, is the one rule that makes
    both spellings address ONE scope. It is applied at THIS store's boundary
    (init, read, write, subscribe, the active panel) so that no caller can
    spell its way into a second bucket — the defect JasSwift carried for its
    artboards selection (native verbs on ``"artboards"``, the YAML's writes on
    the content id) and this reference carried for every short-spelled YAML
    write (a scope nothing had initialised, dropped silently). Mirrors
    jas_dioxus ``panel_menu::panel_content_id`` and JasSwift
    ``StateStore.panelContentId``.
    """
    return raw if raw.endswith(PANEL_CONTENT_SUFFIX) else raw + PANEL_CONTENT_SUFFIX



#: The five top-level Document keys `jas/geometry/test_json.py:document_to_test_json`
#: omits when at their default. When `apply_op` re-renders from the Model and
#: one of these keys is absent from the new JSON, the Model holds that default
#: — never the pre-op value.
_TEST_JSON_DEFAULT_OMITTED_KEYS: frozenset[str] = frozenset({
    "artboard_options",
    "artboards",
    "document_setup",
    "print_preferences",
    "symbols",
})


def _test_json_omitted_default(key: str):
    """Return the test-JSON writer's own rendering of the default for one of
    ``_TEST_JSON_DEFAULT_OMITTED_KEYS``."""
    if key in ("artboards", "symbols"):
        return []
    import json
    if key == "artboard_options":
        from document.artboard import ArtboardOptions
        from geometry.test_json import _artboard_options_json
        return json.loads(_artboard_options_json(ArtboardOptions()))
    if key == "document_setup":
        from document.document_setup import DocumentSetup
        from geometry.test_json import _document_setup_json
        return json.loads(_document_setup_json(DocumentSetup()))
    if key == "print_preferences":
        from document.print_preferences import PrintPreferences
        from geometry.test_json import _print_preferences_json
        return json.loads(_print_preferences_json(PrintPreferences()))
    raise KeyError(key)


#: The `active_document.*` properties an effect may write, each a list that
#: `list_push` targets (`active_document.<key>`). One today: the recent
#: colours the Color and Swatches panels read (`runtime_contexts.yaml`).
DOCUMENT_LISTS: tuple[str, ...] = ("recent_colors",)


def canonical_hex(value):
    """A colour as the recent list stores it: ``#rrggbb``, lowercase
    (``runtime_contexts.yaml``, ``recent_colors``). Anything that is not six
    hex digits, with or without the ``#``, is returned unchanged."""
    if isinstance(value, str):
        h = value[1:] if value.startswith("#") else value
        if len(h) == 6 and all(c in "0123456789abcdefABCDEF" for c in h):
            return "#" + h.lower()
    return value

def _holds_reference(node) -> bool:
    """True when any element below ``node`` (a document dict, at any depth) is
    a live reference, in the test-JSON form ``{"type": "live", "kind":
    "reference"}``."""
    if isinstance(node, dict):
        if node.get("type") == "live" and node.get("kind") == "reference":
            return True
        return any(_holds_reference(v) for v in node.values())
    if isinstance(node, list):
        return any(_holds_reference(v) for v in node)
    return False


# The common props the op bridge flattens to an element's top level
# (``geometry.test_json._common_fields``), and its lowercase container types.
_BRIDGED_COMMON = ("locked", "name", "id", "opacity", "transform", "visibility")
_BRIDGED_KIND = {"layer": "Layer", "group": "Group"}


def _op_layer_on_path() -> None:
    """Put the op layer's import root (``jas/``, beside the frozen Python app:
    ``document.model``, ``geometry.test_json``) on ``sys.path``. The store
    reaches it from every op and every ``snapshot`` (item 34), so it must not
    depend on some other module having put it there first: a test file run on
    its own raised ``ModuleNotFoundError: document``."""
    import os
    import sys
    root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "jas"))
    if root not in sys.path:
        sys.path.insert(0, root)


@functools.lru_cache(maxsize=1)
def _bundled_preferences():
    """The bundled workspace's ``preferences`` (``workspace/preferences.yaml``,
    compiled into ``workspace.json``), which both active ports put into their
    expression contexts from the bundle (Rust ``Workspace::load()``, Swift
    ``ws.data``); None when there is no bundle, as Rust's null."""
    import json
    import os
    path = os.path.join(os.path.dirname(__file__), "..", "workspace", "workspace.json")
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f).get("preferences")
    except (OSError, ValueError):
        return None


#: The nineteen Justification and Hyphenation dialog fields exposed under
#: ``active_document.paragraph_wrappers``, paired with the dialog whose
#: ``state:`` declares each field's default and the backing ``Tspan`` attribute.
#: Mirrors Rust ``paragraph_host::paragraph_dialog_values``.
_PARAGRAPH_WRAPPER_FIELDS: tuple[tuple[str, str, str], ...] = (
    ("word_spacing_min", "paragraph_justification", "jas_word_spacing_min"),
    ("word_spacing_desired", "paragraph_justification", "jas_word_spacing_desired"),
    ("word_spacing_max", "paragraph_justification", "jas_word_spacing_max"),
    ("letter_spacing_min", "paragraph_justification", "jas_letter_spacing_min"),
    ("letter_spacing_desired", "paragraph_justification", "jas_letter_spacing_desired"),
    ("letter_spacing_max", "paragraph_justification", "jas_letter_spacing_max"),
    ("glyph_scaling_min", "paragraph_justification", "jas_glyph_scaling_min"),
    ("glyph_scaling_desired", "paragraph_justification", "jas_glyph_scaling_desired"),
    ("glyph_scaling_max", "paragraph_justification", "jas_glyph_scaling_max"),
    ("auto_leading", "paragraph_justification", "jas_auto_leading"),
    ("single_word_justify", "paragraph_justification", "jas_single_word_justify"),
    ("hyphenate", "paragraph_hyphenation", "jas_hyphenate"),
    ("hyphenate_min_word", "paragraph_hyphenation", "jas_hyphenate_min_word"),
    ("hyphenate_min_before", "paragraph_hyphenation", "jas_hyphenate_min_before"),
    ("hyphenate_min_after", "paragraph_hyphenation", "jas_hyphenate_min_after"),
    ("hyphenate_limit", "paragraph_hyphenation", "jas_hyphenate_limit"),
    ("hyphenate_zone", "paragraph_hyphenation", "jas_hyphenate_zone"),
    ("hyphenate_bias", "paragraph_hyphenation", "jas_hyphenate_bias"),
    ("hyphenate_capitalized", "paragraph_hyphenation", "jas_hyphenate_capitalized"),
)


@functools.lru_cache(maxsize=1)
def _paragraph_dialog_defaults() -> dict[str, object]:
    """Read the nineteen Justification and Hyphenation dialog defaults once
    from each dialog's declared ``state:`` block (mirrors Rust
    ``paragraph_host::paragraph_dialog_values``)."""
    import os
    import yaml

    dialogs_dir = os.path.join(os.path.dirname(__file__), "..", "workspace", "dialogs")
    states: dict[str, dict] = {}
    for dialog_id in ("paragraph_justification", "paragraph_hyphenation"):
        path = os.path.join(dialogs_dir, f"{dialog_id}.yaml")
        try:
            with open(path, encoding="utf-8") as f:
                raw = yaml.safe_load(f) or {}
            entry = raw.get(dialog_id)
            states[dialog_id] = entry.get("state", {}) if isinstance(entry, dict) else {}
        except (OSError, ValueError):
            states[dialog_id] = {}
    defaults: dict[str, object] = {}
    for key, dialog_id, _attr in _PARAGRAPH_WRAPPER_FIELDS:
        spec = states.get(dialog_id, {}).get(key)
        defaults[key] = spec.get("default") if isinstance(spec, dict) else None
    return defaults


def _paragraph_value_same(a, b) -> bool:
    """Two dialog field values as one: numbers by value within 1e-9
    (``45`` is ``45.0``), booleans never equated to ints, the rest exact.
    Mirrors Rust ``paragraph_host::json_same``."""
    if isinstance(a, bool) or isinstance(b, bool):
        return isinstance(a, bool) and isinstance(b, bool) and a == b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return abs(float(a) - float(b)) < 1e-9
    return a == b


# The Layers tree's display label per element (Rust `tree_type_label`): the
# test-JSON `type`, and for a live element its `kind`.
_TREE_TYPE_LABELS = {
    "line": "Line", "rect": "Rectangle", "circle": "Circle", "ellipse": "Ellipse",
    "polyline": "Polyline", "polygon": "Polygon", "path": "Path", "text": "Text",
    "text_path": "Text Path", "group": "Group", "layer": "Layer",
}
_TREE_LIVE_LABELS = {
    "compound_shape": "Compound Shape", "reference": "Reference", "recorded": "Recorded",
    "generated": "Generated", "transformed": "Transformed",
}


def _tree_type_label(elem: dict) -> str:
    t = elem.get("type")
    if t == "ellipse" and elem.get("rx") == elem.get("ry"):
        return "Circle"
    if t == "live":
        return _TREE_LIVE_LABELS.get(elem.get("kind"), "Live")
    return _TREE_TYPE_LABELS.get(t, str(t))


def _element_tree(document: dict | None, selected: list) -> list[dict]:
    """`active_document.element_tree` (STATUS-jas item 38): the document's rows
    for the Layers panel's `tree_view`, topmost first (REVERSE z) and depth
    first, as both ports' trees walk it (Rust `tree_flatten_layers`, Swift
    `TreeViewContent.flatten`). A row is selected when its path is at or under
    a selected path. Collapse, panel selection, renaming, filters and isolation
    are the widget's own binds (`layers.yaml` `lp_tree`), not rows' fields.
    `ancestor_layer_color` (row 53(b)) is the colour of the nearest LAYER at or
    above the row, a layer row's own; '' when that layer has none, never a
    synthesised one. `name_or_type` (row 309c) is the name a label is read
    from: the element's own name, or its type label when it has none."""
    rows: list[dict] = []
    sel = [tuple(p) for p in selected]

    def walk(children, prefix, depth, layer_color):
        for i in reversed(range(len(children))):
            elem = children[i]
            if not isinstance(elem, dict):
                continue
            path = prefix + (i,)
            kids = elem.get("children")
            color = (elem.get("color") or "") if elem.get("type") == "layer" else layer_color
            name = elem.get("name") or ""
            type_label = _tree_type_label(elem)
            rows.append({
                "path": list(path), "depth": depth, "id": elem.get("id"),
                "name": name, "type": elem.get("type"),
                "type_label": type_label,
                # Row 309c: the name a label is read from, so a row template's
                # summary resolves on every row (the visible text marks an
                # unnamed element with <type_label>; this carries no brackets).
                "name_or_type": name or type_label,
                "visibility": elem.get("visibility", "preview"),
                "locked": bool(elem.get("locked", False)),
                "is_container": elem.get("type") in ("layer", "group"),
                "element_selected": any(path[:len(p)] == p for p in sel),
                "ancestor_layer_color": color,
            })
            if isinstance(kids, list):
                walk(kids, path, depth + 1, color)

    walk((document or {}).get("layers") or [], (), 0, "")
    return rows


# The types the Layers panel's filter offers (layers.yaml, lp_filter_button).
_LAYERS_FILTER_TYPES = frozenset((
    "layer", "group", "path", "rectangle", "circle", "ellipse",
    "polyline", "polygon", "text", "text_path", "line", "live"))


def layers_selection_showing(rows: list[dict], selection: list, query: str, checked: list) -> list:
    """Of the selected rows ``selection``, those that the Layers panel shows
    while ``query`` is in its search field and ``checked`` are the types checked
    in its filter: a row that matches both, and one that a matching row stands
    in. The panel's commands act on these alone (transcripts/LAYERS.md). ``rows``
    is ``active_document.element_tree``. Mirrors Rust
    ``layers_filter::selection_showing`` and Swift ``layersSelectionShowing``."""
    if not query and not checked:
        return list(selection)
    hidden = _LAYERS_FILTER_TYPES - set(checked) if checked else set()
    query, keep = query.lower(), set()
    for row in rows:
        token = {"rect": "rectangle"}.get(row["type"], row["type"])
        if row["type_label"] == "Circle":
            token = "circle"
        label = row["name"] or f"<{row['type_label']}>"
        if token not in hidden and query in label.lower():
            path = tuple(row["path"])
            keep.update(path[:i] for i in range(1, len(path) + 1))
    return [p for p in selection if _row_path(p) in keep]


def _outermost_rows(showing) -> list:
    """The rows in document order, without those inside another of them."""
    out = []
    for p in sorted((p for p in showing if _row_path(p) is not None), key=_row_path):
        last = _row_path(out[-1]) if out else None
        if last is None or _row_path(p)[:len(last)] != last:
            out.append(p)
    return out


def _row_path(p) -> tuple | None:
    """A Layers row's path in any of the forms the panel holds it in: a
    ``Value.path``, a ``__path__`` marker or a plain list."""
    from workspace_interpreter.expr_types import Value
    if isinstance(p, Value):
        return tuple(p.value) if p.type.name == "PATH" else None
    if isinstance(p, dict):
        p = p.get("__path__")
    return tuple(p) if isinstance(p, (list, tuple)) else None


def tree_visible_rows(rows: list[dict], collapsed: list, panel_selection: list,
                      renaming) -> list[dict]:
    """The Layers tree's ROWS TO DRAW (STATUS-jas item 38 step 1b, flask
    §591): `element_tree`'s rows resolved against the `tree_view` widget's
    binds, in the core, so a materializer draws them verbatim. A row under a
    collapsed CONTAINER is hidden; the container keeps its row. Each row gains
    `collapsed` (true only on a container), `panel_selected` and `renaming`
    (exact path matches). The binds are PATHS, as both ports key them; a leaf
    or a path no row has in `collapsed` is inert. Rows arrive depth first, so
    a parent is seen before its children."""
    folded = {tuple(p) for p in collapsed}
    psel = {tuple(p) for p in panel_selection}
    ren = tuple(renaming) if renaming is not None else None
    hidden_under: list[tuple] = []
    out: list[dict] = []
    for row in rows:
        path = tuple(row["path"])
        if any(path[:len(h)] == h for h in hidden_under):
            continue
        is_folded = bool(row["is_container"]) and path in folded
        if is_folded:
            hidden_under.append(path)
        out.append({**row, "collapsed": is_folded, "panel_selected": path in psel,
                    "renaming": path == ren})
    return out


def open_libraries_at_launch(slugs) -> list[dict]:
    """`state.brushes_open_libraries` at startup (state.yaml; STATUS-jas
    item 37): one open, expanded section per slug of
    `preferences.brushes.persistent_libraries`, in order, or the declared
    fallback when the list is empty. Shared fixture:
    `test_fixtures/preferences/open_libraries_at_launch.json`."""
    slugs = [s for s in (slugs or []) if isinstance(s, str)]
    return [{"id": s, "collapsed": False} for s in (slugs or ["default_brushes"])]


def _native_view(elem):
    """An element of the store's document as the YAML reads it, in the native
    form (``kind``, props under ``common``), from either form the store holds:
    the native one, or the op bridge's test JSON (``type``, common props
    flattened), which ``apply_op`` writes back after ANY op. A shallow copy for
    a bridged element; the element itself otherwise. STATUS-jas item 25."""
    if not isinstance(elem, dict) or "type" not in elem or "kind" in elem:
        return elem
    view = dict(elem)
    view["kind"] = _BRIDGED_KIND.get(elem["type"], elem["type"])
    view["common"] = {k: elem[k] for k in _BRIDGED_COMMON if k in elem}
    return view


def _native_tree(elem):
    """``_native_view`` applied to an element AND every descendant, so a path
    into the tree (``element_at``) reads native ``kind`` / ``common`` at any
    depth, not only at the top level (STATUS-jas row 75: a sublayer's Layer
    Options read ``common.locked`` as null). Copies; never mutates the store."""
    view = _native_view(elem)
    if isinstance(view, dict) and view.get("kind") == "Layer":
        view = {"print": True, **view}
    if isinstance(view, dict) and isinstance(view.get("children"), list):
        view = dict(view)
        view["children"] = [_native_tree(c) for c in view["children"]]
    return view


def _layer_facts(layers) -> dict:
    """The Layers menu's three toggle-all facts over the document's top-level
    layers (`runtime_contexts.yaml`): any layer not invisible, any layer in
    preview, any layer unlocked; all false with no layers. A layer is read in
    either form the store holds, through ``_native_view``. Mirrors Rust
    ``document_views::layer_facts`` and Swift ``layerFacts``."""
    vis, locked = [], []
    for elem in layers or ():
        elem = _native_view(elem)
        if not isinstance(elem, dict) or elem.get("kind") != "Layer":
            continue
        props = elem.get("common") or {}
        vis.append(props.get("visibility", "preview"))
        locked.append(bool(props.get("locked", False)))
    return {
        "any_layer_visible": any(v != "invisible" for v in vis),
        "any_layer_preview": any(v == "preview" for v in vis),
        "any_layer_unlocked": any(not l for l in locked),
    }


def _hidden_layers(kids, at: tuple[int, ...] = ()) -> list[tuple[int, ...]]:
    """``active_document.hidden_layers`` (runtime_contexts.yaml): the layers
    whose own eye is closed, in document order, without what stands in another
    of them. Mirrors Rust ``document_views::hidden_layers``."""
    out: list[tuple[int, ...]] = []
    for i, elem in enumerate(kids or ()):
        elem = _native_view(elem)
        kind = elem.get("kind") if isinstance(elem, dict) else None
        if kind == "Layer" and (elem.get("common") or {}).get("visibility") == "invisible":
            out.append((*at, i))
        elif kind in ("Layer", "Group"):
            out += _hidden_layers(elem.get("children"), (*at, i))
    return out


class StateStore:
    """Manages global state, panel-scoped state, and reactive subscriptions."""

    def __init__(self, defaults: dict | None = None, document: dict | None = None,
                 artboard_id_generator=None, preference_overrides: dict | None = None):
        self._state: dict = dict(defaults) if defaults else {}
        self._panels: dict[str, dict] = {}
        self._active_panel: str | None = None
        # File writes an effect asked for, in order, for the HOST to drain
        # (`brush.save_library`): the interpreter does no file I/O itself.
        self.pending_writes: list[dict] = []
        # The menu an effect asked the HOST to pop up (`open_menu`), by its
        # declared menu item id; the latest request wins.
        self.pending_menu: str | None = None
        # The window requests an effect asked the HOST to carry out
        # (`app.close_window`, `app.save_all_then_close`): the interpreter owns
        # no window and saves no file. Distinct on purpose: a save-all-then-close
        # never sets the bare close, so a host cannot close before saving.
        self.pending_close_window: bool = False
        self.pending_save_all_then_close: bool = False
        # What File > Revert returns to (`doc.revert`, STATUS-jas row 374): the
        # document OPENING the host's saved version gives, in test JSON. The
        # HOST holds the bytes and opens them (`hold_saved_document`, at an
        # open and at a save); the interpreter reads no file. None: the
        # document was never opened from or saved to a file.
        self.saved_document: dict | None = None
        # The writable per-document lists (`active_document.<key>`), keyed by
        # the names in DOCUMENT_LISTS. Not part of the document tree: the
        # apps keep them on their Model beside the document, as this does.
        self._document_lists: dict[str, list] = {k: [] for k in DOCUMENT_LISTS}
        # Tool-scoped state parallels _panels but is keyed by tool id.
        # YAML tool handlers read/write via $tool.<id>.<key>; the `set`
        # effect routes those targets here via the scope-routed set in
        # effects.py. Populated by YamlTool when a tool registers with
        # its declared state defaults.
        self._tools: dict[str, dict] = {}
        self._dialog: dict = {}
        self._dialog_id: str | None = None
        self._dialog_params: dict | None = None
        self._dialog_props: dict = {}  # {key: {"get": expr, "set": expr}}
        # Captured original values of state keys named in the open
        # dialog's preview_targets. Restored on close_dialog (via the
        # close_dialog effect) unless first cleared by the
        # clear_dialog_snapshot effect (used by OK actions).
        self._dialog_snapshot: dict | None = None
        # Action name fired by the post-run hook in run_effects when
        # the dialog mutates. Set by open_dialog from the dialog spec's
        # on_change field. Cleared on close_dialog. See SCALE_TOOL.md
        # §Preview.
        self._dialog_on_change: str | None = None
        # Set by every set_dialog write; consumed by the post-run hook
        # to decide whether to fire the dialog's on_change action.
        self._dialog_dirty: bool = False
        # A nested dialog (the Color Picker from Layer Options) is PUSHED
        # over its parent: each entry is a parent's whole dialog frame
        # (`_DIALOG_FRAME`), restored by close_dialog. `_dialog_result_to`
        # is the open dialog's own: the parent field its result lands in
        # when it closes with one (`close_dialog: {result: ...}`).
        self._dialog_stack: list[dict] = []
        self._dialog_result_to: str | None = None
        # Re-entrancy guard: True while the post-run hook is dispatching
        # the on_change action. Prevents the action's own set effects
        # from re-triggering the hook.
        self._dialog_firing_on_change: bool = False
        self._subscribers: list[tuple[set | None, Callable, bool]] = []
        self._panel_subscribers: dict[str, list[Callable]] = {}
        # Workspace-loaded reference data (swatch_libraries,
        # brush_libraries, etc.). Mirrors the JS-side `data`
        # namespace from store.mjs and the Rust StateStore.data
        # field. Mutated by the brush.* effect handlers; read by
        # the canvas brush registry sync. App startup typically
        # calls set_data() with the loaded workspace.
        self._data: dict = {}
        # Phase 3: optional document tree for doc.set / snapshot effects.
        # Shape: {"layers": [<element>, ...], "artboards": [<artboard>, ...],
        # "artboard_options": {...}}. Real apps use a native Model; tests
        # use plain dicts.
        self._document: dict | None = document
        # The ONE op-layer Model this document lives in across ops, as the
        # apps keep theirs (STATUS-jas item 34): built at the first op, so its
        # undo history, journal and paste run (which test JSON does not carry)
        # last as long as the store. ``_model_view`` is the dict as last
        # rendered from or synced into it; ``_held_model`` syncs any edit the
        # dict took since (a YAML write between ops) as one undoable step.
        self._model = None
        self._model_view: str | None = None
        self._align_key_previous = None
        # The tab's filename (`runtime_contexts.yaml`): minted when the store
        # gets a document, as Model mints one (`_fresh_filename`), and passed
        # to the Model `_held_model()` builds so `_active_document_view()` can
        # publish `filename` and `has_filename` without forcing Model creation.
        self._filename: str | None = None
        if self._document is not None:
            _op_layer_on_path()
            from document.model import _fresh_filename
            self._filename = _fresh_filename()
        # The user's preference OVERRIDES (dotted key -> value) over the
        # bundle's defaults (STATUS-jas item 37); the apps persist theirs in
        # their AppConfig record.
        self._preference_overrides: dict[str, object] = dict(preference_overrides or {})
        # Launch state read from the preferences (state.yaml): the persisted
        # overrides above are what a launch reads.
        if "brushes_open_libraries" in self._state:
            prefs = self.preferences() or {}
            self._state["brushes_open_libraries"] = open_libraries_at_launch(
                (prefs.get("brushes") or {}).get("persistent_libraries"))
        # What a `doc.copy_selection_to_clipboard` copied: the selected paths
        # IN SELECTION ORDER, or None until a copy of a non-empty selection.
        # The reference names WHAT is copied; the BYTES are the apps' (see
        # copy_selection_to_clipboard), as the engine names its payload and
        # leaves the system clipboard to the shell.
        self.copied_paths: list[tuple[int, ...]] | None = None
        # Random-like rng (has .choices()) used for artboard id generation.
        # ensure_artboards_invariant expects a zero-arg callable, so wrap.
        self._artboard_id_rng = artboard_id_generator
        if self._document is not None:
            self._store_shape(self._document)
        self._snapshots: list[dict] = []

    # ── Global state ─────────────────────────────────────────

    def get(self, key: str):
        return self._state.get(key)

    def set(self, key: str, value):
        old = self._state.get(key)
        same = old is value or old == value
        if not same:
            self._state[key] = value
        self._notify(key, value, same)

    def adopt(self, values: dict) -> None:
        """Write globals and tell no subscriber: values that a write already
        being told of brought with it, so telling would run it again."""
        self._state.update(values)

    def get_all(self) -> dict:
        return dict(self._state)

    def seed_globals_from(self, other: "StateStore", allowlist) -> None:
        """Copy an ALLOWLIST of global ``state.*`` keys from ``other`` into
        this store's global namespace, silently (no ``_notify``).

        This is the per-app side of the app-state -> tool-store bridge
        (BLOB_BRUSH_TOOL.md / TESTING_STRATEGY.md): a YAML tool owns a
        self-contained store whose global ``state.*`` namespace is empty,
        so its commit-effects that read ``state.fill_color`` /
        ``state.blob_brush_*`` would resolve to null (the blob brush
        commits ``fill=None`` -> hollow). Before each event dispatch the
        live app's unified store is bridged in here.

        An ALLOWLIST (not a denylist): keys a tool's own handlers WRITE to
        the global namespace (e.g. ``transform_reference_point``,
        ``eyedropper_cache``) are deliberately absent so the bridge can
        never clobber a mid-gesture handler write. The set must stay
        identical across all four apps for cross-language equivalence.

        A ``None`` source value is SKIPPED rather than copied, so a
        white ``#ffffff`` fill default already sitting in this store is
        left standing — mirroring the Rust ``live_fill_stroke_strings``
        returning ``None`` ("leave the existing value; the workspace
        ``#ffffff`` default then stands"). Genuine "no fill" is the
        empty-string hex ``""`` (a uniform selection with fill cleared),
        which DOES copy through. Writes ``self._state`` directly, never
        ``self._tools``, so it lands in the global namespace the
        commit-effects read as ``state.<key>``."""
        for key in allowlist:
            value = other._state.get(key)
            if value is None:
                continue
            self._state[key] = value

    # ── Data namespace ───────────────────────────────────────

    def set_data(self, data: dict) -> None:
        """Replace the data namespace. App startup calls this with the
        loaded workspace so data.brush_libraries etc. resolve in YAML
        expressions."""
        self._data = dict(data) if data else {}

    def get_data(self) -> dict:
        return self._data

    def get_data_path(self, raw_path: str):
        """Read a value at a dotted "data.x.y" or "x.y" path. Returns
        None on any missing intermediate."""
        path = raw_path[5:] if raw_path.startswith("data.") else raw_path
        if not path:
            return self._data
        cur = self._data
        for seg in path.split("."):
            if not isinstance(cur, dict) or seg not in cur:
                return None
            cur = cur[seg]
        return cur

    def set_data_path(self, raw_path: str, value) -> None:
        """Write at a dotted path inside the data namespace.
        Intermediate dicts are created on demand."""
        path = raw_path[5:] if raw_path.startswith("data.") else raw_path
        if not path:
            if isinstance(value, dict):
                self._data = dict(value)
            return
        segs = path.split(".")
        cur = self._data
        for seg in segs[:-1]:
            if not isinstance(cur.get(seg), dict):
                cur[seg] = {}
            cur = cur[seg]
        cur[segs[-1]] = value

    # ── Panel state ──────────────────────────────────────────

    # Every panel id crossing this boundary is canonicalised by
    # ``panel_content_id`` — see its docstring for why the rule lives HERE.

    def init_panel(self, panel_id: str, defaults: dict):
        """Initialize a panel's state scope with defaults."""
        self._panels[panel_content_id(panel_id)] = dict(defaults)

    def get_panel(self, panel_id: str, key: str):
        scope = self._panels.get(panel_content_id(panel_id))
        if scope is None:
            return None
        return scope.get(key)

    def set_panel(self, panel_id: str, key: str, value):
        panel_id = panel_content_id(panel_id)
        scope = self._panels.get(panel_id)
        if scope is None:
            return
        old = scope.get(key)
        if old is value or old == value:
            return
        scope[key] = value
        self._notify_panel(panel_id, key, value)

    def get_panel_state(self, panel_id: str) -> dict:
        return dict(self._panels.get(panel_content_id(panel_id), {}))

    def set_active_panel(self, panel_id: str | None):
        self._active_panel = panel_content_id(panel_id) if panel_id is not None else None

    def get_active_panel_id(self) -> str | None:
        return self._active_panel

    def get_active_panel_state(self) -> dict:
        if self._active_panel is None:
            return {}
        return dict(self._panels.get(self._active_panel, {}))

    def destroy_panel(self, panel_id: str):
        panel_id = panel_content_id(panel_id)
        self._panels.pop(panel_id, None)
        self._panel_subscribers.pop(panel_id, None)
        if self._active_panel == panel_id:
            self._active_panel = None

    # ── Tool state ─────────────────────────────────────────────

    def init_tool(self, tool_id: str, defaults: dict):
        """Seed a tool's state with its declared defaults. Called by
        YamlTool when the tool is constructed or reactivated."""
        self._tools[tool_id] = dict(defaults)

    def has_tool(self, tool_id: str) -> bool:
        return tool_id in self._tools

    def get_tool(self, tool_id: str, key: str):
        scope = self._tools.get(tool_id)
        if scope is None:
            return None
        return scope.get(key)

    def set_tool(self, tool_id: str, key: str, value):
        """Write into a tool's scope. Auto-creates the namespace on
        first write — matches Rust/Swift set_tool behavior so callers
        that didn't explicitly init_tool still work."""
        scope = self._tools.get(tool_id)
        if scope is None:
            scope = {}
            self._tools[tool_id] = scope
        scope[key] = value

    def get_tool_state(self, tool_id: str) -> dict:
        return dict(self._tools.get(tool_id, {}))

    def destroy_tool(self, tool_id: str):
        self._tools.pop(tool_id, None)

    def get_tool_scopes(self) -> dict:
        """Return the whole tool scope (for tests / inspection)."""
        return {tid: dict(scope) for tid, scope in self._tools.items()}

    # ── Dialog state ───────────────────────────────────────────

    def init_dialog(self, dialog_id: str, defaults: dict,
                    params: dict | None = None,
                    props: dict | None = None):
        """Initialize dialog-local state. Replaces any previous dialog.

        Args:
            defaults: Initial stored values for plain variables.
            params: Parameters passed when opening the dialog.
            props: Property definitions {key: {"get": expr, "set": expr}}.
                   Variables with "get" are computed on read from sibling state.
                   Variables with "set" run a lambda on write to update targets.
        """
        self._dialog_id = dialog_id
        self._dialog = dict(defaults)
        self._dialog_params = dict(params) if params else None
        self._dialog_props = dict(props) if props else {}

    def _dialog_panel_scope(self) -> dict:
        """``panel`` as a dialog's computed fields read it: the active panel's
        values over the Artboards panel's, for the reference point of Artboard
        Options counts whichever panel is active (DIALOGS.md)."""
        return {**self._panels.get("artboards_panel_content", {}),
                **self._panels.get(self._active_panel or "", {})}

    def get_dialog(self, key: str):
        if self._dialog_id is None:
            return None
        prop = self._dialog_props.get(key)
        if prop and "get" in prop:
            from workspace_interpreter.expr import evaluate
            # Build local scope: all sibling state vars by bare name,
            # plus panel + state + active_document + param for
            # cross-scope reads (used by ARTBOARDS reference-point
            # transforms that depend on panel.reference_point).
            local = dict(self._dialog)
            local["panel"] = self._dialog_panel_scope()
            local["state"] = dict(self._state)
            local["active_document"] = self._active_document_view()
            if self._dialog_params is not None:
                local["param"] = dict(self._dialog_params)
            result = evaluate(prop["get"], local)
            return result.value
        return self._dialog.get(key)

    def set_dialog(self, key: str, value):
        if self._dialog_id is None:
            return
        self._dialog_dirty = True
        prop = self._dialog_props.get(key)
        if prop and "set" in prop:
            from workspace_interpreter.expr import evaluate
            from workspace_interpreter.expr_types import Value, ValueType
            # Parse the setter as a lambda and apply with the value.
            # Expose the same cross-scope bindings as the getter so
            # the setter's body can reference panel.* / state.* etc.
            local = dict(self._dialog)
            local["panel"] = self._dialog_panel_scope()
            local["state"] = dict(self._state)
            local["active_document"] = self._active_document_view()
            if self._dialog_params is not None:
                local["param"] = dict(self._dialog_params)
            # Store callback: assignments in the setter write to
            # dialog state. Notify subscribers so widgets bound to
            # the mutated key (e.g. preview swatch reading
            # dialog.color, channel value boxes reading dialog.h)
            # repaint when the setter rebuilds the canonical color
            # from a sibling channel write. Without the notify the
            # color picker's R/G/B/H/S/B inputs would each only
            # update the value they were typed into, leaving every
            # other widget stale (CLR-210/213 Python).
            def store_cb(target, val):
                self._dialog[target] = val.value
                self._notify(f"dialog.{target}", val.value)
            local["__store_cb__"] = store_cb
            # Evaluate the setter lambda
            setter_val = evaluate(prop["set"], local)
            if setter_val.type == ValueType.CLOSURE:
                params, body, captured = setter_val.value
                if len(params) == 1:
                    from workspace_interpreter.expr_eval import eval_node
                    call_ctx = dict(captured)
                    call_ctx.update(local)
                    call_ctx[params[0]] = value
                    eval_node(body, call_ctx)
            return
        if prop and "get" in prop and "set" not in prop:
            return  # read-only — ignore writes
        self._dialog[key] = value
        # Notify global subscribers so reactive bindings tied to
        # ``dialog.X`` re-evaluate. Without this a select that flips
        # ``dialog.artboard_range_mode`` doesn't enable the range
        # text_input whose ``bind.disabled`` references the same
        # field — _apply_bindings only subscribes to the global
        # _subscribers list, and set_dialog used to mutate silently.
        self._notify(f"dialog.{key}", value)

    def get_dialog_state(self) -> dict:
        return dict(self._dialog)

    def get_dialog_id(self) -> str | None:
        return self._dialog_id

    def get_dialog_params(self) -> dict | None:
        return self._dialog_params

    _DIALOG_FRAME = ("_dialog_id", "_dialog", "_dialog_params", "_dialog_props",
                     "_dialog_on_change", "_dialog_dirty", "_dialog_snapshot",
                     "_dialog_result_to")

    def push_dialog(self, result_to: str | None = None):
        """Keep the open dialog under the next one. The next init_dialog
        opens the child over it, and close_dialog returns to it intact. The
        child starts with no preview snapshot, and `result_to` names the
        parent's field that the child's result is written to."""
        self._dialog_stack.append({k: getattr(self, k) for k in self._DIALOG_FRAME})
        self._dialog_snapshot = None
        self._dialog_result_to = result_to

    def get_dialog_result_to(self) -> str | None:
        return self._dialog_result_to

    def dialog_depth(self) -> int:
        """How many dialogs are open: 0, 1, or more when nested."""
        return (self._dialog_id is not None) + len(self._dialog_stack)

    def close_dialog(self):
        if self._dialog_stack:
            for k, v in self._dialog_stack.pop().items():
                setattr(self, k, v)
            return
        self._dialog_result_to = None
        self._dialog_id = None
        self._dialog = {}
        self._dialog_params = None
        self._dialog_props = {}
        self._dialog_on_change = None
        self._dialog_dirty = False
        # _dialog_firing_on_change is intentionally NOT cleared here —
        # close_dialog can be invoked from inside an on_change-fired
        # chain, and the guard must remain set until run_effects
        # unwinds.
        # Notify global subscribers so YamlDialogView can call
        # self.accept() / self.reject() — the inline OK button's
        # close_dialog effect doesn't go through the action
        # dispatch path that would close the widget directly.
        self._notify("dialog._closed", None)

    # ── Dialog on_change hook (Phase 1.7b) ─────────────────────

    def set_dialog_on_change(self, action: str | None) -> None:
        self._dialog_on_change = action

    def get_dialog_on_change(self) -> str | None:
        return self._dialog_on_change

    def take_dialog_dirty(self) -> bool:
        """Take the dirty flag, leaving it False. Used by the post-run
        hook in run_effects to decide whether to fire on_change."""
        was = self._dialog_dirty
        self._dialog_dirty = False
        return was

    def is_firing_on_change(self) -> bool:
        return self._dialog_firing_on_change

    def set_firing_on_change(self, firing: bool) -> None:
        self._dialog_firing_on_change = firing

    # ── Dialog preview snapshot/restore (Phase 0) ──────────────

    def capture_dialog_snapshot(self, targets: dict):
        """Capture the current value of every state key referenced by
        a dialog's preview_targets. Phase 0 supports only top-level
        state keys (no dots in the path); deep paths are silently
        skipped and will land alongside their first real consumer in
        Phase 8/9. `targets` maps dialog_state_key -> state_key."""
        snap = {}
        for state_key in targets.values():
            if "." not in state_key:
                snap[state_key] = self._state.get(state_key)
        self._dialog_snapshot = snap

    def get_dialog_snapshot(self) -> dict | None:
        return self._dialog_snapshot

    def clear_dialog_snapshot(self):
        self._dialog_snapshot = None

    def has_dialog_snapshot(self) -> bool:
        return self._dialog_snapshot is not None

    # ── List operations ──────────────────────────────────────

    def document_list_push(self, key: str, value, unique: bool = False,
                           max_length: int | None = None) -> bool:
        """Push a value to the front of the per-document list ``key`` (one of
        DOCUMENT_LISTS), with ``list_push``'s semantics. Returns False, writing
        nothing, for any other key."""
        if key not in self._document_lists:
            return False
        if key == "recent_colors":
            value = canonical_hex(value)
        lst = [v for v in self._document_lists[key] if not (unique and v == value)]
        lst.insert(0, value)
        if max_length is not None:
            lst = lst[:max_length]
        self._document_lists[key] = lst
        return True

    def list_push(self, panel_id: str, key: str, value,
                  unique: bool = False, max_length: int | None = None):
        """Push a value to the front of a list in panel state."""
        panel_id = panel_content_id(panel_id)
        scope = self._panels.get(panel_id)
        if scope is None:
            return
        lst = scope.get(key)
        if not isinstance(lst, list):
            lst = []
        lst = list(lst)  # copy
        if unique and value in lst:
            lst.remove(value)
        lst.insert(0, value)
        if max_length is not None and len(lst) > max_length:
            lst = lst[:max_length]
        scope[key] = lst
        self._notify_panel(panel_id, key, lst)

    def list_toggle(self, panel_id: str, key: str, value, *,
                    key_field: str | None = None, insert: dict | None = None,
                    flip: str | None = None):
        """Add `value` to a panel-state list, or remove it if already present.

        The membership primitive a CHECKBOX SET needs, and the one the effect
        vocabulary was missing. `list_push` prepends (with an optional `unique`
        that moves an existing entry to the front) -- it models a
        most-recently-used list, not a set, and cannot express "unchecked".

        Added for the Layers type filter (council Q3.2, 2026-07-30), whose
        `toggle_layers_type_filter` had carried a bare `- log:` stub since it
        was written: no effect in the vocabulary could say what it meant, so
        BOTH active ports reached around the declared action and mutated their
        own native state instead.

        Appends rather than prepends: this is a set, and stable order keeps the
        panel-state goldens from churning on every click.
        """
        panel_id = panel_content_id(panel_id)
        scope = self._panels.get(panel_id)
        if scope is None:
            return
        lst = scope.get(key)
        if not isinstance(lst, list):
            lst = []
        lst = list(lst)  # copy
        if key_field:
            # Keyed membership over a list of objects: the first item whose
            # `key_field` equals `value` is removed, else `{key_field: value}`
            # is appended beside `insert` (a YAML literal; the key wins).
            hit = next((i for i, it in enumerate(lst)
                        if isinstance(it, dict) and it.get(key_field) == value), None)
            if flip:
                # The entry stays and one of its fields is turned over: true
                # becomes false, anything else true. No entry, no change.
                if hit is not None:
                    lst[hit] = {**lst[hit], flip: lst[hit].get(flip) is not True}
            elif hit is not None:
                del lst[hit]
            else:
                item = dict(insert) if isinstance(insert, dict) else {}
                item[key_field] = value
                lst.append(item)
        elif value in lst:
            lst.remove(value)
        else:
            lst.append(value)
        scope[key] = lst
        self._notify_panel(panel_id, key, lst)

    # ── Subscriptions ────────────────────────────────────────

    def subscribe(self, keys: list[str] | None, callback: Callable,
                  every_write: bool = False):
        """Subscribe to global state changes.

        If keys is None, callback fires for any key change.
        callback receives (key, new_value). With ``every_write`` it hears a
        write of the value already held too: a control that shows the
        SELECTION's value can be given the one its global holds.
        """
        key_set = set(keys) if keys is not None else None
        self._subscribers.append((key_set, callback, every_write))

    def subscribe_panel(self, panel_id: str, callback: Callable):
        """Subscribe to panel state changes. callback receives (key, new_value)."""
        self._panel_subscribers.setdefault(panel_content_id(panel_id), []).append(callback)

    def _notify(self, key: str, value, same: bool = False):
        for key_set, callback, every_write in self._subscribers:
            if (key_set is None or key in key_set) and (every_write or not same):
                callback(key, value)

    def _notify_panel(self, panel_id: str, key: str, value):
        for callback in self._panel_subscribers.get(panel_id, []):
            callback(key, value)

    # ── Document (Phase 3) ───────────────────────────────────

    def preferences(self):
        """The bundle's preferences with the user's overrides applied (a copy:
        the bundle is never written)."""
        base = _bundled_preferences()
        if base is None or not self._preference_overrides:
            return base
        prefs = copy.deepcopy(base)
        for key, value in self._preference_overrides.items():
            node = prefs
            *parents, leaf = key.split(".")
            for p in parents:
                node = node.setdefault(p, {})
            node[leaf] = copy.deepcopy(value)
        return prefs

    def toggle_preference_member(self, key: str, value) -> bool:
        """Add ``value`` to the LIST preference at ``key`` when absent, remove
        it when present, as an override; an override equal to the bundle's
        default is dropped. Refuses (False) a key the bundle does not declare
        as a list."""
        node = _bundled_preferences()
        for p in key.split("."):
            node = node.get(p) if isinstance(node, dict) else None
        if not isinstance(node, list):
            return False
        current = self.preferences()
        for p in key.split("."):
            current = current[p]
        new = [v for v in current if v != value] if value in current else current + [value]
        if new == node:
            self._preference_overrides.pop(key, None)
        else:
            self._preference_overrides[key] = new
        return True

    def document(self) -> dict | None:
        """Return the live document tree, or None."""
        return self._document

    def snapshot(self) -> None:
        """Deep-copy the current document into the snapshots stack.
        No-op when there is no document."""
        if self._document is not None:
            self._snapshots.append(copy.deepcopy(self._document))
            self.apply_op({"op": "snapshot"})

    def snapshots(self) -> list[dict]:
        """Return the snapshots list (for tests / inspection)."""
        return self._snapshots

    def get_element(self, path: tuple[int, ...]) -> dict | None:
        """Resolve a path tuple to an element dict. None if invalid."""
        if self._document is None:
            return None
        layers = self._document.get("layers")
        if not isinstance(layers, list):
            return None
        if len(path) == 0:
            # Root path refers to the document itself
            return self._document
        if path[0] < 0 or path[0] >= len(layers):
            return None
        elem = layers[path[0]]
        for idx in path[1:]:
            children = elem.get("children") if isinstance(elem, dict) else None
            if not isinstance(children, list) or idx < 0 or idx >= len(children):
                return None
            elem = children[idx]
        return elem

    def clone_element_at(self, path: tuple[int, ...]):
        """Deep-copy the element at path. Returns the clone, or None. A copy
        is born without ids, in all it holds and its masks: its original stays,
        and no id stands twice."""
        elem = self.get_element(path)
        if elem is None:
            return None
        clone = copy.deepcopy(elem)

        def clear(e):
            if not isinstance(e, dict):
                return
            if e.get("id") is not None:
                e["id"] = None
            for part in (*(e.get("children") or ()), *(e.get("operands") or ()), e.get("child"),
                         (e.get("mask") or {}).get("subtree")):
                clear(part)

        clear(clone)
        return clone

    def insert_after(self, path: tuple[int, ...], element) -> bool:
        """Insert element at index path[-1]+1 under the parent of path, by the
        op layer's ``insert_after`` (item 34: one law, not a dict copy of it).
        True when the document changed."""
        if self._document is None or len(path) == 0:
            return False
        return self._op_changed({"op": "insert_after", "path": list(path),
                                 "element": self._as_element(element)})

    def insert_at(self, parent_path: tuple[int, ...], index: int, element) -> bool:
        """Insert element at parent_path[index], by the op layer's
        ``insert_at``. True when the document changed."""
        if self._document is None:
            return False
        return self._op_changed({"op": "insert_at", "parent_path": list(parent_path),
                                 "index": index, "element": self._as_element(element)})

    def _as_element(self, element):
        """An element the store holds (test JSON) as the op layer's Element,
        which its insert ops take verbatim; None when it does not parse."""
        self._held_model()
        from geometry.test_json import parse_element_json
        try:
            return parse_element_json(element)
        except Exception:
            return None

    def _op_changed(self, op: dict) -> bool:
        """Apply ``op`` and answer whether the document changed (``apply_op``
        replaces the dict only then)."""
        before = self._document
        self.apply_op(op)
        return self._document is not before

    def make_instance(self, offset: float) -> None:
        """Object > Make Instance on the store's document: the two ops
        ``document.controller.make_instance_ops`` mints (an offset by-id
        reference to the one selected element), applied in order through the
        op layer, across the same test-JSON bridge as :meth:`apply_op`.
        Nothing changes unless exactly one whole element is selected."""
        if self._document is None:
            return
        import json
        from document.controller import make_instance_ops
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        ops = make_instance_ops(doc, offset)
        if ops is None:
            return
        for op in ops:
            self.apply_op(op)

    def place_instance(self, master_id, offset: float) -> None:
        """The Symbols panel's Place Instance on the store's document: the op
        ``document.controller.place_instance_ops`` mints, then the move by
        ``offset``, applied through the op layer (as :meth:`make_instance`).
        Nothing without a master or into a locked active layer."""
        if self._document is None:
            return
        import json
        from document.controller import place_instance_ops
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        if doc.layers and doc.layers[min(doc.selected_layer, len(doc.layers) - 1)].locked:
            return
        ops = place_instance_ops(doc, master_id if isinstance(master_id, str) else None)
        if not ops:
            return
        for op in ops:
            self.apply_op(op)
        # The move is for the reference alone, where the placing selected it.
        doc = self._held_model().document
        placed = [doc.get_element_opt(es.path) for es in doc.selection]
        if len(placed) == 1 and getattr(placed[0], "id", None) == ops[0]["ref_id"]:
            self.apply_op({"op": "move_selection", "dx": offset, "dy": offset})

    def place_concept_instance(self, concept_id) -> None:
        """The Concepts panel's Place Instance on the store's document: the op
        ``document.controller.place_concept_instance_ops`` mints, its defaults
        read from the bundled workspace's concept registry (as Rust's
        ``Workspace::load`` and Swift's ``WorkspaceData.load``). Nothing
        without a concept the registry declares."""
        if self._document is None or not isinstance(concept_id, str):
            return
        import json
        import os
        from document.controller import place_concept_instance_ops
        from geometry.test_json import test_json_to_document
        from workspace_interpreter.loader import concept, load_workspace
        ws = load_workspace(os.path.join(os.path.dirname(os.path.dirname(
            os.path.abspath(__file__))), "workspace"))
        doc = test_json_to_document(json.dumps(self._document))
        for op in place_concept_instance_ops(doc, concept_id, concept(ws, concept_id)) or []:
            self.apply_op(op)

    def promote_to_gradient(self, fill_on_top: bool) -> None:
        """The fill/stroke widget's Gradient button on the store's document:
        the op ``document.controller.promote_to_gradient_ops`` builds, applied
        through the op layer. Nothing when no selected member is left without
        a gradient on the active attribute."""
        if self._document is None:
            return
        import json
        from document.controller import promote_to_gradient_ops
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        for op in promote_to_gradient_ops(doc, fill_on_top):
            self.apply_op(op)

    def demote_to_solid(self, fill_on_top: bool) -> None:
        """The fill/stroke widget's Color button on the store's document: the
        op ``document.controller.demote_to_solid_ops`` builds, applied through
        the op layer. Nothing when no selected member holds a gradient on the
        active attribute."""
        if self._document is None:
            return
        import json
        from document.controller import demote_to_solid_ops
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        for op in demote_to_solid_ops(doc, fill_on_top):
            self.apply_op(op)

    def promote_to_concept(self) -> None:
        """Object > Promote to Concept on the store's document: the op
        ``document.controller.promote_to_concept_ops`` builds against the
        bundled workspace's concept registry, applied through the op layer.
        Nothing unless a fitter matches the one selected shape."""
        if self._document is None:
            return
        import json
        import os
        from document.controller import promote_to_concept_ops
        from geometry.test_json import test_json_to_document
        from workspace_interpreter.loader import concepts, load_workspace
        ws = load_workspace(os.path.join(os.path.dirname(os.path.dirname(
            os.path.abspath(__file__))), "workspace"))
        doc = test_json_to_document(json.dumps(self._document))
        for op in promote_to_concept_ops(doc, concepts(ws)) or []:
            self.apply_op(op)
    def new_symbol(self):
        """Make Symbol on the store's document: the op
        ``document.controller.new_symbol_ops`` mints, applied through the op
        layer; returns the master it made (read after the op), or None."""
        if self._document is None:
            return None
        import json
        from document.controller import new_symbol_ops, new_symbol_master
        from geometry.test_json import test_json_to_document
        ops = new_symbol_ops(test_json_to_document(json.dumps(self._document)))
        if not ops:
            return None
        for op in ops:
            self.apply_op(op)
        return new_symbol_master(test_json_to_document(json.dumps(self._document)), ops[0]["path"])

    def _run_symbol_ops(self, build) -> list[dict]:
        """The ops ``build`` makes of the store's document, applied through the
        op layer (none without a document)."""
        if self._document is None:
            return []
        import json
        from geometry.test_json import test_json_to_document
        ops = build(test_json_to_document(json.dumps(self._document))) or []
        for op in ops:
            self.apply_op(op)
        return ops

    def duplicate_symbol(self, master) -> str | None:
        """Duplicate Symbol (``document.controller.duplicate_symbol_ops``): the
        copy's id, or None when ``master`` names no master."""
        def build(doc):
            from document.controller import duplicate_symbol_ops
            return duplicate_symbol_ops(doc, master)
        ops = self._run_symbol_ops(build)
        return ops[0]["new_id"] if ops else None

    def redefine_symbol(self, master) -> None:
        """Redefine Symbol (``document.controller.redefine_symbol_ops``).
        Nothing unless the selected element can become ``master``."""
        def build(doc):
            from document.controller import redefine_symbol_ops
            from workspace_interpreter.effects import _box_in_parent, _resolved_geometric_bounds

            def bounds(elem):
                own = _resolved_geometric_bounds(elem, doc, [None])
                return None if own is None else _box_in_parent(elem, own)
            return redefine_symbol_ops(doc, master, bounds)
        self._run_symbol_ops(build)

    def detach_instances(self) -> None:
        """Detach Instance (``document.controller.detach_instances_ops``)."""
        def build(doc):
            from document.controller import detach_instances_ops
            return detach_instances_ops(doc)
        self._run_symbol_ops(build)

    def delete_symbol(self, master) -> None:
        """Delete Symbol on the store's document: the op
        ``document.controller.delete_symbol_ops`` builds, applied through the
        op layer. Nothing unless ``master`` names a master."""
        if self._document is None:
            return
        import json
        from document.controller import delete_symbol_ops
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        for op in delete_symbol_ops(doc, master) or []:
            self.apply_op(op)

    def apply_concept_operation(self, op_id) -> None:
        """A Concepts-panel operation button on the store's document: the op
        ``document.controller.apply_concept_operation_ops`` builds for the one
        selected generated instance against its concept in the bundled
        workspace, applied through the op layer. Nothing unless it builds one."""
        if self._document is None:
            return
        import json
        import os
        from document.controller import apply_concept_operation_ops
        from geometry.element import GeneratedElem
        from geometry.test_json import test_json_to_document
        from workspace_interpreter.loader import concept, load_workspace
        doc = test_json_to_document(json.dumps(self._document))
        if len(doc.selection) != 1:
            return
        try:
            elem = doc.get_element(next(iter(doc.selection)).path)
        except (ValueError, IndexError, KeyError):
            return
        if not isinstance(elem, GeneratedElem):
            return
        ws = load_workspace(os.path.join(os.path.dirname(os.path.dirname(
            os.path.abspath(__file__))), "workspace"))
        for op in apply_concept_operation_ops(doc, op_id, concept(ws, elem.concept_id)) or []:
            self.apply_op(op)

    def set_concept_param(self, name, value) -> None:
        """A Concepts-panel parameter field's commit on the store's document:
        the op ``document.controller.set_concept_param_ops`` builds, applied
        through the op layer. Nothing unless it builds one."""
        if self._document is None:
            return
        import json
        from document.controller import set_concept_param_ops
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        for op in set_concept_param_ops(doc, name, value) or []:
            self.apply_op(op)

    def apply_op(self, op: dict) -> None:
        """Apply one journaled op (``{"op": <name>, ...}``) to the document.

        The op layer is ``document.op_apply`` (beside the frozen Python app,
        the same import root ``effects.py`` uses for ``geometry.element``), so
        the reference's meaning of an op IS that layer's. It runs on the
        store's ONE held Model (``_held_model``), so ``undo``/``redo`` walk the
        store's history and the paste run lasts; the dict is re-rendered from
        it through canonical test JSON. For the five keys the writer omits at
        their default (``artboard_options``, ``artboards``, ``document_setup``,
        ``print_preferences``, ``symbols``), absence from the new JSON means
        the model holds that default, so the writer's own rendering of the
        default is carried rather than the pre-op value; keys the writer never
        emits are carried across untouched. An op name the layer does not know
        changes nothing. The layer keeps a transaction open between ops (a
        ``snapshot`` op commits it and opens the next), so ops with no snapshot
        between them are one undo step.
        """
        if self._document is None:
            return
        model = self._held_model()
        from document.op_apply import op_apply
        doc = model.document
        op_apply(model, op)
        if model.document is doc:
            return
        self._render_held_document(model)

    def _render_held_document(self, model) -> None:
        """Re-render ``self._document`` from ``model.document`` through
        canonical test JSON, carrying the writer's own default for the five
        omitted keys and keeping non-bridged keys untouched."""
        import json
        from geometry.test_json import document_to_test_json
        new = json.loads(document_to_test_json(model.document))
        for k, v in self._document.items():
            if k not in new:
                if k in _TEST_JSON_DEFAULT_OMITTED_KEYS:
                    new[k] = _test_json_omitted_default(k)
                else:
                    new[k] = v
        self._document = new
        self._model_view = json.dumps(new, sort_keys=True)

    def document_preview(self, act: str) -> None:
        """Out-of-band document preview snapshot on the held Model for
        transform dialogs (Scale / Rotate / Shear Options). Mirrors Rust's
        ``doc.preview.{capture,restore,clear}`` and ``close_dialog_in``."""
        if self._document is None:
            return
        if act == "capture":
            self._held_model().capture_preview_snapshot()
            return
        if self._model is None or not self._model.has_preview_snapshot:
            return
        if act == "clear":
            self._model.clear_preview_snapshot()
            return
        model = self._held_model()
        if act == "restore":
            before = model.document
            model.restore_preview_snapshot()
            if model.document is not before:
                self._render_held_document(model)
        elif act == "cancel":
            before = model.document
            model.restore_preview_snapshot()
            model.clear_preview_snapshot()
            if model.document is not before:
                self._render_held_document(model)

    def preview_paragraph_dialog(self, dialog_id) -> None:
        """What OK in the open Justification or Hyphenation dialog would write
        on every selected paragraph wrapper, on the document without an undo
        step: a blank field leaves the wrapper's own value, a field at its
        default is left out. Mirrors Rust ``paragraph_host::preview_dialog``."""
        if self._document is None or self.get_dialog_id() is None \
                or all(dialog != dialog_id for _, dialog, _ in _PARAGRAPH_WRAPPER_FIELDS):
            return
        from dataclasses import replace
        model = self._held_model()
        from geometry.element import Text, TextPath
        from workspace_interpreter.paragraph_law import ensure_paragraph_wrapper
        defaults = _paragraph_dialog_defaults()
        updates = {}
        for key, dialog, attr in _PARAGRAPH_WRAPPER_FIELDS:
            value = self.get_dialog(key)
            if dialog == dialog_id and value is not None:
                updates[attr] = None if _paragraph_value_same(value, defaults[key]) else value
        doc = model.document
        for es in doc.selection:
            elem = doc.get_element_opt(es.path)
            if not isinstance(elem, (Text, TextPath)):
                continue
            tspans = list(elem.tspans)
            for i in ensure_paragraph_wrapper(tspans):
                tspans[i] = replace(tspans[i], **updates)
            doc = doc.replace_element(es.path, replace(elem, tspans=tuple(tspans)))
        model.set_document_unbracketed(doc)
        self._render_held_document(model)

    def transform_reference_point(self, value) -> tuple[float, float]:
        """Resolve the transform pivot (``state.transform_reference_point`` or
        selection union centre) on the held Model's document."""
        from workspace_interpreter.transform_law import reference_point
        doc = self._held_model().document if self._document is not None else None
        return reference_point(doc, value)

    def apply_scale(
        self,
        sx: float,
        sy: float,
        copy: bool,
        scale_strokes: bool,
        scale_corners: bool,
        wrap: bool,
        journal: bool,
        ref_value,
    ) -> None:
        """Apply a Scale transform to the selection.

        Mirrors Rust's ``scale_apply`` / ``scale_apply_journaled`` in
        ``effects.rs``.
        """
        if self._document is None or (abs(sx - 1.0) < 1e-9 and abs(sy - 1.0) < 1e-9):
            return
        from workspace_interpreter.transform_law import reference_point
        if journal:
            if copy:
                self.apply_op({"op": "copy_selection", "dx": 0.0, "dy": 0.0})
            rx, ry = reference_point(self._held_model().document, ref_value)
            op = {
                "op": "scale_transform",
                "sx": sx,
                "sy": sy,
                "rx": rx,
                "ry": ry,
                "scale_strokes": scale_strokes,
                "scale_corners": scale_corners,
            }
            if wrap:
                op["wrap"] = True
            self.apply_op(op)
            return
        model = self._held_model()
        from document.controller import Controller
        from document.model import Model
        from document.op_apply import apply_scale
        if copy:
            Controller(model).copy_selection(0.0, 0.0)
        rx, ry = reference_point(model.document, ref_value)
        scratch = Model(document=model.document)
        scratch.begin_txn()
        apply_scale(scratch, sx, sy, rx, ry, scale_strokes, scale_corners, wrap)
        model.set_document_unbracketed(scratch.document)
        self._render_held_document(model)

    def apply_transform(
        self,
        kind: str,
        angle: float,
        axis: str,
        axis_angle: float,
        copy: bool,
        journal: bool,
        value,
    ) -> None:
        """Apply a Rotate or Shear transform to the selection.

        Mirrors Rust's ``rotate_apply`` / ``rotate_apply_journaled`` and
        ``shear_apply`` / ``shear_apply_journaled`` in ``effects.rs``.
        """
        if self._document is None or abs(angle) < 1e-9:
            return
        from workspace_interpreter.transform_law import reference_point
        if journal:
            if copy:
                self.apply_op({"op": "copy_selection", "dx": 0.0, "dy": 0.0})
            rx, ry = reference_point(self._held_model().document, value)
            if kind == "rotate":
                self.apply_op({
                    "op": "rotate_transform",
                    "angle": angle,
                    "rx": rx,
                    "ry": ry,
                })
            elif kind == "shear":
                self.apply_op({
                    "op": "shear_transform",
                    "angle": angle,
                    "axis": axis,
                    "axis_angle": axis_angle,
                    "rx": rx,
                    "ry": ry,
                })
            return
        model = self._held_model()
        from document.controller import Controller
        from document.model import Model
        from document.op_apply import apply_rotate, apply_shear
        if copy:
            Controller(model).copy_selection(0.0, 0.0)
        rx, ry = reference_point(model.document, value)
        scratch = Model(document=model.document)
        scratch.begin_txn()
        if kind == "rotate":
            apply_rotate(scratch, angle, rx, ry)
        elif kind == "shear":
            apply_shear(scratch, angle, axis, axis_angle, rx, ry)
        else:
            return
        model.set_document_unbracketed(scratch.document)
        self._render_held_document(model)

    def apply_view(self, verb: str, args: dict) -> None:
        """Apply one of the shipped ``doc.zoom.*`` view effects directly
        on the held Model.

        ``min_zoom`` / ``max_zoom`` are read from ``self.preferences()["viewport"]``
        (defaults ``0.1`` and ``64.0``), mirroring Rust's ``read_pref_number``.
        View state is not document content, so nothing journals and
        ``self._document`` is not re-rendered.
        """
        if self._document is None:
            return
        model = self._held_model()
        prefs = self.preferences()
        viewport = prefs.get("viewport") if isinstance(prefs, dict) else None
        raw_min = viewport.get("min_zoom") if isinstance(viewport, dict) else None
        raw_max = viewport.get("max_zoom") if isinstance(viewport, dict) else None
        min_zoom = (
            float(raw_min)
            if isinstance(raw_min, (int, float)) and not isinstance(raw_min, bool)
            else 0.1
        )
        max_zoom = (
            float(raw_max)
            if isinstance(raw_max, (int, float)) and not isinstance(raw_max, bool)
            else 64.0
        )
        from workspace_interpreter.view_law import apply_view_effect
        apply_view_effect(model, verb, args, min_zoom=min_zoom, max_zoom=max_zoom)

    def apply_paragraph_panel(self, pp) -> bool:
        """Apply a :class:`~workspace_interpreter.paragraph_law.ParagraphPanelState`
        to every selected Text / TextPath in the store's document through the
        held Model (one undoable step) and re-render ``self._document``.
        Returns whether any element changed.
        """
        if self._document is None:
            return False
        import json
        model = self._held_model()
        from geometry.test_json import document_to_test_json
        from workspace_interpreter.paragraph_law import apply_to_document
        new_doc, changed = apply_to_document(model.document, pp)
        if not changed:
            return False
        model.edit_document(new_doc)
        new = json.loads(document_to_test_json(model.document))
        for k, v in self._document.items():
            if k not in new:
                new[k] = v
        self._document = new
        self._model_view = json.dumps(new, sort_keys=True)
        return True

    def reset_character_panel(self) -> None:
        """The Character panel's Reset Panel on the store's document: one
        undoable step through the held Model, and ``self._document`` anew."""
        import json
        from types import SimpleNamespace
        model = self._held_model()
        from geometry.test_json import document_to_test_json
        from workspace_interpreter.effects import reset_character_panel
        reset_character_panel(self, SimpleNamespace(model=model))
        new = json.loads(document_to_test_json(model.document))
        for k, v in self._document.items():
            if k not in new:
                new[k] = v
        self._document = new
        self._model_view = json.dumps(new, sort_keys=True)

    def apply_paragraph_field(self, key: str, value: Any) -> bool:
        """Apply ONE Paragraph-panel field write to every selected Text /
        TextPath through the held Model (one undoable step), preserving all
        other attributes on each element.
        """
        if self._document is None:
            return False
        import json
        model = self._held_model()
        from geometry.test_json import document_to_test_json
        from workspace_interpreter.paragraph_law import apply_field_to_document
        new_doc, changed = apply_field_to_document(model.document, key, value)
        if not changed:
            return False
        model.edit_document(new_doc)
        new = json.loads(document_to_test_json(model.document))
        for k, v in self._document.items():
            if k not in new:
                new[k] = v
        self._document = new
        self._model_view = json.dumps(new, sort_keys=True)
        return True

    def apply_align_operation(self, op: str) -> bool:
        """Apply one of the fourteen Align operations to the store's document
        through the held Model (one undoable step) and re-render
        ``self._document``. Returns whether any element moved.
        """
        if self._document is None:
            return False
        import json
        model = self._held_model()
        from geometry.test_json import document_to_test_json
        from workspace_interpreter.align_law import ALIGN_PANEL, apply_align_to_document
        align_panel = self._panels.get(ALIGN_PANEL, {})
        ab_panel = self._panels.get(panel_content_id("artboards"), {})
        ab_sel = ab_panel.get("artboards_panel_selection", [])
        artboard_selection = (
            [s for s in ab_sel if isinstance(s, str)]
            if isinstance(ab_sel, list) else []
        )
        new_doc = apply_align_to_document(
            model.document, op, align_panel, artboard_selection,
        )
        if new_doc is None:
            return False
        model.edit_document(new_doc)
        new = json.loads(document_to_test_json(model.document))
        for k, v in self._document.items():
            if k not in new:
                new[k] = v
        self._document = new
        self._model_view = json.dumps(new, sort_keys=True)
        return True

    def release_transform(self) -> None:
        """Object > Release Transform on the store's document through the held
        Model (one undoable step) and re-render ``self._document``."""
        if self._document is None:
            return
        import json
        model = self._held_model()
        from document.controller import Controller
        from geometry.test_json import document_to_test_json
        before = model.document
        Controller(model).release_transform()
        if model.document is before:
            return
        new = json.loads(document_to_test_json(model.document))
        for k, v in self._document.items():
            if k not in new:
                new[k] = v
        self._document = new
        self._model_view = json.dumps(new, sort_keys=True)

    def _held_model(self):
        """The store's one op-layer Model, its document synced to the dict: built
        from the dict at the first op; afterwards, if the dict changed since it
        was last rendered from the Model (a YAML write between ops), the change
        enters as ONE undoable step (``edit_document``), keeping the paste run,
        which test JSON does not carry."""
        import json
        from dataclasses import replace
        _op_layer_on_path()
        from document.model import Model
        from geometry.test_json import test_json_to_document
        view = json.dumps(self._document, sort_keys=True)
        if self._model is None:
            self._model = Model(
                document=test_json_to_document(json.dumps(self._document)),
                filename=self._filename,
            )
            self._align_key_previous = self._model.document
            self._model.on_document_changed(self._align_key_law)
        elif view != self._model_view:
            self._model.edit_document(replace(test_json_to_document(json.dumps(self._document)),
                                              paste_run=self._model.document.paste_run))
        self._model_view = view
        return self._model

    def _align_key_law(self, document) -> None:
        """Clear the designated Align key when a document write changes the
        selection and leaves that key element out (ALIGN.md §Panel state)."""
        previous, self._align_key_previous = self._align_key_previous, document
        from workspace_interpreter.align_law import (
            ALIGN_PANEL,
            key_object_survives,
            path_value,
        )
        key = path_value(self.get_panel(ALIGN_PANEL, "key_object_path"))
        if key is None:
            key = path_value(self._state.get("align_key_object_path"))
        if key is None or key_object_survives(previous, document, key):
            return
        self.set_panel(ALIGN_PANEL, "key_object_path", None)
        self.set("align_key_object_path", None)

    def _store_shape(self, document: dict) -> None:
        """Put a document dict in the shape the store holds, in place: the
        artboard invariant (at least one artboard, the ``artboard_options``
        defaults) and the Document's own top-level fields, so the dict always
        decodes into the held Model (item 34): a store built from a partial dict
        (artboards only, say) takes the empty Document's values."""
        id_fn = lambda: _generate_artboard_id(self._artboard_id_rng)
        repaired = ensure_artboards_invariant(document, id_generator=id_fn)
        if repaired:
            logging.getLogger("workspace_interpreter").info(
                "Document had no artboards; inserted default."
            )
        for key, empty in (("layers", []), ("selected_layer", 0), ("selection", [])):
            document.setdefault(key, empty)

    def _is_modified(self) -> bool:
        """Whether the held Model has changes its file does not. The layer keeps
        the last op's transaction OPEN and the Model's own flag moves at a
        commit, so an edit in it is asked for here: ``close_tab`` would
        otherwise close an edited document without asking (row 531). The active
        ports' models answer the same (Rust ``Model::is_modified``)."""
        from dataclasses import replace
        model = self._model
        if model is None:
            return False
        if model.is_modified or not model.in_txn:
            return model.is_modified
        # A selection and the active layer are not edits.
        before, now = model._pending_txn.doc_at_begin, model.document
        return replace(before, selection=now.selection, selected_layer=now.selected_layer) != now

    def hold_saved_document(self, document: dict) -> None:
        """The host's report that the active document was opened from, or saved
        as, a version that OPENS to ``document`` (test JSON): File > Revert
        returns to it, and the current document is clean from here. A copy is
        held, in the shape the store holds (``_store_shape``), so a caller's
        later write does not reach it and a revert leaves the store's own
        invariants in place. The host opens the bytes (Rust
        ``open_svg_document``, Swift ``documentForOpen``): the interpreter
        reads no file."""
        import copy
        held = copy.deepcopy(document)
        self._store_shape(held)
        self.saved_document = held
        if self._document is not None:
            model = self._held_model()
            if model.in_txn:
                model.commit_txn()
            model.mark_saved()

    def revert_document(self) -> bool:
        """File > Revert (``doc.revert``, actions.yaml ``revert``): when the
        document is modified AND the host holds a saved version, the document
        becomes exactly that version, as ONE undoable step, and reads clean.
        Otherwise nothing changes. Returns whether it ran.

        THE ORDER, the same in every port (Rust ``effects::revert_document``,
        Swift ``MenuActions.revertDocument``): the open transaction, then the
        modified flag, then the saved version. The layer keeps a transaction
        OPEN between ops (``apply_op``), so the edit before a revert is not yet
        journaled when it runs: it is committed first, as its own step. Joined,
        one undo would take back the edit and the revert together. Keys the op
        bridge does not produce are the saved version's, never the edited
        document's."""
        if self._document is None:
            return False
        import json
        model = self._held_model()
        if model.in_txn:
            model.commit_txn()
        if not model.is_modified or self.saved_document is None:
            return False
        from geometry.test_json import document_to_test_json, test_json_to_document
        from document.op_apply import PathRemap
        model.edit_document_with_remap(
            test_json_to_document(json.dumps(self.saved_document)),
            PathRemap.clear_all(),
        )
        model.mark_saved()
        new = json.loads(document_to_test_json(model.document))
        for k, v in self.saved_document.items():
            if k not in new:
                new[k] = v
        self._document = new
        self._model_view = json.dumps(new, sort_keys=True)
        return True

    def copy_selection_to_clipboard(self) -> None:
        """Edit > Copy (and Cut's orphan OK): record WHAT is copied, the
        selected paths that resolve, IN SELECTION ORDER (the store's own
        ``selection`` list; the op layer's selection is a set and its test
        JSON sorts by path). Nothing selected records nothing; a copy edits
        nothing.

        ⛔ NOT THE BYTES, and deliberately: the payload is SVG whose viewBox
        is the copied elements' bounds, and the reference's SVG writer
        measures text with Qt font metrics (``geometry.element`` Text.bounds),
        which ABORTS the process without a running application. The bytes are
        pinned where they are produced, byte for byte across the apps
        (``test_fixtures/clipboard/copy_payload.json``)."""
        if self._document is None:
            return
        paths = []
        for es in self._document.get("selection") or []:
            path = es.get("path") if isinstance(es, dict) else None
            if isinstance(path, list) and self.get_element(tuple(path)) is not None:
                paths.append(tuple(path))
        if paths:
            self.copied_paths = paths

    def delete_element_at(self, path: tuple[int, ...]):
        """Delete the element at path, by the op layer's ``delete_at``. Returns
        the deleted element, or None."""
        if self._document is None or len(path) == 0:
            return None
        elem = self.get_element(path)
        if elem is None or not self._op_changed({"op": "delete_at", "path": list(path)}):
            return None
        return elem

    def create_artboard(self, overrides: dict | None = None) -> dict | None:
        """Append a new artboard to ``document.artboards``.

        A fresh 8-char base36 id is minted; on (astronomically unlikely)
        collision the id generator is retried up to 100 times. Name
        defaults to the next unused ``Artboard N`` if not supplied in
        overrides. Field overrides map 1:1 onto artboard fields (``x``,
        ``y``, ``width``, ``height``, ``fill``, display toggles).

        The append is the op layer's ``create_artboard`` (the id and the name
        are minted here: the op takes them verbatim). Returns the new artboard
        dict (live inside the document until the next op), or None when there
        is no document."""
        if self._document is None:
            return None
        artboards = self._document.setdefault("artboards", [])
        if not isinstance(artboards, list):
            return None
        existing_ids = {a.get("id") for a in artboards if isinstance(a, dict)}
        aid = None
        for _ in range(100):
            candidate = _generate_artboard_id(self._artboard_id_rng)
            if candidate not in existing_ids:
                aid = candidate
                break
        if aid is None:
            return None
        overrides = overrides or {}
        name = overrides.get("name")
        if not isinstance(name, str) or not name.strip():
            name = next_artboard_name(artboards)
        artboard = _default_artboard(aid, name)
        for k, v in overrides.items():
            if k == "name":
                continue
            if k in artboard:
                artboard[k] = v
        if not self._op_changed({"op": "create_artboard", "id": aid,
                                 "fields": {k: v for k, v in artboard.items() if k != "id"}}):
            return None
        return self.find_artboard_by_id(aid)

    def find_artboard_by_id(self, artboard_id: str) -> dict | None:
        """Return the live artboard dict with this id, or None."""
        if self._document is None:
            return None
        artboards = self._document.get("artboards")
        if not isinstance(artboards, list):
            return None
        for a in artboards:
            if isinstance(a, dict) and a.get("id") == artboard_id:
                return a
        return None

    def delete_artboard_by_id(self, artboard_id: str) -> dict | None:
        """Remove the artboard with this id, by the op layer's
        ``delete_artboard_by_id``. Returns the deleted dict, or None if not
        found. Callers enforce the at-least-one-artboard invariant (via
        enabled_when predicates in the panel yaml)."""
        found = self.find_artboard_by_id(artboard_id) if self._document is not None else None
        if found is None or not self._op_changed({"op": "delete_artboard_by_id", "id": artboard_id}):
            return None
        return found

    def set_artboard_field(self, artboard_id: str, field: str, value) -> bool:
        """Write value to the named field of the artboard with this id.
        Returns True on success, False if the artboard wasn't found."""
        ab = self.find_artboard_by_id(artboard_id)
        if ab is None:
            return False
        ab[field] = value
        return True

    def set_artboard_options_field(self, field: str, value) -> bool:
        """Write value to ``document.artboard_options[field]``. Used
        by the dialog's Global section (fade_region_outside_artboard,
        update_while_dragging). Returns True on success. The op layer's law
        (``op_apply.apply_set_artboard_options_field``): only those two
        fields, and only a bool. Written directly to the store's dict (which
        ``_held_model`` syncs into the Model before the next op); test JSON
        carries ``artboard_options`` whenever it differs from the default, and
        ``apply_op`` carries the default when test JSON omits it."""
        if self._document is None:
            return False
        if field not in ("fade_region_outside_artboard", "update_while_dragging") \
                or not isinstance(value, bool):
            return False
        options = self._document.setdefault("artboard_options", {})
        if not isinstance(options, dict):
            return False
        options[field] = value
        return True

    def move_artboards_up(self, selected_ids: list) -> bool:
        """Each selected artboard swaps with the one above it, unless that one
        is also selected or it is already at the top: the op layer's
        ``move_artboards_up``. True if any swap occurred."""
        if self._document is None:
            return False
        return self._op_changed({"op": "move_artboards_up", "ids": list(selected_ids)})

    def move_artboards_down(self, selected_ids: list) -> bool:
        """Symmetric to Move Up: the op layer's ``move_artboards_down``. True
        if any swap occurred."""
        if self._document is None:
            return False
        return self._op_changed({"op": "move_artboards_down", "ids": list(selected_ids)})

    def duplicate_artboard(
        self, artboard_id: str, offset_x: float = 20, offset_y: float = 20,
        among: list | None = None,
    ) -> dict | None:
        """Deep-copy the artboard with this id, mint a fresh id, pick
        the next unused ``Artboard N`` name, offset position by
        ``(offset_x, offset_y)`` pt, and append to
        ``document.artboards``. Returns the new artboard, or None if
        the source wasn't found or there is no document.

        The artwork that lies wholly on it is copied too (ARTBOARDS.md,
        Menu), as it was before the command: of two artboards selected
        together, the second does not copy the first one's copies. ``among``
        names the artboards duplicated together, by the same offset: what lies
        on several is copied once, so the first brings the artwork of all."""
        source = self.find_artboard_by_id(artboard_id)
        if source is None or self._document is None:
            return None
        artboards = self._document.setdefault("artboards", [])
        if not isinstance(artboards, list):
            return None
        existing_ids = {a.get("id") for a in artboards if isinstance(a, dict)}
        aid: str | None = None
        for _ in range(100):
            candidate = _generate_artboard_id(self._artboard_id_rng)
            if candidate not in existing_ids:
                aid = candidate
                break
        if aid is None:
            return None
        before = self._held_model().document_before_txn
        from document.artboard_artwork import artwork_on_artboards
        there = {a.id for a in before.artboards}
        among = [a for a in among or [] if a in there]
        if artboard_id not in among:
            among = [artboard_id]
        artwork = artwork_on_artboards(before, among) if among[0] == artboard_id else []
        if not self._op_changed({"op": "duplicate_artboard", "id": artboard_id, "new_id": aid,
                                 "artwork": [list(p) for p in artwork],
                                 "name": next_artboard_name(artboards),
                                 "offset_x": offset_x, "offset_y": offset_y}):
            return None
        return self.find_artboard_by_id(aid)

    def set_element_field(self, path: tuple[int, ...], dotted_field: str, value) -> bool:
        """Write value to the element at path under dotted_field.
        Creates intermediate dicts as needed. Returns True on success."""
        elem = self.get_element(path)
        if elem is None or not isinstance(elem, dict):
            return False
        keys = dotted_field.split(".")
        # A layer's own colour (row 53(b)) is stored normalised (#rrggbb
        # lowercase); a non-colour writes nothing, as in both ports.
        if dotted_field == "color" and elem.get("type", elem.get("kind")) in ("layer", "Layer"):
            from geometry.element import normalize_layer_color
            value = normalize_layer_color(value)
            if value is None:
                return False
        # A layer that is not for print says so; one that is says nothing.
        if dotted_field == "print":
            if elem.get("type", elem.get("kind")) not in ("layer", "Layer") or not isinstance(value, bool):
                return False
            if value:
                elem.pop("print", None)
                return True
        # A bridged element keeps its common props at its top level.
        if "type" in elem and "kind" not in elem and keys[0] == "common" \
                and len(keys) == 2 and keys[1] in _BRIDGED_COMMON:
            keys = keys[1:]
        for k in keys[:-1]:
            if k not in elem or not isinstance(elem[k], dict):
                elem[k] = {}
            elem = elem[k]
        elem[keys[-1]] = value
        return True

    # ── Context for expression evaluation ────────────────────

    def eval_context(self, extra: dict | None = None) -> dict:
        """Build an evaluation context dict for the expression evaluator.

        Returns {"state": {...}, "panel": {...}, "active_document": {...}, ...}.
        When a dialog is open, also includes "dialog" and "param" keys.
        """
        ctx = {"state": dict(self._state)}
        if self._active_panel and self._active_panel in self._panels:
            ctx["panel"] = dict(self._panels[self._active_panel])
        else:
            ctx["panel"] = {}
        # Tool scope — one nested dict per registered tool. Expressions
        # read as tool.<id>.<key>. Populated by YamlTool.
        ctx["tool"] = {tid: dict(scope) for tid, scope in self._tools.items()}
        # The data namespace (brush_libraries, swatch_libraries), so a dialog
        # init or an action reads `data.*` from the store the library effects
        # write. Until 2026-10-15 no port's context carried it, so Brush
        # Options' edit-mode inits were null everywhere.
        ctx["data"] = self._data
        # `preferences.*` (zoom_in's zoom_step, the Brushes menu's persistent
        # check), from the bundle as both ports read it.
        ctx["preferences"] = self.preferences()
        if self._dialog_id is not None:
            # Evaluate any get: lambdas in dialog props so derived
            # keys (e.g. color_picker's h = hsb_h(color)) appear in
            # the dialog namespace alongside the canonical stored
            # values. Without this a `bind: "dialog.r"` on a value
            # box reads None instead of the computed RGB channel
            # (CLR-210 Python).
            dlg = dict(self._dialog)
            for key, prop in self._dialog_props.items():
                if "get" not in prop:
                    continue
                try:
                    from workspace_interpreter.expr import evaluate
                    local = dict(self._dialog)
                    local["state"] = dict(self._state)
                    local["panel"] = (
                        dict(self._panels[self._active_panel])
                        if self._active_panel and self._active_panel in self._panels
                        else {}
                    )
                    if self._dialog_params is not None:
                        local["param"] = dict(self._dialog_params)
                    dlg[key] = evaluate(prop["get"], local).value
                except Exception:
                    pass
            ctx["dialog"] = dlg
            if self._dialog_params is not None:
                ctx["param"] = dict(self._dialog_params)
        ctx["active_document"] = self._active_document_view()
        if extra:
            ctx.update(extra)
        return ctx

    def _active_document_view(self) -> dict:
        """Build the active_document namespace from the document tree.
        Includes top_level_layers and top_level_layer_paths (Phase 3 §7.2).
        Also exposes computed properties for new_layer: next_layer_name and
        new_layer_insert_index — derived from current layers + panel state.
        Artboard fields (ARTBOARDS.md): artboards, artboard_options,
        artboards_count, next_artboard_name, current_artboard_id,
        artboards_panel_selection_ids.
        """
        from workspace_interpreter.expr_types import Value
        canvas_sel = self._canvas_selection_paths()
        has_selection = len(canvas_sel) > 0
        selection_count = len(canvas_sel)
        element_selection = [Value.path(p) for p in canvas_sel]
        # BRUSHES.md § Bottom toolbar's two gates (runtime_contexts.yaml):
        # a selected element is a brushed stroke when it carries a non-empty
        # stroke_brush. Only the selected elements are read, never their
        # descendants.
        brushed = [p for p in canvas_sel if self._is_brushed_stroke(p)]
        single_brushed = selection_count == 1 and len(brushed) == 1
        brush_lib: str | None = None
        brush_slug: str | None = None
        if single_brushed:
            elem = self.get_element(brushed[0])
            raw_brush = elem.get("stroke_brush") if isinstance(elem, dict) else None
            if isinstance(raw_brush, str) and "/" in raw_brush:
                brush_lib, brush_slug = raw_brush.split("/", 1)
        brush_facts = {
            "selection_is_only_text": self._selection_is_only_text(canvas_sel),
            "selection_has_brushed_stroke": len(brushed) > 0,
            "selection_drawn_by_brushes": self._selection_drawn_by_brushes(canvas_sel),
            "selection_is_single_brushed_stroke": single_brushed,
            "selection_brush_library": brush_lib,
            "selection_brush_slug": brush_slug,
        }
        # How many live references deleting the selection would leave pointing
        # at a deleted target (REFERENCE_GRAPH.md): delete_selection asks
        # before it strands one. Bridged through test JSON, as apply_op is.
        brush_facts["selection_orphan_count"] = self._selection_orphan_count(canvas_sel)
        # Every master's live instance count (SYMBOLS.md §8): Delete Symbol
        # asks before it empties one.
        brush_facts["symbol_usage"] = self._symbol_usage()
        # What Redefine Symbol and Detach Instance can do with the selection.
        brush_facts.update(self._symbol_choices(canvas_sel))
        # Whether Outline Stroke has something to do with it.
        brush_facts["selection_has_stroke_to_outline"] = self._has_stroke_to_outline(canvas_sel)
        # The Layers tree's rows (STATUS-jas item 38 step 1).
        brush_facts["element_tree"] = _element_tree(self._document, canvas_sel)
        # Edit > Undo / Redo's gates (runtime_contexts.yaml): the held Model's
        # history, as the apps read their Model's. No op yet, no history.
        brush_facts["can_undo"] = self._model is not None and self._model.can_undo
        brush_facts["can_redo"] = self._model is not None and self._model.can_redo
        # Artboard-view computation (works whether document is None or not)
        if self._document is None:
            raw_artboards: list = []
            raw_options: dict = {}
        else:
            raw_ab = self._document.get("artboards")
            raw_artboards = raw_ab if isinstance(raw_ab, list) else []
            raw_opt = self._document.get("artboard_options")
            raw_options = raw_opt if isinstance(raw_opt, dict) else {}
        artboards_view: list = []
        for i, a in enumerate(raw_artboards):
            if isinstance(a, dict):
                v = dict(a)
                v["number"] = i + 1
                artboards_view.append(v)
        artboards_count = len(artboards_view)
        next_ab_name = next_artboard_name(raw_artboards)
        ab_panel = self._panels.get(panel_content_id("artboards"), {})
        ab_sel = ab_panel.get("artboards_panel_selection", [])
        artboards_panel_selection_ids = (
            [s for s in ab_sel if isinstance(s, str)]
            if isinstance(ab_sel, list) else []
        )
        current_artboard_id: str | None = None
        current_artboard: dict | None = None
        selected_set = set(artboards_panel_selection_ids)
        if selected_set:
            for a in raw_artboards:
                if isinstance(a, dict) and a.get("id") in selected_set:
                    current_artboard_id = a["id"]
                    current_artboard = dict(a)
                    break
        if current_artboard is None and raw_artboards:
            first = raw_artboards[0]
            if isinstance(first, dict):
                current_artboard_id = first.get("id")
                current_artboard = dict(first)
        # When there are no artboards at all (document is None),
        # current_artboard is {} rather than None so expressions like
        # current_artboard.width don't null-deref.
        if current_artboard is None:
            current_artboard = {}
        artboards_common = {
            "artboards": artboards_view,
            "artboard_options": dict(raw_options),
            "artboards_count": artboards_count,
            "next_artboard_name": next_ab_name,
            "current_artboard_id": current_artboard_id,
            "current_artboard": current_artboard,
            "artboards_panel_selection_ids": artboards_panel_selection_ids,
            "deletable_empty_artboard_ids": self._deletable_empty_artboard_ids(),
        }
        # The writable per-document lists ride with the artboard facts, on
        # both branches below (with and without a document).
        artboards_common.update({k: list(v) for k, v in self._document_lists.items()})
        if self._document is None:
            showing = []
            if self._active_panel == panel_content_id("layers"):
                panel = self._panels.get(panel_content_id("layers"), {})
                sel = panel.get("layers_panel_selection", [])
                if isinstance(sel, list):
                    showing = sel
            return {
                "top_level_layers": [],
                "top_level_layer_paths": [],
                "next_layer_name": "Layer 1",
                "new_layer_insert_index": 0,
                "layers_panel_selection_count": len(showing),
                "layers_panel_selection_showing": showing,
                "layers_panel_selection_in_order": sorted(
                    (p for p in showing if _row_path(p) is not None), key=_row_path),
                "layers_panel_selection_outermost": _outermost_rows(showing),
                # No document: nothing can be stranded (row 327).
                "layers_panel_selection_orphan_count": 0,
                "hidden_layers": [],
                "hidden_layers_orphan_count": 0,
                # No document: no item is a container, none is a group, and none is groupable.
                "layers_panel_selection_is_container": False,
                "layers_panel_selection_has_group": False,
                "layers_panel_selection_groupable": False,
                **_layer_facts([]),
                "has_selection": has_selection,
                "selection_count": selection_count,
                "element_selection": element_selection,
                "is_modified": False,
                "any_modified": False,
                "has_filename": False,
                "filename": "",
                "document_setup": {},
                "print_preferences": {},
                "paragraph_wrappers": self._paragraph_wrappers_view(),
                **brush_facts,
                **artboards_common,
            }
        layers = self._document.get("layers", [])
        top_level_layers = []
        top_level_layer_paths = []
        layer_names = set()
        for i, elem in enumerate(layers):
            elem = _native_tree(elem)
            if isinstance(elem, dict) and elem.get("kind") == "Layer":
                # Expose layer with its path for HOF predicates
                view = dict(elem)
                view["path"] = Value.path((i,))
                top_level_layers.append(view)
                top_level_layer_paths.append(Value.path((i,)))
                name = elem.get("name")
                if isinstance(name, str):
                    layer_names.add(name)
        # Next unused "Layer N" name
        n = 1
        while f"Layer {n}" in layer_names:
            n += 1
        next_layer_name = f"Layer {n}"
        # The Layers panel's selected rows that are showing, read if it is
        # active: its commands act on these alone (runtime_contexts.yaml).
        showing: list = []
        if self._active_panel == panel_content_id("layers"):
            panel = self._panels.get(panel_content_id("layers"), {})
            sel = panel.get("layers_panel_selection", [])
            if isinstance(sel, list):
                showing = layers_selection_showing(
                    brush_facts["element_tree"], sel,
                    panel.get("search_query") or "", panel.get("type_filter") or [])
        sel_paths = [p for p in map(_row_path, showing) if p is not None]
        # Insertion index: directly above the topmost selected top layer, else end.
        insert_idx = len(layers)
        top_level_indices = [p[0] for p in sel_paths if len(p) == 1]
        if top_level_indices:
            insert_idx = max(top_level_indices) + 1
        # runtime_contexts.yaml's two layers-panel rollups — "the sole
        # selected layer item is a container (group or layer)" and "at least
        # one selected layer item is a group". Declared there, read by
        # layers.yaml's Enter Isolation Mode / Flatten Artwork rows (and those
        # actions' own enabled_when), and built by NO port until the active
        # ports' panel-menu enabled_when went live and their read census
        # found both unpublished. Mirrors build_active_document_view in
        # jas_dioxus and buildActiveDocumentView in JasSwift.
        def _kind(path: tuple[int, ...]) -> str | None:
            elem = _native_view(self.get_element(path))
            return elem.get("kind") if isinstance(elem, dict) else None
        layers_panel_selection_is_container = (
            len(sel_paths) == 1 and _kind(sel_paths[0]) in ("Group", "Layer")
        )
        layers_panel_selection_has_group = any(
            _kind(p) == "Group" for p in sel_paths
        )
        # `new_group`'s rollup (row 402, runtime_contexts.yaml): non-empty, no
        # path of length 1 (top level holds layers only), and every path shares
        # one immediate parent (the path without its last index). Mirrors
        # build_active_document_view in jas_dioxus and buildActiveDocumentView
        # in JasSwift.
        layers_panel_selection_groupable = (
            bool(sel_paths)
            and all(len(p) > 1 and p[:-1] == sel_paths[0][:-1] for p in sel_paths)
        )
        is_modified = self._is_modified()
        filename = self._model.filename if self._model is not None else self._filename
        if filename is None:
            _op_layer_on_path()
            from document.model import _fresh_filename
            filename = self._filename = _fresh_filename()
        has_filename = not filename.startswith("Untitled-")
        hidden = _hidden_layers(layers)
        return {
            "top_level_layers": top_level_layers,
            "top_level_layer_paths": top_level_layer_paths,
            "next_layer_name": next_layer_name,
            "new_layer_insert_index": insert_idx,
            "layers_panel_selection_count": len(showing),
            "layers_panel_selection_showing": showing,
            "layers_panel_selection_in_order": sorted(
                (p for p in showing if _row_path(p) is not None), key=_row_path),
            "layers_panel_selection_outermost": _outermost_rows(showing),
            "layers_panel_selection_is_container": layers_panel_selection_is_container,
            "layers_panel_selection_has_group": layers_panel_selection_has_group,
            "layers_panel_selection_groupable": layers_panel_selection_groupable,
            # Row 327: the Layers delete's question over the PANEL selection, by
            # the predicate selection_orphan_count uses over the canvas one;
            # delete_layer_selection asks in its YAML when it is > 0.
            "layers_panel_selection_orphan_count": self._selection_orphan_count(sel_paths),
            "hidden_layers": [Value.path(p) for p in hidden],
            "hidden_layers_orphan_count": self._selection_orphan_count(hidden),
            **_layer_facts(layers),
            "has_selection": has_selection,
            "selection_count": selection_count,
            "element_selection": element_selection,
            "is_modified": is_modified,
            "any_modified": is_modified,
            "has_filename": has_filename,
            "filename": filename,
            "document_setup": self._document_setup_view(),
            "print_preferences": self._print_preferences_view(),
            "paragraph_wrappers": self._paragraph_wrappers_view(),
            **brush_facts,
            **artboards_common,
        }

    def _paragraph_wrappers_view(self) -> dict:
        """Build ``active_document.paragraph_wrappers`` (nineteen Justification
        and Hyphenation dialog fields; mirrors Rust
        ``paragraph_host::paragraph_dialog_values``).

        Each field is the value every selected paragraph wrapper agrees on,
        ``None`` where they differ, and an absent attribute reads as its
        dialog's declared default. With no paragraph selected (or no document),
        every field is its default.
        """
        defaults = _paragraph_dialog_defaults()
        if self._document is None or not self._canvas_selection_paths():
            return dict(defaults)
        import json
        _op_layer_on_path()
        from geometry.test_json import test_json_to_document
        from workspace_interpreter.paragraph_law import selected_wrappers
        try:
            doc = test_json_to_document(json.dumps(self._document))
        except Exception:
            return dict(defaults)
        wrappers = selected_wrappers(doc)
        if not wrappers:
            return dict(defaults)
        out: dict = {}
        for key, _dialog_id, attr in _PARAGRAPH_WRAPPER_FIELDS:
            default = defaults[key]
            values = [
                v if (v := getattr(w, attr)) is not None else default
                for w in wrappers
            ]
            first = values[0]
            out[key] = (
                first
                if all(_paragraph_value_same(v, first) for v in values[1:])
                else None
            )
        return out

    def _document_setup_view(self) -> dict:
        """Build `active_document.document_setup` (fifteen fields; mirrors
        Rust `document_views.rs`), reading omitted keys as `DocumentSetup()`
        defaults."""
        if self._document is None:
            return {}
        _op_layer_on_path()
        from document.document_setup import DocumentSetup
        d = DocumentSetup()
        raw = self._document.get("document_setup")
        if not isinstance(raw, dict):
            raw = {}
        return {
            "bleed_top": raw.get("bleed_top", d.bleed_top),
            "bleed_right": raw.get("bleed_right", d.bleed_right),
            "bleed_bottom": raw.get("bleed_bottom", d.bleed_bottom),
            "bleed_left": raw.get("bleed_left", d.bleed_left),
            "bleed_uniform": raw.get("bleed_uniform", d.bleed_uniform),
            "show_images_outline": raw.get("show_images_outline", d.show_images_outline),
            "highlight_substituted_glyphs": raw.get(
                "highlight_substituted_glyphs", d.highlight_substituted_glyphs
            ),
            "page_isolated_blending": raw.get(
                "page_isolated_blending", d.page_isolated_blending
            ),
            "page_knockout_group": raw.get(
                "page_knockout_group", d.page_knockout_group
            ),
            "grid_size": raw.get("grid_size", d.grid_size),
            "grid_color": raw.get("grid_color", d.grid_color),
            "paper_color": raw.get("paper_color", d.paper_color),
            "simulate_colored_paper": raw.get(
                "simulate_colored_paper", d.simulate_colored_paper
            ),
            "transparency_flattener_preset": raw.get(
                "transparency_flattener_preset", d.transparency_flattener_preset.value
            ),
            "discard_white_overprint": raw.get(
                "discard_white_overprint", d.discard_white_overprint
            ),
        }

    def _print_preferences_view(self) -> dict:
        """Build ``active_document.print_preferences`` (mirrors Rust
        ``document_views.rs``), reading omitted keys as ``PrintPreferences()``
        defaults and encoding every enum as its canonical string."""
        if self._document is None:
            return {}
        _op_layer_on_path()
        from geometry.test_json import _parse_print_preferences
        p = _parse_print_preferences(self._document.get("print_preferences"))
        m = p.marks_and_bleed
        o = p.output
        g = p.graphics
        c = p.color_management
        a = p.advanced
        return {
            "preset_name": p.preset_name,
            "printer_name": p.printer_name,
            "copies": p.copies,
            "collate": p.collate,
            "reverse_order": p.reverse_order,
            "artboard_range_mode": p.artboard_range_mode.value,
            "artboard_range": p.artboard_range,
            "ignore_artboards": p.ignore_artboards,
            "skip_blank_artboards": p.skip_blank_artboards,
            "media_size": p.media_size.value,
            "media_width": p.media_width,
            "media_height": p.media_height,
            "orientation": p.orientation.value,
            "auto_rotate": p.auto_rotate,
            "transverse": p.transverse,
            "print_layers": p.print_layers.value,
            "placement_x": p.placement_x,
            "placement_y": p.placement_y,
            "scaling_mode": p.scaling_mode.value,
            "custom_scale": p.custom_scale,
            "tile_overlap_h": p.tile_overlap_h,
            "tile_overlap_v": p.tile_overlap_v,
            "tile_range": p.tile_range,
            "marks_and_bleed": {
                "all_printer_marks": m.all_printer_marks,
                "trim_marks": m.trim_marks,
                "registration_marks": m.registration_marks,
                "color_bars": m.color_bars,
                "page_information": m.page_information,
                "printer_mark_type": m.printer_mark_type.value,
                "trim_mark_weight": m.trim_mark_weight,
                "mark_offset": m.mark_offset,
                "use_document_bleed": m.use_document_bleed,
                "bleed_top": m.bleed_top,
                "bleed_right": m.bleed_right,
                "bleed_bottom": m.bleed_bottom,
                "bleed_left": m.bleed_left,
            },
            "output": {
                "mode": o.mode.value,
                "emulsion": o.emulsion.value,
                "image_polarity": o.image_polarity.value,
                "printer_resolution": o.printer_resolution,
                "convert_spot_to_process": o.convert_spot_to_process,
                "overprint_black": o.overprint_black,
                "inks": [
                    {
                        "name": ink.name,
                        "print": ink.print,
                        "frequency": ink.frequency,
                        "angle": ink.angle,
                        "dot_shape": ink.dot_shape.value,
                    }
                    for ink in o.inks
                ],
            },
            "graphics": {
                "flatness": g.flatness,
                "font_download": g.font_download.value,
                "postscript_level": g.postscript_level.value,
                "data_format": g.data_format.value,
                "compatible_gradient_printing": g.compatible_gradient_printing,
                "raster_effects_resolution": g.raster_effects_resolution,
            },
            "color_management": {
                "document_profile": c.document_profile,
                "color_handling": c.color_handling.value,
                "printer_profile": c.printer_profile,
                "rendering_intent": c.rendering_intent.value,
                "preserve_rgb_numbers": c.preserve_rgb_numbers,
            },
            "advanced": {
                "print_as_bitmap": a.print_as_bitmap,
                "overprint_flattener_preset": a.overprint_flattener_preset.value,
            },
        }

    def _is_brushed_stroke(self, path: tuple[int, ...]) -> bool:
        elem = self.get_element(path) if self._document is not None else None
        brush = elem.get("stroke_brush") if isinstance(elem, dict) else None
        return isinstance(brush, str) and brush != ""

    def _selection_drawn_by_brushes(self, canvas_sel: list[tuple[int, ...]]) -> bool:
        """Something selected has a stroke, and each such stroke, at any depth
        of a group, is a path's whose brush is found and has what it needs
        (runtime_contexts.yaml)."""
        import json

        def leaves(elem: object) -> list[dict]:
            if not isinstance(elem, dict):
                return []
            if elem.get("type") in ("group", "layer"):
                return [k for c in elem.get("children") or [] for k in leaves(c)]
            return [elem]

        def has_stroke(leaf: dict) -> bool:
            worn = [t["stroke"] if t.get("stroke") else leaf.get("stroke")
                    for t in leaf.get("tspans") or []
                    if isinstance(t, dict) and t.get("content")]
            return any(worn or [leaf.get("stroke")])

        def drawn(leaf: dict) -> bool:
            slug = leaf.get("stroke_brush")
            if leaf.get("type") != "path" or not isinstance(slug, str) or "/" not in slug:
                return False
            library, name = slug.split("/", 1)
            libs = self.get_data_path("brush_libraries")
            entry = libs.get(library) if isinstance(libs, dict) else None
            brush = next((b for b in (entry or {}).get("brushes") or []
                          if b.get("slug") == name), None)
            if brush is None:
                return False
            try:
                over = json.loads(leaf.get("stroke_brush_overrides") or "{}")
            except ValueError:
                over = {}
            brush = {**brush, **(over if isinstance(over, dict) else {})}
            art = {"art": brush.get("artwork"),
                   "pattern": brush["tiles"].get("side") if isinstance(brush.get("tiles"), dict) else None}
            if brush.get("type") in art:
                need = art[brush["type"]]
                return (isinstance(need, dict) and isinstance(need.get("polygons"), list)
                        and all(isinstance(need.get(k), (int, float)) for k in ("width", "height")))
            return brush.get("type") in ("calligraphic", "bristle")

        stroked = [leaf for p in canvas_sel if self._document is not None
                   for leaf in leaves(self.get_element(p)) if has_stroke(leaf)]
        return bool(stroked) and all(drawn(leaf) for leaf in stroked)

    def _selection_is_only_text(self, canvas_sel: list[tuple[int, ...]]) -> bool:
        """Something is selected and every leaf of it, at any depth of a
        group, is a text or a text on a path (runtime_contexts.yaml)."""
        def leaves(elem: object) -> list:
            if not isinstance(elem, dict):
                return []
            if elem.get("type") in ("group", "layer"):
                return [k for c in elem.get("children") or [] for k in leaves(c)]
            return [elem.get("type")]
        kinds = [k for p in canvas_sel if self._document is not None
                 for k in leaves(self.get_element(p))]
        return bool(kinds) and all(k in ("text", "text_path") for k in kinds)

    def _selection_orphan_count(self, canvas_sel: list[tuple[int, ...]]) -> int:
        # With no reference anywhere in the document nothing can be stranded,
        # so the answer is 0 by the law itself, not a fallback; only a
        # document that holds one is bridged (a partial store document, which
        # many unit tests build, holds none and need not be well-formed).
        if self._document is None or not canvas_sel or not _holds_reference(self._document):
            return 0
        import json
        from document.dependency_index import orphaned_references
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        return len(orphaned_references(doc, [list(p) for p in canvas_sel]))

    def _deletable_empty_artboard_ids(self) -> list[str]:
        # With fewer than two artboards the answer is [] by the law itself (a
        # document always keeps position 1), so only a document with two or
        # more is bridged (partial unit-test store documents need not be
        # well-formed). Mirrors Rust `evaluated_bounds::deletable_empty_artboard_ids`.
        if self._document is None:
            return []
        raw_ab = self._document.get("artboards")
        if not isinstance(raw_ab, list) or len(raw_ab) < 2:
            return []
        import json
        _op_layer_on_path()
        from geometry.test_json import test_json_to_document
        from workspace_interpreter.effects import _element_evaluated_bbox
        doc = test_json_to_document(json.dumps(self._document))
        occupied: list[tuple[float, float, float, float]] = []
        for li, layer in enumerate(doc.layers):
            children = getattr(layer, "children", ()) or ()
            for ci in range(len(children)):
                bbox = _element_evaluated_bbox(doc, (li, ci))
                if bbox is not None:
                    occupied.append(bbox)
        empty = [
            ab.id
            for ab in doc.artboards
            if not any(
                x < ab.x + ab.width
                and x + w > ab.x
                and y < ab.y + ab.height
                and y + h > ab.y
                for (x, y, w, h) in occupied
            )
        ]
        if doc.artboards and len(empty) == len(doc.artboards):
            return empty[1:]
        return empty

    def _symbol_usage(self) -> dict:
        # A store document with no masters has nothing to count, so only one
        # that holds one is bridged (as _selection_orphan_count does).
        if self._document is None or not self._document.get("symbols"):
            return {}
        import json
        from document.dependency_index import dependency_index
        from geometry.test_json import test_json_to_document
        doc = test_json_to_document(json.dumps(self._document))
        rdeps = dependency_index(doc).rdeps
        return {m.id: len(rdeps.get(m.id, ())) for m in doc.symbols if m.id}

    def _symbol_choices(self, canvas_sel) -> dict:
        none = {"redefinable_symbols": [], "selected_instances": 0}
        if self._document is None or not canvas_sel:
            return none
        import json
        from document.controller import redefinable_symbols, selected_instances
        from geometry.test_json import test_json_to_document
        raw = json.dumps(self._document)
        # A document with neither has nothing to ask, and is not bridged.
        if not self._document.get("symbols") and '"reference"' not in raw:
            return none
        doc = test_json_to_document(raw)
        return {"redefinable_symbols": redefinable_symbols(doc), "selected_instances": len(selected_instances(doc))}

    def _has_stroke_to_outline(self, canvas_sel) -> bool:
        if self._document is None or not canvas_sel:
            return False
        import json
        from document.controller import has_stroke_to_outline
        from geometry.test_json import test_json_to_document
        # The selection may be bare paths here.
        held = {**self._document, "selection": [{"kind": "all", "path": list(p)} for p in canvas_sel]}
        return has_stroke_to_outline(test_json_to_document(json.dumps(held)))

    def _canvas_selection_paths(self) -> list[tuple[int, ...]]:
        """Extract canvas selection from the document as a list of path
        tuples. Accepts entries that are tuples, lists, dicts with a
        "path" field, or ``__path__`` markers. Missing / malformed
        entries are skipped silently."""
        if self._document is None:
            return []
        sel = self._document.get("selection")
        if not isinstance(sel, list):
            return []
        out: list[tuple[int, ...]] = []
        for entry in sel:
            if isinstance(entry, tuple):
                out.append(entry)
            elif isinstance(entry, list):
                out.append(tuple(entry))
            elif isinstance(entry, dict):
                if "__path__" in entry:
                    out.append(tuple(entry["__path__"]))
                elif "path" in entry:
                    p = entry["path"]
                    if isinstance(p, (list, tuple)):
                        out.append(tuple(p))
        return out
