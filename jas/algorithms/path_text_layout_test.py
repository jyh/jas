"""path_text_layout tests. Mirrors jas_dioxus/src/algorithms/path_text_layout.rs."""

from __future__ import annotations

from algorithms.path_text_layout import layout_path_text
from geometry.element import MoveTo, LineTo


def straight():
    return (MoveTo(0.0, 0.0), LineTo(100.0, 0.0))


def fixed(w):
    return lambda s: len(s) * w


def approx(a, b, tol=1e-6):
    return abs(a - b) < tol


def test_empty_content_is_empty_layout():
    l = layout_path_text(straight(), "", 0.0, 16.0, fixed(10.0))
    assert l.char_count == 0
    assert l.glyphs == []
    x, y, ang = l.cursor_pos(0)
    assert approx(x, 0.0) and approx(y, 0.0) and approx(ang, 0.0)


def test_glyphs_advance_along_straight_path():
    l = layout_path_text(straight(), "abc", 0.0, 16.0, fixed(10.0))
    assert len(l.glyphs) == 3
    assert approx(l.glyphs[0].cx, 5.0)
    assert approx(l.glyphs[1].cx, 15.0)
    assert approx(l.glyphs[2].cx, 25.0)
    for g in l.glyphs:
        assert approx(g.cy, 0.0)
        assert approx(g.angle, 0.0)


def test_cursor_pos_at_start_is_path_origin():
    l = layout_path_text(straight(), "abc", 0.0, 16.0, fixed(10.0))
    x, y, _ = l.cursor_pos(0)
    assert approx(x, 0.0)
    assert approx(y, 0.0)


def test_cursor_pos_at_end_is_after_last_glyph():
    l = layout_path_text(straight(), "abc", 0.0, 16.0, fixed(10.0))
    x, _, _ = l.cursor_pos(3)
    assert approx(x, 30.0)


def test_hit_test_picks_nearest_cursor_index():
    l = layout_path_text(straight(), "abc", 0.0, 16.0, fixed(10.0))
    assert l.hit_test(12.0, 0.0) == 1
    assert l.hit_test(1000.0, 0.0) == 3
    assert l.hit_test(-100.0, 0.0) == 0


def test_start_offset_shifts_glyphs_along_path():
    l = layout_path_text(straight(), "abc", 0.5, 16.0, fixed(10.0))
    assert approx(l.glyphs[0].cx, 55.0)
    assert approx(l.glyphs[1].cx, 65.0)
    assert approx(l.glyphs[2].cx, 75.0)


def test_total_length_matches_straight_path():
    l = layout_path_text(straight(), "ab", 0.0, 16.0, fixed(10.0))
    assert approx(l.total_length, 100.0)


def test_cursor_pos_for_index_in_middle():
    l = layout_path_text(straight(), "abc", 0.0, 16.0, fixed(10.0))
    x, _, _ = l.cursor_pos(1)
    assert approx(x, 10.0)


def test_empty_path_has_zero_total_length():
    l = layout_path_text((), "abc", 0.0, 16.0, fixed(10.0))
    assert l.total_length == 0.0
    assert layout_path_text((), "", 0.0, 16.0, fixed(10.0)).cursor_pos(0) is None


def test_glyphs_overflow_when_path_too_short():
    l = layout_path_text(straight(), "abcdefghijkl", 0.0, 16.0, fixed(10.0))
    assert any(g.overflow for g in l.glyphs)


def test_path_hit_test_never_lands_inside_grapheme_cluster():
    """Row 708: pressing along type-on-a-path never puts the caret inside a cluster."""
    from algorithms.text_layout import grapheme_end_indices

    def cluster_measure(s: str) -> float:
        return 12.0 * len(grapheme_end_indices(s))

    for text in ("e\u0301a", "👨\u200d👩\u200d👧a", "क्षिa"):
        boundaries = {0, *(e + 1 for e in grapheme_end_indices(text))}
        first_end = min(b for b in boundaries if b > 0)
        lay = layout_path_text(straight(), text, 0.0, 16.0, cluster_measure)
        x = -2.0
        while x <= 30.0:
            idx = lay.hit_test(x, 0.0)
            assert idx in boundaries, (text, x, idx, boundaries)
            x += 0.5
        assert lay.hit_test(3.0, 0.0) == 0, text
        assert lay.hit_test(9.0, 0.0) == first_end, text


def test_an_anchor_moves_where_the_line_begins():
    """Row 770: by half the advance for `middle`, by all of it for `end`."""
    from geometry.element import TextPath

    def begins(anchor):
        return TextPath(d=straight(), content="abcd", start_offset=0.5, text_anchor=anchor).start_arc(100.0, 40.0)

    assert [begins(a) for a in ("", "middle", "end")] == [50.0, 30.0, 10.0]


def test_letters_off_the_path_are_hidden_and_take_no_click():
    """Row 770: an anchored line may begin before its path. Mirrors Rust's test of this name."""
    def at(text, start):
        return layout_path_text(straight(), text, start, 16.0, fixed(10.0))

    before = at("abcd", -0.2)
    assert [g.overflow for g in before.glyphs] == [True, True, False, False]
    assert approx(before.glyphs[2].cx, 5.0) and approx(before.glyphs[3].cx, 15.0)
    assert [before.hit_test(x, 0.0) for x in (-50.0, 1.0, 9.0, 50.0)] == [2, 2, 3, 4]
    # Twelve letters on a path of ten.
    assert [at("abcdefghijkl", 0.0).hit_test(x, 0.0) for x in (94.0, 96.0, 1000.0)] == [9, 10, 10]
    # None is shown.
    assert [at("abcd", -1.0).hit_test(x, 0.0) for x in (-50.0, 50.0)] == [0, 0]
    # Row 788: the caret after the last letter stands past its spacing, and a
    # click goes by the half of the letter and its spacing, as on a line.
    spaced = layout_path_text(straight(), "ab", 0.1, 16.0, fixed(10.0), 6.0)
    assert [round(spaced.cursor_pos(i)[0]) for i in range(3)] == [10, 26, 42]
    assert [spaced.hit_test(x, 0.0) for x in (14.0, 17.0, 19.0, 25.0, 33.0, 35.0, 41.0)] == [0, 0, 1, 1, 1, 2, 2]
    # The letter is on the path and the accent it wears is past the end.
    accent = at("e\u0301a", 0.88)
    assert [g.overflow for g in accent.glyphs] == [False, True, True]
    assert [accent.hit_test(x, 0.0) for x in (80.0, 120.0)] == [0, 2]


def test_the_shared_layout_cases():
    """`algorithms/path_text_layout.json`, which both apps read, in the reference."""
    import json
    import os
    from geometry.element import ClosePath, CurveTo, QuadTo
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
    with open(os.path.join(root, "test_fixtures", "algorithms", "path_text_layout.json")) as f:
        cases = json.load(f)["vectors"]
    assert len(cases) >= 24
    kinds = {
        "M": lambda c: MoveTo(c["x"], c["y"]), "L": lambda c: LineTo(c["x"], c["y"]), "Z": lambda c: ClosePath(),
        "C": lambda c: CurveTo(c["x1"], c["y1"], c["x2"], c["y2"], c["x"], c["y"]),
        "Q": lambda c: QuadTo(c["x1"], c["y1"], c["x"], c["y"]),
    }
    asked = 0
    for case in cases:
        if "pairs" in case:
            continue  # a pair's own width needs the apps' measurer
        d = tuple(kinds[c["cmd"]](c) for c in case["path"])
        got = layout_path_text(d, case["content"], case["start_offset"], case["font_size"],
                               fixed(case["char_width"]), case.get("letter_spacing", 0.0))
        want = case["expected"]
        assert approx(got.total_length, want["total_length"], 1e-4), case["name"]
        assert len(got.glyphs) == len(want["glyphs"]), case["name"]
        for g, w in zip(got.glyphs, want["glyphs"], strict=True):
            assert g.overflow == w["overflow"], (case["name"], g)
            for a, b in ((g.cx, w["cx"]), (g.cy, w["cy"]), (g.angle, w["angle"])):
                assert approx(a, b, 1e-4), (case["name"], g)
        if want["caret"] is not None:
            caret = got.cursor_pos(0)
            assert caret is not None, case["name"]
            for a, b in zip(caret, (want["caret"][k] for k in ("x", "y", "angle")), strict=True):
                assert approx(a, b, 1e-4), (case["name"], caret, want["caret"])
        asked += 1
    assert asked >= 23
