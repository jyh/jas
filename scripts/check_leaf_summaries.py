#!/usr/bin/env python3
"""Every pressable leaf the spec draws has a NAME (row 317b).

A screen reader announces a control by its accessible name, and every shell
takes that name from the spec: a leaf's `summary` (Windows' UIA Name, the web's
`aria-label`, the Mac's accessibility label), or its visible `label`. A
pressable leaf with neither reaches a screen reader as an unnamed control.
flask's UIA census (STATUS-flask 1094) counted 233 such elements on Windows
from spec nodes like the swatch tile, which carried no summary at all.

WHAT IS READ: the compiled bundle `workspace/workspace.json`, its `panels` and
`dialogs`, walked whole. A node is a PRESSABLE LEAF when its `type` is one of
INTERACTIVE, or when it carries a non-empty `behavior`, and it is not a
container (row 316 names containers) and not a `text` (its content is its
name). It is NAMED when its `summary` or its `label` is a non-empty string.

THE RATCHET: `scripts/leaf_summaries_baseline.tsv` lists unnamed leaves
accepted as debt (the dialogs, row 317b part ii). It may only SHRINK: an
unnamed leaf not listed reds, and a listed leaf that is now named (or gone)
reds too, so the file never outlives its debt.

WHAT IT DOES NOT COVER: whether the name is GOOD (that is a reading); leaves
the bundle does not hold (native widgets: the Layers tree's rows, whose names
row 316 resolves from the spec); a kind missing from INTERACTIVE that carries
no behaviour.

    python scripts/check_leaf_summaries.py --self-test
    python scripts/check_leaf_summaries.py
"""
from __future__ import annotations

import argparse
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BUNDLE = os.path.join(ROOT, "workspace", "workspace.json")
BASELINE = os.path.join(ROOT, "scripts", "leaf_summaries_baseline.tsv")

# The leaf kinds a person presses, types into or drags.
INTERACTIVE = frozenset({
    "button", "icon_button", "icon_button_group", "toggle", "checkbox", "radio",
    "radio_group", "number_input", "length_input", "text_input", "slider",
    "select", "icon_select", "combo_box", "color_swatch", "gradient_tile",
    "gradient_slider", "color_bar", "color_gradient", "color_hue_bar", "dropdown",
    "reference_point_widget", "fill_stroke_widget",
})
CONTAINERS = frozenset({"container", "row", "col", "grid", "panel", "tabs",
                        "disclosure", "tree_view"})
SECTIONS = ("panels", "dialogs")


def _named(node: dict) -> bool:
    return any(isinstance(node.get(k), str) and node[k].strip() for k in ("summary", "label"))


def _key(where: str, node: dict, path: str) -> str:
    """A leaf's stable key: its section/owner, its type and its id, or its
    path inside the owner when it has no id."""
    return f"{where}\t{node.get('type')}\t{node.get('id') or path}"


def census(bundle: dict) -> tuple[int, list[str]]:
    """(pressable leaves read, keys of the unnamed ones), over panels and dialogs."""
    seen = 0
    unnamed: list[str] = []

    def walk(n, where: str, path: str):
        nonlocal seen
        if isinstance(n, dict):
            t = n.get("type")
            if isinstance(t, str) and t not in CONTAINERS and t != "text" and (
                    t in INTERACTIVE or n.get("behavior")):
                seen += 1
                if not _named(n):
                    unnamed.append(_key(where, n, path))
            for k, v in n.items():
                walk(v, where, f"{path}/{k}")
        elif isinstance(n, list):
            for i, v in enumerate(n):
                walk(v, where, f"{path}/{i}")

    for sect in SECTIONS:
        for name, body in sorted((bundle.get(sect) or {}).items()):
            walk(body, f"{sect}/{name}", "")
    return seen, unnamed


def read_baseline(path: str) -> list[str]:
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8") as f:
        return [l.rstrip("\n") for l in f if l.strip() and not l.startswith("#")]


def verdict(seen: int, unnamed: list[str], baseline: list[str]) -> tuple[int, list[str]]:
    """(rc, report lines). rc 1 on a new unnamed leaf, a stale baseline row,
    a duplicate key, or a census that read nothing."""
    out: list[str] = []
    if seen == 0:
        return 1, ["check_leaf_summaries: REFUSED -- the census read 0 pressable leaves (wrong bundle?)"]
    dup = sorted({k for k in unnamed if unnamed.count(k) > 1})
    new = sorted(set(unnamed) - set(baseline))
    stale = sorted(set(baseline) - set(unnamed))
    for k in dup:
        out.append(f"  DUPLICATE KEY (two unnamed leaves share it; give one an id): {k}")
    for k in new:
        out.append(f"  UNNAMED (no summary, no label): {k}")
    for k in stale:
        out.append(f"  STALE BASELINE ROW (now named or gone; delete it): {k}")
    if dup or new or stale:
        out.insert(0, f"check_leaf_summaries: FAIL ({len(new)} new unnamed, {len(stale)} stale, "
                      f"{len(dup)} duplicate; {seen} pressable leaves read)")
        return 1, out
    return 0, [f"check_leaf_summaries: OK ({seen} pressable leaves read in panels + dialogs; "
               f"{seen - len(unnamed)} named; {len(unnamed)} baselined debt in "
               f"{os.path.basename(BASELINE)}). NOT COVERED: native leaves outside the bundle; "
               f"whether a name is good."]


def self_test() -> int:
    """Each arm drives the verdict on a planted bundle; every one must hold."""
    def bundle(*leaves, sect="panels"):
        return {sect: {"p": {"content": {"type": "container", "children": list(leaves)}}}}
    arms = []

    def arm(name, cond):
        arms.append((name, bool(cond)))

    s, u = census(bundle({"type": "number_input", "id": "a"}))
    arm("an unnamed input is caught", u == ["panels/p\tnumber_input\ta"] and s == 1)
    arm("...and reds", verdict(s, u, [])[0] == 1)
    s, u = census(bundle({"type": "number_input", "id": "a", "summary": "Width"}))
    arm("a summary names it", u == [] and s == 1 and verdict(s, u, [])[0] == 0)
    s, u = census(bundle({"type": "button", "id": "b", "label": "OK"}))
    arm("a label names it", u == [] and s == 1)
    s, u = census(bundle({"type": "slider", "id": "c", "summary": "  "}))
    arm("a blank summary does not", u == ["panels/p\tslider\tc"])
    s, u = census(bundle({"type": "text", "content": "x", "behavior": [{"event": "click"}]}))
    arm("a text with behaviour is named by its content", s == 0 and u == [])
    s, u = census(bundle({"type": "icon", "behavior": [{"event": "click"}]}))
    arm("any kind with behaviour is pressable", s == 1 and len(u) == 1)
    s, u = census(bundle({"type": "icon"}))
    arm("an icon without behaviour is not", s == 0)
    s, u = census(bundle({"type": "container", "behavior": [{"event": "click"}]}))
    arm("a container is row 316's, not this gate's", s == 0)
    s, u = census(bundle({"type": "color_swatch"}))
    arm("an id-less leaf is keyed by its path", u == ["panels/p\tcolor_swatch\t/content/children/0"])
    s, u = census(bundle({"type": "select", "id": "d"}, sect="dialogs"))
    arm("dialogs are read", u == ["dialogs/p\tselect\td"])
    arm("a baselined leaf passes", verdict(s, u, ["dialogs/p\tselect\td"])[0] == 0)
    arm("a stale baseline row reds", verdict(s, [], ["dialogs/p\tselect\td"])[0] == 1 if s else False)
    arm("an empty census refuses", verdict(0, [], [])[0] == 1)
    s, u = census(bundle({"type": "slider", "id": "e"}, {"type": "slider", "id": "e"}))
    arm("a duplicate key reds", verdict(s, u, ["panels/p\tslider\te"])[0] == 1)
    failed = [n for n, ok in arms if not ok]
    for n, ok in arms:
        print(f"  {'ok ' if ok else 'FAIL'} {n}")
    print(f"check_leaf_summaries --self-test: {len(arms) - len(failed)}/{len(arms)} arms hold")
    return 1 if failed else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--bundle", default=BUNDLE)
    ap.add_argument("--baseline", default=BASELINE)
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    with open(a.bundle, encoding="utf-8") as f:
        seen, unnamed = census(json.load(f))
    rc, lines = verdict(seen, unnamed, read_baseline(a.baseline))
    print("\n".join(lines))
    return rc


if __name__ == "__main__":
    sys.exit(main())
