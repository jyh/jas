"""SVG 2 section 9.3.9 damaged path data conformance (row 592c).

Drives ``test_fixtures/path_data/damaged_paths.json`` (curated syntax faults
plus seeded random damaged paths verified against headless Chrome) through
``geometry.svg.svg_to_document`` and pins bounded linear-time termination on
pathological path strings.
"""

from __future__ import annotations

import json
import os
import sys
import time

_JAS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "jas"))
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

from geometry.element import ClosePath, CurveTo, LineTo, MoveTo, Path, QuadTo
from geometry.svg import _parse_path_d, svg_to_document

_FIXTURE_PATH = os.path.join(
    os.path.dirname(__file__), "..", "..", "test_fixtures", "path_data", "damaged_paths.json"
)


def _xml_attr(s: str) -> str:
    return (
        s.replace("&", "&amp;")
        .replace('"', "&quot;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("\t", "&#9;")
        .replace("\n", "&#10;")
        .replace("\r", "&#13;")
    )


def _parse_via_svg(d: str):
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">'
        f'<path d="{_xml_attr(d)}"/>'
        "</svg>"
    )
    doc = svg_to_document(svg)
    elem = doc.layers[0].children[0]
    assert isinstance(elem, Path)
    return elem.d


def _kinds(cmds) -> str:
    m = {MoveTo: "M", LineTo: "L", CurveTo: "C", QuadTo: "Q", ClosePath: "Z"}
    return "".join(m[type(c)] for c in cmds)


def _coords(cmd) -> tuple[float, ...]:
    if isinstance(cmd, (MoveTo, LineTo)):
        return (cmd.x, cmd.y)
    if isinstance(cmd, CurveTo):
        return (cmd.x1, cmd.y1, cmd.x2, cmd.y2, cmd.x, cmd.y)
    if isinstance(cmd, QuadTo):
        return (cmd.x1, cmd.y1, cmd.x, cmd.y)
    return ()


def test_damaged_path_data_matches_chrome_fixture():
    with open(_FIXTURE_PATH, encoding="utf-8") as f:
        fx = json.load(f)
    cases = fx["cases"]
    assert len(cases) >= fx["min_vectors"]

    for case in cases:
        name = case["name"]
        got = _parse_via_svg(case["d"])
        want = _parse_via_svg(case["expected_d"])
        assert len(got) == case["expected_count"], (
            f"{name}: got {len(got)} segments ({_kinds(got)!r}), "
            f"expected {case['expected_count']} ({case['expected_kinds']!r}) for d={case['d']!r}"
        )
        assert _kinds(got) == case["expected_kinds"], (
            f"{name}: got kinds {_kinds(got)!r}, expected {case['expected_kinds']!r} for d={case['d']!r}"
        )
        assert len(got) == len(want), f"{name}: parsed vs expected_d length mismatch"
        for idx, (a, b) in enumerate(zip(got, want)):
            assert type(a) is type(b), f"{name}[{idx}]: {type(a)} != {type(b)}"
            for ca, cb in zip(_coords(a), _coords(b)):
                assert abs(ca - cb) < 1e-3, (
                    f"{name}[{idx}]: coordinate mismatch {a} vs {b} for d={case['d']!r}"
                )


def test_damaged_path_data_is_linear_on_pathological_inputs():
    # Also verify non-XML control whitespace directly on _parse_path_d.
    assert _kinds(_parse_path_d("M10 10\x0cL50 10")) == "ML"
    assert _kinds(_parse_path_d("M10 10\x0bL50 10")) == "M"

    t0 = time.monotonic()
    assert _kinds(_parse_path_d("M0 0L9 9Z " + "30 " * 5000)) == "MLZ"
    assert _parse_path_d("M" * 20000) == ()
    assert _parse_path_d("1 " * 20000) == ()
    assert _parse_path_d(",," * 20000) == ()
    assert _kinds(_parse_path_d("M10 10 " + "L20 20 " * 2000 + "X " + "L30 30 " * 2000)) == "M" + "L" * 2000
    elapsed = time.monotonic() - t0
    assert elapsed < 2.0, f"path parser took {elapsed:.2f}s on bounded pathological inputs"
