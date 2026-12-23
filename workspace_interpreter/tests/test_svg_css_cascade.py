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
    _each_twin(FIXTURE_PATH, 61)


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
    _each_twin(GEOMETRY_PATH, 137)


def test_style_open_func_not_split_in_flatten_and_unread():
    from geometry.svg import _flatten_parse_style_map, _unread_parse_css_decls
    s = "width:calc(10px; height:5px"
    assert _flatten_parse_style_map(s) == {"width": "calc(10px; height:5px"}
    assert _unread_parse_css_decls(s) == {"width": "calc(10px; height:5px"}
    s2 = "width:calc(10px; height:5px); fill:#0a0"
    assert _flatten_parse_style_map(s2) == {"width": "calc(10px; height:5px)", "fill": "#0a0"}
    assert _unread_parse_css_decls(s2) == {"width": "calc(10px; height:5px)", "fill": "#0a0"}


def test_svg_spellings_corpus():
    _each_twin(SPELLINGS_PATH, 359)


def test_link_fragment_id_edge_cases():
    from geometry.svg import _link_fragment_id, svg_unread_parts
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
    _each_twin(TRANSFORM_PATH, 131)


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
