"""Shared open-unread-notice corpus (``test_fixtures/svg_open_notice/unread_parts.json``)
against the Python reference SVG reader and workspace dialog spec (row 552).

Rust reads the same file in
``jas_dioxus/src/geometry/svg.rs::svg_open_unread_notice_corpus``
and Swift in
``JasSwift/Tests/Geometry/SvgTests.swift::svgOpenUnreadNoticeCorpus``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.expr import evaluate, evaluate_text
from workspace_interpreter.loader import load_workspace
from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

import geometry.svg as svg_mod

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_open_notice", "unread_parts.json")
EMPTY_LAYER_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_open_notice", "empty_svg_layer.json")
BROKEN_XML_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_open_notice", "broken_xml.json")


def _open_dialog_state(ws: dict, dialog_id: str, params: dict) -> dict:
    spec = ws["dialogs"][dialog_id]
    state = {}
    for k, defn in (spec.get("state") or {}).items():
        state[k] = defn.get("default") if isinstance(defn, dict) else defn
    resolved_params = {}
    for k, pdef in (spec.get("params") or {}).items():
        if k in params:
            resolved_params[k] = params[k]
        elif isinstance(pdef, dict) and "default" in pdef:
            resolved_params[k] = pdef["default"]
    init_map = spec.get("init") or {}
    # Two-pass init matching Rust/Swift
    deferred = []
    for k, expr_str in init_map.items():
        if "dialog." in expr_str:
            deferred.append((k, expr_str))
        else:
            ctx = {"state": {}, "dialog": dict(state), "param": dict(resolved_params)}
            state[k] = evaluate(expr_str, ctx).value
    for k, expr_str in deferred:
        ctx = {"state": {}, "dialog": dict(state), "param": dict(resolved_params)}
        state[k] = evaluate(expr_str, ctx).value
    return {"spec": spec, "state": state, "params": resolved_params}


def test_open_unread_notice_corpus():
    ws = load_workspace(os.path.join(REPO_ROOT, "workspace"))
    assert "open_unread_notice" in ws["dialogs"], "missing workspace/dialogs/open_unread_notice.yaml"
    spec = ws["dialogs"]["open_unread_notice"]
    assert spec["summary"] == "Some Parts Were Left Out"

    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 32

    unread_fn = getattr(svg_mod, "svg_unread_parts", None)
    assert unread_fn is not None, "jas/geometry/svg.py missing svg_unread_parts"

    text_nodes = [c for c in spec["content"]["children"] if c.get("type") == "text"]
    assert len(text_nodes) == 2, f"expected 2 text lines in dialog, got {len(text_nodes)}"

    for case in cases:
        name = case["name"]
        kinds = unread_fn(case["svg"])
        assert kinds == case["expected_kinds"], f"{name}: got kinds={kinds}, expected {case['expected_kinds']}"
        if not kinds:
            assert case["expected_sentence"] is None
            continue
        params = {k: True for k in kinds}
        params["can_overwrite"] = case["can_overwrite"]
        dlg = _open_dialog_state(ws, "open_unread_notice", params)
        ctx = {"state": {}, "dialog": dlg["state"], "param": dlg["params"]}
        line1 = evaluate_text(text_nodes[0]["content"], ctx)
        assert line1 == case["expected_sentence"], f"{name}: line1={line1!r}, expected {case['expected_sentence']!r}"
        vis2 = bool(evaluate(text_nodes[1]["bind"]["visible"], ctx).value)
        assert vis2 == case["expected_overwrite_visible"], f"{name}: overwrite visible={vis2}"
        line2 = evaluate_text(text_nodes[1]["content"], ctx)
        assert line2 == "If you save over it, they will be gone."

    # Verify all 26 unread kinds join cleanly in open_unread_notice.yaml.
    all_params = {
        k: True
        for k in (
            "image", "clip_path", "mask", "filter", "pattern", "marker",
            "foreign_object", "animation", "deep_groups", "external_stylesheet",
            "word_spacing", "text_places", "text_length", "vertical_text",
            "letter_order", "blending", "paint_order", "text_line_style",
            "long_dash_list", "motion_path", "text_features", "css_box",
            "use_cycle", "text_gradient", "unused_symbol", "missing_original",
        )
    }
    all_params["can_overwrite"] = True
    dlg_all = _open_dialog_state(ws, "open_unread_notice", all_params)
    ctx_all = {"state": {}, "dialog": dlg_all["state"], "param": dlg_all["params"]}
    assert evaluate_text(text_nodes[0]["content"], ctx_all) == (
        "This file has things that were left out: images, clipping paths, masks, "
        "filters, patterns, markers, embedded objects, animations, deeply nested groups, "
        "external stylesheets, word spacing, custom letter positions, fitted text lengths, "
        "vertical text, reordered text, blending, text paint order, text line styles, "
        "long dash patterns, motion paths, extra text features, CSS box styles, "
        "copies that lead back to themselves, gradients on text, unused symbols "
        "and copies whose original is missing."
    )


def test_open_unread_notice_deep_use_chain_and_cycles():
    # Row 552 (#1411 review): a 20,000-use chain must not overflow the stack,
    # and <use> cycles (2-node and self-use) must terminate with bounded visits.
    n = 20000
    defs = ['<image id="u0" width="10" height="10" href="x.png"/>']
    defs.extend(f'<use id="u{i}" href="#u{i - 1}"/>' for i in range(1, n + 1))
    chain_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg"><defs>'
        + "".join(defs)
        + f'</defs><use href="#u{n}"/></svg>'
    )
    parts1, visits1, total1 = svg_mod._svg_unread_parts_counted(chain_svg)
    assert parts1 == ["image"]
    assert visits1 <= total1 * 10

    two_cycle_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg">'
        '<defs><use id="a" href="#b"/><use id="b" href="#a"/></defs>'
        '<use href="#a"/></svg>'
    )
    parts2, visits2, total2 = svg_mod._svg_unread_parts_counted(two_cycle_svg)
    assert parts2 == ["use_cycle"]
    assert visits2 <= total2 * 10

    self_cycle_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg">'
        '<defs><use id="s" href="#s"/></defs>'
        '<use href="#s"/></svg>'
    )
    parts3, visits3, total3 = svg_mod._svg_unread_parts_counted(self_cycle_svg)
    assert parts3 == ["use_cycle"]
    assert visits3 <= total3 * 10


def test_empty_svg_layer_name_corpus():
    with open(EMPTY_LAYER_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 3
    for case in cases:
        name = case["name"]
        doc = svg_mod.svg_to_document(case["svg"])
        assert len(doc.layers) == 1, f"{name}: expected 1 layer, got {len(doc.layers)}"
        assert len(doc.layers[0].children) == 0, f"{name}: expected empty layer"
        assert doc.layers[0].name == case["expected_layer_name"], (
            f"{name}: got layer name {doc.layers[0].name!r}, expected {case['expected_layer_name']!r}"
        )


def test_broken_xml_corpus():
    with open(BROKEN_XML_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) == 153
    notice = data["refused_notice"]
    for case in cases:
        name = case["name"]
        svg = case["svg"]
        well_formed = case["well_formed"]
        got = svg_mod.try_svg_to_document(svg)
        if not well_formed:
            assert got is None, f"{name}: expected None from try_svg_to_document"
            fallback = svg_mod.svg_to_document(svg)
            assert len(fallback.layers) == 1, f"{name}: expected 1 layer"
            assert len(fallback.layers[0].children) == 0, f"{name}: expected empty layer"
            assert fallback.layers[0].name == "Layer", f"{name}: expected Layer fallback"
            assert svg_mod.open_svg_or_refuse(svg, notice["filename"]) == (None, {"filename": notice["filename"]}), name
        else:
            assert got is not None, f"{name}: expected Document from try_svg_to_document"
            want = (got, None) if case.get("opens", True) else (None, {"filename": notice["filename"]})
            assert svg_mod.open_svg_or_refuse(svg, notice["filename"]) == want, name
            count = sum(len(l.children) for l in got.layers)
            assert count == case["expected_elements"], (
                f"{name}: expected {case['expected_elements']} elements, got {count}"
            )


def test_a_refused_file_says_so():
    """What a person is told of a file that is not well-formed: ``open_refused_notice.yaml``, in the corpus's words."""
    with open(BROKEN_XML_PATH, encoding="utf-8") as f:
        want = json.load(f)["refused_notice"]
    ws = load_workspace(os.path.join(REPO_ROOT, "workspace"))
    spec = ws["dialogs"]["open_refused_notice"]
    assert spec["summary"] == want["summary"]

    def said(filename):
        _, params = svg_mod.open_svg_or_refuse("<svg", filename)
        dlg = _open_dialog_state(ws, "open_refused_notice", params)
        ctx = {"state": {}, "dialog": dlg["state"], "param": dlg["params"]}
        return [evaluate_text(c["content"], ctx) for c in spec["content"]["children"] if c.get("type") == "text"]

    assert said(want["filename"]) == want["lines"]
    # A file's name is a value, never an expression: "not finished.svg" is not `true`.
    assert len(want["names"]) == 8
    for name in want["names"]:
        assert said(name) == [line.replace(want["filename"], name) for line in want["lines"]], name


def test_undeclared_xlink_resolves_target_and_unread():
    """Row 860: undeclared ``xlink:href`` resolves its target and feeds unread-parts."""
    svg = '<svg xmlns="http://www.w3.org/2000/svg"><defs><rect id="r" width="10" height="10"/></defs><use xlink:href="#r"/></svg>'
    doc = svg_mod.try_svg_to_document(svg)
    assert doc is not None
    assert len(doc.layers) == 1 and len(doc.layers[0].children) == 1
    assert type(doc.layers[0].children[0]).__name__ == "Rect"

    unread_svg = '<svg xmlns="http://www.w3.org/2000/svg"><defs><image id="im" width="10" height="10" href="x.png"/></defs><use xlink:href="#im"/></svg>'
    assert svg_mod.svg_unread_parts(unread_svg) == ["image"]


def test_undeclared_layer_and_attlist_not_mended():
    """Row 860 review (line 306): synthetic xmlns added by the mend must not flip
    _is_old_jas_svg to miter 10, and sound SVGs (including DOCTYPE ATTLIST
    namespace declarations) must bypass the mend entirely."""
    undecl_layer = (
        '<svg xmlns="http://www.w3.org/2000/svg">'
        '<g inkscape:groupmode="layer" inkscape:label="Bg">'
        '<path d="M0 0 L10 0 L10 10" fill="none" stroke="black"/>'
        '</g></svg>'
    )
    doc = svg_mod.try_svg_to_document(undecl_layer)
    assert doc is not None
    assert doc.layers[0].name == "Bg"
    assert doc.layers[0].children[0].stroke.miter_limit == 4.0

    attlist_ink = (
        '<!DOCTYPE svg [<!ATTLIST svg xmlns:ink CDATA #FIXED '
        '"http://www.inkscape.org/namespaces/inkscape">]>'
        '<svg xmlns="http://www.w3.org/2000/svg">'
        '<g ink:groupmode="layer" ink:label="Bg"><rect width="10" height="10"/></g></svg>'
    )
    doc_ink = svg_mod.try_svg_to_document(attlist_ink)
    assert doc_ink is not None
    assert doc_ink.layers[0].name == "Bg"

    attlist_jas = (
        '<!DOCTYPE svg [<!ATTLIST svg xmlns:jas CDATA #FIXED '
        '"http://example.com/not-jas">]>'
        '<svg xmlns="http://www.w3.org/2000/svg" jas:note="1">'
        '<path d="M0 0 L10 0 L10 10" fill="none" stroke="black"/></svg>'
    )
    doc_jas = svg_mod.try_svg_to_document(attlist_jas)
    assert doc_jas is not None
    assert doc_jas.layers[0].children[0].stroke.miter_limit == 4.0

    # Sound files must not invoke _mend_svg_namespaces at all.
    calls = []
    orig = svg_mod._mend_svg_namespaces
    def spy(*a, **k):
        calls.append(1)
        return orig(*a, **k)
    svg_mod._mend_svg_namespaces = spy
    try:
        assert svg_mod.try_svg_to_document('<svg xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10"/></svg>') is not None
    finally:
        svg_mod._mend_svg_namespaces = orig
    assert calls == []


def test_a_refused_pasted_svg_says_so():
    """Row 862: a clipboard payload that begins as SVG yet is not well-formed
    XML opens ``open_refused_notice.yaml`` in the corpus's clipboard words; a
    well-formed SVG (including an empty one) and non-SVG text stay silent."""
    from document import op_apply as op_mod

    with open(BROKEN_XML_PATH, encoding="utf-8") as f:
        data = json.load(f)
    want = data["paste_refused_notice"]
    ws = load_workspace(os.path.join(REPO_ROOT, "workspace"))
    spec = ws["dialogs"]["open_refused_notice"]
    assert spec["summary"] == want["summary"]

    def said(params):
        dlg = _open_dialog_state(ws, "open_refused_notice", params)
        ctx = {"state": {}, "dialog": dlg["state"], "param": dlg["params"]}
        return [evaluate_text(c["content"], ctx) for c in spec["content"]["children"] if c.get("type") == "text"]

    for case in data["cases"]:
        name = case["name"]
        params = op_mod.paste_refused_notice_params(case["svg"])
        if not case["well_formed"]:
            if case.get("paste_as_svg", True):
                assert params is not None, f"{name}: expected paste notice params"
                assert said(params) == want["lines"], name
            else:
                assert params is None, f"{name}: expected no paste notice params"
        else:
            assert params is None, f"{name}: well-formed SVG must not show refused notice"

    for silent in (None, "", "hello from another app", "<b>not svg</b>", "   "):
        assert op_mod.paste_refused_notice_params(silent) is None, repr(silent)
    for key, svg in (("begins_as_svg", True), ("begins_as_text", False)):
        assert [t for t in want[key] if op_mod.clipboard_text_is_svg(t) != svg] == [], key
    marks = want["after_byte_order_marks"]
    assert [r for r in marks if op_mod.clipboard_text_is_svg("\ufeff" * r[0] + r[1]) != r[2]] == []
    assert len(marks) >= 3


def test_mend_svg_namespaces_linear_depth():
    """Row 876 / Row 882 MED-4: _mend_svg_namespaces tracks open prefix
    declarations by count in O(N) instead of scanning the scope stack per use."""
    import time

    # Scoped declaration inside a nested pair must stay in scope after the inner
    # element closes (count 2 -> 1), and leave scope after the outer closes (1 -> 0).
    nested_ok = '<svg xmlns="http://www.w3.org/2000/svg"><g xmlns:a="urn:a"><g xmlns:a="urn:b"></g><g a:k="1"/></g></svg>'
    assert svg_mod._mend_svg_namespaces(nested_ok) == nested_ok
    sibling_undecl = '<svg xmlns="http://www.w3.org/2000/svg"><g xmlns:a="urn:a"><g a:k="1"/></g><g a:k="2"/></svg>'
    assert 'xmlns:a="urn:undeclared:a"' in svg_mod._mend_svg_namespaces(sibling_undecl)

    depth = 20_000
    deep_svg = '<svg xmlns="http://www.w3.org/2000/svg">' + '<g a:k="1">' * depth + '</g>' * depth + '</svg>'
    t0 = time.perf_counter()
    mended = svg_mod._mend_svg_namespaces(deep_svg)
    elapsed = time.perf_counter() - t0
    assert 'xmlns:a="urn:undeclared:a"' in mended
    assert elapsed < 2.0, f"_mend_svg_namespaces took {elapsed:.2f}s for depth {depth} (expected < 2.0s)"


def test_old_jas_svg_with_bad_xml_char_keeps_miter_and_unread_parts():
    """Row 873(2): an old jas drawing carrying U+000B still opens with miter
    limit 10 and still reports its unread parts (both `_is_old_jas_svg` and
    `_svg_unread_parts_counted` go through `_svg_for_parser`, not raw text)."""
    old_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 100 100">'
        '<defs><filter id="f"/></defs>'
        '<path d="M0,0 L10,10" stroke="#000" filter="url(#f)"/>'
        '<text x="1" y="10">a\x0bb</text>'
        '</svg>'
    )
    assert svg_mod._is_old_jas_svg(old_svg) is True
    doc = svg_mod.svg_to_document(old_svg)
    assert doc.layers[0].children[0].stroke.miter_limit == 10.0
    parts, _, _ = svg_mod._svg_unread_parts_counted(old_svg)
    assert "filter" in parts, parts


def test_external_dtd_skipped_entities_and_leading_bom():
    """Row 893: direct Document assertions for skipped entities under an
    external DTD (attr, text, internal ref, CDATA/builtin preserved) and
    single leading BOM vs BOM after DOCTYPE."""
    # Leading BOM before DOCTYPE is valid; BOM after DOCTYPE is refused.
    ok_bom = '\ufeff<!DOCTYPE svg><svg xmlns="http://www.w3.org/2000/svg"><rect id="b1" width="10" height="10"/></svg>'
    doc_bom = svg_mod.try_svg_to_document(ok_bom)
    assert doc_bom is not None and doc_bom.layers[0].children[0].id == "b1"
    bad_bom = '<!DOCTYPE svg>\ufeff<svg xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10"/></svg>'
    assert svg_mod.try_svg_to_document(bad_bom) is None

    # External DTD: undeclared entities are skipped in attrs/text/internal refs,
    # while CDATA and predefined entities stay intact.
    attr_svg = '<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x.dtd"><svg xmlns="&g;http://www.w3.org/2000/svg"><rect id="&g;r1" width="10" height="10"/></svg>'
    doc_attr = svg_mod.try_svg_to_document(attr_svg)
    assert doc_attr is not None and doc_attr.layers[0].children[0].id == "r1"

    text_svg = '<!DOCTYPE svg SYSTEM "x.dtd"><svg xmlns="http://www.w3.org/2000/svg"><text x="10" y="20">a&g;b&amp;g;</text></svg>'
    doc_text = svg_mod.try_svg_to_document(text_svg)
    assert doc_text is not None and doc_text.layers[0].children[0].content == "ab&g;"

    cdata_svg = '<!DOCTYPE svg SYSTEM "x.dtd"><svg xmlns="http://www.w3.org/2000/svg"><text x="10" y="20"><![CDATA[a&g;b]]></text></svg>'
    doc_cdata = svg_mod.try_svg_to_document(cdata_svg)
    assert doc_cdata is not None and doc_cdata.layers[0].children[0].content == "a&g;b"

    ref_svg = '<!DOCTYPE svg SYSTEM "x.dtd" [<!ENTITY a "X&b;Y">]><svg xmlns="http://www.w3.org/2000/svg"><rect id="&a;" width="10" height="10"/></svg>'
    doc_ref = svg_mod.try_svg_to_document(ref_svg)
    assert doc_ref is not None and doc_ref.layers[0].children[0].id == "XY"
def test_unread_text_scan_linear_on_kept_blanks():
    """Row 905: svg_unread_parts stays linear on kept blanks with long dx/y lists
    (no cubic walk through anchor_resets_chunk inside has_vis_from)."""
    import time

    def make_dx_spaces(n: int, extra: str = "", dx_val: str = "0") -> str:
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9">'
            f'<text xml:space="preserve"{extra} x="1" y="5" dx="{" ".join([dx_val] * n)}">a{" " * n}</text></svg>'
        )

    def make_y_spaces(n: int, extra: str = "") -> str:
        return (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9">'
            f'<text xml:space="preserve"{extra} x="1" y="{" ".join(["5"] * n)}">a{" " * n}</text></svg>'
        )

    # Small guard first so a cubic regression fails immediately instead of hanging.
    for label, svg in (("dx-600", make_dx_spaces(600)), ("y-600", make_y_spaces(600))):
        t0 = time.perf_counter()
        got = svg_mod.svg_unread_parts(svg)
        dt = time.perf_counter() - t0
        assert got == [], (label, got)
        assert dt < 0.25, f"{label} took {dt:.3f}s (expected < 0.25s)"

    # 10,000 kept blanks must finish well under a second in both dx and y forms.
    for label, svg in (("dx-10000", make_dx_spaces(10_000)), ("y-10000", make_y_spaces(10_000))):
        t0 = time.perf_counter()
        got = svg_mod.svg_unread_parts(svg)
        dt = time.perf_counter() - t0
        assert got == [], (label, got)
        assert dt < 1.0, f"{label} took {dt:.3f}s (expected < 1.0s)"

    # Anchored/RTL kept blanks in a chunk with a preceding visible glyph still report text_places.
    assert svg_mod.svg_unread_parts(make_dx_spaces(200, ' text-anchor="middle"', "2")) == ["text_places"]
    assert svg_mod.svg_unread_parts(make_y_spaces(200, ' text-anchor="end"')) == ["text_places"]
    assert svg_mod.svg_unread_parts(make_dx_spaces(200, ' direction="rtl"', "2")) == ["text_places"]

    # Two chunks: chunk 0 is middle-anchored, chunk 1 starts a new x chunk with
    # text-anchor="start" and a trailing kept space carrying dx="0 2". Because
    # line_start_at resets at chunk 1, chunk 1 is start-anchored and stays silent.
    two_chunk = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
        '<text xml:space="preserve" x="10" y="20">'
        '<tspan text-anchor="middle">a</tspan>'
        '<tspan x="50" text-anchor="start" dx="0 2">b </tspan>'
        '</text></svg>'
    )
    assert svg_mod.svg_unread_parts(two_chunk) == []
