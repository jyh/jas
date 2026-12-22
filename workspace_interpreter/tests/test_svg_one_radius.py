"""Shared SVG one-radius (<rect>, <ellipse>) and currentColor import tests (row 591b)."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import document_to_svg, svg_to_document
from geometry.test_json import document_to_test_json

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_radii", "one_radius.json")
SAVE_IDEMPOTENCE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_radii", "save_idempotence.json")


def test_svg_one_radius_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 14

    wrong = []
    for c in cases:
        name = c["name"]
        got = document_to_test_json(svg_to_document(c["svg"]))
        want = document_to_test_json(svg_to_document(c["twin"]))
        if got != want:
            wrong.append(f"{name}: parsed SVG differs from twin\n  got ={got}\n  want={want}")
    assert not wrong, f"{len(wrong)}/{len(cases)} cases failed:\n" + "\n".join(wrong)


def test_svg_save_idempotence_corpus():
    with open(SAVE_IDEMPOTENCE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 9

    wrong = []
    for c in cases:
        name = c["name"]
        save1 = document_to_svg(svg_to_document(c["svg"]))
        for needle in c["must_contain"]:
            if needle not in save1:
                wrong.append(f"{name}: missing {needle!r} in:\n{save1}")
        for needle in c["must_not_contain"]:
            if needle in save1:
                wrong.append(f"{name}: unexpected {needle!r} in:\n{save1}")
        save2 = document_to_svg(svg_to_document(save1))
        if save2 != save1:
            wrong.append(f"{name}: save2 != save1\n--- save1 ---\n{save1}\n--- save2 ---\n{save2}")
    assert not wrong, f"{len(wrong)} failure(s):\n" + "\n".join(wrong)
