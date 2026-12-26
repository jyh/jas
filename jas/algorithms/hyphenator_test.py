"""Tests for the Knuth-Liang hyphenation algorithm."""
from algorithms.hyphenator import (
    EN_US_PATTERNS_SAMPLE, hyphenate, split_pattern,
)


def test_split_pattern_simple():
    letters, digits = split_pattern("2'2")
    assert letters == "'"
    assert digits == [2, 2]


def test_split_pattern_no_digits():
    letters, digits = split_pattern("abc")
    assert letters == "abc"
    assert digits == [0, 0, 0, 0]


def test_split_pattern_with_word_anchors():
    letters, digits = split_pattern(".un1")
    assert letters == ".un"
    assert digits == [0, 0, 0, 1]


def test_empty_word_returns_empty_breaks():
    breaks = hyphenate("", [".un1"], 1, 1)
    assert breaks == []


def test_no_patterns_no_breaks():
    breaks = hyphenate("hello", [], 1, 1)
    assert len(breaks) == 6
    assert all(not b for b in breaks)


def test_min_before_suppresses_early_breaks():
    breaks = hyphenate("hello", ["1ello"], 2, 1)
    assert breaks[1] is False


def test_min_after_suppresses_late_breaks():
    breaks = hyphenate("hello", ["hell1o"], 1, 2)
    assert breaks[4] is False


def test_en_us_sample_breaks_repeat():
    breaks = hyphenate("repeat", EN_US_PATTERNS_SAMPLE, 1, 1)
    assert breaks[2] is True


def test_shared_hyphenator_corpus():
    """Shared corpus ``test_fixtures/algorithms/hyphenator.json``."""
    import json
    import os

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "hyphenator.json")
    with open(fixture, encoding="utf-8") as fh:
        vectors = [v for v in json.load(fh)["vectors"] if not v.get("_skip", False)]

    checked = 0
    for tc in vectors:
        fn = tc["function"]
        want = tc["expected"]
        if fn == "split_pattern":
            assert set(want.keys()) == {"letters", "digits"}, (
                f"{tc['name']}: unexpected keys {sorted(want.keys())}"
            )
            letters, digits = split_pattern(tc.get("pattern", ""))
            assert letters == want["letters"], f"{tc['name']}: letters {letters!r} != {want['letters']!r}"
            assert digits == want["digits"], f"{tc['name']}: digits {digits!r} != {want['digits']!r}"
        elif fn == "hyphenate":
            assert set(want.keys()) == {"breaks", "spelled"}, (
                f"{tc['name']}: unexpected keys {sorted(want.keys())}"
            )
            word = tc.get("word", "")
            breaks = hyphenate(word, tc["patterns"], tc.get("min_before", 0), tc.get("min_after", 0))
            spelled = "".join(
                ("-" + ch if i > 0 and i < len(breaks) and breaks[i] else ch)
                for i, ch in enumerate(word)
            )
            assert breaks == want["breaks"], f"{tc['name']}: breaks {breaks!r} != {want['breaks']!r}"
            assert spelled == want["spelled"], f"{tc['name']}: spelled {spelled!r} != {want['spelled']!r}"
        else:
            raise AssertionError(f"Unknown hyphenator function: {fn}")
        checked += 1
    assert checked >= 19, f"expected >= 19 vectors, checked {checked}"
