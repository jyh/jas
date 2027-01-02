#!/usr/bin/env python3
"""Every action whose DECLARED effects do nothing must say which port implements
it natively -- and the two ports must agree.

WHY THIS EXISTS
---------------
64 of the 237 actions in `workspace/actions.yaml` are LOG-ONLY: their entire
effect list is `- log: "name"`. That is not a defect by itself. `undo`, `copy`,
`paste`, `save`, `group` are all log-only, and they all work, because the effect
vocabulary cannot express "run the undo stack" and each port implements them
natively. That is legitimate and permanent.

THE PROBLEM IS THAT NOTHING DISTINGUISHES THEM. In the spec,
`toggle_artboard_orientation` -- implemented in NEITHER active port, and rendered
ALWAYS ENABLED in `artboard_options.yaml` -- has exactly the same shape as
`undo`. 83 enabled controls point into this undifferentiated pile, and no one can
tell from the spec which of them do anything.

A convention exists and it is WRONG. Nine of the 64 carry the literal string
`(native)` inside their log message. At least two of those nine --
`toggle_artboard_orientation` and `toggle_artboard_chain_link` -- were implemented
in neither port when this was written (both are effects in actions.yaml now, since
2026-10-15 and 2026-10-24). A marker that is false on 22% of its own uses is worse than no
marker, and it is the house's recurring shape: a human-readable claim in a
machine-read file that nobody rechecks.

The mechanism to say it properly ALREADY EXISTS and holds exactly one entry:
`native_intercepts` at the top of `actions.yaml` lists `export_to_pdf` and
nothing else.

WHAT THIS GATE DOES
-------------------
It reads both ports' native dispatch tables and classifies every log-only action
four ways:

  native_both     both ports handle it natively -- legitimate, belongs in
                  `native_intercepts`
  DIVERGENT       exactly one port handles it -- a PRIME DIRECTIVE VIOLATION,
                  and an artist-visible one: the control works in one app and
                  does nothing in the other
  unclassified    NO DISPATCH ENTRY FOUND IN EITHER PORT. This is a MIXED
                  bucket and must not be read as "dead". It contains genuinely
                  unbuilt actions AND actions whose feature works natively
                  behind a different entry point -- the Layers row controls
                  (eye / lock / twirl / rename / select) live in
                  `lp_tree`'s row template (`do`), which no native port
                  reads, because both draw tree rows natively; the action id is unreferenced while
                  the feature works. Separating the two needs per-action
                  tracing, which is what the ledger is for. Guessing function
                  names does not do it -- this gate's author tried and got one
                  of three.
  deferred        dispatched by name in neither port, and its `enabled_when`
                  is the literal false: no control can ever run it, so the log
                  stub is its whole behaviour (a spec deferral shown greyed out,
                  "Coming soon"). DERIVED from the YAML, never declared. An
                  expression that is merely false today is not a deferral.
  bypassed        declared, dispatched by name in neither port, but the FEATURE
                  exists natively behind a different entry point. Judgement, so
                  it must be DECLARED in `action_implementation_ledger.json`
                  with machine-checked claims -- see `verify_asserts` in
                  check_widget_kind_dispatch.py for the mechanism and the reason
                  it exists.

THE EXTRACTION RULE, which is the whole trick
---------------------------------------------
A dispatch arm whose body merely ROUTES BACK to the generic action pipeline is
NOT native handling. This is not a detail -- it is the exact misread this gate
was predicted to make. In jas_dioxus:

    "save_as" | "revert" | "quit" | ... => {
        let _ = dispatch_action(&action, ...);      // <- back to the log stub
    }

`save_as` LOOKS like a handled arm. It is a pass-through, and Save As does
nothing in that port. JasSwift has the same shape with `runYamlActionByName`,
and additionally uses `break` for declared placeholders. So an arm counts as
native only when its body does real work.

WHAT IT DOES NOT COVER
----------------------
* It reads dispatch TABLES, not behaviour. An arm that is present and wrong is
  native here.
* Reachability is not checked: an action no control invokes is still classified.
* The frozen ports are out of scope by POLICY.md section 1.
"""

import json
import pathlib
import re
import sys

import yaml

REPO = pathlib.Path(__file__).resolve().parent.parent
ACTIONS = REPO / "workspace" / "actions.yaml"
LEDGER = REPO / "scripts" / "action_implementation_ledger.json"

RUST_DISPATCH = [
    REPO / "jas_dioxus" / "src" / "workspace" / "menu_bar.rs",
] + sorted((REPO / "jas_dioxus" / "src" / "panels").glob("*.rs"))

SWIFT_DISPATCH = [
    REPO / "JasSwift" / "Sources" / "Menu" / "JasCommands.swift",
    REPO / "JasSwift" / "Sources" / "Interpreter" / "YamlPanelBodyView.swift",
    # The panel action dispatcher (`dispatchPanelAction`) moved here out of
    # the view; its native arms (set_concept_param, ...) are the view's.
    REPO / "JasSwift" / "Sources" / "Interpreter" / "PanelWidgetEvents.swift",
    # The model-pure menu verbs by name (`MenuActions.run`, Rust's
    # `menu_native::run`): JasCommands routes them here, as Rust's menu_bar.rs
    # routes them to menu_native.
    REPO / "JasSwift" / "Sources" / "Menu" / "MenuActions.swift",
] + sorted((REPO / "JasSwift" / "Sources" / "Panels").glob("*.swift"))

# THE THIRD RUST DISPATCH TABLE, and the one that made this gate report four
# false divergences on its first production run. `dispatch_action` in the
# renderer carries NATIVE INTERCEPTS -- `if action == "new_symbol" || ...` --
# which is why symbols_panel.rs's arm is a deliberate pass-through: its own
# docstring says "the shared dispatch_action pipeline, where the native
# intercept mints ids and calls the Controller ops". A panel arm that routes
# is not always an unimplemented action; sometimes the implementation is one
# layer down.
RUST_INTERCEPTS = REPO / "jas_dioxus" / "src" / "interpreter" / "renderer.rs"
RUST_INTERCEPT_RE = re.compile(r'action == "([a-z_0-9]+)"')

# A HOST MODULE'S DECLARED ACTION LIST (W2b-17). A native intercept can live in
# a web-free host that both the renderer and the Windows engine call; the
# renderer then tests membership in its `pub const ACTIONS` list, and the verb
# names appear only there. The literal scan above cannot see them, and it read
# `new_symbol` and `place_instance` as DIVERGENT:swift the moment they moved:
# the self-test's anchors caught it. So every `interpreter/*_host.rs` declaring
# `pub const ACTIONS` is read as intercepts too.
RUST_HOST_DIR = REPO / "jas_dioxus" / "src" / "interpreter"
RUST_HOST_ACTIONS_RE = re.compile(r'pub const ACTIONS: \[&str; \d+\] = \[(.*?)\];', re.S)

# Guard arms: `c if c.starts_with("toggle_panel_") => {...}`. A pattern guard,
# invisible to a string-literal scan, and jas_dioxus routes every panel toggle
# through one.
RUST_GUARD_PREFIX_RE = re.compile(r'starts_with\("([a-z_0-9]+)_"\)')

# Calls that mean "hand this back to the generic pipeline". An arm whose body
# contains one of these and nothing else is a pass-through, not a handler.
ROUTING_CALLS = ("dispatch_action", "runYamlActionByName", "run_yaml_action")

# jas_dioxus's menu keys on a legacy cmd string, not the action name. From
# `cmd_for` in menu_bar.rs. Actions absent here pass through unchanged.
RUST_CMD_ALIAS = {
    "new_document": "new",
    "open_file": "open",
    "open_document_setup": "document_setup",
    "open_print_dialog": "print",
    "hide_selection": "hide",
    # toggle_pane / toggle_panel fold a param into the cmd; handled by prefix.
}
RUST_CMD_PREFIX = ("toggle_pane", "toggle_panel")

# Anti-vacuity floors, EXACT rather than slack (Flask's law). An extraction that
# silently stopped matching would report every action dead and read as a
# catastrophe rather than as a broken parse -- but one that matched everything
# would read as a clean tree, which is the dangerous direction.
# 51 since `exit_isolation_to_level` gained its pops (2026-10-25): both
# breadcrumbs had truncated their own stacks natively, and now run it. 48 the
# same day: `unlock_all`, `hide_selection` and `show_all` became `doc.op` (the op
# layer by name) and left both ports' native menu tables. 47 the same day:
# `lock` followed them (`doc.op: {op: lock_selection}`). 46 the same day:
# `select_all` (`doc.op: {op: select_all}`, no snapshot), and every route to it.
# 43 the same day: `group`, `ungroup` and `ungroup_all` (by-name ops
# `group_selection`, `ungroup_selection`, `ungroup_all` in all three op layers).
# 42 the same day: `make_instance` (`doc.make_instance`, which mints its two ids
# and applies create_reference + move_selection); every native table is gone.
# 41 on 2026-10-26: `delete_selection` (reference-aware: it asks through
# `active_document.selection_orphan_count`, else `doc.op: {op: delete_selection}`).
# 40 the same day: `place_instance` (`doc.place_instance`, which mints its id).
# 38 the same day: `place_concept_instance` and `set_concept_param`
# (`doc.place_concept_instance`, `doc.set_concept_param`).
# 37 the same day: `promote_to_concept` (`doc.promote_to_concept`).
# 36 the same day: `new_symbol` (`doc.new_symbol`, which binds its master).
# 35 the same day: `apply_concept_operation` (`doc.apply_concept_operation`).
# 33 the same day: `delete_symbol_action` and `delete_symbol_orphan_confirm_ok`
# (`doc.delete_symbol`, the confirm asked through `active_document.symbol_usage`).
# 30 on 2026-10-26 evening: `paste`, `paste_in_place`, `paste_preserving_layers`
# (`doc.paste`, fed the shell's clipboard read as `param.clipboard`; item 8 M′).
# 29 the same evening: `noop` (the Print dialog's two disabled placeholders)
# declares an EMPTY effect list: it does nothing on purpose.
# 28 the same evening: `copy` (`doc.copy_selection_to_clipboard`, the payload
# the shell writes; item 8 M′ step (d)).
# 26 on 2026-10-27: `undo` and `redo` (`doc.op: {op: undo|redo}`, STATUS-jas
# item 36).
# 25 the same day: `toggle_brush_library_persistent`
# (`preferences.toggle_member`, STATUS-jas item 37).
# 19 the same day: the Layers row's six (STATUS-jas item 38 step 3b):
# `cycle_element_visibility`, `toggle_element_lock` (`doc.op` with an evaluated
# `path`), `toggle_element_twirl` (`list_toggle` on `collapsed_paths`),
# `rename_element`, `confirm_rename`, `cancel_rename` (`renaming_element`, and
# `doc.op: {op: set_element_name}`). Both native trees still run their own
# handlers; routing them through these actions is a later step.
# 17 the same day: `layers_panel_select` and `layers_element_select` (item 38
# step 3c: a plain click; the panel selection is `[as_path(param.path)]`, the
# element selection the op layer's `select_element`). Shift and Command are a
# later step, and both native trees still run their own handlers.
# 16 on 2026-10-28: `toggle_panel` runs its YAML (`layout: {op: toggle_panel}`,
# the shared layout-op runtime; the engine runs it on the dock it holds).
# 12 the same day: `layers_nav_up/down/left/right` (item 8 class L) run their
# YAML: a move dispatches `layers_panel_select`, a twirl is a `list_toggle` on
# `collapsed_paths` (panel_scope_actions.json). No port routes the tree's
# arrow keys to them yet; that is a later step.
# 11 the same day: `layers_select_all` runs its YAML (the visible rows, scoped
# to an isolation); both trees' Ctrl/Command+A dispatch it through the
# `keyboard:` rows, and both native select-all arms are gone.
# 10 the same day: `solo_element_visibility` runs its YAML (`set_element_visibility`
# ops, the saved siblings in `solo_path`/`solo_saved`); both trees' Option-click on
# the eye dispatches it, and both native solo arms are gone.
# 9 on 2026-11-07: `scroll_to_selected` runs its YAML (row 78: a
# `set_panel_state` of the Layers panel's `collapsed_paths` through
# `tree_reveal`). No port dispatches it yet; both still reveal in the tree's
# draw until the trigger lands (row 78 step 2).
# 7 on 2026-11-17: `save_brush_library` opens its dialog and
# `open_brush_libraries_menu` runs `open_menu` (STATUS-jas row 8's wiring).
# 5 on 2026-12-01 (STATUS-jas row 374): `close_window` and
# `save_all_then_close` LEFT together. Each runs a declared effect now
# (`app.close_window`, `app.save_all_then_close`) that the reference records
# on its store, the engine names in its reply and Swift's `HostWindow` seam
# carries out, all three driven by the dialog-action corpus's
# `save_changes.json`. Two leaving at once is why the delta is 2.
# 4 on 2026-12-01 (STATUS-jas row 374): `revert` LEFT. It runs `doc.revert`,
# File > Revert's one law: the reference over the saved document its host
# holds (`StateStore.hold_saved_document`), Rust through
# `effects::revert_document` (the engine's host lends its `saved_svg`, the web
# its tab's), Swift through the `HostDocument` seam; the dialog-action
# corpus's `revert.json` drives all three.
# 5 on 2026-12-31: pick_color_from_screen came, a picker of the system or browser.
MIN_LOG_ONLY = 5
# Of those, the ones that DECLARE `native: <reason>` (host acts: an OS dialog,
# the dock), each verified native in both ports. EXACT, as MIN_LOG_ONLY is.
# 4 on 2026-10-26: open_file, save_as, revert, toggle_panel (item 8 class H;
# close_window and save_all_then_close have no arm in either port, so they
# cannot declare it, and the clipboard four are engine law plus a host write).
# 3 on 2026-10-28: toggle_panel left (it declares a `layout:` effect now).
# 2 on 2026-12-01: revert left (row 374: `doc.revert`, its YAML does the work,
# so its `native:` declaration would be false and was removed with the log).
# 3 on 2026-12-31: pick_color_from_screen.
NATIVE_DECLARED = 3
MIN_RUST_ARMS = 60
MIN_SWIFT_ARMS = 60


class ParseFailure(Exception):
    """The source did not have the shape this gate reads."""


def log_only_actions(doc: dict) -> set[str]:
    """Actions whose entire effect list is `- log:`."""
    out = set()
    for name, spec in (doc.get("actions") or {}).items():
        if not isinstance(spec, dict):
            continue
        eff = spec.get("effects")
        if not isinstance(eff, list) or not eff:
            continue
        kinds = [next(iter(e)) if isinstance(e, dict) else str(e) for e in eff]
        if set(kinds) == {"log"}:
            out.add(name)
    return out


def never_enabled(doc: dict) -> set[str]:
    """Actions whose `enabled_when` is the literal false: no control can ever
    run them, so a log stub is their whole and honest behaviour (a spec
    deferral, "Coming soon"). Derived from the YAML, never declared."""
    out = set()
    for name, spec in (doc.get("actions") or {}).items():
        if not isinstance(spec, dict) or "enabled_when" not in spec:
            continue
        ew = spec["enabled_when"]
        if ew is False or (isinstance(ew, str) and ew.strip() == "false"):
            out.add(name)
    return out


def native_declared(doc: dict) -> dict[str, str]:
    """Actions that DECLARE themselves native: `native: <reason>` on the action
    entry (a non-empty string), the host acts a YAML cannot do (an OS dialog,
    the window, the dock). Declared ON the entry, not in `native_intercepts`,
    because `check_workspace_ids` refuses a verb in both tables and the entry
    keeps its description and `enabled_when`."""
    out = {}
    for name, spec in (doc.get("actions") or {}).items():
        if isinstance(spec, dict) and isinstance(spec.get("native"), str) and spec["native"]:
            out[name] = spec["native"]
    return out


def check_native_declared(declared: dict, rows: dict) -> list[str]:
    """A declaration is a claim, so verify it: each declared action must be a
    log-only action native in BOTH ports. Returns one line per false one."""
    out = []
    for a in sorted(declared):
        v = rows.get(a)
        if v is None:
            out.append(f"{a}: declares `native:` but is not a log-only action, so its YAML does the work")
        elif v != "native_both":
            out.append(f"{a}: declares `native:` but classifies {v}")
    return out


def native_intercepts(doc: dict) -> set[str]:
    ni = doc.get("native_intercepts") or []
    out = set()
    for e in ni:
        out.add(e if isinstance(e, str) else str(
            e.get("action") or e.get("name") or next(iter(e))))
    return out


def _rust_arm_body(src: str, at: int) -> str:
    """The body of a Rust match arm whose `=>` ends at `at`.

    BRACE-MATCHED, not "up to the next label". The first draft of this gate read
    to the next label or 4000 characters, which meant the LAST arm of a match
    swallowed whatever functions followed it -- and the last arm of
    menu_bar.rs's match is the pass-through, so `save_as` read as native. The
    anchor self-test caught it, which is the entire reason the anchors are
    hand-verified against the live tree rather than against a fixture I wrote.
    """
    i = at
    while i < len(src) and src[i].isspace():
        i += 1
    if i < len(src) and src[i] == "{":
        depth = 0
        for j in range(i, len(src)):
            if src[j] == "{":
                depth += 1
            elif src[j] == "}":
                depth -= 1
                if depth == 0:
                    return src[i:j + 1]
        return src[i:]
    # Expression arm: read to the comma that ends it, at depth zero.
    depth = 0
    for j in range(i, len(src)):
        c = src[j]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                return src[i:j]
            depth -= 1
        elif c == "," and depth == 0:
            return src[i:j]
    return src[i:]


SWIFT_TERMINATOR = re.compile(r'^[ \t]*(?:case[ \t]+|default[ \t]*:)', re.M)


def arms(src: str, case_re: re.Pattern, lang: str) -> dict[str, str]:
    """Map every string-literal dispatch label to the body that follows it.

    Rust bodies are brace-matched. Swift `case` bodies have no braces, so they
    run to the next `case`/`default` -- `default` included deliberately, since
    the last real case before it would otherwise absorb the pass-through
    default and read as native.
    """
    hits = list(case_re.finditer(src))
    out: dict[str, str] = {}
    for i, m in enumerate(hits):
        if lang == "rust":
            body = _rust_arm_body(src, m.end())
        else:
            nxt = SWIFT_TERMINATOR.search(src, m.end())
            body = src[m.end():nxt.start() if nxt else min(len(src), m.end() + 2000)]
        for label in re.findall(r'"([a-z_0-9]+)"', m.group(0)):
            out.setdefault(label, "")
            out[label] += body
    return out


RUST_CASE = re.compile(
    r'^[ \t]*"[a-z_0-9]+"(?:[ \t]*\|[ \t]*(?:\n[ \t]*\|[ \t]*)?"[a-z_0-9]+")*[ \t]*(?:\n[ \t]*\|[^=]*)?=>',
    re.M)
SWIFT_CASE = re.compile(
    r'^[ \t]*case[ \t]+"[a-z_0-9]+"(?:[ \t]*,[ \t]*"[a-z_0-9]+")*[ \t]*:', re.M)


# Calls that are PLUMBING, not work: allocation, cloning, borrowing, option
# handling. A body whose only calls are these plus a routing call is delivering
# the routing call, not handling the action.
CALL_NOISE = {
    "to_string", "clone", "borrow", "borrow_mut", "new", "unwrap", "unwrap_or",
    "unwrap_or_else", "unwrap_or_default", "Some", "None", "into", "as_str",
    "as_ref", "format", "String", "default", "from", "map", "and_then", "get",
    "expect", "to_owned", "iter", "collect", "Box", "Ok", "Err",
}


def body_is_native(body: str) -> bool:
    """True when an arm's body does real work.

    THE TEST IS WHAT IT CALLS, not how long it is. A first draft measured the
    residue in characters after deleting the routing call, and the deferred-
    effect closure that jas_dioxus wraps its pass-through in
    (`(act.0.borrow_mut())(Box::new(move |st| ...))`) is far more than any
    character threshold -- so the pass-through read as a handler and `save_as`
    came back native. Boilerplate is bulky; that is the point of boilerplate.

    A handler calls something that is not plumbing. A pass-through's only
    non-plumbing call is the routing call itself.
    """
    stripped = re.sub(r'//[^\n]*', '', body)      # prose must not count as code
    code = stripped.strip().strip("{}").strip()
    if not code:
        return False
    if all(line.strip() in ("break", "", "{", "}", "()", ";")
           for line in code.splitlines()):
        return False
    calls = set(re.findall(r'([A-Za-z_][A-Za-z_0-9]*)\s*\(', stripped))
    meaningful = calls - CALL_NOISE - set(ROUTING_CALLS)
    return bool(meaningful)


def rust_cmds(action: str) -> list[str]:
    """The cmd string(s) jas_dioxus's menu would key on for an action."""
    if action in RUST_CMD_ALIAS:
        return [RUST_CMD_ALIAS[action]]
    if action in RUST_CMD_PREFIX:
        return [action]          # folded per-target; prefix-matched below
    return [action]


def rust_extra_handlers() -> dict[str, bool]:
    """Native intercepts in `dispatch_action`, plus guard-arm prefixes."""
    out: dict[str, bool] = {}
    try:
        src = RUST_INTERCEPTS.read_text(encoding="utf-8")
    except OSError:
        return out
    for name in RUST_INTERCEPT_RE.findall(src):
        out[name] = True
    for host in sorted(RUST_HOST_DIR.glob("*_host.rs")):
        try:
            text = host.read_text(encoding="utf-8")
        except OSError:
            continue
        for body in RUST_HOST_ACTIONS_RE.findall(text):
            for name in re.findall(r'"([a-z_0-9]+)"', body):
                out[name] = True
    try:
        menu = (REPO / "jas_dioxus" / "src" / "workspace" / "menu_bar.rs").read_text(
            encoding="utf-8")
        for prefix in RUST_GUARD_PREFIX_RE.findall(menu):
            out[prefix] = True
    except OSError:
        pass
    return out


def port_handlers(files, case_re, lang) -> dict[str, bool]:
    """label -> is_native, unioned across a port's dispatch files."""
    out: dict[str, bool] = {}
    for f in files:
        try:
            src = f.read_text(encoding="utf-8")
        except OSError:
            continue
        for label, body in arms(src, case_re, lang).items():
            out[label] = out.get(label, False) or body_is_native(body)
    return out


def classify(log_only, rust, swift, declared_bypassed, deferred=frozenset()):
    rows = {}
    for a in sorted(log_only):
        r = any(rust.get(c, False) for c in rust_cmds(a)) or any(
            k.startswith(a) and v for k, v in rust.items()
            if a in RUST_CMD_PREFIX)
        s = swift.get(a, False) or any(
            k.startswith(a) and v for k, v in swift.items()
            if a in RUST_CMD_PREFIX)
        if a in declared_bypassed:
            rows[a] = "bypassed"
        elif r and s:
            rows[a] = "native_both"
        elif r or s:
            rows[a] = "DIVERGENT:rust" if r else "DIVERGENT:swift"
        elif a in deferred:
            rows[a] = "deferred"
        else:
            rows[a] = "dead_both"
    return rows


def load_ledger():
    if not LEDGER.exists():
        return {}
    return json.loads(LEDGER.read_text(encoding="utf-8")).get("bypassed", {})


def stale_bypass_rows(declared_bypassed, log_only):
    """Ledger `bypassed` rows naming an action that is no longer log-only.

    A bypass row classifies a `- log:` stub. When the stub becomes real
    effects the row describes nothing this gate reads, and `classify` never
    looks at it again, so it would sit there asserting a bypass forever
    (scroll_to_selected, 2026-11-07, row 78). Twin of the retired-divergence
    check below."""
    return sorted(set(declared_bypassed) - set(log_only))


def load_known_divergences():
    if not LEDGER.exists():
        return {}
    raw = json.loads(LEDGER.read_text(encoding="utf-8")).get("known_divergences", {})
    return {k: _sib().normalise_row(v) for k, v in raw.items()}


def _sib():
    """check_widget_kind_dispatch, imported for its claim verifier.

    IMPORTED RATHER THAN COPIED, deliberately. The law those functions enforce
    is that a claim nobody rechecks goes stale; a second copy of the enforcer
    is the same hazard one level up.
    """
    import importlib.util
    spec = importlib.util.spec_from_file_location(
        "_wkd", pathlib.Path(__file__).with_name("check_widget_kind_dispatch.py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


# --------------------------------------------------------------------------
# self-test
# --------------------------------------------------------------------------

def self_test() -> int:
    """Prove the gate reads the real tree correctly, against KNOWN ANCHORS.

    Anchors rather than synthetic fixtures, because the predicted failure mode
    of this gate is not a logic bug -- it is misreading two hand-written
    switches. A synthetic switch I wrote would be one I already understood.
    """
    failures = []

    # (a) The pass-through rule, which is the whole trick.
    if body_is_native('{ let _ = dispatch_action(&action, &m, st); }'):
        failures.append("  a: a bare dispatch_action pass-through must NOT be native")
    if body_is_native('\n    runYamlActionByName(cmd, params: [:], model: model)\n'):
        failures.append("  a: a bare runYamlActionByName pass-through must NOT be native")
    if body_is_native('\n    // placeholder until the plumbing lands\n    break\n'):
        failures.append("  a: a `break` placeholder must NOT be native")
    if body_is_native('   '):
        failures.append("  a: an empty body must NOT be native")
    if not body_is_native('{ st.tab_mut().map(|t| t.model.undo()); redraw(st); }'):
        failures.append("  a: a real body MUST be native")
    # A handler that does real work AND delegates is still a handler.
    if not body_is_native('''{
            let svg = document_to_svg(tab.model.document());
            let filename = format!("{}.svg", tab.model.filename);
            download_file(&filename, &svg);
            tab.model.mark_saved();
            let _ = dispatch_action(&action, &m, st);
        }'''):
        failures.append("  a: work-plus-delegate MUST be native")

    # (b) THE ANCHORS, against the live tree. Each was verified by hand at
    #     council on 2026-07-30; if the extraction drifts, these move first.
    try:
        doc = yaml.safe_load(ACTIONS.read_text(encoding="utf-8"))
        lo = log_only_actions(doc)
        rust = port_handlers(RUST_DISPATCH, RUST_CASE, "rust")
        rust.update(rust_extra_handlers())
        swift = port_handlers(SWIFT_DISPATCH, SWIFT_CASE, "swift")
        rows = classify(lo, rust, swift, load_ledger(), never_enabled(doc))
    except (OSError, ParseFailure, yaml.YAMLError) as e:
        print(f"SELF-TEST FAILED -- cannot read the tree: {e}")
        return 1

    # (c) A `native:` declaration is a CLAIM, verified: the action must be
    #     native in both ports, or the declaration is false.
    if check_native_declared({"x": "the OS"}, {"x": "native_both"}):
        failures.append("  c: a declared action native in both ports must pass")
    for rows_x, why in (({"x": "dead_both"}, "no arm in either port"),
                        ({"x": "DIVERGENT:rust"}, "an arm in one port"),
                        ({}, "not a log-only action at all")):
        if len(check_native_declared({"x": "the OS"}, rows_x)) != 1:
            failures.append(f"  c: a declaration over {why} must be refused")
    if native_declared({"actions": {"x": {"native": ""}, "y": {"native": 3},
                                    "z": {"native": "the OS"}}}) != {"z": "the OS"}:
        failures.append("  c: only a non-empty string declares")

    # (d) DEFERRED: a log-only action no port dispatches whose `enabled_when`
    #     is the literal false is a spec deferral, not an unknown. Only the
    #     literal counts (quoted or bare); an expression that is false today
    #     is not a deferral.
    nev = never_enabled({"actions": {"q": {"enabled_when": "false"},
                                     "b": {"enabled_when": False},
                                     "e": {"enabled_when": "selection_count == 0"},
                                     "n": {}, "s": {"enabled_when": " false "}}})
    if nev != {"q", "b", "s"}:
        failures.append(f"  d: never_enabled must read exactly the literal false, read {sorted(nev)}")
    d_rows = classify({"q", "u"}, {}, {}, {}, deferred={"q"})
    if d_rows != {"q": "deferred", "u": "dead_both"}:
        failures.append(f"  d: an undispatched never-enabled action is deferred, the rest dead_both; read {d_rows}")
    if classify({"q"}, {"q": True}, {"q": True}, {}, deferred={"q"}) != {"q": "native_both"}:
        failures.append("  d: a native arm outranks a deferral (it is what the ports do)")
    if classify({"q"}, {}, {}, {"q": "x"}, deferred={"q"}) != {"q": "bypassed"}:
        failures.append("  d: a declared bypass outranks a deferral")

    anchors = {
        # verified by hand 2026-10-27: menu_bar.rs:44 (`"open"`, mapped from
        # `open_file` at :906) calls open_file_dialog / JasCommands.swift:293
        # calls openFile(). This anchor was `undo` until 2026-10-27, when undo
        # and redo became `doc.op` effects and left the log-only set.
        "open_file": "native_both",
        # The dead_both anchor: an action neither port names at all. This
        # anchor was `toggle_artboard_orientation` until
        # 2026-10-15, `toggle_artboard_chain_link` until 2026-10-24,
        # `set_artboard_fill_preset` until 2026-10-25 (each became effects in
        # actions.yaml), `scroll_to_selected` until 2026-10-27 (declared
        # bypassed: both ports run it as render behaviour) and
        # `layers_nav_left` until 2026-10-28 (it runs its YAML now) and
        # `save_brush_library` until 2026-11-17 (it opens its dialog, row 8).
        # Verified 2026-11-17: `rearrange_artboards` is in 0 files of
        # JasSwift/Sources, and jas_dioxus/src names it only in
        # artboards_panel.rs, which hands it to the YAML pipeline (its log),
        # and in a test that pins the log; `open_file` is found native in both
        # as the control.
        # Since 2026-11-20 it is `deferred` (enabled_when: "false"), like
        # convert_to_artboards, so no live action holds `dead_both`; arm (d)
        # holds that class on a fixture.
        "rearrange_artboards": "deferred",
        # save_as was DIVERGENT:swift when this gate was written and is
        # native_both since council O1.1 wired jas_dioxus's picker. The anchor
        # MOVED WITH THE FIX -- an anchor is a claim about the tree like any
        # other, and this one expired the moment the defect did. Keeping it
        # here, now asserting the repaired state, is what stops the repair
        # silently regressing.
        "save_as": "native_both",
        # revert followed save_as out of the divergence list once JYH ruled
        # how a browser should name "the saved version": the tab retains the
        # bytes it was opened from or last saved as, and revert re-parses them.
        # It anchored native_both until 2026-12-01 (row 374), when it became
        # the `doc.revert` effect and LEFT the log-only set. Dropped rather
        # than moved: open_file and save_as still hold the native_both class.
        # sort_swatches_by_name was anchored here as native_both from council
        # O1.3 (2026-07-30) until 2026-10-25, when it and the other four swatch
        # verbs became `swatch.*` effects in actions.yaml and LEFT the log-only
        # set this table classifies. Dropped rather than moved: open_file and
        # save_as still hold the native_both class.
        # place_instance, new_symbol and then delete_symbol_action anchored the
        # `symbols_host::ACTIONS` scan until 2026-10-26, when each became a
        # `doc.*` effect and left the set. symbols_host no longer declares
        # ACTIONS and no other host does, so that scan has no anchor: it stays
        # because it reads any host that declares one later.
        # THE TWO CLASSES THAT PRODUCED FALSE DIVERGENCES on the first
        # production run, anchored so they cannot regress:
        #   guard arm -- jas_dioxus routed panel toggles through
        #   `c if c.starts_with("toggle_panel_")`, invisible to a
        #   string-literal scan. toggle_panel anchored it until 2026-10-28,
        #   when it became a `layout:` effect and LEFT the log-only set;
        #   no log-only action takes a guard arm now, so the scan stays
        #   (it reads any guard arm added later) and has no anchor.
        #   native intercept -- a host's `pub const ACTIONS` (W2b-17's
        #   symbols_host, until 2026-10-26): its anchors caught the literal
        #   scan going blind to them, and none is left to anchor.
    }
    for a, want in anchors.items():
        got = rows.get(a, "<not in the log-only set>")
        if got != want:
            failures.append(f"  b: {a}: expected {want}, read {got}")

    if len(lo) != MIN_LOG_ONLY:
        failures.append(f"  c: {len(lo)} log-only actions, floor is exactly {MIN_LOG_ONLY}")
    # 64 when this gate was written; 63 once `toggle_layers_type_filter` gained
    # real effects (council Q3.2); 62 once `delete_empty_artboards` gained real
    # effects (EMPTYARTBOARDS) -- it had been a log-only stub whose menu command
    # did nothing in either port. The floor is EXACT so a stub leaving the set
    # -- or a new one joining it -- has to be noticed and accounted for, which
    # is the friction working rather than an obstacle to it. It worked twice:
    # this gate is how each change announced itself.
    #
    # 63 again as of the state-read repair, and this is the FIRST time the count
    # went UP. `sort_brushes_by_name` JOINED the log-only set. It is not a new
    # stub -- it was always a no-op; it declared
    # `data.list_sort` with a `${panel.selected_library}` in its path, and
    # `${...}` is `loader.substitute_params`, which never runs on an effect
    # payload. So it read as implemented to this gate (a non-log effect) while
    # doing nothing at all, which is precisely the undifferentiated pile this
    # gate's docstring was written about -- one rung worse, because a broken
    # effect declaration hides in the classified bucket rather than the
    # unclassified one. Declaring it log-only moves it into the bucket that
    # says "no port does this", which is true. See VISION.md section 11.
    #
    # 61 when the Brushes menu's two stubs left TOGETHER: `sort_brushes_by_name`
    # took the fix its own description named (a `brush.sort_by_name` shortcut
    # with `library:` as an expression), and `select_all_unused_brushes` the
    # same shape (`brush.select_unused`). Two leaving at once is why the delta
    # is 2 -- a delta of 1 here would mean one of them is still a stub.
    #
    # 60 when `apply_artboard_preset` left: the Artboard Options preset table
    # is now effects in actions.yaml (an `if`/`set` per sized preset), driven
    # in all three interpreters against the dropdown's own labels. One stub,
    # a delta of 1.
    #
    # 59 when `toggle_artboard_orientation` left (2026-10-15, flask STATUS
    # §290): an anchor-preserving swap in four `set`s, driven in the reference
    # (every anchor, and twice is the identity) and on the engine's dialog door.
    # One stub, a delta of 1.
    #
    # 61 when `save_all_then_close` JOINED (2026-10-15, jas STATUS # 303): Save
    # All's work, "save every document, then close", is the host's, so its
    # body is a `log` the engine claims and names in its act reply
    # (`"save_all_then_close": true`), exactly as `close_window`'s below.
    # Log-only by design, not a stub. `save_all_and_close` did not join: it
    # closes the dialog and dispatches it. A delta of 1.
    #
    # 60 when `close_window` JOINED (2026-10-15, jas STATUS # 299/# 300): the
    # host closes the window, so its body is a `log` that the engine claims
    # and names in its act reply (`"close_window": true`), as `remove_tab`'s
    # is claimed. It is log-only by design, not a stub. It lands in "no
    # dispatch entry in either port" because the two ports this gate reads
    # (the web app, Swift) have none: the browser has no window of its own,
    # and Swift's Quit is native (`applicationShouldTerminate`). Its claimer
    # is the ENGINE host, which this gate does not read. `quit` and
    # `close_without_saving` dispatch it and did not join (each has a
    # non-log effect). A delta of 1.
    #
    # 60 when `toggle_artboard_chain_link` left (2026-10-24, jas STATUS item
    # 7): ARTBOARDS.md's chain link, written as effects in actions.yaml (a
    # toggle plus the ratio captured on engage) and as Width's and Height's
    # commit behaviours, driven on both corpus runners. One stub, a delta of 1.
    #
    # 59 when `document_setup_toggle_bleed_uniform` left the same day: the
    # Document Setup bleed link, a toggle plus each side's commit behaviour
    # mirroring to all four while engaged. Its description had cited the
    # chain link as precedent for "not yet wired". One stub, a delta of 1.
    #
    # 54 when the five swatch verbs left (2026-10-25, jas STATUS item 8):
    # duplicate_swatch, delete_swatch, sort_swatches_by_name,
    # select_all_unused_swatches and add_used_colors are `swatch.*` effects in
    # actions.yaml, built in the reference first. Five stubs, a delta of 5.
    #
    # 53 when `toggle_brush_category` left (2026-10-25, jas STATUS item 8):
    # the Brushes menu's Show <Type> Brushes, a `list_toggle` on
    # panel.category_filter. One stub, a delta of 1.
    #
    # 52 when `set_artboard_fill_preset` left (2026-10-25, jas STATUS item 8):
    # the Artboard Options fill dropdown, written as `set` and a dispatch to
    # the color picker, driven on both corpus runners. One stub, a delta of 1.
    if len(rust) < MIN_RUST_ARMS:
        failures.append(f"  c: only {len(rust)} rust dispatch labels parsed "
                        f"(floor {MIN_RUST_ARMS}) -- the extraction is broken")
    if len(swift) < MIN_SWIFT_ARMS:
        failures.append(f"  c: only {len(swift)} swift dispatch labels parsed "
                        f"(floor {MIN_SWIFT_ARMS}) -- the extraction is broken")

    # (s) A bypass row outlives its stub: the row names an action whose YAML
    # became real effects, and nothing else would ever re-read it.
    if stale_bypass_rows({"gone": "x", "kept": "y"}, {"kept", "other"}) != ["gone"]:
        failures.append("  s: a bypass row whose action is no longer log-only must be reported")
    if stale_bypass_rows({"kept": "y"}, {"kept"}) != []:
        failures.append("  s: a bypass row for a log-only action must not be reported")
    if stale_bypass_rows(load_ledger(), log_only_actions(yaml.safe_load(ACTIONS.read_text(encoding="utf-8")))):
        failures.append("  s: the live ledger carries a bypass row for an action that is not log-only")

    if failures:
        print("SELF-TEST FAILED -- the gate does not read what it claims:")
        print("\n".join(failures))
        return 1
    # The summary is DERIVED from `anchors`, never restated. The hand-written
    # version of this line survived three anchors moving (save_as, revert and
    # sort_swatches_by_name all became native_both as their divergences were
    # fixed) and went on reporting them as divergent -- stale prose in a
    # machine-read file, in the summary of the gate whose whole subject is
    # stale prose in machine-read files.
    summary = ", ".join(f"{a}={v}" for a, v in sorted(anchors.items()))
    print(f"self-test: pass-through / placeholder / empty / real / "
          f"work-plus-delegate bodies all classified correctly, and "
          f"{len(anchors)} HAND-VERIFIED anchors read as expected against the "
          f"live tree ({summary}); {len(lo)} log-only actions, {len(rust)} "
          f"rust and {len(swift)} swift dispatch labels parsed.")
    return 0


def _read_repo(rel):
    try:
        return (REPO / rel).read_text(encoding="utf-8")
    except OSError:
        return None


def main() -> int:
    if "--self-test" in sys.argv:
        return self_test()

    try:
        doc = yaml.safe_load(ACTIONS.read_text(encoding="utf-8"))
        lo = log_only_actions(doc)
        ni = native_intercepts(doc)
        rust = port_handlers(RUST_DISPATCH, RUST_CASE, "rust")
        rust.update(rust_extra_handlers())
        swift = port_handlers(SWIFT_DISPATCH, SWIFT_CASE, "swift")
        rows = classify(lo, rust, swift, load_ledger(), never_enabled(doc))
    except (OSError, yaml.YAMLError, json.JSONDecodeError) as e:
        print(f"ERROR: cannot read the dispatch tables: {e}", file=sys.stderr)
        return 1

    if len(lo) != MIN_LOG_ONLY or len(rust) < MIN_RUST_ARMS or len(swift) < MIN_SWIFT_ARMS:
        print(f"ERROR: below the anti-vacuity floor -- {len(lo)} log-only "
              f"actions (exactly {MIN_LOG_ONLY} expected), {len(rust)}/{len(swift)} "
              f"dispatch labels parsed.", file=sys.stderr)
        print("A parse that stopped matching classifies everything as dead, and "
              "a parse that over-matches classifies everything as fine. Neither "
              "is a result.", file=sys.stderr)
        return 1

    declared = native_declared(doc)
    false_decl = check_native_declared(declared, rows)
    if false_decl or len(declared) != NATIVE_DECLARED:
        print(f"ERROR: {len(declared)} action(s) declare `native:` (exactly "
              f"{NATIVE_DECLARED} expected); {len(false_decl)} declaration(s) do "
              f"not hold:", file=sys.stderr)
        for line in false_decl:
            print(f"  {line}", file=sys.stderr)
        return 1

    stale_byp = stale_bypass_rows(load_ledger(), lo)
    if stale_byp:
        print(f"ERROR: {len(stale_byp)} ledger `bypassed` row(s) name an action "
              f"that is no longer log-only: {', '.join(stale_byp)}. Delete them "
              f"(its YAML runs now).", file=sys.stderr)
        return 1

    divergent = {a: v for a, v in rows.items() if v.startswith("DIVERGENT")}

    # A declared divergence is RULED AND SCHEDULED, not accepted -- and its
    # claim is verified before it is honoured, written to red WHEN THE
    # DIVERGENCE IS FIXED so the row cannot outlive the defect.
    known = load_known_divergences()
    stale = _sib().verify_asserts(known, lambda rel: _read_repo(rel))
    if stale:
        print(f"ERROR: {len(stale)} declared-divergence claim(s) no longer hold.",
              file=sys.stderr)
        for key, why in stale:
            print(f"  {key}: {why}", file=sys.stderr)
        print(file=sys.stderr)
        print("Most likely the divergence was FIXED -- delete the row. That is "
              "the mechanism working, not an obstacle to it.", file=sys.stderr)
        return 1
    undeclared = {a: v for a, v in divergent.items() if a not in known}
    retired = sorted(set(known) - set(divergent))
    if retired:
        print(f"ERROR: {len(retired)} row(s) declare a divergence that no longer "
              f"exists: {', '.join(retired)}. Delete them.", file=sys.stderr)
        return 1
    divergent = undeclared
    dead = [a for a, v in rows.items() if v == "dead_both"]   # = unclassified
    both = [a for a, v in rows.items() if v == "native_both"]
    byp = [a for a, v in rows.items() if v == "bypassed"]
    deferred = [a for a, v in rows.items() if v == "deferred"]

    print(f"action implementations: {len(lo)} log-only action(s) -- "
          f"{len(both)} native in both ports, {len(byp)} declared bypassed, "
          f"{len(deferred)} deferred (never enabled), "
          f"{len(dead)} with no dispatch entry (MIXED -- see below), "
          f"{len(known)} DECLARED divergence(s) awaiting their queued fix, "
          f"{len(divergent)} UNDECLARED.")
    print()
    print(f"  declared `native:` ({len(declared)}, each verified native in both): "
          f"{', '.join(sorted(declared))}; {len(lo) - len(declared)} log-only "
          f"action(s) undeclared.")
    if both:
        missing_ni = sorted(set(both) - ni - set(declared))
        print(f"  native in both ({len(both)}): {', '.join(sorted(both))}")
        if missing_ni:
            print(f"    -> {len(missing_ni)} not yet declared: a permanent host act "
                  f"takes `native: <reason>` on its entry (not `native_intercepts`, "
                  f"which check_workspace_ids refuses for a verb `actions:` defines).")
    if dead:
        print()
        print(f"  NO DISPATCH ENTRY IN EITHER PORT ({len(dead)}) -- a MIXED "
              f"bucket, NOT a list of dead controls. Some of these work "
              f"natively behind another entry point (the Layers row controls "
              f"are the known family). Tracing each is what moves it into the "
              f"ledger as `bypassed` or into a fix:")
        for a in dead:
            print(f"    {a}")
    if byp:
        print()
        print(f"  declared bypassed ({len(byp)}): {', '.join(sorted(byp))}")
    if deferred:
        print()
        print(f"  deferred, never enabled ({len(deferred)}; `enabled_when` is the "
              f"literal false, so no control can run the stub): "
              f"{', '.join(sorted(deferred))}")

    if not divergent:
        return 0

    print(file=sys.stderr)
    print(f"ERROR: {len(divergent)} action(s) are implemented in ONE active "
          f"port only. Each is a prime-directive violation and an "
          f"artist-visible one -- the control works in one app and does "
          f"nothing in the other.", file=sys.stderr)
    print(file=sys.stderr)
    for a, v in sorted(divergent.items()):
        who = v.split(":")[1]
        other = "JasSwift" if who == "rust" else "jas_dioxus"
        print(f"  {a}: implemented in {who}, DEAD in {other}", file=sys.stderr)
    print(file=sys.stderr)
    print("Fix the port that lacks it, or -- if the divergence is intended and "
          "scheduled -- declare it in "
          f"{LEDGER.relative_to(REPO).as_posix()} with machine-checked claims, "
          "never with prose alone.", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
