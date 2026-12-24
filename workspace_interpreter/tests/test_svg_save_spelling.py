"""Shared SVG save-spelling and default-attribute idempotence corpora.

Claims:
  - test_fixtures/svg_save/matrix_entry_spelling.json
  - test_fixtures/svg_save/default_attrs_idempotence.json
"""

from __future__ import annotations

import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
JAS_DIR = os.path.join(ROOT, "jas")
if JAS_DIR not in sys.path:
    sys.path.insert(0, JAS_DIR)

from geometry.svg import document_to_svg, svg_to_document


def test_matrix_entry_spelling_corpus():
    from geometry.svg import fmt_matrix_entry

    path = os.path.join(ROOT, "test_fixtures", "svg_save", "matrix_entry_spelling.json")
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    vectors = data["vectors"]
    assert len(vectors) >= 23
    failures = []
    for row in vectors:
        v = float(row["input"])
        want = row["want"]
        got = fmt_matrix_entry(v)
        if got != want:
            failures.append(f"vector {row['input']!r}: got {got!r}, want {want!r}")
    for case in data["transform_cases"]:
        doc = svg_to_document(case["svg"])
        saved1 = document_to_svg(doc)
        saved2 = document_to_svg(svg_to_document(saved1))
        for req in case["require"]:
            if req not in saved1:
                failures.append(f"{case['name']}: missing {req!r} in:\n{saved1}")
        if saved1 != saved2:
            failures.append(f"{case['name']}: save2 != save1")
    assert not failures, f"{len(failures)} failure(s):\n" + "\n".join(failures)


def test_default_attrs_idempotence_corpus():
    path = os.path.join(ROOT, "test_fixtures", "svg_save", "default_attrs_idempotence.json")
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 15
    failures = []
    for case in cases:
        saved1 = document_to_svg(svg_to_document(case["svg"]))
        saved2 = document_to_svg(svg_to_document(saved1))
        for bad in case["forbid"]:
            if bad in saved1:
                failures.append(f"{case['name']}: forbidden {bad!r} appeared in save1:\n{saved1}")
        for req in case["require"]:
            if req not in saved1:
                failures.append(f"{case['name']}: missing {req!r} in save1:\n{saved1}")
        if saved1 != saved2:
            failures.append(f"{case['name']}: save2 != save1:\nSAVE1:\n{saved1}\nSAVE2:\n{saved2}")
    assert not failures, f"{len(failures)} failure(s):\n" + "\n".join(failures)


def test_an_empty_word_for_the_line_of_a_text_is_no_line():
    """The panel's word for no line is empty; no SVG holds it, so no case above can."""
    import dataclasses

    look = 'font-family="sans-serif" font-size="16"'
    ranges = '<tspan>AB</tspan><tspan text-decoration="underline">CD</tspan>'
    for text in (f'<text x="10" y="50" {look} xml:space="preserve">{ranges}</text>',
                 f'<text {look}><textPath path="M10,50 L200,50" xml:space="preserve">{ranges}</textPath></text>'):
        doc = svg_to_document(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 100">{text}</svg>')
        layer = doc.layers[0]
        bare = dataclasses.replace(layer.children[0], text_decoration="")
        saved = document_to_svg(dataclasses.replace(doc, layers=(dataclasses.replace(layer, children=(bare,)),)))
        assert ranges in saved, saved
        assert saved.count("text-decoration") == 1, saved
