#!/usr/bin/env python3
"""Every effect word and function word that Flask's panels/actions/dialogs/layout
YAML uses must either have an arm in ``jas_flask/static/js/app.js`` or be listed
in the shrink-only ledger ``scripts/flask_app_js_words_ledger.json`` (row 782).

WHY THIS EXISTS
---------------
``workspace/actions.yaml`` called ``invert(old_color)`` and
``complement(old_color)`` for the Color menu's Invert and Complement actions,
while ``jas_flask/static/js/app.js`` lacked both arms in ``colorFunctions`` —
so both menu items silently wrote an empty string in Flask. A new effect word
or expression function added to the YAML was never checked against ``app.js``.

WHAT IT ASSERTS
---------------
1. Every effect word (key of an effect object in ``effects`` / ``on_check`` /
   ``then`` / ``else`` / ``do`` / ``in``) and every expression function call
   name used across the YAML surfaces Flask runs (``workspace/actions.yaml``,
   ``workspace/layout.yaml``, ``workspace/panels/*.yaml``,
   ``workspace/dialogs/*.yaml``) is extracted from the live YAML.
2. The sets of effect words and function words handled by ``app.js`` are
   DERIVED from ``app.js``'s own source (``runEffects``, ``runEffect``,
   ``colorFunctions``, ``evalExpr``, ``dialogEvalExpr``), never typed by hand.
3. Any YAML word missing from ``app.js`` that is NOT in the shrink-only ledger
   ``scripts/flask_app_js_words_ledger.json`` FAILS the gate.
4. Any row in the ledger that ``app.js`` now handles or that YAML no longer
   uses is flagged as STALE so the ledger can only shrink.

WHAT IT DOES NOT COVER
----------------------
* ``workspace/tools/*.yaml`` is executed by ``engine/tools.mjs``, not
  ``app.js``, so tool YAMLs are out of scope here.
* CSS blocks (``style:`` subtrees and ``theme.yaml``) hold CSS functions such
  as ``rgba(...)`` and ``var(...)``, not expression calls.
* Having an arm in ``app.js`` proves the word is dispatched, not that its
  runtime semantics match the reference (that is pinned by
  ``jas_flask/tests/js/test_app_effects.mjs``).

    python3 scripts/check_flask_app_js_words.py              # the gate
    python3 scripts/check_flask_app_js_words.py --self-test  # can it fail?
"""
from __future__ import annotations

import argparse
import dataclasses
import json
import os
import pathlib
import re
import sys
import tempfile

import yaml

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from workspace_interpreter.expr_parser import FuncCall, Lambda, Let, parse  # noqa: E402

APP_JS = ROOT / "jas_flask" / "static" / "js" / "app.js"
WORKSPACE_DIR = ROOT / "workspace"
LEDGER_PATH = ROOT / "scripts" / "flask_app_js_words_ledger.json"

PROSE_KEYS = frozenset({
    "description", "summary", "label", "tooltip", "comment", "menu_label",
    "title", "help", "placeholder", "notes", "text", "message", "caption",
})
CSS_KEYS = frozenset({"style"})
CALL_RE = re.compile(r"\b[A-Za-z_][A-Za-z0-9_]*\(")

# Anti-vacuity floors: minimum counts proving the walks reached real subjects.
MIN_USED_EFFECTS = 100
MIN_USED_FUNCS = 25
MIN_HANDLED_EFFECTS = 30
MIN_HANDLED_FUNCS = 12


def _cut_block(src: str, start_marker: str, end_marker: str, label: str) -> str:
    start = src.find(start_marker)
    if start < 0:
        raise ValueError(f"anchor vanished in app.js: missing {label!r} ({start_marker!r})")
    end = src.find(end_marker, start)
    if end < 0:
        raise ValueError(f"anchor vanished in app.js: missing end of {label!r} ({end_marker!r})")
    return src[start:end + len(end_marker)]


def extract_app_js_words(app_js_src: str) -> tuple[set[str], set[str]]:
    """Derive handled (effect_words, function_words) directly from app.js source."""
    re_src = (
        _cut_block(app_js_src, "  function runEffects(", "\n  }\n", "runEffects")
        + "\n"
        + _cut_block(app_js_src, "  function runEffect(", "\n  }\n", "runEffect")
    )
    handled_effects: set[str] = set()
    handled_effects.update(re.findall(r"effect\.([A-Za-z_][A-Za-z0-9_]*)\b", re_src))
    handled_effects.update(re.findall(r'effect\["([A-Za-z0-9_.]+)"\]', re_src))
    handled_effects.update(re.findall(r"effect\['([A-Za-z0-9_.]+)'\]", re_src))
    handled_effects.update(re.findall(r'effect\.hasOwnProperty\("([A-Za-z0-9_.]+)"\)', re_src))
    handled_effects.discard("hasOwnProperty")
    handled_effects.discard("in")

    cf_src = _cut_block(app_js_src, "  var colorFunctions = {", "\n  };\n", "colorFunctions")
    ee_src = _cut_block(app_js_src, "  function evalExpr(", "\n  }\n", "evalExpr")
    de_src = _cut_block(app_js_src, "  function dialogEvalExpr(", "\n  }\n", "dialogEvalExpr")

    handled_funcs: set[str] = set()
    handled_funcs.update(re.findall(r"^\s+([A-Za-z_][A-Za-z0-9_]*)\s*:\s*function\b", cf_src, re.M))
    handled_funcs.update(re.findall(r'fnMatch\[1\]\s*===\s*"([A-Za-z_][A-Za-z0-9_]*)"', ee_src))
    handled_funcs.update(re.findall(r'fname\s*===\s*"([A-Za-z_][A-Za-z0-9_]*)"', de_src))
    return handled_effects, handled_funcs


def _extract_calls_ast(node, bound: frozenset[str], out: list[str]) -> None:
    if isinstance(node, Lambda):
        _extract_calls_ast(node.body, bound | frozenset(node.params), out)
        return
    if isinstance(node, Let):
        _extract_calls_ast(node.value, bound, out)
        _extract_calls_ast(node.body, bound | {node.name}, out)
        return
    if isinstance(node, FuncCall) and node.name not in bound:
        out.append(node.name)
    if dataclasses.is_dataclass(node):
        for f in dataclasses.fields(node):
            _extract_calls_ast(getattr(node, f.name), bound, out)
    elif isinstance(node, (list, tuple)):
        for item in node:
            _extract_calls_ast(item, bound, out)


def _walk_effects(eff_list, rel: str, keypath: str, effects_sites: dict[str, str]) -> None:
    if not isinstance(eff_list, list):
        return
    for idx, eff in enumerate(eff_list):
        if not isinstance(eff, dict):
            continue
        item_path = f"{keypath}[{idx}]"
        for k, v in eff.items():
            # Modifier keys on compound effect forms are not effect verbs.
            if k == "in" and "let" in eff:
                _walk_effects(v, rel, f"{item_path}.in", effects_sites)
                continue
            if k == "as" and len(eff) > 1:
                continue
            if k == "do" and "foreach" in eff:
                _walk_effects(v, rel, f"{item_path}.do", effects_sites)
                continue
            effects_sites.setdefault(k, f"{rel}{item_path}")
            if k == "if" and isinstance(v, dict):
                _walk_effects(v.get("then"), rel, f"{item_path}.if.then", effects_sites)
                _walk_effects(v.get("else"), rel, f"{item_path}.if.else", effects_sites)
            elif k == "start_timer" and isinstance(v, dict):
                _walk_effects(v.get("effects"), rel, f"{item_path}.start_timer.effects", effects_sites)


def flask_yaml_files(workspace_dir: pathlib.Path) -> list[pathlib.Path]:
    """Return every YAML file Flask loads and passes to app.js."""
    files: list[pathlib.Path] = []
    for name in ("actions.yaml", "layout.yaml"):
        p = workspace_dir / name
        if p.is_file():
            files.append(p)
    for sub in ("panels", "dialogs"):
        sub_dir = workspace_dir / sub
        if sub_dir.is_dir():
            for p in sorted(sub_dir.glob("*.yaml")):
                files.append(p)
    return files


def scan_yaml_words(workspace_dir: pathlib.Path) -> tuple[dict[str, str], dict[str, str]]:
    """Return ({effect_word: first_site}, {func_word: first_site}) across Flask YAML."""
    effects_sites: dict[str, str] = {}
    funcs_sites: dict[str, str] = {}
    ws_parent = workspace_dir.resolve().parent

    def walk(node, rel: str, keypath: str) -> None:
        if isinstance(node, dict):
            for k, v in node.items():
                if k in ("effects", "on_check") and isinstance(v, list):
                    _walk_effects(v, rel, f"{keypath}.{k}", effects_sites)
                if isinstance(k, str) and (k in PROSE_KEYS or k in CSS_KEYS):
                    continue
                walk(v, rel, f"{keypath}.{k}")
        elif isinstance(node, list):
            for i, v in enumerate(node):
                walk(v, rel, f"{keypath}[{i}]")
        elif isinstance(node, str) and CALL_RE.search(node):
            texts = re.findall(r"\{\{(.*?)\}\}", node) if "{{" in node else [node]
            for text in texts:
                try:
                    ast = parse(text.strip())
                except Exception:
                    continue
                found: list[str] = []
                _extract_calls_ast(ast, frozenset(), found)
                for fn in found:
                    if fn != "__apply__":
                        funcs_sites.setdefault(fn, f"{rel}{keypath}")

    for path in flask_yaml_files(workspace_dir):
        rel = path.resolve().relative_to(ws_parent).as_posix()
        with open(path, encoding="utf-8") as f:
            doc = yaml.safe_load(f)
        walk(doc, rel, "")

    return effects_sites, funcs_sites


def load_ledger(ledger_path: pathlib.Path) -> tuple[set[str], set[str], list[str]]:
    """Load shrink-only ledger; returns (effects, funcs, format_errors)."""
    raw = json.loads(ledger_path.read_text(encoding="utf-8"))
    errs: list[str] = []
    eff_list = raw.get("unhandled_effects")
    fn_list = raw.get("unhandled_functions")
    if not isinstance(eff_list, list) or not isinstance(fn_list, list):
        return set(), set(), [f"{ledger_path.name}: missing unhandled_effects / unhandled_functions lists"]
    if len(eff_list) != len(set(eff_list)):
        errs.append(f"{ledger_path.name}: duplicate entries in unhandled_effects")
    if len(fn_list) != len(set(fn_list)):
        errs.append(f"{ledger_path.name}: duplicate entries in unhandled_functions")
    return set(eff_list), set(fn_list), errs


def check(
    workspace_dir: pathlib.Path,
    app_js_path: pathlib.Path,
    ledger_path: pathlib.Path,
    *,
    enforce_floors: bool = True,
) -> tuple[list[str], dict[str, int]]:
    """Run the gate. Returns (errors, counts)."""
    errors: list[str] = []
    app_js_src = app_js_path.read_text(encoding="utf-8")
    try:
        handled_effects, handled_funcs = extract_app_js_words(app_js_src)
    except ValueError as e:
        return [str(e)], {}

    used_effects, used_funcs = scan_yaml_words(workspace_dir)
    ledger_effects, ledger_funcs, ledger_errs = load_ledger(ledger_path)
    errors.extend(ledger_errs)

    counts = {
        "used_effects": len(used_effects),
        "handled_effects": len(handled_effects),
        "used_funcs": len(used_funcs),
        "handled_funcs": len(handled_funcs),
    }

    if enforce_floors:
        if len(used_effects) < MIN_USED_EFFECTS:
            errors.append(
                f"anti-vacuity: only {len(used_effects)} effect words found in YAML (floor {MIN_USED_EFFECTS})"
            )
        if len(used_funcs) < MIN_USED_FUNCS:
            errors.append(
                f"anti-vacuity: only {len(used_funcs)} function words found in YAML (floor {MIN_USED_FUNCS})"
            )
        if len(handled_effects) < MIN_HANDLED_EFFECTS:
            errors.append(
                f"anti-vacuity: only {len(handled_effects)} effect arms extracted from app.js (floor {MIN_HANDLED_EFFECTS})"
            )
        if len(handled_funcs) < MIN_HANDLED_FUNCS:
            errors.append(
                f"anti-vacuity: only {len(handled_funcs)} function arms extracted from app.js (floor {MIN_HANDLED_FUNCS})"
            )

    live_missing_effects = set(used_effects) - handled_effects
    live_missing_funcs = set(used_funcs) - handled_funcs
    counts["missing_effects"] = len(live_missing_effects)
    counts["missing_funcs"] = len(live_missing_funcs)

    new_effects = sorted(live_missing_effects - ledger_effects)
    for w in new_effects:
        errors.append(
            f"NEW unhandled effect word in app.js: `{w}` (first used at {used_effects[w]}) — "
            f"add an arm in jas_flask/static/js/app.js"
        )

    new_funcs = sorted(live_missing_funcs - ledger_funcs)
    for w in new_funcs:
        errors.append(
            f"NEW unhandled function word in app.js: `{w}(...)` (first used at {used_funcs[w]}) — "
            f"add an arm in jas_flask/static/js/app.js"
        )

    # Shrink-only ledger: stale rows (now handled by app.js or no longer used in YAML) must be deleted.
    stale_effects = sorted(ledger_effects - live_missing_effects)
    for w in stale_effects:
        why = "now handled by app.js" if w in handled_effects else "no longer used in Flask YAML"
        errors.append(
            f"STALE ledger row in unhandled_effects: `{w}` ({why}) — delete the row so the ledger shrinks"
        )

    stale_funcs = sorted(ledger_funcs - live_missing_funcs)
    for w in stale_funcs:
        why = "now handled by app.js" if w in handled_funcs else "no longer used in Flask YAML"
        errors.append(
            f"STALE ledger row in unhandled_functions: `{w}` ({why}) — delete the row so the ledger shrinks"
        )

    return errors, counts


def self_test() -> int:
    """Prove the gate fails closed on every fault class it claims to catch."""
    real_app_js = APP_JS.read_text(encoding="utf-8")

    with tempfile.TemporaryDirectory() as td:
        tmp = pathlib.Path(td)
        ws = tmp / "workspace"
        (ws / "panels").mkdir(parents=True)
        (ws / "dialogs").mkdir(parents=True)
        app_js = tmp / "app.js"
        ledger = tmp / "flask_app_js_words_ledger.json"

        app_js.write_text(real_app_js, encoding="utf-8", newline="\n")
        (ws / "actions.yaml").write_text(
            "actions:\n"
            "  sample_action:\n"
            "    effects:\n"
            "      - let: { c: 'invert(state.fill_color)' }\n"
            "      - set: { fill_color: 'complement(c)' }\n"
            "      - doc.op: { op: noop }\n",
            encoding="utf-8",
            newline="\n",
        )
        (ws / "panels" / "sample_panel.yaml").write_text(
            "content:\n"
            "  type: button\n"
            "  bind: { value: 'hex(state.fill_color)' }\n"
            "  behavior:\n"
            "    - event: click\n"
            "      effects:\n"
            "        - set_panel_state: { key: x, value: 'trim(state.name)' }\n",
            encoding="utf-8",
            newline="\n",
        )
        ledger.write_text(
            json.dumps({"unhandled_effects": ["doc.op"], "unhandled_functions": []}),
            encoding="utf-8",
            newline="\n",
        )

        # 1. Clean baseline passes.
        errs, _ = check(ws, app_js, ledger, enforce_floors=False)
        assert not errs, f"clean self-test unexpectedly failed: {errs}"

        # 2. Planted unhandled effect word -> MUST FAIL naming it.
        (ws / "panels" / "planted_eff.yaml").write_text(
            "content:\n"
            "  behavior:\n"
            "    - event: click\n"
            "      effects:\n"
            "        - planted_effect_word: { x: 1 }\n",
            encoding="utf-8",
            newline="\n",
        )
        errs, _ = check(ws, app_js, ledger, enforce_floors=False)
        assert any("planted_effect_word" in e for e in errs), f"planted effect missed: {errs}"
        (ws / "panels" / "planted_eff.yaml").unlink()

        # 3. Planted unhandled function word -> MUST FAIL naming it.
        (ws / "panels" / "planted_fn.yaml").write_text(
            "content:\n"
            "  bind:\n"
            "    value: 'planted_func_word(state.fill_color)'\n",
            encoding="utf-8",
            newline="\n",
        )
        errs, _ = check(ws, app_js, ledger, enforce_floors=False)
        assert any("planted_func_word" in e for e in errs), f"planted func missed: {errs}"
        (ws / "panels" / "planted_fn.yaml").unlink()

        # 4. Stale ledger row (word already handled by app.js) -> MUST FAIL demanding shrink.
        ledger.write_text(
            json.dumps({"unhandled_effects": ["doc.op", "set"], "unhandled_functions": ["invert"]}),
            encoding="utf-8",
            newline="\n",
        )
        errs, _ = check(ws, app_js, ledger, enforce_floors=False)
        assert any("STALE" in e and "`set`" in e for e in errs), f"stale effect missed: {errs}"
        assert any("STALE" in e and "`invert`" in e for e in errs), f"stale func missed: {errs}"
        ledger.write_text(
            json.dumps({"unhandled_effects": ["doc.op"], "unhandled_functions": []}),
            encoding="utf-8",
            newline="\n",
        )

        # 5. Row 782 regression proof: removing invert and complement from app.js -> MUST FAIL naming both.
        stripped_js = re.sub(
            r"^\s+(?:invert|complement):\s*function\s*\(c\)\s*\{.*?\n\s+\},\n",
            "",
            real_app_js,
            flags=re.M | re.S,
        )
        assert stripped_js != real_app_js, "failed to strip invert/complement for regression test"
        app_js.write_text(stripped_js, encoding="utf-8", newline="\n")
        errs, _ = check(ws, app_js, ledger, enforce_floors=False)
        assert any("`invert(...)`" in e for e in errs), f"removed invert missed: {errs}"
        assert any("`complement(...)`" in e for e in errs), f"removed complement missed: {errs}"

        # 6. Vanished app.js anchor -> MUST FAIL rather than returning a false zero.
        app_js.write_text("// empty file\n", encoding="utf-8", newline="\n")
        errs, _ = check(ws, app_js, ledger, enforce_floors=False)
        assert any("anchor vanished" in e for e in errs), f"vanished anchor missed: {errs}"

    print("check_flask_app_js_words --self-test: OK (6/6 arms)")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--self-test", action="store_true", help="prove the gate catches planted words and stale rows")
    args = ap.parse_args()
    if args.self_test:
        return self_test()

    errors, counts = check(WORKSPACE_DIR, APP_JS, LEDGER_PATH, enforce_floors=True)
    if errors:
        print(f"check_flask_app_js_words: FAIL ({len(errors)} finding(s))", file=sys.stderr)
        for e in errors:
            print(f"  - {e}", file=sys.stderr)
        return 1

    print(
        f"check_flask_app_js_words: OK ("
        f"effects: {counts['used_effects']} used, {counts['handled_effects']} in app.js, "
        f"{counts['missing_effects']} in shrink-only ledger; "
        f"functions: {counts['used_funcs']} used, {counts['handled_funcs']} in app.js, "
        f"{counts['missing_funcs']} in shrink-only ledger)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
