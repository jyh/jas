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
* REFUSED (row 332): a row with no `decoration` bool, or a decoration kind that
  takes its summary. The run names the decoration kinds it read.
* DEAD SUMMARY (row 338): a node of a decoration kind that still carries a
  `summary`. No port reads it (the kind is hidden), so the words are dead and
  a reader of the yaml would take the node for a named one.
* MISSING: a leaf kind the bundle draws that has no fixture row (a new kind
  would reach a screen reader unclassified).
* STALE: a fixture row for a kind the bundle never draws.
* UNLABELLED (rows 328, 330): an option with no `label`, in any of the
  OPTION_KINDS (`select`, `icon_select`, `combo_box`, `dropdown`,
  `radio_group`, `icon_button_group`). An icon option shows no text, so its
  label is the only name a shell can give it; without one every port named it
  by its raw value ("portrait"). The one exception is a group's SOLE option
  under a non-blank `summary`: the summary names it (the Color Picker's six
  channel radios), and the run prints each such option and their count.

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
import re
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


def _content_nodes(bundle: dict):
    """(owner, node) for every node of the content trees drawn_kinds reads."""
    out: list[tuple[str, dict]] = []

    def walk(n, owner):
        if isinstance(n, list):
            for v in n:
                walk(v, owner)
            return
        if not isinstance(n, dict):
            return
        out.append((owner, n))
        for k in ("children", "do", "content"):
            if k in n:
                walk(n[k], owner)
        for page in n.get("tabs") or []:
            if isinstance(page, dict):
                walk(page.get("content"), owner)

    for sec in SECTIONS:
        for name, owner in (bundle.get(sec) or {}).items():
            if isinstance(owner, dict):
                walk(owner.get("content"), name)
    return out


def dead_summaries(bundle: dict, decoration: list[str]) -> list[str]:
    """`<owner>/<id or kind>` for each content-tree node of a decoration kind
    that carries a non-blank `summary` (row 338). The kind is hidden on every
    port, so no port reads the summary."""
    return sorted(f"{owner}/{n.get('id') or n['type']}" for owner, n in _content_nodes(bundle)
                  if n.get("type") in decoration and not _blank(n.get("summary")))


def fixture_rows(doc: dict) -> dict[str, bool]:
    """kind -> takes_summary, refusing a malformed or repeated row by name.

    Row 332: every row carries `decoration` (a bool, never a default by
    omission), and a decoration kind cannot take its summary: it has no name to
    give, because the control beside it carries the name."""
    rows: dict[str, bool] = {}
    for r in doc.get("kinds") or []:
        if not (isinstance(r, dict) and isinstance(r.get("kind"), str)
                and isinstance(r.get("takes_summary"), bool)
                and isinstance(r.get("decoration"), bool)
                and isinstance(r.get("why"), str) and r["why"].strip()):
            raise ValueError(f"malformed fixture row: {r!r}")
        if r["decoration"] and r["takes_summary"]:
            raise ValueError(f"a decoration kind takes no summary: {r['kind']}")
        if r["kind"] in rows:
            raise ValueError(f"repeated fixture row: {r['kind']}")
        rows[r["kind"]] = r["takes_summary"]
    return rows


def decoration_kinds(doc: dict) -> list[str]:
    """The kinds the fixture marks `decoration: true` (row 332): drawn, and
    hidden from a screen reader on every port. Validated by fixture_rows."""
    fixture_rows(doc)
    return sorted(r["kind"] for r in doc.get("kinds") or [] if r["decoration"])


# The widget kinds whose options a shell draws as separately named items, each
# with the key that holds its options (row 330), in two classes by how an
# option with no `label` is named:
# * LABEL_KINDS show an icon or a bare control, not the option's text, so the
#   label is the only name: the web's radio and icon groups fall back to the
#   group's `summary` (renderer.rs `option_ax_name`), and `icon_select`'s
#   renderer says each option must carry a label.
# * TEXT_KINDS name an option by its label, else by its value's text: a bare
#   item is an option labelled by its own text (SCHEMA.md `options`, Rust
#   `widget_commit::option_item`).
LABEL_KINDS = {"icon_button_group": "options", "radio_group": "options", "icon_select": "options"}
TEXT_KINDS = {"select": "options", "combo_box": "options", "dropdown": "items"}
OPTION_KINDS = {**LABEL_KINDS, **TEXT_KINDS}
# A machine token: a lowercase identifier, one word or snake_case ("portrait",
# "top_left"). Words a person reads are capitalised in this bundle; a number
# ("45") reads as itself.
MACHINE_TOKEN = re.compile(r"[a-z][a-z0-9]*(?:_[a-z0-9]+)*")


def _blank(s) -> bool:
    return not (isinstance(s, str) and s.strip())


def unlabelled_options(bundle: dict) -> tuple[list[str], list[str], list[str]]:
    """(UNLABELLED, NAMED BY SUMMARY, NAMED BY VALUE), each
    `<owner>/<widget id>=<value>`, over every OPTION_KINDS widget in the bundle's
    panels and dialogs (rows 328, 330). An option with a non-blank `label` is
    named by it and is in none of the three.

    * A LABEL_KINDS option with a blank or absent label is named by its group's
      `summary`, and that name is the option's own only when it is the group's
      SOLE option and the summary is not blank: NAMED BY SUMMARY. Otherwise it is
      UNLABELLED (several options would all read the group's name).
    * A TEXT_KINDS option with no `label` key, or a bare item, is named by its
      value's text: NAMED BY VALUE, unless that text is a MACHINE_TOKEN, which is
      UNLABELLED (row 328's "portrait"). A label that is present and blank draws
      a blank row: UNLABELLED.

    Not options, so in none of the three: a bare `separator` (the divider) and,
    in TEXT_KINDS, a map with no `value` (SCHEMA.md: not offered). The two NAMED
    lists are counted by the run so a fallback is never taken silently."""
    unlabelled: list[str] = []
    by_summary: list[str] = []
    by_value: list[str] = []

    def walk(n, owner):
        if isinstance(n, list):
            for v in n:
                walk(v, owner)
            return
        if not isinstance(n, dict):
            return
        # A state block may hold a field NAMED `type` (Gradient's), whose value
        # is a dict: only a string `type` names a widget kind.
        t = n.get("type")
        key = OPTION_KINDS.get(t) if isinstance(t, str) else None
        if key and isinstance(n.get(key), list):
            text_kind = t in TEXT_KINDS
            opts = [o for o in n[key] if o != "separator"
                    and not (text_kind and isinstance(o, dict) and o.get("value") is None)]
            for o in opts:
                label = o.get("label") if isinstance(o, dict) else None
                if not _blank(label):
                    continue
                value = o.get("value", o.get("id")) if isinstance(o, dict) else o
                k = f"{owner}/{n.get('id', '?')}={value}"
                if text_kind:
                    if isinstance(o, dict) and "label" in o:
                        unlabelled.append(k)
                    elif isinstance(value, str) and MACHINE_TOKEN.fullmatch(value):
                        unlabelled.append(k)
                    else:
                        by_value.append(k)
                elif len(opts) == 1 and not _blank(n.get("summary")):
                    by_summary.append(k)
                else:
                    unlabelled.append(k)
        for v in n.values():
            walk(v, owner)

    for sec in SECTIONS:
        for name, owner in (bundle.get(sec) or {}).items():
            walk(owner, name)
    return sorted(unlabelled), sorted(by_summary), sorted(by_value)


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
    fx = {"kinds": [{"kind": k, "takes_summary": t, "decoration": False, "why": "w"} for k, t in
                    (("number_input", True), ("text", False), ("checkbox", True), ("slider", True))]}
    cases = []
    d = drawn_kinds(bundle)
    cases.append(("the walk reads the 4 leaf kinds, not state fields, menu items or containers",
                  sorted(d) == ["checkbox", "number_input", "slider", "text"]))
    cases.append(("the real pair is green", verdict(d, fixture_rows(fx)) == ([], [])))
    dropped = {"kinds": [r for r in fx["kinds"] if r["kind"] != "slider"]}
    cases.append(("MUTANT drop a kind: MISSING slider", verdict(d, fixture_rows(dropped)) == (["slider"], [])))
    stale = {"kinds": fx["kinds"] + [{"kind": "warp_drive", "takes_summary": True, "decoration": False, "why": "w"}]}
    cases.append(("MUTANT add a stale kind: STALE warp_drive", verdict(d, fixture_rows(stale)) == ([], ["warp_drive"])))
    flipped = {"kinds": [dict(r, takes_summary=not r["takes_summary"]) if r["kind"] == "text" else r for r in fx["kinds"]]}
    cases.append(("MUTANT flip takes_summary: GREEN HERE BY DESIGN (the C# arm pins it)",
                  verdict(d, fixture_rows(flipped)) == ([], [])))
    icons = {"dialogs": {"d": {"content": {"type": "row", "children": [
        {"type": "icon_button_group", "id": "g", "options": [
            {"icon": "a", "value": "a", "label": "A"}, {"icon": "b", "value": "b"},
            {"icon": "c", "value": "c", "label": " "}]}]}}}}
    cases.append(("UNLABELLED: an icon option with no label, or a blank one, is named; a labelled one is not",
                  unlabelled_options(icons) == (["d/g=b", "d/g=c"], [], [])))
    cases.append(("control: a bundle whose icon options all carry labels has none",
                  unlabelled_options({"dialogs": {"d": {"content": {"type": "icon_button_group", "id": "g",
                                      "options": [{"icon": "a", "value": "a", "label": "A"}]}}}}) == ([], [], [])))
    # Row 330: every option-bearing kind, not only icon groups. Each kind gets
    # its own unlabelled option, so a kind dropped from OPTION_KINDS drops its
    # own row from the expected list and the arm reds by name.
    kinds = {"panels": {"p": {"content": {"type": "col", "children": [
        {"type": "select", "id": "s", "options": [
            {"value": "v1", "label": "One"}, "separator", {"glyph": "-"},
            {"value": "portrait"}, "top_left", {"value": "Normal"}, 25, {"value": "Blank", "label": " "}]},
        {"type": "icon_select", "id": "i", "options": [{"value": "x", "label": "X"}, {"value": "y", "label": ""},
                                                     {"value": "Z"}]},
        {"type": "combo_box", "id": "c", "options": [{"value": "12", "label": "12"}, {"value": "14"}, -45]},
        {"type": "dropdown", "id": "dd", "items": [{"value": "all", "label": "All"}, {"value": "path"}]},
        {"type": "radio_group", "id": "r2", "summary": "Two", "options": [{"id": "a", "label": ""}, {"id": "b"}]},
        {"type": "radio_group", "id": "r1", "summary": "Show Hue", "options": [{"id": "h", "label": ""}]},
        {"type": "radio_group", "id": "r0", "options": [{"id": "z", "label": ""}]},
    ]}}}}
    got_u, got_s, got_v = unlabelled_options(kinds)
    cases.append(("UNLABELLED: a machine-token value with no label (a map and a bare item) in select and dropdown; "
                  "a present blank label; an icon_select option with no label, even a capitalised value; "
                  "a radio group of two; a sole option with no summary",
                  got_u == ["p/dd=path", "p/i=Z", "p/i=y", "p/r0=z", "p/r2=a", "p/r2=b",
                            "p/s=Blank", "p/s=portrait", "p/s=top_left"]))
    cases.append(("NAMED BY SUMMARY: a group's sole unlabelled option takes the group's summary, and is counted",
                  got_s == ["p/r1=h"]))
    cases.append(("NAMED BY VALUE: a text-list option whose value reads as words or a number, counted; "
                  "a divider and a map with no value are not options",
                  got_v == ["p/c=-45", "p/c=14", "p/s=25", "p/s=Normal"]))
    typed = {"panels": {"p": {"state": {"type": {"type": "enum", "values": ["a", "b"]}},
                              "content": {"type": "select", "id": "s", "options": [{"value": "a"}, {"value": "b", "label": "B"}]}}}}
    cases.append(("a state field NAMED `type` (a dict) is walked past, not read as a kind",
                  unlabelled_options(typed) == (["p/s=a"], [], [])))
    lone = {"dialogs": {"d": {"content": {"type": "radio_group", "id": "r", "summary": " ",
                                          "options": [{"id": "h", "label": ""}]}}}}
    cases.append(("a blank summary names nothing: the sole option is UNLABELLED",
                  unlabelled_options(lone) == (["d/r=h"], [], [])))
    try:
        fixture_rows({"kinds": [{"kind": "x", "takes_summary": "yes", "decoration": False, "why": "w"}]})
        cases.append(("a malformed row is refused by name", False))
    except ValueError:
        cases.append(("a malformed row is refused by name", True))
    # Row 332: `decoration` is a column on EVERY row, never a default by
    # omission, and a decoration kind cannot also take its summary (it has no
    # name to give: the control beside it carries the name).
    for label, row in (
            ("a row with no `decoration` is refused by name",
             {"kind": "x", "takes_summary": False, "why": "w"}),
            ("a row whose `decoration` is not a bool is refused by name",
             {"kind": "x", "takes_summary": False, "decoration": "yes", "why": "w"}),
            ("a decoration kind that takes its summary is refused by name",
             {"kind": "x", "takes_summary": True, "decoration": True, "why": "w"})):
        # Any other exception is a crash, not the refusal: it reds by name too.
        try:
            fixture_rows({"kinds": [row]})
            cases.append((label, False))
        except Exception as e:  # noqa: BLE001 -- the arm classifies it
            cases.append((label, isinstance(e, ValueError) and "x" in str(e)))
    # Two decoration kinds, one of them not `icon`, beside a self-naming kind
    # that takes no summary (`text`): a reader that names `icon` alone, or reads
    # `not takes_summary`, disagrees with the column.
    cases.append(("decoration_kinds reads the column: exactly the rows marked true",
                  decoration_kinds({"kinds": [
                      {"kind": "icon", "takes_summary": False, "decoration": True, "why": "w"},
                      {"kind": "rule", "takes_summary": False, "decoration": True, "why": "w"},
                      {"kind": "text", "takes_summary": False, "decoration": False, "why": "w"},
                      {"kind": "slider", "takes_summary": True, "decoration": False, "why": "w"}]})
                  == ["icon", "rule"]))
    # Row 338: a decoration-kind node with words is refused by name; the same
    # kind without them, a named non-decoration kind, a blank summary and a
    # decoration kind's name outside the content tree (a state field) are not.
    deco_bundle = {"panels": {"p": {"state": {"x": {"type": "icon", "summary": "Not drawn"}},
                                    "content": {"type": "row", "children": [
                                        {"type": "icon", "id": "i1", "summary": "Lock"},
                                        {"type": "icon", "id": "i2"},
                                        {"type": "separator", "summary": " "},
                                        {"type": "slider", "id": "s", "summary": "Size"},
                                        {"type": "tabs", "tabs": [{"content": {"type": "rule", "summary": "Edge"}}]}]}}}}
    cases.append(("DEAD SUMMARY: each decoration-kind node in the content tree with a non-blank summary, by id or kind",
                  dead_summaries(deco_bundle, ["icon", "rule", "separator"]) == ["p/i1", "p/rule"]))
    cases.append(("control: with no decoration kinds, the same bundle has no dead summary",
                  dead_summaries(deco_bundle, []) == []))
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
        doc = yaml.safe_load(f)
    rows = fixture_rows(doc)
    decoration = decoration_kinds(doc)
    drawn = drawn_kinds(bundle)
    missing, stale = verdict(drawn, rows)
    for k in missing:
        print(f"  MISSING {k}: the bundle draws it, and the fixture does not classify it")
    for k in stale:
        print(f"  STALE {k}: the fixture classifies it, and no panel or dialog draws it")
    unlabelled, by_summary, by_value = unlabelled_options(bundle)
    for k in unlabelled:
        print(f"  UNLABELLED {k}: no `label`, and no name of its own to fall back to")
    for k in by_summary:
        print(f"  named by summary {k}: its group's sole option, so the group's summary names it")
    dead = dead_summaries(bundle, decoration)
    for k in dead:
        print(f"  DEAD SUMMARY {k}: a decoration kind is hidden on every port, so its summary is never read")
    ok = not missing and not stale and not unlabelled and not dead
    print(f"check_leaf_name_kinds: {'OK' if ok else 'RED'} -- {len(drawn)} drawn leaf kind(s), "
          f"{len(rows)} fixture row(s), {len(missing)} missing, {len(stale)} stale, "
          f"{len(unlabelled)} unlabelled option(s), {len(by_summary)} named by summary, "
          f"{len(by_value)} named by value, {len(dead)} dead summary(ies) "
          f"(option kinds: {', '.join(sorted(OPTION_KINDS))}; "
          f"decoration: {', '.join(decoration) or 'NONE'})")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
