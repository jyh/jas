"""Shared SVG <style> CSS cascade corpus tests (row 619), and two spellings of one drawing (rows 638, 642)."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "css_cascade.json")
GEOMETRY_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "css_geometry.json")
SPELLINGS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "spellings.json")
TRANSFORM_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "css_transform.json")
STROKE_BOX_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "stroke_box.json")


def test_svg_css_cascade_corpus():
    _each_twin(FIXTURE_PATH, 19)


def test_svg_css_geometry_corpus():
    _each_twin(GEOMETRY_PATH, 69)


def test_svg_spellings_corpus():
    _each_twin(SPELLINGS_PATH, 153)


def test_color_from_hex_rejects_short_and_multi_hash():
    from geometry.element import Color
    assert Color.from_hex("#f0a") is None
    assert Color.from_hex("###ff0000") is None
    assert Color.from_hex("#ff0000") is not None


def test_svg_css_transform_corpus():
    _each_twin(TRANSFORM_PATH, 67)


def test_svg_css_stroke_box_corpus():
    _each_twin(STROKE_BOX_PATH, 57)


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
