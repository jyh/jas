"""Point-text ``text-anchor`` through the reference domain layer (PARAGRAPH.md §Storage).

Mirrors Rust's ``mod text_anchor_codec_tests`` (``jas_dioxus/src/geometry/svg.rs``)
plus a canonical ``test_json`` round trip: ``middle`` and ``end`` are read and
written back, ``start`` / absent / unknown normalise to the empty default and
are omitted from both SVG and canonical JSON so every existing golden stays
byte-identical, point-text bounds shift by ``anchor_shift(width)``, and text on
a path carries no anchor field.
"""

from __future__ import annotations

import os
import sys

_JAS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "jas"))
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

from geometry.element import Layer, Text, TextPath
from geometry.svg import document_to_svg, svg_to_document
from geometry.test_json import (
    document_to_test_json,
    test_json_to_document as _json_to_document,
)


def _text_of(attrs: str) -> Text:
    svg = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        f'<text x="100" y="50" font-size="10" {attrs}>ABCD</text></svg>'
    )
    doc = svg_to_document(svg)
    for layer in doc.layers:
        if isinstance(layer, Layer):
            for child in layer.children:
                if isinstance(child, Text):
                    return child
    raise AssertionError("expected a Text element")


def test_middle_and_end_are_read_and_start_is_the_default():
    assert _text_of('text-anchor="middle"').text_anchor == "middle"
    assert _text_of('text-anchor="end"').text_anchor == "end"
    assert _text_of('text-anchor=" middle "').text_anchor == "middle"
    assert _text_of('text-anchor="start"').text_anchor == ""
    assert _text_of("").text_anchor == ""
    assert _text_of('text-anchor="sideways"').text_anchor == ""


def test_an_anchor_is_written_back_and_read_again():
    for anchor in ("middle", "end"):
        svg = (
            '<?xml version="1.0" encoding="UTF-8"?>'
            '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
            f'<text x="100" y="50" font-size="10" text-anchor="{anchor}">ABCD</text></svg>'
        )
        doc = svg_to_document(svg)
        out = document_to_svg(doc)
        assert f'text-anchor="{anchor}"' in out, f"writer dropped `{anchor}`:\n{out}"
        again = svg_to_document(out)
        assert document_to_svg(again) == out, f"`{anchor}` is a fixpoint"


def test_no_anchor_writes_no_attribute():
    svg = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<text x="100" y="50" font-size="10" text-anchor="start">ABCD</text></svg>'
    )
    doc = svg_to_document(svg)
    assert "text-anchor" not in document_to_svg(doc)


def test_bounds_sit_where_the_anchor_puts_the_line():
    start = _text_of("")
    sx, sy, sw, sh = start.bounds()
    assert sw > 1.0, f"a measured width: {sw}"
    for attrs, k in (('text-anchor="middle"', 0.5), ('text-anchor="end"', 1.0)):
        x, y, w, h = _text_of(attrs).bounds()
        assert abs(x - (sx - k * sw)) < 1e-9, (
            f"{attrs}: left {x}, expected {sx - k * sw}"
        )
        assert (y, w, h) == (sy, sw, sh), f"{attrs}: only x moves"
    # Area text ignores text-anchor in bounds (its anchor_shift is always 0).
    area = _text_of('text-anchor="end" style="inline-size: 100px"')
    assert area.is_area_text
    assert area.text_anchor == "end"
    assert area.anchor_shift(50.0) == 0.0
    assert area.bounds()[0] == area.x


def test_canonical_json_carries_only_a_set_anchor():
    plain_svg = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<text x="1" y="5" font-size="10">A</text></svg>'
    )
    plain = document_to_test_json(svg_to_document(plain_svg))
    assert "text_anchor" not in plain, plain

    for anchor in ("middle", "end"):
        set_svg = (
            '<?xml version="1.0" encoding="UTF-8"?>'
            '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
            f'<text x="1" y="5" font-size="10" text-anchor="{anchor}">A</text></svg>'
        )
        encoded = document_to_test_json(svg_to_document(set_svg))
        assert f'"text_anchor":"{anchor}"' in encoded, encoded
        back = _json_to_document(encoded)
        assert document_to_test_json(back) == encoded, f"{anchor} JSON round trip"
        child = back.layers[0].children[0]
        assert isinstance(child, Text)
        assert child.text_anchor == anchor


def test_text_on_a_path_carries_no_anchor_field():
    svg = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<text font-size="12" text-anchor="end">'
        '<textPath path="M0,50 L100,50">D</textPath></text></svg>'
    )
    doc = svg_to_document(svg)
    tp = doc.layers[0].children[0]
    assert isinstance(tp, TextPath)
    assert not hasattr(tp, "text_anchor")
    assert "text_anchor" not in document_to_test_json(doc)
