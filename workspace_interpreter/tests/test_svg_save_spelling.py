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
