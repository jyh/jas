"""Shared pairs of a `<use>` that stays live and one that is opened (row 796)."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_symbols", "live_uses.json")


def _read(svg):
    return document_to_test_json(svg_to_document(svg))


def test_svg_live_uses_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    assert len(cases) >= 104
    wrong = [c["name"] for c in cases if _read(c["svg"]) != _read(c["twin"])]
    assert not wrong, f"{len(wrong)} of {len(cases)} differ from their twins: {wrong}"


def test_a_copy_named_live_is_live():
    """A pair whose two sides both lost their copy would be green: where the name says
    `live`, or that an inner copy is asked again, the page holds a live copy, and
    nowhere else."""
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    for c in cases:
        live = '"type": "live"' in json.dumps(json.loads(_read(c["svg"]))["layers"])
        named = "stays_live" in c["name"] or "stay_live" in c["name"] or c["name"].endswith("where_it_lands")
        assert live == named, c["name"]
