"""Shared SVG <style> CSS cascade corpus tests (row 619), and two spellings of one drawing (rows 638, 642)."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import document_to_svg, svg_to_document
from geometry.test_json import document_to_test_json, test_json_to_document

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "css_cascade.json")
GEOMETRY_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "css_geometry.json")
SPELLINGS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "spellings.json")
NAMES_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "family_names.json")
TRANSFORM_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "css_transform.json")
STROKE_BOX_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "stroke_box.json")


def test_svg_css_cascade_corpus():
    _each_twin(FIXTURE_PATH, 305)


def test_css_import_data_cost_bounded():
    """Row 779: deep nested and wide fanout data:text/css @import chains stay bounded."""
    import base64
    import time

    t0 = time.monotonic()
    # 20 levels deep (> CSS_IMPORT_MAX_DEPTH = 16); innermost must be clipped without hanging.
    inner = "rect{fill:#0000ff}"
    for _ in range(20):
        b64 = base64.b64encode(inner.encode("utf-8")).decode("ascii")
        inner = f'@import url("data:text/css;base64,{b64}");'
    svg_deep = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40">'
        f"<style>{inner}rect{{fill:#00aa00}}</style>"
        '<rect x="2" y="2" width="16" height="16"/></svg>'
    )
    doc_deep = svg_to_document(svg_deep)
    assert doc_deep.layers[0].children[0].fill.color.g > 0.5

    # 80 sibling data: imports (> CSS_IMPORT_MAX_COUNT = 64); first 64 apply, extras clipped.
    wide_css = "".join(
        f'@import url("data:text/css,rect{{fill:%23{i:02x}0000}}");' for i in range(1, 81)
    )
    svg_wide = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40">'
        f"<style>{wide_css}</style>"
        '<rect x="2" y="2" width="16" height="16"/></svg>'
    )
    doc_wide = svg_to_document(svg_wide)
    assert doc_wide.layers[0].children[0].fill is not None
    assert time.monotonic() - t0 < 5.0


def test_css_var_budget_counts_utf8_bytes():
    """Row 799: the 65,536-byte var() expansion budget counts UTF-8 bytes
    consistently across Python, Rust, and Swift (not Unicode code points)."""
    # 15 two-byte chars + 2 commas = 17 code points, 32 UTF-8 bytes.
    # Doubling 4^5 = 1024 -> --f is 17,408 code points / 32,768 UTF-8 bytes.
    # --h (2x --f) = 34,816 code points / 65,536 bytes (fits -> IACVT black).
    # --g (3x --f) = 52,224 code points (< 65,536!) / 98,304 bytes (> 65,536 -> fallback #0a0).
    base = "," + ("\u00e9" * 15) + ","
    decls = (
        f"--a:{base};"
        "--b:var(--a)var(--a)var(--a)var(--a);"
        "--c:var(--b)var(--b)var(--b)var(--b);"
        "--d:var(--c)var(--c)var(--c)var(--c);"
        "--e:var(--d)var(--d)var(--d)var(--d);"
        "--f:var(--e)var(--e)var(--e)var(--e);"
        "--h:var(--f)var(--f);"
        "--g:var(--f)var(--f)var(--f);"
    )
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40">'
        f'<rect x="4" y="4" width="16" height="16" fill="#c00" style="{decls}fill:var(--g,#0a0)"/>'
        f'<rect x="28" y="4" width="16" height="16" fill="#c00" style="{decls}fill:var(--h,#0a0)"/>'
        "</svg>"
    )
    twin = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40">'
        '<rect x="4" y="4" width="16" height="16" fill="#0a0"/>'
        '<rect x="28" y="4" width="16" height="16" fill="#000"/>'
        "</svg>"
    )
    assert document_to_test_json(svg_to_document(svg)) == document_to_test_json(svg_to_document(twin))


def test_r791_and_r816_pairs_fail_when_styles_dropped():
    """Row 816: every r791_* and r816_* cascade pair must fail a reader that drops <style> and style=''."""
    import re
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    vacuous = []
    for c in cases:
        name = c["name"]
        if not (name.startswith("r791_") or name.startswith("r816_")):
            continue
        bare = re.sub(r"<style\b[^>]*>.*?</style>|<style\b[^>]*/>", "", c["svg"], flags=re.S)
        bare = re.sub(r'\sstyle\s*=\s*("[^"]*"|\'[^\']*\')', "", bare)
        if document_to_test_json(svg_to_document(bare)) == document_to_test_json(svg_to_document(c["twin"])):
            vacuous.append(name)
    assert not vacuous, f"{len(vacuous)} pairs still pass with every style dropped: {vacuous}"


def test_css_nesting_and_layers_cost_bounded():
    """Row 742 v2: deep CSS nesting (`g{` x25, `& &{` x25, `&,&{` x18) and
    2,000 cascade layers over 300 rects must run in bounded time without
    exponential backtracking."""
    import time
    t0 = time.monotonic()
    deep_g = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style>'
        + "g{" * 25 + "rect{fill:#ff0000}" + "}" * 25
        + "</style>"
        + "<g>" * 100 + '<rect width="1" height="1"/>' + "</g>" * 100
        + "</svg>"
    )
    d1 = svg_to_document(deep_g)
    e = d1.layers[0]
    while getattr(e, "children", None):
        e = e.children[-1]
    assert e.fill is not None and e.fill.color.r == 1.0 and e.fill.color.g == 0.0

    amp_desc = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style><![CDATA['
        + "g{" + "& &{" * 25 + "rect{fill:#ff0000}" + "}" * 26
        + "]]></style>"
        + "<g>" * 40 + '<rect width="1" height="1"/>' + "</g>" * 40
        + "</svg>"
    )
    d2 = svg_to_document(amp_desc)
    e = d2.layers[0]
    while getattr(e, "children", None):
        e = e.children[-1]
    assert e.fill is not None and e.fill.color.r == 1.0 and e.fill.color.g == 0.0

    amp_list = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style><![CDATA['
        + "g{" + "&,&{" * 18 + "rect{fill:#ff0000}" + "}" * 19
        + "]]></style>"
        + "<g>" * 3 + '<rect width="1" height="1"/>' + "</g>" * 3
        + "</svg>"
    )
    d3 = svg_to_document(amp_list)
    e = d3.layers[0]
    while getattr(e, "children", None):
        e = e.children[-1]
    assert e.fill is not None and e.fill.color.r == 1.0 and e.fill.color.g == 0.0

    # The selector around a rule stands in it once for each `&`: 3^18 readings, if each is read again.
    for nest in ("&,&,&{", "&&&{"):
        shared = (
            '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style><![CDATA['
            + "rect{" + nest * 18 + "fill:#ff0000" + "}" * 19
            + ']]></style><rect width="1" height="1"/></svg>'
        )
        assert svg_to_document(shared).layers[0].children[-1].fill.color.r == 1.0

    many_layers = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style>'
        + "".join(f"@layer a{i}{{rect{{fill:#ff0000}}}}" for i in range(2000))
        + "</style>"
        + '<rect width="1" height="1"/>' * 300
        + "</svg>"
    )
    d4 = svg_to_document(many_layers)
    assert d4.layers[0].children[-1].fill.color.r == 1.0

    elapsed = time.monotonic() - t0
    assert elapsed < 10.0, f"CSS nesting/layers stress took {elapsed:.2f}s (limit 10.0s)"


def test_css_selector_combinator_cost_and_depth_bounded():
    """Row 741: long combinator chains and repeated ~ / descendant selectors
    must stay O(N) per step without blowing the recursion stack."""
    import time
    t0 = time.monotonic()
    deep_chain = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style>'
        + "+".join(["rect"] * 2000)
        + "{fill:#ff0000}</style>"
        + '<rect width="1" height="1"/>' * 2000
        + "</svg>"
    )
    svg_to_document(deep_chain)
    sib_stress = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style>'
        ".no~rect~rect~rect~rect{fill:#ff0000}</style>"
        + '<rect width="1" height="1"/>' * 300
        + "</svg>"
    )
    svg_to_document(sib_stress)
    desc_stress = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="40"><style>'
        ".no g g g g rect{fill:#ff0000}</style>"
        + "<g>" * 100
        + '<rect width="1" height="1"/>'
        + "</g>" * 100
        + "</svg>"
    )
    svg_to_document(desc_stress)
    elapsed = time.monotonic() - t0
    assert elapsed < 60.0, f"CSS combinator stress took {elapsed:.2f}s (limit 60.0s)"


def test_svg_css_geometry_corpus():
    _each_twin(GEOMETRY_PATH, 140)


def test_style_open_func_not_split_in_flatten_and_unread():
    from geometry.svg import _flatten_parse_style_map, _unread_parse_css_decls
    s = "width:calc(10px; height:5px"
    assert _flatten_parse_style_map(s) == {"width": "calc(10px; height:5px"}
    assert _unread_parse_css_decls(s) == {"width": "calc(10px; height:5px"}
    s2 = "width:calc(10px; height:5px); fill:#0a0"
    assert _flatten_parse_style_map(s2) == {"width": "calc(10px; height:5px)", "fill": "#0a0"}
    assert _unread_parse_css_decls(s2) == {"width": "calc(10px; height:5px)", "fill": "#0a0"}


def test_svg_spellings_corpus():
    _each_twin(SPELLINGS_PATH, 540)


def test_a_stroke_with_a_pattern_keeps_its_line():
    """Row 900: a pattern is not read, and its line stays, in black; a link to nothing has none."""
    src = (
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg">'
        '<defs><g><pattern id="p 1" width="4" height="4"/></g><s:pattern id="q"/></defs>'
        '<rect width="40" height="40" stroke-width="12" stroke="url(#p%201)"/><rect width="40" height="40" stroke-width="12" stroke="url(#q)"/><rect width="40" height="40" stroke-width="12" stroke="url(#no)"/></svg>'
    )
    said = [e.stroke and (e.stroke.color.to_rgba(), e.stroke.width) for e in svg_to_document(src).layers[0].children if hasattr(e, "stroke")]
    assert said == [((0.0, 0.0, 0.0, 1.0), 9.0), ((0.0, 0.0, 0.0, 1.0), 9.0), None]
    # The next file does not see the patterns of this one.
    after = '<svg xmlns="http://www.w3.org/2000/svg"><rect width="40" height="40" stroke-width="12" stroke="url(#q)"/></svg>'
    assert svg_to_document(after).layers[0].children[0].stroke is None


def test_text_range_translucent_color_folds_alpha_into_opacity():
    """Row 763: translucent fill/stroke on a text or textPath range folds color alpha into opacity."""
    from geometry.element import Text, TextPath
    from geometry.svg import document_to_svg, svg_to_document

    src = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="160" height="100">'
        '<text x="10" y="25" font-size="20" fill="rgba(0,0,200,.5)" stroke="rgba(0,0,200,.5)">A'
        '<tspan stroke-width="6" fill="rgba(9,9,9,.5)">B</tspan></text>'
        '<text font-size="20" fill="rgba(0,0,200,.5)" stroke="rgba(0,0,200,.5)">'
        '<textPath path="M10 75 L150 75">C<tspan stroke-width="4" fill="rgba(9,9,9,.5)" stroke="rgba(200,0,0,.5)">D</tspan></textPath></text>'
        '</svg>'
    )
    doc = svg_to_document(src)
    text_el = next(el for el in doc.layers[0].children if isinstance(el, Text))
    assert text_el.fill is not None and text_el.fill.color.alpha == 1.0 and abs(text_el.fill.opacity - 0.5) < 1e-9
    assert text_el.stroke is not None and text_el.stroke.color.alpha == 1.0 and abs(text_el.stroke.opacity - 0.5) < 1e-9
    ts = text_el.tspans[1]
    assert ts.fill is not None and ts.fill != "none"
    assert ts.fill.color.alpha == 1.0 and abs(ts.fill.opacity - 0.5) < 1e-9
    assert ts.stroke is not None and ts.stroke != "none"
    assert ts.stroke.color.alpha == 1.0 and abs(ts.stroke.opacity - 0.5) < 1e-9

    tp_el = next(el for el in doc.layers[0].children if isinstance(el, TextPath))
    tp_ts = tp_el.tspans[1]
    assert tp_ts.fill is not None and tp_ts.fill != "none"
    assert tp_ts.fill.color.alpha == 1.0 and abs(tp_ts.fill.opacity - 0.5) < 1e-9
    assert tp_ts.stroke is not None and tp_ts.stroke != "none"
    assert tp_ts.stroke.color.alpha == 1.0 and abs(tp_ts.stroke.opacity - 0.5) < 1e-9

    saved1 = document_to_svg(doc)
    saved2 = document_to_svg(svg_to_document(saved1))
    assert saved1 == saved2


def test_textpath_empty_path_stays_empty_and_empty_href_unread():
    """Row 798: path="" href="#p" stays empty (SVG 2), and href="" xlink:href="#r" does not report pattern unread."""
    from geometry.element import TextPath
    from geometry.svg import svg_to_document, svg_unread_parts

    empty_path_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<defs><path id="p" d="M10 60 H110"/></defs>'
        '<text font-size="14"><textPath path="" href="#p">HI</textPath></text></svg>'
    )
    doc = svg_to_document(empty_path_svg)
    tp = next(el for el in doc.layers[0].children if isinstance(el, TextPath))
    assert len(tp.d) == 0

    unread_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100">'
        '<defs><pattern id="pat" width="10" height="10"><rect width="10" height="10"/></pattern>'
        '<rect id="r" width="20" height="20" fill="url(#pat)"/></defs>'
        '<use href="" xlink:href="#r"/></svg>'
    )
    assert svg_unread_parts(unread_svg) == []


def test_textpath_negative_startoffset_and_spoof_guard():
    """Row 818: negative startOffset round-trips, zero/near-zero omits startOffset,
    and spoofed _jas_tp_offset_px is ignored."""
    from geometry.element import TextPath
    from geometry.svg import document_to_svg, svg_to_document

    neg_svg = '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="-10" font-size="14"><textPath path="M15 40 L115 40">HIL</textPath></text></svg>'
    doc = svg_to_document(neg_svg)
    tp = next(el for el in doc.layers[0].children if isinstance(el, TextPath))
    assert abs(tp.start_offset - (-0.1)) < 1e-9
    saved = document_to_svg(doc)
    assert 'startOffset="-10%"' in saved, saved
    doc2 = svg_to_document(saved)
    tp2 = next(el for el in doc2.layers[0].children if isinstance(el, TextPath))
    assert abs(tp2.start_offset - (-0.1)) < 1e-9

    from dataclasses import replace
    zero_svg = '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14"><textPath path="M15 40 L115 40">HIL</textPath></text></svg>'
    zdoc = svg_to_document(zero_svg)
    assert "startOffset=" not in document_to_svg(zdoc)
    ztp = next(el for el in zdoc.layers[0].children if isinstance(el, TextPath))
    zdoc = replace(zdoc, layers=(replace(zdoc.layers[0], children=(replace(ztp, start_offset=-1e-9),)),))
    assert "startOffset=" not in document_to_svg(zdoc)

    spoof_svg = '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14"><textPath path="M15 40 L115 40" _jas_tp_offset_px="50">HIL</textPath></text></svg>'
    spoof_doc = svg_to_document(spoof_svg)
    spoof_tp = next(el for el in spoof_doc.layers[0].children if isinstance(el, TextPath))
    assert abs(spoof_tp.start_offset) < 1e-9


def test_textpath_deep_links_cost_bounded():
    """Row 792 cure 6: deeply nested <a> wrappers around <textPath> must be
    classified in one linear bottom-up pass (not O(N^2) per level)."""
    import time
    n = 6000
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="140">'
        '<defs><path id="p" d="M15 40L105 40"/></defs>'
        '<text x="10" y="90">'
        + "<a>" * n + 'A<textPath href="#p">HIL</textPath>B' + "</a>" * n
        + "</text></svg>"
    )
    t0 = time.monotonic()
    doc = svg_to_document(svg)
    elapsed = time.monotonic() - t0
    assert doc.layers and doc.layers[0].children
    assert elapsed < 5.0, f"deep nested <a> around <textPath> took {elapsed:.2f}s (limit 5.0s)"


def test_textpath_pathlength_boundary_cases():
    """Row 769: startOffset length scaling by pathLength in viewBox, <use>, overflow, and spoof guard."""
    from geometry.element import TextPath
    from geometry.svg import svg_to_document

    # viewBox scaling preserves user-unit startOffset / pathLength ratio.
    vb_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200" viewBox="0 0 200 100">'
        '<defs><path id="p" d="M15 30L105 30" pathLength="100"/></defs>'
        '<text font-size="14"><textPath href="#p" startOffset="50">Hi</textPath></text></svg>'
    )
    vb_doc = svg_to_document(vb_svg)
    vb_tp = [e for e in vb_doc.layers[0].children if isinstance(e, TextPath)]
    assert len(vb_tp) == 1
    assert abs(vb_tp[0].start_offset - 0.5) < 1e-9

    # <use> containing <textPath> still scales by referenced pathLength.
    use_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<defs><path id="p" d="M15 30L105 30" pathLength="100"/>'
        '<g id="g"><text font-size="14"><textPath href="#p" startOffset="25">Hi</textPath></text></g></defs>'
        '<use href="#g"/></svg>'
    )
    use_doc = svg_to_document(use_svg)
    use_tp = [e for c in use_doc.layers[0].children for e in getattr(c, "children", [c]) if isinstance(e, TextPath)]
    assert len(use_tp) == 1
    assert abs(use_tp[0].start_offset - 0.25) < 1e-9

    # pathLength="0" with nonzero startOffset drops text even with text-anchor="end",
    # and tiny pathLength overflowing to infinity also drops text.
    drop_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<defs><path id="z" d="M15 30L105 30" pathLength="0"/>'
        '<path id="tiny" d="M15 60L105 60" pathLength="1e-320"/></defs>'
        '<text font-size="14" text-anchor="end"><textPath href="#z" startOffset="50">A</textPath></text>'
        '<text font-size="14"><textPath href="#tiny" startOffset="50">B</textPath></text></svg>'
    )
    assert len(svg_to_document(drop_svg).layers[0].children) == 0

    # Spoofed internal _jas_path_len attribute on inline <textPath> is stripped and ignored.
    spoof_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<text font-size="14"><textPath path="M15 30L105 30" _jas_path_len="100" startOffset="45">Hi</textPath></text></svg>'
    )
    spoof_tp = [e for e in svg_to_document(spoof_svg).layers[0].children if isinstance(e, TextPath)]
    assert len(spoof_tp) == 1
    assert abs(spoof_tp[0].start_offset - 0.5) < 1e-9


def test_textpath_text_anchor_codec_and_roundtrip():
    """Row 770: text-anchor on <textPath> (middle/end, by length and percent)."""
    from geometry.svg import document_to_svg, svg_to_document
    from geometry.test_json import document_to_test_json, test_json_to_document

    with open(SPELLINGS_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    pair = next(c for c in cases if c["name"] == "textpath_text_anchor_middle_and_end_percent_and_length")
    got = document_to_test_json(svg_to_document(pair["svg"]))
    want = document_to_test_json(svg_to_document(pair["twin"]))
    assert got == want
    assert got.count('"text_anchor":"middle"') == 2, got
    assert got.count('"text_anchor":"end"') == 3, got
    assert document_to_test_json(test_json_to_document(got)) == got

    for anchor in ("middle", "end"):
        src = (
            f'<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
            f'<text font-size="14" text-anchor="{anchor}">'
            f'<textPath path="M10 50L190 50" startOffset="50%">HILHIL</textPath></text></svg>'
        )
        out = document_to_svg(svg_to_document(src))
        assert f'text-anchor="{anchor}"' in out, out
        assert document_to_svg(svg_to_document(out)) == out

    plain_src = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<text font-size="14" text-anchor="start">'
        '<textPath path="M10 50L190 50" startOffset="50%">HILHIL</textPath></text></svg>'
    )
    plain_doc = svg_to_document(plain_src)
    assert "text-anchor" not in document_to_svg(plain_doc)
    assert "text_anchor" not in document_to_test_json(plain_doc)


def test_link_fragment_id_edge_cases():
    from geometry.svg import _link_fragment_id, _link_to, svg_unread_parts
    assert _link_fragment_id("") is None
    assert _link_fragment_id("#") is None
    assert _link_fragment_id("g") is None
    assert _link_fragment_id("#g") == "g"
    assert _link_fragment_id("  #g  ") == "g"
    assert _link_fragment_id("##h") == "#h"
    assert _link_fragment_id("#a%20b") == "a b"
    assert _link_fragment_id("#a%2520b") == "a%20b"
    assert _link_fragment_id("#%67") == "g"
    assert _link_fragment_id("#%C3%A9") == "é"
    assert _link_fragment_id("#%c3%a9") == "é"
    assert _link_fragment_id("#é%20a") == "é a"
    assert _link_fragment_id("#a%b") == "a%b"
    assert _link_fragment_id("#a%") == "a%"
    assert _link_fragment_id("#a%2") == "a%2"
    assert _link_fragment_id("#a%2z") == "a%2z"
    assert _link_fragment_id("#a+b") == "a+b"
    assert _link_fragment_id("#g\nh") == "gh"
    assert _link_fragment_id("#g\th") == "gh"
    assert _link_fragment_id("#g\rh") == "gh"
    assert _link_fragment_id("#a%\t20b") == "a b"
    assert _link_fragment_id("#g%09h") == "g\th"
    assert _link_fragment_id("# g") == " g"
    assert _link_fragment_id("#g ") == "g"
    assert _link_fragment_id("#g%20") == "g "
    assert _link_fragment_id("#%FF") == "\u00ff"
    assert _link_fragment_id("#%C3%20") == "\u00c3 "
    assert _link_fragment_id("#%EF%BB%BFa") == "\ufeffa"
    # An id that ends in a tab is read back from its own attribute with a space there.
    assert _link_to("a\t") == "#a%20" and _link_to("a\tb") == "#a\tb"
    # Unread-parts traversal follows percent-decoded <use> and pattern url()
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg">'
        '<defs><pattern id="p 1" width="4" height="4"/>'
        '<g id="u 1"><rect width="10" height="10" fill="url(#p%201)"/></g></defs>'
        '<use href="#u%201"/></svg>'
    )
    assert "pattern" in svg_unread_parts(svg)


def test_color_from_hex_rejects_short_and_multi_hash():
    from geometry.element import Color
    assert Color.from_hex("#f0a") is None
    assert Color.from_hex("###ff0000") is None
    assert Color.from_hex("#ff0000") is not None


def test_svg_css_transform_corpus():
    _each_twin(TRANSFORM_PATH, 143)


def _in_family(attribute):
    """A text, a range of a text and a type on a path in the family `attribute`."""
    from xml.sax.saxutils import quoteattr
    f = quoteattr(attribute)
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">'
            f'<text x="1" y="20" font-size="12" font-family={f}>Hi</text>'
            f'<text x="1" y="40" font-size="12" font-family="Courier">a<tspan font-family={f}>b</tspan></text>'
            f'<text font-size="12" font-family={f}><textPath path="M0,60 L90,60">Hi</textPath></text></svg>')


def test_family_names_corpus():
    """Row 707: a name CSS cannot take bare is saved in quotes, and read without them."""
    import re
    from xml.sax.saxutils import unescape

    with open(NAMES_PATH, encoding="utf-8") as f:
        data = json.load(f)
    assert len(data["saved"]) >= 23 and len(data["read"]) >= 10
    plain = document_to_test_json(svg_to_document(_in_family("Zzz")))
    assert plain.count('"Zzz"') == 3
    wrong = []

    def reads_as(svg, family, what):
        got = json.loads(document_to_test_json(svg_to_document(svg)))
        if got != json.loads(plain.replace('"Zzz"', json.dumps(family))):
            wrong.append(f"{what}: {re.findall('font_family.{,60}', json.dumps(got, ensure_ascii=False))}")

    for c in data["read"]:
        reads_as(_in_family(c["attribute"]), c["family"], f"read {c['attribute']}")
    for c in data["saved"]:
        saved = document_to_svg(test_json_to_document(plain.replace('"Zzz"', json.dumps(c["family"]))))
        said = [unescape(v, {"&quot;": '"', "&apos;": "'"}) for v in re.findall(r' font-family="([^"]*)"', saved)]
        if [v for v in said if v != "Courier"] != [c["attribute"]] * 3:
            wrong.append(f"saved {c['family']}: {said}, want {c['attribute']}")
        reads_as(saved, c["family"], f"saved and opened {c['family']}")
    assert not wrong, f"{len(wrong)} wrong:\n" + "\n".join(wrong)


def test_svg_css_stroke_box_corpus():
    _each_twin(STROKE_BOX_PATH, 83)


def test_font_shorthand_cascade_and_attr_ignored():
    """Row 875: CSS `font` shorthand cascades in source/specificity/origin order
    against `font-size` and resets omitted longhands; XML `font="..."` is ignored;
    `calc(...)`, `var(...)`, `revert-layer`, and invalid `font` follow Chrome."""
    from geometry.element import Rect, Text
    from geometry.svg import svg_to_document

    def first_text(body: str) -> Text:
        doc = svg_to_document(f'<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160">{body}</svg>')
        return next(el for el in doc.layers[0].children if isinstance(el, Text))

    def first_rect(body: str) -> Rect:
        doc = svg_to_document(f'<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160">{body}</svg>')
        return next(el for el in doc.layers[0].children if isinstance(el, Rect))

    # Sheet `font` beats presentation `font-size="40"`; inline beats sheet; later wins.
    t1 = first_text('<style>.t{font:18px serif}</style><text class="t" font-size="40" x="10" y="60">H</text>')
    assert abs(t1.font_size - 13.5) < 1e-6 and t1.font_family == "serif"
    r1 = first_rect('<style>.t{font-size:40px}</style><rect class="t" style="font:18px serif" x="1em" y="0" width="2em" height="1em"/>')
    assert abs(r1.x - 13.5) < 1e-6 and abs(r1.width - 27.0) < 1e-6
    t2 = first_text('<style>.t{font-size:40px;font:18px serif}</style><text class="t" x="10" y="60">H</text>')
    assert abs(t2.font_size - 13.5) < 1e-6
    t3 = first_text('<style>.t{font:18px serif;font-size:40px}</style><text class="t" x="10" y="60">H</text>')
    assert abs(t3.font_size - 30.0) < 1e-6 and t3.font_family == "serif"

    # XML `font="..."` attribute is ignored on `<svg>`, `<rect>`, and `<text>`.
    t_attr = first_text('<text font="18px serif" x="10" y="60">H</text>')
    assert abs(t_attr.font_size - 12.0) < 1e-6
    doc_root_attr = svg_to_document('<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" font="24px Arial"><rect x="1rem" y="0" width="10" height="10"/></svg>')
    r_root = next(el for el in doc_root_attr.layers[0].children if isinstance(el, Rect))
    assert abs(r_root.x - 12.0) < 1e-6

    # `calc(...)` in size and line-height, spaces around `/`, and `var(...)` valid + IACVT.
    t_calc = first_text('<text style="font:bold calc(10px + 14px) / 1.5 serif" x="10" y="60">H</text>')
    assert abs(t_calc.font_size - 18.0) < 1e-6 and t_calc.font_weight == "bold" and t_calc.font_family == "serif" and t_calc.line_height == "27pt"
    t_var_ok = first_text('<text style="font-size:40px;--f:italic 24px serif;font:var(--f)" x="10" y="60">H</text>')
    assert abs(t_var_ok.font_size - 18.0) < 1e-6 and t_var_ok.font_style == "italic" and t_var_ok.font_family == "serif"
    t_var_bad = first_text('<text style="font-size:40px;--f:bogus;font:var(--f)" x="10" y="60">H</text>')
    assert abs(t_var_bad.font_size - 12.0) < 1e-6

    # `revert-layer` rolls all font longhands back to the lower layer (direct and via `var()`).
    t_rl = first_text('<style>@layer a{text{font-size:36px;font-weight:bold}}@layer b{text{font:18px serif;font:revert-layer}}</style><text x="10" y="60">H</text>')
    assert abs(t_rl.font_size - 27.0) < 1e-6 and t_rl.font_weight == "bold"
    t_rl_var = first_text('<style>@layer a{text{font-size:36px}}@layer b{text{font:18px serif;font:var(--undef, revert-layer)}}</style><text x="10" y="60">H</text>')
    assert abs(t_rl_var.font_size - 27.0) < 1e-6

    # CSS-wide keywords, prefix keywords (`normal`, `small-caps`, `condensed`, `oblique`, `oblique 15deg`, numeric weight),
    # tight `size/line`, `line-height` length & `normal`, size keyword `large`, and `0` size/line.
    doc_inh = svg_to_document('<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160"><g font-size="30" font-weight="bold"><text style="font-size:10px;font:inherit" x="10" y="60">H</text></g></svg>')
    t_inh = next(el for el in doc_inh.layers[0].children if isinstance(el, Text))
    assert abs(t_inh.font_size - 22.5) < 1e-6 and t_inh.font_weight == "bold"
    t_full = first_text('<text style="font:normal small-caps condensed 300 20px/1.5 serif" x="10" y="60">H</text>')
    assert abs(t_full.font_size - 15.0) < 1e-6 and t_full.font_variant == "small-caps" and t_full.font_weight == "300" and t_full.line_height == "22.5pt"
    t_obl = first_text('<text style="font:oblique 15deg large/24px serif" x="10" y="60">H</text>')
    assert abs(t_obl.font_size - 13.5) < 1e-6 and t_obl.font_style == "oblique 15deg" and t_obl.line_height == "18pt"
    t_obl2 = first_text('<text line-height="2" style="font:oblique 18px/normal serif" x="10" y="60">H</text>')
    assert abs(t_obl2.font_size - 13.5) < 1e-6 and t_obl2.font_style == "oblique" and t_obl2.line_height == ""
    t_zero = first_text('<text font-size="40" style="font:0/0 serif" x="10" y="60">H</text>')
    assert abs(t_zero.font_size - 0.0) < 1e-6 and t_zero.font_family == "serif"

    # Invalid `font` shorthands are dropped without clobbering earlier `font-size`.
    for bad in (
        "20 serif", "20px/bogus serif", "italic oblique 20px serif", "bold 700 20px serif",
        "small-caps small-caps 20px serif", "condensed expanded 20px serif",
        "normal normal normal normal normal 20px serif", "bold", "18px",
        "18px/ serif", "18px/-1 serif", "-10px serif", "calc(10 + 10) serif", "18px inherit",
        "var(not-custom)",
    ):
        tb = first_text(f'<text font-size="40" style="font:{bad}" x="10" y="60">H</text>')
        assert abs(tb.font_size - 30.0) < 1e-6, f"{bad}: got {tb.font_size}"

    # Omitted longhands reset presentation attributes (`font-weight`, `font-style`, `font-variant`).
    t_rst = first_text('<text font-weight="bold" font-style="italic" font-variant="small-caps" style="font:20px serif" x="10" y="60">H</text>')
    assert abs(t_rst.font_size - 15.0) < 1e-6 and t_rst.font_weight == "normal" and t_rst.font_style == "normal" and t_rst.font_variant == ""

    # Row 875 v2 (five review points + line-height bogus/negative):
    # 1. Pure-number calc() line-height in shorthand and longhand, plus bogus/-1 dropped and calc(-1) -> 0pt.
    t_lh_sh = first_text('<text style="font:18px/calc(1 + 1) serif" x="10" y="60">H</text>')
    assert abs(t_lh_sh.font_size - 13.5) < 1e-6 and t_lh_sh.font_family == "serif" and t_lh_sh.line_height == "27pt"
    t_lh_ln = first_text('<text style="font-size:18px;line-height:calc(1 + 1)" x="10" y="60">H</text>')
    assert abs(t_lh_ln.font_size - 13.5) < 1e-6 and t_lh_ln.line_height == "27pt"
    t_lh_bad = first_text('<text style="font-size:18px;line-height:2;line-height:bogus;line-height:-1;line-height:calc(1 + 1px)" x="10" y="60">H</text>')
    assert t_lh_bad.line_height == "27pt"
    t_lh_neg = first_text('<text style="font-size:18px;line-height:calc(-1)" x="10" y="60">H</text>')
    assert t_lh_neg.line_height == "0pt"

    # 2. No-space quote and closing-paren token boundaries.
    t_q1 = first_text('<text style="font:18px&#39;Courier New&#39;" x="10" y="60">H</text>')
    assert abs(t_q1.font_size - 13.5) < 1e-6 and t_q1.font_family == "'Courier New'"
    t_q2 = first_text('<text style="font:18px/1.5&#39;Courier New&#39;" x="10" y="60">H</text>')
    assert abs(t_q2.font_size - 13.5) < 1e-6 and t_q2.line_height == "20.25pt" and t_q2.font_family == "'Courier New'"
    t_q3 = first_text('<text style="font:calc(18px)serif" x="10" y="60">H</text>')
    assert abs(t_q3.font_size - 13.5) < 1e-6 and t_q3.font_family == "serif"

    # 3. Generic family + trailing word rejected in font and font-family; non-generic + generic accepted.
    for bad_fam in ("serif serif", "serif sans", "math x", "system-ui x", "fantasy one", "-webkit-body x"):
        tf_sh = first_text(f'<text font-size="40" font-family="Georgia" style="font:18px {bad_fam}" x="10" y="60">H</text>')
        assert abs(tf_sh.font_size - 30.0) < 1e-6 and tf_sh.font_family == "Georgia", f"shorthand {bad_fam}"
        tf_ln = first_text(f'<text style="font-family:Georgia;font-family:{bad_fam}" x="10" y="60">H</text>')
        assert tf_ln.font_family == "Georgia", f"longhand {bad_fam}"
    tf_ok1 = first_text('<text style="font:18px Arial serif" x="10" y="60">H</text>')
    assert abs(tf_ok1.font_size - 13.5) < 1e-6 and tf_ok1.font_family == "Arial serif"
    tf_ok2 = first_text('<text style="font:18px ui-serif x" x="10" y="60">H</text>')
    assert abs(tf_ok2.font_size - 13.5) < 1e-6 and tf_ok2.font_family == "ui-serif x"

    # 4. `oblique 0` rejected in both font and font-style; `oblique 0deg` normalizes to `normal`.
    t_ob0 = first_text('<text font-size="40" style="font-style:italic;font-style:oblique 0;font:oblique 0 18px serif" x="10" y="60">H</text>')
    assert abs(t_ob0.font_size - 30.0) < 1e-6 and t_ob0.font_style == "italic"
    t_ob0d = first_text('<text style="font:oblique 0deg 18px serif" x="10" y="60">H</text>')
    assert abs(t_ob0d.font_size - 13.5) < 1e-6 and t_ob0d.font_style == "normal"

    # 5. `<tspan style="font:inherit|unset|revert|var(--missing)|initial">` does not leak CSS-wide keywords.
    t_sp = first_text(
        '<text font-family="Georgia" font-size="24" font-weight="bold" font-style="italic">'
        'A<tspan style="font:inherit">B</tspan><tspan style="font:unset">C</tspan>'
        '<tspan style="font:revert">D</tspan><tspan style="font:var(--missing)">E</tspan>'
        '<tspan style="font:initial">F</tspan></text>'
    )
    for sp in t_sp.tspans[1:5]:
        assert sp.font_family is None and sp.font_weight is None and sp.font_style is None and sp.font_variant is None
    sp_init = t_sp.tspans[5]
    assert sp_init.font_family == "sans-serif" and abs(sp_init.font_size - 12.0) < 1e-6
    assert sp_init.font_weight == "normal" and sp_init.font_style == "normal" and sp_init.font_variant == "normal"


def _each_twin(path, floor):
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= floor

    wrong = []
    for c in cases:
        name = c["name"]
        got = document_to_test_json(svg_to_document(c["svg"]))
        want = document_to_test_json(svg_to_document(c["twin"]))
        if got != want:
            wrong.append(f"{name}: differs from its twin\n  got ={got}\n  want={want}")
    assert not wrong, f"{len(wrong)}/{len(cases)} cases failed:\n" + "\n".join(wrong)


def test_xlink_href_resolved_by_namespace_uri():
    """Rows 869 & 882 MED-3: XLink href is resolved by namespace URI, not literal prefix."""
    from geometry.element import ReferenceElem, Rect, TextPath
    from geometry.svg import try_svg_to_document, svg_unread_parts

    # Alternate prefix (ElementTree style: xmlns:ns1="http://www.w3.org/1999/xlink").
    svg_ns1 = (
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:ns1="http://www.w3.org/1999/xlink" width="200" height="120">'
        '<defs>'
        '<rect id="r" x="10" y="10" width="30" height="30" fill="#cc2222" stroke="none"/>'
        '<linearGradient id="base"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient>'
        '<linearGradient id="g" ns1:href="#base" x1="0" y1="0" x2="100" y2="0" gradientUnits="userSpaceOnUse"/>'
        '<path id="p" d="M10 90 L110 90"/>'
        '</defs>'
        '<use ns1:href="#r"/>'
        '<rect x="10" y="50" width="80" height="20" fill="url(#g)"/>'
        '<text font-size="14"><textPath ns1:href="#p">Hi</textPath></text>'
        '</svg>'
    )
    doc = try_svg_to_document(svg_ns1)
    assert doc is not None
    kids = doc.layers[0].children
    assert isinstance(kids[0], ReferenceElem) and kids[0].target == "r"
    assert isinstance(kids[1], Rect) and kids[1].fill_gradient is not None
    assert len(kids[1].fill_gradient.stops) >= 2
    assert isinstance(kids[2], TextPath) and len(kids[2].d) >= 2

    # Wrong namespace URI on prefix `xlink` (including non-URI `h tp://x`): ignored everywhere.
    for bad_uri in ("http://x", "http://www.w3.org/1999/xlink/", "https://www.w3.org/1999/xlink", "h tp://x"):
        svg_bad = (
            f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="{bad_uri}" width="200" height="120">'
            '<defs>'
            '<rect id="r" x="10" y="10" width="30" height="30" fill="#cc2222" stroke="none"/>'
            '<linearGradient id="base"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient>'
            '<linearGradient id="g" xlink:href="#base" x1="0" y1="0" x2="100" y2="0" gradientUnits="userSpaceOnUse"/>'
            '<path id="p" d="M10 90 L110 90"/>'
            '<image id="im" width="10" height="10" href="x.png"/>'
            '</defs>'
            '<use xlink:href="#r"/>'
            '<rect x="10" y="50" width="80" height="20" fill="url(#g)"/>'
            '<text font-size="14"><textPath xlink:href="#p">Hi</textPath></text>'
            '<use xlink:href="#im"/>'
            '</svg>'
        )
        bad_doc = try_svg_to_document(svg_bad)
        assert bad_doc is not None, bad_uri
        bkids = bad_doc.layers[0].children
        assert isinstance(bkids[0], ReferenceElem) and bkids[0].target == "", bad_uri
        assert isinstance(bkids[1], Rect) and bkids[1].fill_gradient is None, bad_uri
        assert isinstance(bkids[2], TextPath) and len(bkids[2].d) == 0, bad_uri
        assert svg_unread_parts(svg_bad) == [], bad_uri

    # Internal marker name in raw SVG cannot be spoofed.
    spoof = (
        '<svg xmlns="http://www.w3.org/2000/svg"><defs>'
        '<rect id="r" width="10" height="10" fill="red" stroke="none"/>'
        '</defs><use _jas_xlink_href="#r"/></svg>'
    )
    spoof_doc = try_svg_to_document(spoof)
    assert spoof_doc is not None
    assert isinstance(spoof_doc.layers[0].children[0], ReferenceElem)
    assert spoof_doc.layers[0].children[0].target == ""

    # Deep-group flattening preserves ns1:href target even after outer <g> disappears.
    deep = (
        '<svg xmlns="http://www.w3.org/2000/svg"><defs>'
        '<rect id="r" width="10" height="10" fill="red" stroke="none"/>'
        '</defs><g xmlns:ns1="http://www.w3.org/1999/xlink">'
        + '<a ns1:href="https://example.com">' * 66
        + '<use ns1:href="#r"/>'
        + '</a>' * 66
        + '</g></svg>'
    )
    deep_doc = try_svg_to_document(deep)
    assert deep_doc is not None
    found_ref = None
    stack = list(deep_doc.layers)
    while stack:
        el = stack.pop()
        if isinstance(el, ReferenceElem):
            found_ref = el
            break
        for ch in getattr(el, "children", ()):
            stack.append(ch)
    assert found_ref is not None and found_ref.target == "r"


def test_polygon_and_polyline_fill_rule_evenodd():
    """Item 190: fill-rule='evenodd' on <polygon>/<polyline> lowers to evenodd Path and round-trips through save."""
    from geometry.element import ClosePath, FillRule, LineTo, MoveTo, Path, Polygon, Polyline, Rect
    from geometry.svg import document_to_svg, svg_to_document, svg_unread_parts

    pg_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120">'
        '<polygon points="60,10 100,105 15,45 105,45 20,105" fill="#d33" fill-rule="evenodd"/>'
        '</svg>'
    )
    assert svg_unread_parts(pg_svg) == []
    pg_doc = svg_to_document(pg_svg)
    pg_el = pg_doc.layers[0].children[0]
    assert isinstance(pg_el, Path)
    assert pg_el.fill_rule == FillRule.EVENODD
    assert isinstance(pg_el.d[0], MoveTo) and isinstance(pg_el.d[-1], ClosePath) and len(pg_el.d) == 6
    pg_saved = document_to_svg(pg_doc)
    assert 'fill-rule="evenodd"' in pg_saved
    pg_rt = svg_to_document(pg_saved).layers[0].children[0]
    assert isinstance(pg_rt, Path) and pg_rt.fill_rule == FillRule.EVENODD and isinstance(pg_rt.d[-1], ClosePath)

    pl_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120">'
        '<polyline points="60,10 100,105 15,45 105,45 20,105" fill="#d33" stroke="#115" stroke-width="4" fill-rule="evenodd"/>'
        '</svg>'
    )
    assert svg_unread_parts(pl_svg) == []
    pl_doc = svg_to_document(pl_svg)
    pl_el = pl_doc.layers[0].children[0]
    assert isinstance(pl_el, Path)
    assert pl_el.fill_rule == FillRule.EVENODD
    assert isinstance(pl_el.d[0], MoveTo) and isinstance(pl_el.d[-1], LineTo) and len(pl_el.d) == 5
    pl_saved = document_to_svg(pl_doc)
    assert 'fill-rule="evenodd"' in pl_saved
    assert "Z" not in pl_saved
    pl_rt = svg_to_document(pl_saved).layers[0].children[0]
    assert isinstance(pl_rt, Path) and pl_rt.fill_rule == FillRule.EVENODD and not any(isinstance(c, ClosePath) for c in pl_rt.d)

    # Nonzero / omitted fill-rule stays Polygon / Polyline.
    keep_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120">'
        '<polygon points="0,0 10,0 10,10" fill="#d33" fill-rule="nonzero"/>'
        '<polyline points="0,0 10,0 10,10" fill="#d33"/>'
        '</svg>'
    )
    keep_kids = svg_to_document(keep_svg).layers[0].children
    assert isinstance(keep_kids[0], Polygon)
    assert isinstance(keep_kids[1], Polyline)

    # Empty and single-point evenodd polygon/polyline do not crash.
    edge_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120">'
        '<polygon points="" fill-rule="evenodd"/>'
        '<polyline points="" fill-rule="evenodd"/>'
        '<polygon points="10,20" fill-rule="evenodd"/>'
        '<polyline points="10,20" fill-rule="evenodd"/>'
        '</svg>'
    )
    edge_kids = svg_to_document(edge_svg).layers[0].children
    assert all(isinstance(k, Path) and k.fill_rule == FillRule.EVENODD for k in edge_kids)
    assert len(edge_kids[0].d) == 0 and len(edge_kids[1].d) == 0
    assert len(edge_kids[2].d) == 2 and isinstance(edge_kids[2].d[0], MoveTo) and isinstance(edge_kids[2].d[1], ClosePath)
    assert len(edge_kids[3].d) == 1 and isinstance(edge_kids[3].d[0], MoveTo)

    # Inside <clipPath>, clip-rule (default nonzero) still overrides fill-rule="evenodd".
    clip_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120">'
        '<defs><clipPath id="c"><polygon points="60,10 100,105 15,45 105,45 20,105" fill-rule="evenodd"/></clipPath></defs>'
        '<rect width="120" height="120" fill="#d33" clip-path="url(#c)"/>'
        '</svg>'
    )
    clipped = svg_to_document(clip_svg).layers[0].children[0]
    assert isinstance(clipped, Rect) and clipped.mask is not None
    clip_shape = clipped.mask.subtree
    assert isinstance(clip_shape, Path) and clip_shape.fill_rule == FillRule.NONZERO

    # Live <defs> polygon master with fill-rule="evenodd" keeps evenodd on the symbol master.
    sym_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120">'
        '<defs><polygon id="star" points="60,10 100,105 15,45 105,45 20,105" fill="#d33" stroke="none" fill-rule="evenodd"/></defs>'
        '<use href="#star"/>'
        '</svg>'
    )
    sym_doc = svg_to_document(sym_svg)
    assert len(sym_doc.symbols) == 1
    assert isinstance(sym_doc.symbols[0], Path) and sym_doc.symbols[0].fill_rule == FillRule.EVENODD


