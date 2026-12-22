"""A word and the colour it names: typed in a hex box, and read by the expression language.

Held to test_fixtures/algorithms/typed_hex.json, as Rust's and Swift's readers are.
"""
import json
import os

from workspace_interpreter import color_util

FIXTURE = os.path.join(
    os.path.dirname(__file__), "..", "..", "test_fixtures", "algorithms", "typed_hex.json")


def test_every_word_names_its_colour_or_none():
    with open(FIXTURE, encoding="utf-8") as f:
        vectors = json.load(f)["vectors"]
    assert len(vectors) >= 22

    def spell(rgb):
        return None if rgb is None else color_util.rgb_to_hex(*rgb)

    wrong = []
    for v in vectors:
        got = (spell(color_util.typed_hex(v["text"], False)), spell(color_util.typed_hex(v["text"], True)),
               spell(color_util.parse_hex(v["text"])))
        want = (v["typed"], v["web_safe"], v["parsed"])
        if got != want:
            wrong.append((v["name"], got, want))
    assert wrong == []


def test_a_web_safe_channel_is_the_nearest_multiple_of_51():
    for c in range(256):
        n = color_util.web_safe_channel(c)
        assert n % 51 == 0 and abs(n - c) <= 25, c
