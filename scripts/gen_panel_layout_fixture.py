#!/usr/bin/env python3
"""Generate the Path B panel golden corpora (rects, structure, and values).

Runs the three canonical panel passes over seed panels from the compiled
workspace bundle and writes their pinned goldens:

  * ``layout_panel``  -> test_fixtures/algorithms/panel_layout.json
  * ``widget_tree``   -> test_fixtures/algorithms/panel_widget_tree.json
  * ``bind_values``   -> test_fixtures/algorithms/panel_bind_values.json
  * the INITIAL STATE MAP (every `state:` variable's spec default, the map an
    app starts from before any document or override) ->
    test_fixtures/algorithms/initial_state_map.json
  * ``widget_tree`` over every DIALOG -> test_fixtures/algorithms/dialog_widget_tree.json
  * ``layout_panel`` over layout PANES -> test_fixtures/algorithms/pane_layout.json
  * ``layout_panel`` over DIALOGS at their declared widths -> test_fixtures/algorithms/dialog_layout.json

A layout pane (``layout.children[i]`` with an ``id`` and ``content``, the
toolbar) is planned by the same pass as a panel. Its vectors live in their own
file because the frozen Python app's runner replays ``panel_layout.json`` and
looks every vector up in ``panels``.

Every app's cross_language_test asserts its own implementation against these
files (Template A — pinned vectors, in-suite, byte-exact).

The first two share one seed list over all 16 panels.  ``bind_values`` has its
OWN, deliberately short seed list (``BIND_SEED``): it pins resolved VALUES, so
its vectors need a rich data scope, and a value snapshot of every panel would be
mostly repetition that churns on unrelated edits.  See the module docstring of
``workspace_interpreter/bind_values.py``.

Regenerate after changing an algorithm, a seed list, or the bundle:

    python -m workspace_interpreter.compile workspace/ workspace/workspace.json
    python scripts/gen_panel_layout_fixture.py

See PATH_B_DESIGN.md (esp. Appendix A) for the contract.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

from workspace_interpreter.bind_values import bind_values  # noqa: E402
from workspace_interpreter.panel_layout import layout_panel  # noqa: E402
from workspace_interpreter.widget_tree import widget_tree  # noqa: E402

# (case name, compiled panel id, available content width).
# avail_w = 228 is the canonical dock content width (dock 240 - 12 scrollbar).
# All 16 panels. avail_h=600 drives vertical flex (foreach lists grow to fill).
# Per-panel `ctx` is the data scope used to evaluate foreach sources and text
# bindings; symbols carries a deterministic master list so its foreach expands
# (the first foreach data slice). Panels left at {} expand foreach to empty
# (no-data state) and resolve bound text to null.
_PANELS = [
    "symbols", "opacity", "align", "artboards", "boolean", "brushes",
    "character", "concepts", "magic_wand", "paragraph", "properties",
    "stroke", "swatches", "color", "gradient", "layers",
]

_SYMBOLS_CTX = {
    "active_document": {
        "symbols": [
            {"id": "m1", "name": "Star", "usage_count": 3},
            {"id": "m2", "name": "Gear", "usage_count": 0},
            {"id": "m3", "name": "Logo Mark", "usage_count": 12},
        ],
        "selection_count": 1,
    },
    "panel": {"selected_symbol": "m1"},
}

# artboards + concepts use column-only foreach, which the v1 engine handles, so
# a data fixture is all that's needed (no engine change). brushes/gradient/layers/
# swatches use row/wrap (and nested) foreach — deferred until the engine grows
# row/wrap expansion — so they stay at {} (empty lists) for now.
_ARTBOARDS_CTX = {
    "active_document": {
        "artboards": [
            {"name": "Artboard 1", "number": 1},
            {"name": "Mobile", "number": 2},
            {"name": "Desktop Hero", "number": 3},
        ],
    },
}

_CONCEPTS_CTX = {
    "active_document": {
        "selected_concept": {
            "name": "Gear",
            "params": [{"name": "radius"}, {"name": "teeth"}, {"name": "angle"}],
            "operations": [{"label": "Rotate 45"}, {"label": "Mirror"}],
            "violations": [{"message": "teeth must be >= 3"}],
        },
    },
    "data": {"concepts": [{"name": "Gear"}, {"name": "Star"}, {"name": "Spiral"}]},
}

# layers uses a ROW foreach (isolation-stack breadcrumb); gradient a WRAP foreach
# (gradient tile grid — the tiles have no bindings, so only the count matters).
# The Layers tree_view expands its `do` once per row of
# `tree_visible_rows(active_document.element_tree, ...)` (STATUS-jas item 38):
# the rows are the element-tree fixture's first case, read from that file
# rather than typed here, and one panel-selected group marks its row.
def _element_tree_rows() -> list:
    path = os.path.join(ROOT, "test_fixtures", "layers/element_tree.json")
    with open(path, encoding="utf-8") as f:
        return json.load(f)["cases"][0]["expected"]


_LAYERS_CTX = {
    "panel": {
        # Row 72(a): the stack holds PATHS, as every runner stores it, and the
        # breadcrumb draws each level's element_tree row (`tree_rows_at`):
        # "Back" > "G" > "<Circle>". The third level is the group's unnamed
        # child, so the segment's '<' + type_label + '>' arm is exercised.
        "isolation_stack": [
            {"__path__": [0]},
            {"__path__": [0, 1]},
            {"__path__": [0, 1, 0]},
        ],
        "layers_panel_selection": [{"__path__": [0, 1]}],
    },
    "active_document": {"element_tree": _element_tree_rows()},
}

_GRADIENT_CTX = {
    "panel": {"active_library_id": "lib1", "thumbnail_size": "large"},
    "data": {"gradient_libraries": {"lib1": {"gradients": [{}, {}, {}, {}, {}, {}, {}, {}]}}},
}

# brushes + swatches: outer column foreach over open libraries -> a disclosure
# section per library -> inner WRAP foreach of brush/swatch tiles.
_BRUSHES_CTX = {
    # Row 648: a type that the menu's "Show ... Brushes" leaves out has no tile.
    "panel": {"open_libraries": [{"id": "lib1"}], "thumbnail_size": "small", "view_mode": "thumbnail",
              "category_filter": ["calligraphic", "art"], "selected_library": "lib1", "selected_brushes": ["f3"]},
    "data": {"brush_libraries": {"lib1": {"name": "Calligraphic", "brushes": [
        {"name": "5 pt Round", "slug": "r5", "type": "calligraphic"},
        {"name": "Loose", "slug": "sc", "type": "scatter"},
        {"name": "3 pt Flat", "slug": "f3", "type": "calligraphic"},
        {"name": "Tapered", "slug": "tp", "type": "art"},
    ]}}},
}

_SWATCHES_CTX = {
    "panel": {"open_libraries": [{"id": "lib1"}], "thumbnail_size": "small"},
    "data": {"swatch_libraries": {"lib1": {"name": "Default", "swatches": [
        {} for _ in range(10)
    ]}}},
}

_CTX = {
    "symbols": _SYMBOLS_CTX,
    "artboards": _ARTBOARDS_CTX,
    "concepts": _CONCEPTS_CTX,
    "layers": _LAYERS_CTX,
    "gradient": _GRADIENT_CTX,
    "brushes": _BRUSHES_CTX,
    "swatches": _SWATCHES_CTX,
    # Row 215: the Snap to Glyph section binds `visible` to this flag, so the
    # canonical case seeds its declared default (shown) to keep the section's
    # layout covered; `character@snap_hidden` below witnesses the hide.
    "character": {"panel": {"snap_to_glyph_visible": True}},
}
_AVAIL_H = 600

# Dialogs whose plans the corpus pins (STATUS-flask 705: the two plans the
# row floor changes). Each is planned at its declared width.
DIALOG_LAYOUT_SEED = ["color_picker", "layer_options"]

SEED = [
    (f"{name}@228", f"{name}_panel_content", 228, _AVAIL_H, _CTX.get(name, {}))
    for name in _PANELS
] + [
    ("character@snap_hidden", "character_panel_content", 228, _AVAIL_H,
     {"panel": {"snap_to_glyph_visible": False}}),
] + [
    # A library's tiles at the sizes that are not the panel's default (B.9):
    # the scope holds the NAME, as the app's state does.
    (f"{panel}@{size}", f"{panel}_panel_content", 228, _AVAIL_H,
     {**_CTX[panel], "panel": {**_CTX[panel]["panel"], "thumbnail_size": size}})
    for panel, size in (("gradient", "small"), ("gradient", "medium"),
                        ("swatches", "medium"), ("swatches", "large"),
                        ("brushes", "medium"), ("brushes", "large"))
] + [
    # Row 648: the panel's other view, a row per brush.
    ("brushes@list", "brushes_panel_content", 228, _AVAIL_H,
     {**_BRUSHES_CTX, "panel": {**_BRUSHES_CTX["panel"], "view_mode": "list"}}),
] + [
    # Row 662: two libraries, the first folded, which is its header alone.
    (f"{panel}@folded", f"{panel}_panel_content", 228, _AVAIL_H,
     {"panel": {**_CTX[panel]["panel"], "open_libraries": [
         {"id": "lib1", "collapsed": True}, {"id": "lib2", "collapsed": False}]},
      "data": {libs: {"lib1": _CTX[panel]["data"][libs]["lib1"],
                      "lib2": {**_CTX[panel]["data"][libs]["lib1"], "name": "Second"}}}})
    for panel, libs in (("swatches", "swatch_libraries"), ("brushes", "brush_libraries"))
]

# Layout panes, at the size the layout declares (`default_position`). The
# toolbar is PATH_B_DESIGN B.7's shipped case: its `tool_grid` is a 2-D grid.
PANE_SEED = [
    ("toolbar@72", "toolbar_pane", 72, 900, {}),
]


def layout_pane(bundle: dict, pane_id: str) -> dict:
    """The layout pane with this id that has `content` (each port's runner
    resolves a pane the same way)."""
    for child in bundle["layout"]["children"]:
        if child.get("id") == pane_id and "content" in child:
            return child
    raise KeyError(pane_id)

# ---------------------------------------------------------------------------
# bind_values seeds — four vectors over three panels, one per expression shape
# ---------------------------------------------------------------------------
#
# Chosen to cover the shapes the value surface can take, not to cover panels:
#   * a colour swatch                 -> color/swatches `bind.color`
#   * a numeric field (weight, dashes) -> stroke `bind.value` on length_input
#   * a conditional `visible`          -> color `bind.visible` on the five
#     per-mode slider containers (exactly one true per vector)
#   * a `foreach`                      -> swatches, two NESTED foreach levels,
#     including the `{{ }}` disclosure label panel_layout reduces to a count
# Plus the arms that only a value snapshot can tell apart: a null colour vs a
# present one, an empty string vs null, and non-integral numbers.

# The colour bug's own panel, with a selection: `panel.hex` is the six-character
# field whose divergence started the census ("664040" vs "664141").
_BV_COLOR_SELECTED = {
    "state": {
        "fill_color": "#664040",
        "stroke_color": "#112233",
        "fill_on_top": True,
    },
    "panel": {
        "mode": "hsb",
        "hex": "664040",
        # HSB of #664040 as the panel shows it (h=0 because r>g==b).
        "h": 0, "s": 37.254902, "b": 40,
        "r": 102, "g": 64, "bl": 64,
        "c": 0, "m": 37.254902, "y": 37.254902, "k": 60,
    },
    # Three filled recent slots; slots 3..9 resolve to null, so the same
    # widget kind is pinned in both its present and its empty state.
    "active_document": {"recent_colors": ["#664040", "#112233", "#ffffff"]},
}

# No active colour: every `bind.disabled` flips true, every `bind.color` that
# reads the active attribute goes null, and a different slider container is
# visible. `hex: ""` is the empty STRING, which canonicalizes to the same
# characters as null and is distinguished only by the record's `type`.
_BV_COLOR_NONE = {
    "state": {
        "fill_color": None,
        "stroke_color": "#112233",
        "fill_on_top": True,
    },
    "panel": {
        "mode": "cmyk",
        "hex": "",
        "h": 0, "s": 0, "b": 0,
        "r": 0, "g": 0, "bl": 0,
        "c": 0, "m": 0, "y": 0, "k": 0,
    },
    "active_document": {"recent_colors": []},
}

# Two libraries, one expanded and one collapsed: the outer foreach expands per
# library and the inner one per swatch, so tile colours resolve from the foreach
# item and the disclosure label from a bundle lookup keyed by it.
_BV_SWATCHES = {
    "state": {
        "fill_color": "#ff0000",
        "stroke_color": None,
        "fill_on_top": False,
    },
    "panel": {
        "open_libraries": [
            {"id": "lib1", "collapsed": False},
            {"id": "lib2", "collapsed": True},
        ],
        "selected_swatches": ["lib1:0"],
        "thumbnail_size": "small",
    },
    "active_document": {"recent_colors": ["#ff0000"]},
    "data": {
        "swatch_libraries": {
            "lib1": {"name": "Default", "swatches": [
                {"color": "#ff0000"}, {"color": "#00ff00"},
            ]},
            "lib2": {"name": "Grays", "swatches": [
                {"color": "#808080"},
            ]},
        },
    },
}

# Dash + arrowhead state, for the numeric-field shape: `weight` and the dash /
# gap lengths are length_input bindings, and 2.5 / 0.5 / 1.25 are the
# non-integral values that separate a real value pin from a length pin.
_BV_STROKE = {
    "state": {"stroke_brush": None},
    "panel": {
        "weight": 2.5,
        "cap": "round",
        "join": "bevel",
        "miter_limit": 4,
        "align_stroke": "inside",
        "dashed": True,
        "dash_align_anchors": False,
        "dash_1": 6, "gap_1": 3,
        "dash_2": 0.5, "gap_2": 1.25,
        "dash_3": 0, "gap_3": 0,
        "start_arrowhead": "none",
        "end_arrowhead": "Arrow 5",
        "start_arrowhead_scale": 100,
        "end_arrowhead_scale": 200,
        "link_arrowhead_scale": True,
        "arrow_align": "tip_at_end",
        "profile": "Width Profile 1",
        "profile_flipped": False,
    },
}

# ---------------------------------------------------------------------------
# LIST-shaped bind values (CORPUS_CENSUS.md 10(c))
# ---------------------------------------------------------------------------
#
# `canon_value` documents the list form as "[" + elements joined by "," + "]",
# each element canonicalized the same way (so a nested list nests its
# brackets).  Every list row the four seeds above produce is the SINGLE-element
# `[lib1:0]`, which exercises neither the separator nor the recursion: changing
# the join string to ";" in any port leaves all three rows byte-identical.  The
# three seeds below are the vectors that make those two halves of the contract
# observable.

# Multi-element, from live-shaped data: three swatches selected across two
# libraries.  `bind.selected_in` is `panel.selected_swatches` verbatim, so each
# of the three tiles reports the whole selection and the joined form appears
# three times.  (The ids are the "lib:index" strings `swatches@two_libraries`
# already uses, not the `item_type: number` the panel's state block declares --
# matching the existing vector rather than introducing a second convention.)
_BV_SWATCHES_MULTI = {
    "state": {"fill_color": "#ff0000", "stroke_color": None,
              "fill_on_top": False},
    "panel": {
        "open_libraries": [
            {"id": "lib1", "collapsed": False},
            {"id": "lib2", "collapsed": True},
        ],
        "selected_swatches": ["lib1:0", "lib1:1", "lib2:0"],
        "thumbnail_size": "small",
    },
    "active_document": {"recent_colors": []},
    "data": {
        "swatch_libraries": {
            "lib1": {"name": "Default", "swatches": [
                {"color": "#ff0000"}, {"color": "#00ff00"},
            ]},
            "lib2": {"name": "Grays", "swatches": [
                {"color": "#808080"},
            ]},
        },
    },
}

# NESTED, and deliberately SYNTHETIC: no binding in the compiled bundle
# produces a list of lists today (checked over all 311 declared bind entries:
# the ones that can evaluate to a list are selected_swatches, selected_brushes,
# type_filter, panel_selection and element_selection -- all flat -- plus the
# gradient panel's `stops`, a flat list of OBJECTS, which is excluded for the
# same key-order reason `element_tree` is).  The recursion
# is nevertheless implemented and documented in all three ports, so this scope
# feeds `panel.selected_swatches` a list of lists purely to pin it: an inner
# multi-element list, an EMPTY inner list (which must render as `[]`, not as
# the empty string a null renders as), and one doubly-nested element.
_BV_SWATCHES_NESTED = {
    "state": {"fill_color": None, "stroke_color": None, "fill_on_top": True},
    "panel": {
        "open_libraries": [{"id": "lib1", "collapsed": False}],
        "selected_swatches": [["lib1:0", "lib1:1"], [], ["lib2:0", ["deep"]]],
        "thumbnail_size": "small",
    },
    "active_document": {"recent_colors": []},
    "data": {
        "swatch_libraries": {
            "lib1": {"name": "Default", "swatches": [{"color": "#ff0000"}]},
        },
    },
}

# The layers tree_view, whose `bind` block is the bundle's densest list surface:
# `element_selection` is a list of PATH values (the reference builds it as
# `[Value.path(p) for p in canvas_selection]`; over a JSON scope the same values
# arrive as the `{"__path__": [...]}` marker every port decodes), and
# `layers_panel_selection` / `type_filter` are lists of strings (the seed uses
# ids where the app stores path markers; the vector is about the LIST form).  A path INSIDE a list
# is the one element arm no other vector reaches: `type` "path" occurs zero
# times in the 225 rows of the four seeds above.
#
# `element_tree` is left null on purpose: a null keeps the tree's row foreach
# from expanding, so this vector stays 12 rows wide and is about the list
# forms. The object rows have their own vector, `_BV_LAYERS_TREE` below (census
# row #50, an object's key order, closed 2026-10-27).
_BV_LAYERS_LISTS = {
    "state": {},
    "panel": {
        "layers_panel_selection": ["el_a", "el_b", "el_c"],
        "type_filter": ["path", "text"],
        "isolation_stack": [],
        "collapsed_paths": [],
        "renaming_element": None,
        "drag_active": False,
        "search_query": "",
    },
    "active_document": {
        "element_tree": None,
        "element_selection": [
            {"__path__": [0, 1]},
            {"__path__": [0, 2, 3]},
            {"__path__": [1]},
        ],
        "artboards_panel_selection_ids": [],
    },
}

# The OBJECT-list vector (census row #50, closed 2026-10-27 with this vector):
# `lp_tree`'s `bind.source` is `tree_visible_rows(...)`, a list of row OBJECTS,
# so its value is each row's JSON text. The three ports now agree on that text:
# compact, keys sorted (Rust's serde form; the reference's `Value.to_string`
# and Swift's `.sortedKeys` follow it). The rows are the element-tree
# fixture's, as `_LAYERS_CTX`'s are, and they expand the row template.
_BV_LAYERS_TREE = {
    **_BV_LAYERS_LISTS,
    "panel": {**_BV_LAYERS_LISTS["panel"], "layers_panel_selection": [], "type_filter": []},
    "active_document": {**_BV_LAYERS_LISTS["active_document"],
                        "element_tree": _element_tree_rows()},
}

# The Gradient panel's Location combo (GRADIENT.md STOP_LOCATION_COMBO, row
# 198): with a MIDPOINT selected it shows the midpoint's absolute location,
# `a + (b - a) * midpoint_to_next / 100` (here 20 + 40 * 30 / 100 = 32); with a
# stop selected, that stop's location (the control, 60). The stops are a flat
# list of objects, whose key order the three ports agree on since row #50.
_GRADIENT_STOPS = [
    {"color": "#0000ff", "opacity": 100, "location": 20, "midpoint_to_next": 30},
    {"color": "#ffffff", "opacity": 100, "location": 60, "midpoint_to_next": 50},
]
_BV_GRADIENT_MIDPOINT = {
    "state": {"fill_on_top": True},
    "panel": {"stops": _GRADIENT_STOPS, "selected_stop_index": -1, "selected_midpoint_index": 0},
}
_BV_GRADIENT_STOP = {
    "state": {"fill_on_top": True},
    "panel": {"stops": _GRADIENT_STOPS, "selected_stop_index": 1, "selected_midpoint_index": -1},
}

# (case name, compiled panel id, ctx)
BIND_SEED = [
    ("color@hsb_selected", "color_panel_content", _BV_COLOR_SELECTED),
    ("color@cmyk_no_active_color", "color_panel_content", _BV_COLOR_NONE),
    ("swatches@two_libraries", "swatches_panel_content", _BV_SWATCHES),
    ("stroke@dashed_bevel", "stroke_panel_content", _BV_STROKE),
    ("swatches@multi_selection", "swatches_panel_content", _BV_SWATCHES_MULTI),
    ("swatches@nested_selection", "swatches_panel_content",
     _BV_SWATCHES_NESTED),
    ("layers@selection_lists", "layers_panel_content", _BV_LAYERS_LISTS),
    ("layers@element_tree_rows", "layers_panel_content", _BV_LAYERS_TREE),
    ("gradient@midpoint_selected", "gradient_panel_content", _BV_GRADIENT_MIDPOINT),
    ("gradient@stop_selected", "gradient_panel_content", _BV_GRADIENT_STOP),
]

# (case name, dialog id, ctx): a dialog's binds, read the same way. The
# Artboard Options fill dropdown displays its preset from `dialog.fill`, a
# `color_or_transparent` that resolves to a COLOR, so a quoted '#000000'
# never equals it (typed equality) and White/Black displayed "custom".
DIALOG_BIND_SEED = [
    (f"artboard_options@fill_{label}", "artboard_options", {"dialog": {"fill": fill}})
    for label, fill in [("transparent", "transparent"), ("white", "#ffffff"),
                        ("black", "#000000"), ("custom", "#123456")]
]
DIALOG_BIND_SEED.append(
    ("color_picker@channels", "color_picker",
     {"dialog": {"color": "#12ab34", "hex": "12ab34", "r": 18, "g": 171, "bl": 52,
                 "web_only": True}}))


def _write(path: str, cases: list) -> None:
    """Write one golden. Every golden goes through here, so the reference's
    freshness test (``test_layout_goldens_are_fresh.py``) can collect what
    this script WOULD write and compare it with what is on disk."""
    with open(path, "w", encoding="utf-8", newline="") as f:
        json.dump(cases, f, indent=2)
        f.write("\n")


def main() -> int:
    bundle = json.load(open(os.path.join(ROOT, "workspace", "workspace.json"), encoding="utf-8"))
    panels = bundle["panels"]
    cases = []
    for name, panel_id, avail_w, avail_h, ctx in SEED:
        node = panels[panel_id]
        rects = layout_panel(node, avail_w, avail_h, ctx)
        cases.append({
            "name": name,
            "function": "layout_panel",
            "args": {"panel": panel_id, "avail_w": avail_w, "avail_h": avail_h, "ctx": ctx},
            "expected": rects,
        })
    out_path = os.path.join(ROOT, "test_fixtures", "algorithms", "panel_layout.json")
    _write(out_path, cases)
    print(f"wrote {len(cases)} cases -> {out_path}")

    # STATUS-flask 705 / #806's review: DIALOG plans, each at its declared
    # width (the width every shell plans it at), so the ports cannot drift on
    # them silently. Their own golden, as the panes have theirs (the frozen
    # ports' harnesses read panel_layout.json as panels only): `args.dialog`
    # names the dialog, whose `content` is planned through the same pass.
    dialogs = bundle["dialogs"]
    dl_cases = []
    for dialog_id in DIALOG_LAYOUT_SEED:
        d = dialogs[dialog_id]
        avail_w = d["width"]
        dl_cases.append({
            "name": f"{dialog_id}@{avail_w}",
            "function": "layout_panel",
            "args": {"dialog": dialog_id, "avail_w": avail_w, "avail_h": 0, "ctx": {}},
            "expected": layout_panel({"content": d["content"]}, avail_w, 0, {}),
        })
    dl_path = os.path.join(ROOT, "test_fixtures", "algorithms", "dialog_layout.json")
    _write(dl_path, dl_cases)
    print(f"wrote {len(dl_cases)} cases -> {dl_path}")

    # Widget-tree golden from the SAME seeds/ctx (the panel_widget_tree.json
    # gate had no generator, so it could drift undetected — finding #32). Each
    # app's cross_language_test asserts its widget_tree against this file.
    wt_cases = []
    for name, panel_id, _avail_w, _avail_h, ctx in SEED:
        tree = widget_tree(panels[panel_id], ctx)
        wt_cases.append({
            "name": panel_id,
            "function": "widget_tree",
            "args": {"panel": panel_id, "ctx": ctx},
            "expected": tree,
        })
    wt_path = os.path.join(ROOT, "test_fixtures", "algorithms", "panel_widget_tree.json")
    _write(wt_path, wt_cases)
    print(f"wrote {len(wt_cases)} cases -> {wt_path}")

    # Bind-VALUE golden, from BIND_SEED (its own seeds — see the module docs).
    bv_cases = []
    for name, panel_id, ctx in BIND_SEED:
        bv_cases.append({
            "name": name,
            "function": "bind_values",
            "args": {"panel": panel_id, "ctx": ctx},
            "expected": bind_values(panels[panel_id], ctx),
        })
    for name, dialog_id, ctx in DIALOG_BIND_SEED:
        bv_cases.append({
            "name": name,
            "function": "bind_values",
            "args": {"dialog": dialog_id, "ctx": ctx},
            "expected": bind_values(bundle["dialogs"][dialog_id], ctx),
        })
    bv_path = os.path.join(ROOT, "test_fixtures", "algorithms", "panel_bind_values.json")
    _write(bv_path, bv_cases)
    rows = sum(len(c["expected"]) for c in bv_cases)
    print(f"wrote {len(bv_cases)} cases ({rows} rows) -> {bv_path}")

    # Pane layout golden, from PANE_SEED (see the module docs).
    pane_cases = []
    for name, pane_id, avail_w, avail_h, ctx in PANE_SEED:
        pane_cases.append({
            "name": name,
            "function": "layout_panel",
            "args": {"pane": pane_id, "avail_w": avail_w, "avail_h": avail_h, "ctx": ctx},
            "expected": layout_panel(layout_pane(bundle, pane_id), avail_w, avail_h, ctx),
        })
    pane_path = os.path.join(ROOT, "test_fixtures", "algorithms", "pane_layout.json")
    _write(pane_path, pane_cases)
    print(f"wrote {len(pane_cases)} cases -> {pane_path}")
    # Initial state map: the reference's `state_defaults` over the bundle's
    # whole `state:` section. Each port compares the map its app STARTS from
    # (no document, no override) against it, so a port seeding a variable
    # natively, or dropping one, reds.
    from workspace_interpreter.loader import state_defaults
    sm = state_defaults(bundle["state"])
    sm_cases = [{"name": "no_document", "function": "initial_state_map",
                 "args": {}, "expected": {k: sm[k] for k in sorted(sm)}}]
    sm_path = os.path.join(ROOT, "test_fixtures", "algorithms", "initial_state_map.json")
    _write(sm_path, sm_cases)
    print(f"wrote {len(sm_cases)} cases ({len(sm)} variables) -> {sm_path}")
    # Dialog widget-tree golden: EVERY dialog in the bundle, sorted by id, with
    # an empty data scope. Derived from the bundle, never a typed list, so a new
    # dialog enters the golden when it enters the spec.
    dialogs = bundle["dialogs"]
    dt_cases = [{
        "name": dialog_id,
        "function": "widget_tree",
        "args": {"dialog": dialog_id, "ctx": {}},
        "expected": widget_tree(dialogs[dialog_id], {}),
    } for dialog_id in sorted(dialogs)]
    dt_path = os.path.join(ROOT, "test_fixtures", "algorithms", "dialog_widget_tree.json")
    _write(dt_path, dt_cases)
    print(f"wrote {len(dt_cases)} cases -> {dt_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
