"""Shared SVG save-spelling and default-attribute idempotence corpora.

Claims:
  - test_fixtures/svg_save/matrix_entry_spelling.json
  - test_fixtures/svg_save/default_attrs_idempotence.json
  - test_fixtures/svg_save/apps_save_parity.json
  - test_fixtures/svg_save/new_symbol_of_a_layer.json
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


def test_apps_save_parity_corpus():
    path = os.path.join(ROOT, "test_fixtures", "svg_save", "apps_save_parity.json")
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 9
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


def test_new_symbol_of_a_layer_corpus():
    """``svg_save/new_symbol_of_a_layer.json``: an instance among the layers is saved in a layer of its own."""
    from document.model import Model
    from document.op_apply import op_apply

    with open(os.path.join(ROOT, "test_fixtures", "svg_save", "new_symbol_of_a_layer.json"), encoding="utf-8") as f:
        data = json.load(f)
    for case in data["cases"]:
        model = Model(document=svg_to_document(data["svg"]))
        for op in case["ops"]:
            op_apply(model, op)
        saved = document_to_svg(model.document)
        opened = svg_to_document(saved)
        layers = [{"name": layer.name or None, "copies_of": [c.target for c in layer.children if hasattr(c, "target")]}
                  for layer in opened.layers]
        assert layers == case["layers"], f"{case['name']}:\n{saved}"
        assert document_to_svg(opened) == saved, case["name"]


def test_characters_a_file_can_not_hold():
    """``svg_save/characters.json``: the one function that puts a string in the file, and a text saved and opened again."""
    import dataclasses
    import xml.etree.ElementTree as ET
    from geometry.svg import _escape_xml, try_svg_to_document

    with open(os.path.join(ROOT, "test_fixtures", "svg_save", "characters.json"), encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) == 9
    doc = svg_to_document('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 90 90"><text x="9" y="20">-</text></svg>')
    layer, text = doc.layers[0], doc.layers[0].children[0]
    for case in cases:
        assert _escape_xml(case["in"]) == case["out"], case["name"]
        said = dataclasses.replace(text, content=case["in"],
                                   tspans=tuple(dataclasses.replace(t, content=case["in"]) for t in text.tspans))
        saved = document_to_svg(dataclasses.replace(doc, layers=(dataclasses.replace(layer, children=(said,)),)))
        assert f">{case['out']}<" in saved, f"{case['name']}:\n{saved}"
        # Row 873(3): ask a strict XML parser too — try_svg_to_document strips
        # bad XML 1.0 chars before parsing, so it would hide a leaked control char.
        ET.fromstring(saved)
        assert try_svg_to_document(saved) is not None, f"{case['name']}: the saved drawing does not open"

    for case in data["attribute_cases"]:
        saved = document_to_svg(svg_to_document(case["svg"]))
        ET.fromstring(saved)
        for req in case["require"]:
            assert req in saved, f"{case['name']}: missing {req!r} in:\n{saved}"
        assert try_svg_to_document(saved) is not None, f"{case['name']}: the saved drawing does not open"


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
