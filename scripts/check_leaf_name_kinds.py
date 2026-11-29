#!/usr/bin/env python3
"""Every leaf kind the spec draws is classified in the leaf-name fixture (row 321).

`workspace/tests/leaf_name_kinds.yaml` says, for each leaf kind a shell draws,
whether it TAKES its spec `summary` as its accessible name. The Windows shell's
table (`PanelWire.LeafNameKinds`) is pinned to it by a C# arm in
`prototypes/sb_winui_tests`; the Mac and the web (row 318) build against it.
This is the SPEC side: the fixture covers exactly the leaf kinds the bundle draws.

WHAT IS READ: the compiled bundle `workspace/workspace.json`, the CONTENT TREE of
each of its `panels` and `dialogs`: a node's `children`, `do` and `content`, and
each `tabs` page's `content`. ⚠️ Not every `type` key there is a widget: state
fields (`bool`, `number`, `enum`), brush kinds and menu items share the key, and a
walk over every `type` reads 52 kinds on the bundle where the widget set is 29.
The content tree reads 35: the 29 leaf kinds and the 6 CONTAINERS below, which a
shell lays out rather than names.

THE VERDICTS:
* MISSING: a leaf kind the bundle draws that has no fixture row (a new kind
  would reach a screen reader unclassified).
* STALE: a fixture row for a kind the bundle never draws.
* UNLABELLED (row 328): an option of an `icon_button_group` with no `label`.
  An icon option shows no text, so its label is the only name a shell can give
  it; without one every port named it by its raw value ("portrait").

WHAT IT DOES NOT COVER: whether `takes_summary` is RIGHT. That is a shell's rule
(a checkbox's builder names it, a slider's does not), so the bundle cannot know
it. The C# arm pins it on Windows, and row 318's arms on the Mac and the web.
The self-test says so: a flipped `takes_summary` reads green here by design.

    python scripts/check_leaf_name_kinds.py --self-test
    python scripts/check_leaf_name_kinds.py
"""
from __future__ import annotations

import argparse
import json
import os
import sys

import yaml

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUNDLE = os.path.join(ROOT, "workspace", "workspace.json")
FIXTURE = os.path.join(ROOT, "workspace", "tests", "leaf_name_kinds.yaml")
SECTIONS = ("panels", "dialogs")
# Laid out by the plan, not named as leaves (check_leaf_summaries.py's set).
CONTAINERS = frozenset({"container", "row", "col", "grid", "panel", "tabs",
                        "disclosure", "tree_view"})


def drawn_kinds(bundle: dict) -> set[str]:
    """The leaf kinds the content trees of the bundle's panels and dialogs draw."""
    kinds: set[str] = set()

    def walk(n):
        if isinstance(n, list):
            for v in n:
                walk(v)
            return
        if not isinstance(n, dict):
            return
        t = n.get("type")
        if isinstance(t, str) and t not in CONTAINERS:
            kinds.add(t)
        for k in ("children", "do", "content"):
            if k in n:
                walk(n[k])
        for page in n.get("tabs") or []:
            if isinstance(page, dict):
                walk(page.get("content"))

    for sec in SECTIONS:
        for owner in (bundle.get(sec) or {}).values():
            if isinstance(owner, dict):
                walk(owner.get("content"))
    return kinds


def fixture_rows(doc: dict) -> dict[str, bool]:
    """kind -> takes_summary, refusing a malformed or repeated row by name."""
    rows: dict[str, bool] = {}
    for r in doc.get("kinds") or []:
        if not (isinstance(r, dict) and isinstance(r.get("kind"), str)
                and isinstance(r.get("takes_summary"), bool)
                and isinstance(r.get("why"), str) and r["why"].strip()):
            raise ValueError(f"malformed fixture row: {r!r}")
        if r["kind"] in rows:
            raise ValueError(f"repeated fixture row: {r['kind']}")
        rows[r["kind"]] = r["takes_summary"]
    return rows


def unlabelled_icon_options(bundle: dict) -> list[str]:
    """`<owner>/<widget id>=<value>` for every icon_button_group option in the
    bundle's panels and dialogs that carries no non-empty `label` (row 328)."""
    out: list[str] = []

    def walk(n, owner):
        if isinstance(n, list):
            for v in n:
                walk(v, owner)
            return
        if not isinstance(n, dict):
            return
        if n.get("type") == "icon_button_group" and isinstance(n.get("options"), list):
            for o in n["options"]:
                if isinstance(o, dict) and not (isinstance(o.get("label"), str) and o["label"].strip()):
                    out.append(f"{owner}/{n.get('id', '?')}={o.get('value')}")
        for v in n.values():
            walk(v, owner)

    for sec in SECTIONS:
        for name, owner in (bundle.get(sec) or {}).items():
            walk(owner, name)
    return sorted(out)


def verdict(drawn: set[str], rows: dict[str, bool]) -> tuple[list[str], list[str]]:
    return sorted(drawn - set(rows)), sorted(set(rows) - drawn)


def self_test() -> int:
    bundle = {
        "panels": {"p": {"state": {"mode": {"type": "enum"}},          # a state field, not a widget
                         "menu": [{"type": "item", "label": "X"}],     # a menu item, not a widget
                         "content": {"type": "container", "children": [
                             {"type": "number_input"}, {"type": "text"},
                             {"type": "tabs", "tabs": [{"content": {"type": "checkbox"}}]}]}}},
        "dialogs": {"d": {"content": {"type": "row", "do": {"type": "slider"}}}},
    }
    fx = {"kinds": [{"kind": k, "takes_summary": t, "why": "w"} for k, t in
                    (("number_input", True), ("text", False), ("checkbox", True), ("slider", True))]}
    cases = []
    d = drawn_kinds(bundle)
    cases.append(("the walk reads the 4 leaf kinds, not state fields, menu items or containers",
                  sorted(d) == ["checkbox", "number_input", "slider", "text"]))
    cases.append(("the real pair is green", verdict(d, fixture_rows(fx)) == ([], [])))
    dropped = {"kinds": [r for r in fx["kinds"] if r["kind"] != "slider"]}
    cases.append(("MUTANT drop a kind: MISSING slider", verdict(d, fixture_rows(dropped)) == (["slider"], [])))
    stale = {"kinds": fx["kinds"] + [{"kind": "warp_drive", "takes_summary": True, "why": "w"}]}
    cases.append(("MUTANT add a stale kind: STALE warp_drive", verdict(d, fixture_rows(stale)) == ([], ["warp_drive"])))
    flipped = {"kinds": [dict(r, takes_summary=not r["takes_summary"]) if r["kind"] == "text" else r for r in fx["kinds"]]}
    cases.append(("MUTANT flip takes_summary: GREEN HERE BY DESIGN (the C# arm pins it)",
                  verdict(d, fixture_rows(flipped)) == ([], [])))
    icons = {"dialogs": {"d": {"content": {"type": "row", "children": [
        {"type": "icon_button_group", "id": "g", "options": [
            {"icon": "a", "value": "a", "label": "A"}, {"icon": "b", "value": "b"},
            {"icon": "c", "value": "c", "label": " "}]}]}}}}
    cases.append(("UNLABELLED: an icon option with no label, or a blank one, is named; a labelled one is not",
                  unlabelled_icon_options(icons) == ["d/g=b", "d/g=c"]))
    cases.append(("control: a bundle whose icon options all carry labels has none",
                  unlabelled_icon_options({"dialogs": {"d": {"content": {"type": "icon_button_group", "id": "g",
                                           "options": [{"icon": "a", "value": "a", "label": "A"}]}}}}) == []))
    try:
        fixture_rows({"kinds": [{"kind": "x", "takes_summary": "yes", "why": "w"}]})
        cases.append(("a malformed row is refused by name", False))
    except ValueError:
        cases.append(("a malformed row is refused by name", True))
    bad = 0
    for name, ok in cases:
        print(f"  {'ok  ' if ok else 'FAIL'} {name}")
        bad += 0 if ok else 1
    print(f"check_leaf_name_kinds SELF-TEST: {'OK' if not bad else 'FAILED'} ({len(cases) - bad}/{len(cases)})")
    return 1 if bad else 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--fixture", default=FIXTURE)
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    with open(BUNDLE, encoding="utf-8") as f:
        bundle = json.load(f)
    with open(a.fixture, encoding="utf-8") as f:
        rows = fixture_rows(yaml.safe_load(f))
    drawn = drawn_kinds(bundle)
    missing, stale = verdict(drawn, rows)
    for k in missing:
        print(f"  MISSING {k}: the bundle draws it, and the fixture does not classify it")
    for k in stale:
        print(f"  STALE {k}: the fixture classifies it, and no panel or dialog draws it")
    unlabelled = unlabelled_icon_options(bundle)
    for k in unlabelled:
        print(f"  UNLABELLED {k}: an icon option shows no text, so it needs a `label` to be named")
    ok = not missing and not stale and not unlabelled
    print(f"check_leaf_name_kinds: {'OK' if ok else 'RED'} -- {len(drawn)} drawn leaf kind(s), "
          f"{len(rows)} fixture row(s), {len(missing)} missing, {len(stale)} stale, "
          f"{len(unlabelled)} unlabelled icon option(s)")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
