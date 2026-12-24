"""Point-text ``text-anchor`` through the reference domain layer (PARAGRAPH.md §Storage).

Mirrors Rust's ``mod text_anchor_codec_tests`` (``jas_dioxus/src/geometry/svg.rs``)
plus a canonical ``test_json`` round trip: ``middle`` and ``end`` are read and
written back, ``start`` / absent / unknown normalise to the empty default and
are omitted from both SVG and canonical JSON so every existing golden stays
byte-identical, point-text bounds shift by ``anchor_shift(width)``, and text on
a path carries its own ``text_anchor`` field (row 770).
"""

from __future__ import annotations

from contextlib import contextmanager
import json
import os
import sys
import types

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


def test_text_on_a_path_carries_anchor_field():
    svg = (
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<text font-size="12" text-anchor="end">'
        '<textPath path="M0,50 L100,50">D</textPath></text></svg>'
    )
    doc = svg_to_document(svg)
    tp = doc.layers[0].children[0]
    assert isinstance(tp, TextPath)
    assert tp.text_anchor == "end"
    assert '"text_anchor":"end"' in document_to_test_json(doc)

    plain = svg_to_document(
        '<?xml version="1.0" encoding="UTF-8"?>'
        '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">'
        '<text font-size="12" text-anchor="start">'
        '<textPath path="M0,50 L100,50">D</textPath></text></svg>'
    )
    assert plain.layers[0].children[0].text_anchor == ""
    assert "text_anchor" not in document_to_test_json(plain)


@contextmanager
def _fake_pyside6(app_kind: str):
    """Temporarily install a fake ``PySide6.QtGui`` in ``sys.modules``.

    ``QFontMetricsF`` raises ``AssertionError`` (not ``RuntimeError``, matching
    Qt's C++ ``qFatal`` abort that ``except RuntimeError`` cannot catch) if
    constructed without a running ``QGuiApplication``.
    """
    class FakeQCoreApplication:
        pass

    class FakeQGuiApplication(FakeQCoreApplication):
        _instance: object | None = None

        @staticmethod
        def instance():
            return FakeQGuiApplication._instance

    class FakeQApplication(FakeQGuiApplication):
        pass

    if app_kind == "none":
        FakeQGuiApplication._instance = None
    elif app_kind == "core":
        FakeQGuiApplication._instance = FakeQCoreApplication()
    elif app_kind == "qapp":
        FakeQGuiApplication._instance = FakeQApplication()
    else:
        raise ValueError(app_kind)

    class FakeQFont:
        def __init__(self, family: str, size: int):
            self.family = family
            self.size = size
            self.bold = False
            self.italic = False

        def setBold(self, val: bool):
            self.bold = val

        def setItalic(self, val: bool):
            self.italic = val

    class FakeQFontMetricsF:
        def __init__(self, font: FakeQFont):
            if not isinstance(FakeQGuiApplication.instance(), FakeQGuiApplication):
                raise AssertionError(
                    "QFontDatabase: Must construct a QGuiApplication before "
                    "accessing QFontDatabase"
                )
            self._font = font

        def horizontalAdvance(self, text: str) -> float:
            return len(text) * 10.0

    fake_qtgui = types.ModuleType("PySide6.QtGui")
    fake_qtgui.QFont = FakeQFont
    fake_qtgui.QFontMetricsF = FakeQFontMetricsF
    fake_qtgui.QGuiApplication = FakeQGuiApplication

    fake_pyside6 = types.ModuleType("PySide6")
    fake_pyside6.QtGui = fake_qtgui

    missing = object()
    saved = {
        name: sys.modules.get(name, missing)
        for name in ("PySide6", "PySide6.QtGui")
    }
    sys.modules["PySide6"] = fake_pyside6
    sys.modules["PySide6.QtGui"] = fake_qtgui
    try:
        yield
    finally:
        for name, orig in saved.items():
            if orig is missing:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = orig


def test_bounds_falls_back_without_qguiapplication_when_pyside6_is_installed():
    from document.document import Document

    t = Text(x=100.0, y=50.0, font_size=10.0, content="ABCD", text_anchor="middle")
    doc = Document(layers=(Layer(children=(t,)),))

    # No QGuiApplication -> must not construct QFontMetricsF; uses stub width
    # (4 * 10.0 * 0.6 = 24.0, middle shift = -12.0).
    with _fake_pyside6("none"):
        assert t.bounds() == (88.0, 50.0, 24.0, 10.0)
        svg = document_to_svg(doc)
        assert 'text-anchor="middle"' in svg

    # Plain QCoreApplication (not a QGuiApplication) -> must also fall back.
    with _fake_pyside6("core"):
        assert t.bounds() == (88.0, 50.0, 24.0, 10.0)

    # Running QApplication (subclass of QGuiApplication) -> uses QFontMetricsF
    # (4 * 10.0 = 40.0, middle shift = -20.0).
    with _fake_pyside6("qapp"):
        assert t.bounds() == (80.0, 50.0, 40.0, 10.0)


def test_point_text_bounds_width_is_the_widest_line_bit_for_bit():
    """Shared row-414 fixture: point-text bounds are
    ``(x + anchor_shift(wmax), y, wmax, height)`` (its ``_doc``) EXACTLY under
    this port's own measurer, never ``right - left``.
    """
    fixture_path = os.path.join(
        os.path.dirname(__file__),
        "..",
        "..",
        "test_fixtures",
        "text_bounds",
        "point_text_widths.json",
    )
    with open(fixture_path, encoding="utf-8") as f:
        fx = json.load(f)
    contents = fx["contents"]
    xs = fx["x"]
    sizes = fx["font_size"]
    anchors = fx["text_anchor"]
    y = float(fx["y"])
    combinations = fx["combinations"]
    loaded = 0
    cases = 0
    for c in contents:
        lines = c.split("\n") if c else [""]
        for x in xs:
            x_f = float(x)
            for size in sizes:
                size_f = float(size)
                for anchor in anchors:
                    t = Text(
                        x=x_f,
                        y=y,
                        content=c,
                        font_size=size_f,
                        text_anchor=anchor,
                    )
                    wmax = max(t.measure_line_widths(lines))
                    bx, by, bw, bh = t.bounds()
                    cases += 1
                    if (x_f + wmax) - x_f != wmax:
                        loaded += 1
                    assert bw == wmax, (
                        f"{c!r} x {x_f} size {size_f} anchor {anchor!r}: "
                        f"width {bw!r}, widest line {wmax!r}"
                    )
                    assert bx == x_f + t.anchor_shift(wmax), (
                        f"{c!r} x {x_f} anchor {anchor!r}: "
                        f"left {bx!r}, expected {x_f + t.anchor_shift(wmax)!r}"
                    )
                    height = size_f + (len(lines) - 1) * (size_f * 120 / 100)
                    assert by == y and bh == height, (
                        f"{c!r} x {x_f} size {size_f} anchor {anchor!r}: "
                        f"y/h {(by, bh)!r}, expected {(y, height)!r}"
                    )
    assert cases == combinations, (
        f"ran {cases} of the fixture's {combinations} combinations"
    )
    assert loaded > 0, (
        "no case in the grid separates (x + w) - x from w: "
        "the subject is not loaded"
    )


def test_point_text_height_is_the_lines_the_canvas_draws():
    """``text_session/lines.json`` (TYPE_TOOL.md, Where the lines and the caret
    are): the box is as high as the lines are, whatever sets them apart. The
    caret, and how wide the box is when something moves its letters, are the two
    apps' to read: this reference measures no letter by itself."""
    fixture_path = os.path.join(
        os.path.dirname(__file__), "..", "..", "test_fixtures", "text_session", "lines.json")
    with open(fixture_path, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    seen = 0
    for c in cases:
        if c["height"] is None:
            continue
        doc = svg_to_document(
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 400" width="400" height="400"><g>'
            + c["text"] + "</g></svg>")
        _, _, _, height = doc.layers[0].children[0].bounds()
        assert abs(height - c["height"]) < 1e-6, f"{c['name']}: {height} high, not {c['height']}"
        seen += 1
    assert seen >= 21, f"only {seen} cases name a height"


def test_moved_ranges_box_matches_same_as():
    """Row 603: ``paint/text.json``'s moved cases (``dx`` and a range's own
    transform) put the text's box, caret and hit-test where its letters are
    drawn, derived from ``same_as``."""
    from algorithms.text_layout import is_nudged, moved_caret, moved_hit_test, moved_ranges
    fixture_path = os.path.join(
        os.path.dirname(__file__), "..", "..", "test_fixtures", "paint", "text.json")
    with open(fixture_path, encoding="utf-8") as f:
        cases = {c["name"]: c for c in json.load(f)["cases"]}

    def open_svg(body: str):
        return svg_to_document(
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 200" width="400" height="200">'
            + body + "</svg>")

    def elem_box(elem):
        x, y, w, h = elem.bounds()
        if elem.transform is None:
            return (x, y, x + w, y + h)
        pts = [elem.transform.apply_point(px, py) for px in (x, x + w) for py in (y, y + h)]
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        return (min(xs), min(ys), max(xs), max(ys))

    for name in ("moved_along", "a_range_with_its_own_transform",
                 "moved_along_from_the_end", "moved_along_and_raised"):
        c = cases[name]
        drawn_doc = open_svg(c["drawn"])
        same_doc = open_svg(c["same_as"])
        drawn_t = drawn_doc.layers[0].children[0]
        got = elem_box(drawn_t)
        same_boxes = [elem_box(ch) for ch in same_doc.layers[0].children]
        want = (
            min(b[0] for b in same_boxes),
            min(b[1] for b in same_boxes),
            max(b[2] for b in same_boxes),
            max(b[3] for b in same_boxes),
        )
        assert all(abs(a - b) < 1e-4 for a, b in zip(got, want)), (
            f"{name}: box {got} != same_as {want}"
        )
        # Caret and hit-test for every cursor position 0..=n, derived from `same_as`.
        ranges = moved_ranges(drawn_t, drawn_t.face_measurer)
        same_carets = []
        same_children = same_doc.layers[0].children
        for k, st in enumerate(same_children):
            sx, sy, sw, sh = st.bounds()
            cw = sw / len(st.content)
            limit = len(st.content) + 1 if k + 1 == len(same_children) else len(st.content)
            for j in range(limit):
                p0 = (sx + j * cw, sy)
                p1 = (sx + j * cw, sy + sh)
                if st.transform is not None:
                    p0 = st.transform.apply_point(*p0)
                    p1 = st.transform.apply_point(*p1)
                same_carets.append((p0, p1))
        assert len(same_carets) == len(drawn_t.content) + 1
        for i, (want_top, want_bot) in enumerate(same_carets):
            got_top, got_bot = moved_caret(drawn_t, ranges, i)
            assert all(abs(a - b) < 1e-4 for a, b in (
                (got_top[0], want_top[0]), (got_top[1], want_top[1]),
                (got_bot[0], want_bot[0]), (got_bot[1], want_bot[1]),
            )), f"{name}[{i}]: caret {(got_top, got_bot)} != {(want_top, want_bot)}"
            mid = ((want_top[0] + want_bot[0]) * 0.5, (want_top[1] + want_bot[1]) * 0.5)
            at = moved_hit_test(drawn_t, ranges, mid[0], mid[1])
            assert at == i, f"{name}[{i}]: moved_hit_test({mid}) = {at}, want {i}"

    # Control: area text with `dx` is NOT nudged.
    frame_doc = open_svg(cases["a_range_moved_along_in_a_frame"]["drawn"])
    assert not is_nudged(frame_doc.layers[0].children[0])


def test_row575_python_text_bounds_and_layout_probes():
    """Row 575 items (7), (8), (10), (11), (12) in the Python reference."""
    import math
    from geometry.element import Text, _percent
    from algorithms.text_layout import build_paragraph_segments, layout_with_paragraphs

    def open_svg(inner: str):
        return svg_to_document(
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 400" width="400" height="400"><g>'
            + inner + "</g></svg>")

    # (7) baseline-shift moves point text's box y.
    raised = open_svg('<text x="100" y="200" font-family="Arial" font-size="40" baseline-shift="40pt">ab</text>').layers[0].children[0]
    assert abs(raised.bounds()[1] - 86.0) < 1e-4, f"(7) raised y={raised.bounds()[1]}, want 86.0"

    # (8) Empty text with paragraph wrapper preserves alignment / indent / bullet.
    centred = open_svg(
        '<text x="100" y="200" font-size="40" style="inline-size: 400px; white-space: pre-wrap;" jas:box-height="200">'
        '<tspan jas:role="paragraph" text-align="center"></tspan><tspan></tspan></text>'
    ).layers[0].children[0]
    segs = build_paragraph_segments(centred.tspans, centred.content, True)
    lay = layout_with_paragraphs(centred.content, centred.width, 36.0, segs, lambda s: len(s) * 18.0)
    assert abs(lay.lines[0].width - 150.0) < 1e-4, f"(8) empty centred width={lay.lines[0].width}, want 150.0"

    # (10) Scale 0, negative, NaN, inf fall back to 1.0.
    for bad in ("0", "-100", "nan", "inf"):
        assert _percent(bad) == 1.0, f"(10) _percent({bad!r})={_percent(bad)}, want 1.0"

    # (11) jas:box-height="nan" / "inf" fall back to finite positive height.
    for bad in ("nan", "inf"):
        t = open_svg(
            f'<text x="10" y="30" font-size="16" style="inline-size: 110px; white-space: pre-wrap;" jas:box-height="{bad}">ete a Noel</text>'
        ).layers[0].children[0]
        assert math.isfinite(t.height) and 0 < t.height < 1e6, f"(11) box-height={bad} -> {t.height}"

    # (12) line_height with trailing whitespace parses as pt, not Auto.
    h = Text(x=0, y=0, content="ab\ncd", font_size=20.0, line_height="40pt ").bounds()[3]
    assert abs(h - 60.0) < 1e-6, f"(12) line_height='40pt ' -> height={h}, want 60.0"


def test_styled_point_text_bounds_follow_the_law():
    """Runs test_fixtures/text_bounds/styled_point_text_bounds.json across all three ports."""
    from geometry.element import Text

    fixture_path = os.path.join(
        os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))),
        "test_fixtures",
        "text_bounds",
        "styled_point_text_bounds.json",
    )
    with open(fixture_path, "r", encoding="utf-8") as f:
        fx = json.load(f)

    def plain_cw(size: float) -> float:
        return Text(x=0.0, y=0.0, content="a", font_family="Courier New", font_size=size).bounds()[2]

    cw30, cw21, cw60 = plain_cw(30.0), plain_cw(21.0), plain_cw(60.0)
    assert len(fx["cases"]) >= 9
    for c in fx["cases"]:
        name = c["name"]
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" '
            f'viewBox="0 0 400 400" width="400" height="400"><g>{c["svg"]}</g></svg>'
        )
        doc = svg_to_document(svg)
        bx, by, bw, bh = doc.layers[0].children[0].bounds()
        want_l = c["left_base"] + c["left_cw30"] * cw30
        want_t = c["top"]
        want_w = (
            c["width_base"]
            + c["width_cw30"] * cw30
            + c["width_cw21"] * cw21
            + c["width_cw60"] * cw60
        )
        want_h = c["height"]
        assert abs(bx - want_l) < 1e-4, f"{name}: left {bx}, want {want_l}"
        assert abs(by - want_t) < 1e-4, f"{name}: top {by}, want {want_t}"
        assert abs(bw - want_w) < 1e-4, f"{name}: width {bw}, want {want_w}"
        assert abs(bh - want_h) < 1e-4, f"{name}: height {bh}, want {want_h}"


def test_letter_spacing_follows_grapheme_clusters():
    """Runs test_fixtures/text_bounds/letter_spacing_graphemes.json across all three ports."""
    fixture_path = os.path.join(
        os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))),
        "test_fixtures",
        "text_bounds",
        "letter_spacing_graphemes.json",
    )
    with open(fixture_path, "r", encoding="utf-8") as f:
        fx = json.load(f)

    spacing_em = fx["spacing_em"]
    font_size_svg = fx["font_size_svg"]
    cases = fx["cases"] + fx["cases_unicode_17"]
    assert len(cases) >= 39

    from algorithms.text_layout import add_grapheme_spacing, letter_widths

    unit_meas = lambda s: len(s) * 10.0

    def load_text(text: str, ls: str = "", anchor: str = ""):
        attrs = f'x="16" y="64" font-family="Arial" font-size="{font_size_svg}"'
        if ls:
            attrs += f' letter-spacing="{ls}"'
        if anchor:
            attrs += f' text-anchor="{anchor}"'
        svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" '
            f'viewBox="0 0 400 400" width="400" height="400"><g><text {attrs}>{text}</text></g></svg>'
        )
        return svg_to_document(svg).layers[0].children[0]

    for c in cases:
        name = c["name"]
        text = c["text"]
        want_spacings = c["expected_spacings"]
        plain = load_text(text)
        zero = load_text(text, ls="0em")
        spaced = load_text(text, ls=f"{spacing_em}em")
        assert zero.bounds() == plain.bounds(), f"{name}: 0em must equal unspaced bit-for-bit"

        spacing_px = spacing_em * spaced.font_size
        plain_w = plain.bounds()[2]
        spaced_w = spaced.bounds()[2]
        got_spacings = (spaced_w - plain_w) / spacing_px
        assert abs(got_spacings - want_spacings) < 1e-6, (
            f"{name}: spacings={got_spacings}, want {want_spacings} "
            f"(plain_w={plain_w}, spaced_w={spaced_w}, spacing_px={spacing_px})"
        )

        # Centred line's left shifts by half the added spacing.
        mid_plain = load_text(text, anchor="middle")
        mid_spaced = load_text(text, ls=f"{spacing_em}em", anchor="middle")
        want_shift = -0.5 * want_spacings * spacing_px
        got_shift = mid_spaced.bounds()[0] - mid_plain.bounds()[0]
        assert abs(got_shift - want_shift) < 1e-6, (
            f"{name}: middle anchor shift={got_shift}, want {want_shift}"
        )

        # Type on a path / letter widths: add_grapheme_spacing advance matches expected_spacings.
        base_w = letter_widths(text, unit_meas)
        spaced_w_vec = add_grapheme_spacing(text, base_w, spacing_px)
        got_path_spacings = (sum(spaced_w_vec) - sum(base_w)) / spacing_px
        assert abs(got_path_spacings - want_spacings) < 1e-6, (
            f"{name}: add_grapheme_spacing spacings={got_path_spacings}, want {want_spacings}"
        )


def test_virama_joined_clusters_corpus():
    """Runs test_fixtures/text_bounds/virama_joined_clusters.json (Row 710 / 701 (c))."""
    from algorithms.text_layout import (
        add_grapheme_spacing,
        grapheme_end_indices,
        layout,
        letter_widths,
        shaped_letters,
    )
    from algorithms.path_text_layout import layout_path_text
    from geometry.element import LineTo, MoveTo

    fixture_path = os.path.join(
        os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))),
        "test_fixtures",
        "text_bounds",
        "virama_joined_clusters.json",
    )
    with open(fixture_path, "r", encoding="utf-8") as f:
        fx = json.load(f)

    spacing_px = fx["spacing_px"]
    cases = fx["cases"]
    assert len(cases) >= 14

    for c in cases:
        name = c["name"]
        text = c["text"]
        uax = c["uax_clusters"]
        want_shaped = c["expected_shaped"]
        want_spacings = c["expected_spacings"]
        whole_w = c["whole_width"]
        table = c["widths"]

        def face_measure(s: str, _t=table) -> float:
            if s in _t:
                return _t[s]
            return sum(_t.get(ch, 10.0) for ch in s)

        # 1. Shaped clusters join only when the face joins after a virama.
        got_shaped = [piece for _, piece in shaped_letters(text, face_measure)]
        assert got_shaped == want_shaped, f"{name}: shaped={got_shaped}, want {want_shaped}"

        # 2. Non-joining face control: every string stays at UAX #29 clusters.
        linear = lambda s: float(len(s)) * 10.0
        got_linear = [piece for _, piece in shaped_letters(text, linear)]
        assert got_linear == uax, f"{name}: linear face must not join: {got_linear} vs {uax}"

        # 3. letter_widths sums to whole_width (exact even on 3-cluster conjuncts)
        #    and has no negative width inside a joined conjunct.
        ws = letter_widths(text, face_measure)
        assert abs(sum(ws) - whole_w) < 1e-3, f"{name}: sum(letter_widths)={sum(ws)}, want {whole_w}"
        assert all(w >= -1e-6 for w in ws), f"{name}: negative width in {ws}"

        # 4. Spacing follows shaped clusters; 0 spacing is bit-for-bit identical.
        assert add_grapheme_spacing(text, ws, 0.0, measure=face_measure) == ws
        spaced = add_grapheme_spacing(text, ws, spacing_px, measure=face_measure)
        got_spacings = (sum(spaced) - sum(ws)) / spacing_px
        assert abs(got_spacings - want_spacings) < 1e-6, (
            f"{name}: spacings={got_spacings}, want {want_spacings}"
        )

        # 5. Caret boundaries (Row 708) stay pure UAX #29, independent of face joining.
        uax_ends = [e + 1 for e in grapheme_end_indices(text)]
        assert len(uax_ends) == len(uax)
        lay = layout(text, 0.0, 30.0, face_measure, per_char_widths=ws)
        assert lay.cluster_ends == uax_ends, f"{name}: caret cluster_ends moved: {lay.cluster_ends} != {uax_ends}"
        path_lay = layout_path_text((MoveTo(0.0, 50.0), LineTo(400.0, 50.0)), text, 0.0, 30.0, face_measure)
        assert path_lay.cluster_ends == uax_ends, f"{name}: path caret moved"


def test_a_sign_is_one_letter_at_any_size_and_in_any_range():
    """virama_joined_clusters.json: the same letters at a hundredth of the size, and a text cut into ranges."""
    from algorithms.text_layout import shaped_letters, shaped_spacing_after_runs

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    with open(os.path.join(root, "test_fixtures", "text_bounds", "virama_joined_clusters.json"), encoding="utf-8") as f:
        fx = json.load(f)
    for c in fx["cases"]:
        small = lambda s, _t=c["widths"]: _t[s] / 3000.0
        got = [piece for _, piece in shaped_letters(c["text"], small)]
        assert got == c["expected_shaped"], f"{c['name']} at 0.01 px: {got}"
    assert len(fx["cuts"]) >= 5
    for c in fx["cuts"]:
        face = lambda s, _t=c["widths"]: _t[s] if s in _t else 10.0 * len(s)
        got = shaped_spacing_after_runs([(r, face) for r in c["runs"]], 6.0)
        want = [6.0 if i in c["spaced_ends"] else 0.0 for i in range(sum(map(len, c["runs"])))]
        assert got == want, f"{c['name']}: {got}, want {want}"


def test_shaped_spacing_after_runs_all_cuts_preserve_spacings():
    """Every cut of a word into styled ranges, under a face that joins nothing,
    keeps the exact spacing count of the uncut whole text (including cut flags)."""
    from algorithms.text_layout import add_grapheme_spacing, shaped_spacing_after_runs

    words = [
        "xe\u0301a b",
        "\U0001F1FA\U0001F1F8\U0001F1E8\U0001F1E6a",
        "\U0001F469\u200d\U0001F467 x",
        "a\u0301\u0302\u0303b",
        "\u0633\u0644\u064ea",
        "ab c",
    ]
    non_joining = lambda s: 10.0 * len(s)
    total_cuts = 0
    for w in words:
        want = sum(add_grapheme_spacing(w, [0.0] * len(w), 1.0))
        for mask in range(1 << (len(w) - 1)):
            parts = [""]
            for i, ch in enumerate(w):
                parts[-1] += ch
                if i < len(w) - 1 and (mask >> i) & 1:
                    parts.append("")
            got = sum(shaped_spacing_after_runs([(p, non_joining) for p in parts], 1.0))
            assert abs(got - want) < 1e-9, f"cut {parts!r}: got {got}, want {want}"
            total_cuts += 1
    assert total_cuts == 96
