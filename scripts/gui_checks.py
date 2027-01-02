#!/usr/bin/env python3
"""GUIEYES check suite — visual facts CI could not previously see.

Run through `scripts/gui_drive.sh` (which brings the dev server up first):

    ./scripts/gui_drive.sh                       # every check
    ./scripts/gui_drive.sh --check chain_visible
    ./scripts/gui_drive.sh --list
    ./scripts/gui_drive.sh --regress dead_sweep  # prove a check has teeth
                                                 # (auto-selects its owning check)

Exit status is 0 only when every selected check passed, so a conductor can
gate on it. Under `--regress` the exit code carries the teeth verdict: 0 the
fault was caught, 1 the gate is blind to it, 3 the harness itself broke.

EACH CHECK IS A DEFECT CLASS, NOT A WIDGET
------------------------------------------
  stroke_width_invariance  a rendered property must survive an unrelated
                           panel edit               (JYH's 5pt → 1pt)
  chain_visible            declared-checked must be VISIBLY checked
                           (the pair assertion)     (invisible highlight)
  tile_click_responds      a declared-clickable tile must actually respond
                                                    (dead brush tile)
  behavior_liveness        the generic sweep: every declared-clickable
                           widget live in the DOM must move something
  arrowhead_reflects_scale a head's rendered size must match the panel's
                           Scale field                (JYH's half-size head)
  brush_promotes_line      applying a brush to a Line must thicken its ink
                                                    (Line→Path promotion)
  canvas_transform_balance a brushed repaint must leave the canvas transform
                           where it found it       (the receding artboard)
  button_enter_activates   a focused native button must still activate on
                           Enter — the app may not claim a key's default
                           action out from under the element that owns it
  none_indicator_visible   a no-paint swatch must LOOK like no paint — the
                           white face and the red diagonal, not a colour
                           (the unrendered-fact class)
  container_summary_named  a container with a summary must reach a screen
                           reader as a NAMED GROUP: Chrome's COMPUTED role
                           and name, not the DOM attribute (row 316)
  tree_rows_named          the native Layers rows and select squares must
                           reach a screen reader named in the SPEC's words
                           (row 316)
  tree_row_buttons_named   each native Layers row's eye, lock and twirl reach
                           a screen reader as a button named in the SPEC's
                           words, icon hidden (row 343)
  tree_thumbnails_hidden   each native Layers row's thumbnail is drawn and
                           reaches a screen reader as nothing, element and
                           picture, as the spec's `lp_preview` (a decoration
                           kind) says (row 338)
  tree_buttons_keyboard    each native Layers row's eye, lock and twirl, and
                           the Layers filter's opener, is reached by Tab and
                           activates on Enter and on Space, which stays the
                           button's, not the Hand tool's (row 347)
  toolbar_buttons_keyboard each toolbar tool button, focused, selects its
                           tool on Enter AND on Space; Space is the button's,
                           not the Hand tool's spacebar pass-through (row 352)
  dock_tabs_keyboard       every dock panel tab is reached by Tab, is a button
                           named by its panel's label, and shows its panel on
                           Enter AND on Space, which stays the tab's (row 358)
  search_icon_decorative   the Layers search magnifier is drawn and reaches a
                           screen reader as nothing: no control role, no name
                           (row 323; it was a disabled "Search" button), and,
                           as every plain `icon` is decoration, it is hidden
                           with its glyph (row 331)
  decoration_kinds_hidden  every drawn node of a decoration kind (the leaf-name
                           fixture's `decoration` column) reaches a screen
                           reader as nothing, element and content (row 335)
  leaf_summary_named       every drawn leaf the spec names by its summary
                           (an input, a select, a slider, a swatch, a toggle,
                           an icon button, a group) must reach a screen reader
                           with that name: Chrome's COMPUTED name (row 318),
                           in EVERY panel, each opened by its Window item; a
                           popup leaf as a popup control, and no leaf holding
                           an unnamed image (row 344)
  cold_start_tab           a Tab pressed at a cold start (focus on the page
                           body) is never kept with nothing done: its default
                           runs and focus walks into the app (row 370)
  dialog_tab_round         Tab and Shift+Tab go round inside an open dialog:
                           every control of it, and nothing behind it (row 738)

FAULT INJECTION (`--regress MODE`)
----------------------------------
A green check proves nothing unless it can go red. Each mode reproduces a
real defect at the layer it escaped from, and EACH MODE OWNS EXACTLY ONE
CHECK — the one it must make fail. `--regress MODE` with no `--check`
auto-selects that owning check; pairing a mode with a different `--check`
is a usage error (exit 2), never a fake red.

  MODE                 OWNING CHECK             what it breaks
  invisible_highlight  chain_visible            neutralise the checked
                                                highlight in CSS — the state
                                                still flips, nothing paints
  dead_tile            tile_click_responds      strip the swatch's
                                                `data-dioxus-id` so the
                                                delegated handler cannot
                                                resolve it (declared,
                                                rendered, unwired)
  dead_sweep           behavior_liveness        strip `data-dioxus-id` from
                                                ONE in-scope swept widget, in
                                                the SAME pristine probe that
                                                clicks it, so the sweep must
                                                report that widget DEAD
  dead_brush_tile      brush_promotes_line      strip `data-dioxus-id` from
                                                every brush tile, so the click
                                                applies no brush and the Line
                                                is never promoted
  width_reset          stroke_width_invariance  commit 1pt through the panel's
                                                own production path during the
                                                unrelated edit: it injects the
                                                OBSERVABLE the escape produced,
                                                not the escape's cause — caught
                                                by the INVARIANCE assertion
  thin_stroke          stroke_width_invariance  draw the probe stroke at 1pt
                                                when the check asked for 5pt —
                                                the same check's ABSOLUTE
                                                assertion
  arrow_scale_lie      arrowhead_reflects_scale overwrite the end-scale field's
                                                DOM value to 200 while the head
                                                stays at its true 100% — the
                                                panel then claims a scale the
                                                canvas never rendered
  leaked_ctx_save      canvas_transform_balance push one un-restored save() +
                                                transform onto the live canvas
                                                context, the class the brushed
                                                early `return` used to leak
  none_indicator_flat  none_indicator_visible   strip the red diagonal from the
                                                fill swatch and keep stripping
                                                it, the way reverting the
                                                `explicit_none` plumbing renders
                                                a null colour
  enter_default_stolen button_enter_activates   prevent Enter's default from a
                                                capturing document listener,
                                                regardless of what has focus —
                                                the over-broad suppression that
                                                killed native button activation
  unnamed_leaf         leaf_summary_named       strip `aria-label` from every
                                                summary-named leaf's control,
                                                which is what dropping row 318's
                                                wiring from the renderers renders
  popup_as_group       leaf_summary_named       give every popup leaf's control
                                                the role `group`, the shape the
                                                Layers filter had before row 344
  exposed_leaf_glyph   leaf_summary_named       take away every `aria-hidden`
                                                inside a popup leaf, as dropping
                                                row 344's wiring would
  unnamed_container    container_summary_named  strip `role` and `aria-label`
                                                from every brush tile and
                                                Artboards row, which is what
                                                dropping the wiring from
                                                `render_container` renders
  planted_separator    decoration_kinds_hidden  plant a separator that draws
                                                content and carries no
                                                `aria-hidden`, beside the
                                                drawn decoration nodes
  unnamed_tree_row     tree_rows_named          strip `role` and `aria-label`
                                                from every Layers row and its
                                                select square
  unnamed_row_buttons  tree_row_buttons_named   strip `role` and `aria-label`
                                                from every row's eye, lock and
                                                twirl, the divs main drew
  untabbable_buttons   tree_buttons_keyboard    take the `tabindex` off the
                                                eye, lock, twirl and filter
                                                opener: the named divs main
                                                drew before row 347
  untabbable_dock_tabs dock_tabs_keyboard       take the `tabindex` off every
                                                dock tab: the draggable divs
                                                main drew before row 358
  space_swallowed      toolbar_buttons_keyboard swallow Space before any
                                                toolbar button sees it (a window
                                                capturing listener): the
                                                observable main had, Space
                                                selecting no tool
  exposed_thumbnail    tree_thumbnails_hidden   take `aria-hidden` off every
                                                Layers row's thumbnail, as
                                                dropping row 338's wiring from
                                                `render_tree_view` would
  announced_magnifier  search_icon_decorative   give the Layers search magnifier
                                                a button role and the name
                                                "Search", the disabled button it
                                                was before row 323
  exposed_decoration   search_icon_decorative   take the magnifier's
                                                `aria-hidden` away, as dropping
                                                it from `render_icon` would
                                                (row 331)
  cold_tab_swallowed   cold_start_tab           keep a Tab (prevent its default)
                                                while focus is on the page
                                                body: what keyboard.rs's Tab
                                                arm would do if a body-focused
                                                press reached it (row 370)
  root_tab_swallowed   cold_start_tab           keep a Tab while the app root
                                                holds focus, as it does when the
                                                page loads (row 370)
  dialog_tab_unheard   dialog_tab_round         keep the app's key handler from
                                                hearing Tab, so the browser's own
                                                step leaves the dialog (row 738)

SCORING (`--regress`). The verdict is INVERTED, but not blindly — a red for
the wrong reason proves nothing:

  * the check fails AND the failure carries the mode's expected marker
    (`FAULTS[mode].marker`, a substring of the check's own `ctx.want`
    message) -> `TEETH ok`, exit 0;
  * the check PASSES with the fault injected -> `TEETH MISSING`, exit 1
    (the gate is blind to the defect it claims to catch);
  * the check fails WITHOUT the expected marker, or the harness itself
    errors (no Chrome, dev server down, a CDP timeout, a launch failure)
    -> `HARNESS ERROR`, exit 3 ("teeth unproven") — never scored as a pass,
    because a caught fault and a broken host must not look alike.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import time

from gui_probe import CTRL, SHIFT, GuiProbe, ProbeFailure

WORKSPACE_JSON = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "workspace", "workspace.json")

CHECKS: dict = {}


def check(name: str, about: str):
    def deco(fn):
        fn.about = about
        CHECKS[name] = fn
        return fn
    return deco


class Ctx:
    """Per-check services: logging, evidence collection, fault injection."""

    def __init__(self, probe: GuiProbe, shot_dir: str | None, regress: str | None,
                 new_probe=None, opts=None):
        self.p = probe
        self.shot_dir = shot_dir
        self.regress = regress
        # A factory for ADDITIONAL pristine app instances. The liveness sweep
        # needs one per widget: clicking widgets serially in a single instance
        # accumulates document/panel state, and that accumulation — not any one
        # widget — is what produced a 200-record mutation storm during
        # development (an unresponsive instance followed; that part was never
        # root-caused, and this driver has since been caught manufacturing
        # unresponsiveness of its own — see gui_probe.KEY_TEXT). The mutation
        # storm alone earns the isolation: it makes every verdict attributable.
        self.new_probe = new_probe
        self.opts = opts or {}
        self.notes: list[str] = []

    def note(self, msg: str):
        self.notes.append(msg)
        print(f"    | {msg}", flush=True)

    def shot(self, name: str, target: str | None = None):
        if not self.shot_dir:
            return None
        path = os.path.join(self.shot_dir, f"{name}.png")
        self.p.shot(path, target)
        self.note(f"shot {path}")
        return path

    def want(self, cond: bool, msg: str):
        if not cond:
            raise ProbeFailure(msg)
        self.note(f"OK {msg}")

    # --- fault injection ------------------------------------------------

    def inject(self, mode: str, probe: GuiProbe | None = None) -> bool:
        """Apply fault `mode` if it is the one requested. Returns True if applied.

        The fault lands in `probe` (default: this check's primary probe). The
        liveness sweep passes its per-widget PRISTINE probe here, so the fault
        is stripped in the SAME browser that performs the swept click — an
        earlier version applied it to the primary probe while the sweep clicked
        in a throwaway one, so it never bit anything.
        """
        if self.regress != mode:
            return False
        FAULTS[mode].apply(probe or self.p)
        self.note(f"INJECTED FAULT {mode!r}")
        return True


def _strip_dioxus_id(p: GuiProbe, ids: list[str]):
    """Sever the delegated handler binding on each of `ids`, in probe `p`.

    Dioxus delegates DOM events from the document root and resolves the
    handler by `data-dioxus-id`; removing that attribute cuts the binding
    without touching layout or styling — a widget that looks perfectly
    clickable and does nothing.
    """
    p.cdp.evaluate(
        f"(()=>{{for(const id of {json.dumps(ids)}){{"
        "const e=document.getElementById(id);"
        "if(e){e.removeAttribute('data-dioxus-id');"
        "e.style.pointerEvents='auto';}}return true;})()")


def _fault_none_indicator_flat(p: GuiProbe):
    """Strip the red-diagonal no-paint indicator, and keep stripping it.

    The shape of the escape this check exists for: `explicit_none` is what tells
    `render_color_swatch` that a NULL colour means "no paint" rather than "empty
    slot", and with that plumbing reverted every no-colour swatch renders as a
    plain placeholder — no white face, no diagonal. Reverting it in the source
    left all 2386 Swift tests, the widget_tree goldens and 8/8 gui_drive checks
    green, which is why this check is here.

    A one-shot DOM edit would not survive the click's re-render, so the removal
    is re-applied by a MutationObserver: the indicator can never appear.
    """
    p.cdp.evaluate(
        "(()=>{const strip=()=>{const e=document.getElementById('cp_fill_swatch');"
        "if(!e)return;for(const c of [...e.children]){"
        "if(c.querySelector&&c.querySelector('svg'))c.remove();}};"
        "strip();const mo=new MutationObserver(strip);"
        "mo.observe(document.body,{childList:true,subtree:true});"
        "window.__jasNoneFlat=mo;return true;})()")


def _fault_invisible_highlight(p: GuiProbe):
    """Kill the rendered side of the checked state, keep the declared side.

    Exactly the shape of the escape: `data-checked` flips as designed, so a
    DOM-only check stays green while the user sees nothing.
    """
    p.cdp.evaluate(
        "(()=>{const s=document.createElement('style');"
        "s.textContent='.jas-icon-button[data-checked=\"true\"]"
        "{background:transparent !important;box-shadow:none !important;}';"
        "document.head.appendChild(s);return true;})()")


def _fault_dead_tile(p: GuiProbe):
    """Unwire the colour-panel swatch that `tile_click_responds` clicks."""
    _strip_dioxus_id(p, ["cp_black_swatch", "cp_white_swatch"])


def _fault_dead_brush_tile(p: GuiProbe):
    """Sever the handler on every brush tile the promotion check might click.

    The tile id template reads an outer loop (`bp_tile_{{lib.id}}_{{brush.slug}}`),
    so the DOM carries no tile id (row 302, ruling 1054); the template is named
    on a `display:contents` wrapper, so target the wrapped element by
    `[data-id-template^="bp_tile_"] > *`. With the handler cut, the
    click lands on a live-looking tile that applies no brush — the Line is never
    promoted, the stroke stays thin, and `brush_promotes_line` sees no band.
    """
    p.cdp.evaluate(
        "(()=>{for(const e of document.querySelectorAll('[data-id-template^=\"bp_tile_\"] > *')){"
        "e.removeAttribute('data-dioxus-id');e.style.pointerEvents='auto';}"
        "return true;})()")


def _fault_dead_sweep(p: GuiProbe):
    """Unwire ONE in-default-scope widget the liveness sweep will click.

    The sweep clicks each widget in its own pristine probe; this must run in
    THAT probe (the sweep passes it explicitly), so the widget the sweep is
    about to click is the one that goes dead — and the sweep reports it DEAD.
    """
    _strip_dioxus_id(p, [DEAD_SWEEP_TARGET])


def _fault_width_reset(p: GuiProbe):
    """Reproduce the 5pt → 1pt reset as a side effect of an unrelated edit.

    We cannot make a healthy build reset the width by itself, so we inject the
    OBSERVABLE the escape produced — the rendered stroke is 1pt after an edit
    that had nothing to do with the weight — by committing 1pt through the
    panel's own production path at that exact moment. The check must then go
    red at its INVARIANCE assertion, the one that names the defect class.

    This is the mode that gives that assertion teeth: `thin_stroke` trips the
    check's ABSOLUTE assertion (a 5pt stroke measures thick) before the
    unrelated edit is ever made, so the two are complementary, not redundant.

    HISTORY (2026-07-25): this fault used to carry the marker "the main thread
    is wedged", because the injected commit really did stop the app answering.
    That wedge was the DRIVER's: `set_field`'s Enter was dispatched without its
    control-character text, and Chrome then re-queued it into thousands of
    trusted keydowns (gui_probe.KEY_TEXT — reproduced on a blank page with no
    app loaded). With that fixed the app rides the injection with a flat
    heartbeat, and the fault reds where it always should have.
    """
    p.set_field("stk_weight", "1")


def _fault_thin_stroke(p: GuiProbe):
    """No browser-side mutation: `draw_probe_line` draws the stroke at 1pt when
    this mode is armed, so the 5pt-thickness assertion fails at 2.0px vs the
    4.0px floor — the proof the canvas measurement tells fat from thin, exactly
    the observation JYH made by eye. Trips the check's ABSOLUTE assertion;
    `width_reset` trips its INVARIANCE assertion."""


def _fault_arrow_scale_lie(p: GuiProbe):
    """Make the Scale field CLAIM a scale the head does not have: overwrite the
    end-arrowhead-scale field's DOM value to 200 while the drawn head stays at
    its true 100%. Reproduces JYH's class — the panel reports a scale the
    canvas never rendered (here the head is HALF what the field claims).
    Browser-side; a re-render would revert it, but the check reads the field
    immediately, before it deselects."""
    p.cdp.evaluate(
        "(()=>{const e=document.getElementById('stk_end_arrowhead_scale');"
        "if(e){e.value='200';}return !!e;})()")


# The single widget `dead_sweep` unwires. It must be inside SWEEP_DEFAULT_SCOPES
# (so the default sweep actually reaches it) and reliably LIVE in the stock scene
# (so a healthy sweep passes and only the injection turns it DEAD). This chain
# toggle sits in the Stroke panel, starts unchecked, and flips its own
# `data-checked` on click — a clean, self-contained meaningful mutation to sever.
DEAD_SWEEP_TARGET = "stk_link_arrowhead_scale"


class Fault:
    """A fault mode: how to inject it, which check it must break, and the
    substring the intended failure carries so a red can be attributed to it
    (not to a broken host or an unrelated defect)."""

    def __init__(self, apply, check: str, marker: str):
        self.apply = apply
        self.check = check
        self.marker = marker


# Every mode owns exactly ONE check. `marker` is a stable fragment of that
# check's own failing `ctx.want` message; the regress scorer requires it in the
# failure before reporting TEETH ok (see module doc + main()).
def _fault_menu_tick_lies(p: GuiProbe):
    """Put a check glyph on the Window ▸ Layers row while the Layers panel is
    absent from the DOM. This is MENULIES itself: the menu asserting a panel is
    on screen when the dock is drawing a different tab of its group. Browser
    side and read before the click, so no re-render can launder it."""
    p.cdp.evaluate(
        "(()=>{const e=document.getElementById('menu_layers');"
        "if(!e)return false;const s=e.querySelector('span');"
        "if(s)s.textContent='\u2713 Layers';return !!s;})()")


def _fault_chrome_drop(p: GuiProbe):
    """Delete the toolbar's first tool button and the dock's Color body from
    the DOM after the workspace switch -- the exact symptom JasSwift shows when
    the nil pane layout is saved (PANESNIL). DOM-level, like menu_tick_lies:
    the symptom is planted where the check READS, so a green under this fault
    means the check reads nothing."""
    p.cdp.evaluate(
        "(()=>{for(const id of ['btn_selection','cp_content']){"
        "const e=document.getElementById(id);if(e)e.remove();}return true;})()")


FAULTS = {
    "menu_tick_lies": Fault(_fault_menu_tick_lies, "menu_tick_matches_screen",
                            "agrees with what is on screen"),
    "chrome_drop": Fault(_fault_chrome_drop, "workspace_switch_keeps_chrome",
                         "still drawn after the switch"),
    "invisible_highlight": Fault(_fault_invisible_highlight, "chain_visible",
                                 "RENDERED style moved"),
    "dead_tile": Fault(_fault_dead_tile, "tile_click_responds",
                       "moved the DOM meaningfully"),
    "dead_sweep": Fault(_fault_dead_sweep, "behavior_liveness",
                        DEAD_SWEEP_TARGET),
    "width_reset": Fault(_fault_width_reset, "stroke_width_invariance",
                         "stroke thickness is INVARIANT"),
    "thin_stroke": Fault(_fault_thin_stroke, "stroke_width_invariance",
                         "5pt stroke renders thick"),
    "arrow_scale_lie": Fault(_fault_arrow_scale_lie, "arrowhead_reflects_scale",
                             "matches the panel's Scale field"),
    "dead_brush_tile": Fault(_fault_dead_brush_tile, "brush_promotes_line",
                             "THICKER band"),
    # WEDGESTORM: owns canvas_transform_balance. Re-injects the leaked-save
    # class the render fix removed; the at-rest transform then diverges and
    # the check reds with its own marker.
    "leaked_ctx_save": Fault(lambda p: _fault_leaked_ctx_save(p),
                             "canvas_transform_balance",
                             "the canvas transform is balanced"),
    # KEYCLEAN: owns button_enter_activates. Re-injects the over-broad
    # Enter suppression — a root handler claiming the key's default action
    # while a <button> has focus — so the dialog's OK button goes dead and
    # the check reds with its own marker.
    "enter_default_stolen": Fault(lambda p: _fault_enter_default_stolen(p),
                                  "button_enter_activates",
                                  "ACTIVATED on Enter"),
    # COLORTIERS: owns none_indicator_visible. Removes the red diagonal and
    # keeps removing it, which is what reverting the `explicit_none` plumbing
    # produces on screen — a no-paint swatch indistinguishable from a painted
    # one.
    "none_indicator_flat": Fault(_fault_none_indicator_flat,
                                 "none_indicator_visible",
                                 "carries the red DIAGONAL"),
    # Row 316 (309d): owns container_summary_named. Strips the attributes the
    # web's render_container wiring adds, so the tiles and the row reach the
    # accessibility tree as unnamed generic divs.
    "unnamed_container": Fault(lambda p: _fault_unnamed_container(p),
                               "container_summary_named",
                               "is a NAMED GROUP"),
    # Row 318: owns leaf_summary_named. Strips the `aria-label` each leaf
    # renderer's row-318 wiring adds, so a leaf with no visible label reaches
    # the accessibility tree unnamed (or named by its value).
    "unnamed_leaf": Fault(lambda p: p.cdp.evaluate(
                              "(()=>{for(const e of document.querySelectorAll('[data-leaf318]'))"
                              "e.removeAttribute('aria-label');return true;})()"),
                          "leaf_summary_named",
                          "named by its summary"),
    # Row 344: owns leaf_summary_named's popup arm. Every popup leaf's control
    # computes as a `group`, which is what render_layers_filter_dropdown drew
    # on its root before row 344.
    "popup_as_group": Fault(lambda p: p.cdp.evaluate(
                                "(()=>{const t=[...document.querySelectorAll('[data-popup344]')];"
                                "for(const e of t)e.setAttribute('role','group');return t.length>0;})()"),
                            "leaf_summary_named",
                            "as a popup control"),
    # Row 344: owns leaf_summary_named's image arm. Takes away every
    # `aria-hidden` inside a popup leaf, as dropping row 344's wiring from
    # render_icon_select's glyph and the filter's funnel would.
    "exposed_leaf_glyph": Fault(lambda p: p.cdp.evaluate(
                                    "(()=>{let n=0;for(const r of document.querySelectorAll('[data-leafroot344]'))"
                                    "for(const e of r.querySelectorAll('[aria-hidden]')){e.removeAttribute('aria-hidden');n++;}"
                                    "return n>0;})()"),
                                "leaf_summary_named",
                                "no leaf holds an unnamed image"),
    # Row 335: owns decoration_kinds_hidden. A separator that draws content and
    # was never given `aria-hidden`, marked as the renderers mark one.
    "planted_separator": Fault(lambda p: p.cdp.evaluate(
                                   "(()=>{const a=[...document.querySelectorAll('[data-decoration]')]"
                                   ".find(e=>e.getClientRects().length>0);if(!a||!a.parentElement)return false;"
                                   "const d=document.createElement('div');d.setAttribute('data-decoration','separator');"
                                   "d.textContent='planted';a.parentElement.appendChild(d);return true;})()"),
                               "decoration_kinds_hidden",
                               "every drawn decoration node is hidden from a screen reader"),
    # Row 316 (309d): owns tree_rows_named. Strips what render_tree_view's
    # wiring adds to each Layers row and its select square.
    "unnamed_tree_row": Fault(lambda p: _fault_unnamed_tree_row(p),
                              "tree_rows_named",
                              "is a NAMED GROUP"),
    # Row 343: owns tree_row_buttons_named. Strips what render_tree_view's
    # row-343 wiring adds to each row's eye, lock and twirl.
    "unnamed_row_buttons": Fault(lambda p: p.cdp.evaluate(
                                     "(()=>{const t=[...document.querySelectorAll('[data-rb343]')];"
                                     "for(const e of t){e.removeAttribute('role');e.removeAttribute('aria-label');}"
                                     "return t.length>0;})()"),
                                 "tree_row_buttons_named",
                                 "is a named button"),
    # Row 347: owns tree_buttons_keyboard. Takes the `tabindex` row 347's
    # wiring puts on the eye, lock, twirl and filter opener, leaving the divs
    # main drew: named, and unreachable by keyboard.
    "untabbable_buttons": Fault(lambda p: p.cdp.evaluate(
                                    "(()=>{const t=[...document.querySelectorAll('[data-kb347]')];"
                                    "for(const e of t)e.removeAttribute('tabindex');return t.length>0;})()"),
                                "tree_buttons_keyboard",
                                "takes keyboard focus"),
    # Row 358: owns dock_tabs_keyboard. Takes the `tabindex` row 358 puts on
    # every dock tab, leaving the draggable divs main drew.
    "untabbable_dock_tabs": Fault(lambda p: p.cdp.evaluate(
                                      "(()=>{const t=[...document.querySelectorAll('[data-kb358]')];"
                                      "for(const e of t)e.removeAttribute('tabindex');return t.length>0;})()"),
                                  "dock_tabs_keyboard",
                                  "takes keyboard focus"),
    # Row 352: owns toolbar_buttons_keyboard. Injects the OBSERVABLE main had
    # (Space on a focused tool button selects nothing), not its cause: a window
    # capturing listener runs before every document listener and stops Space.
    "space_swallowed": Fault(lambda p: p.cdp.evaluate(
                                 "(()=>{window.addEventListener('keydown',e=>{"
                                 "if(e.key===' '&&e.target&&e.target.closest&&e.target.closest('.jas-icon-button'))"
                                 "{e.preventDefault();e.stopImmediatePropagation();}},true);return true;})()"),
                             "toolbar_buttons_keyboard",
                             "selects its tool"),
    # Row 338: owns tree_thumbnails_hidden. Takes away the `aria-hidden` that
    # render_tree_view's row-338 wiring puts on every Layers row's thumbnail.
    "exposed_thumbnail": Fault(lambda p: p.cdp.evaluate(
                                   "(()=>{const t=[...document.querySelectorAll(" + json.dumps(TREE_THUMBS) + ")];"
                                   "for(const e of t)e.removeAttribute('aria-hidden');return t.length>0;})()"),
                               "tree_thumbnails_hidden",
                               "hidden from a screen reader, element and picture"),
    # Row 323: owns search_icon_decorative. Gives the magnifier back the
    # disabled "Search" button's semantics it had before it became an `icon`.
    "announced_magnifier": Fault(lambda p: p.cdp.evaluate(
                                     "(()=>{const e=document.querySelector('#lp_search_bar > *');"
                                     "if(!e)return false;e.removeAttribute('aria-hidden');e.setAttribute('role','button');"
                                     "e.setAttribute('aria-label','Search');"
                                     "e.setAttribute('aria-disabled','true');return true;})()"),
                                 "search_icon_decorative",
                                 "reaches a screen reader as nothing"),
    # Row 331: owns search_icon_decorative's second arm. Takes the decoration's
    # `aria-hidden` away, which is what dropping it from `render_icon` renders.
    "exposed_decoration": Fault(lambda p: p.cdp.evaluate(
                                    "(()=>{const e=document.querySelector('#lp_search_bar > *');"
                                    "if(!e)return false;e.removeAttribute('aria-hidden');return true;})()"),
                                "search_icon_decorative",
                                "hidden from a screen reader"),
    # Row 370: owns cold_start_tab. Plants the observable keyboard.rs's Tab arm
    # would give if a BODY-focused press reached it: the Tab kept (default
    # prevented) while focus stays on the page body.
    "cold_tab_swallowed": Fault(lambda p: p.cdp.evaluate(
                                    "(()=>{window.addEventListener('keydown',e=>{if(e.key==='Tab'"
                                    "&&['BODY','HTML'].includes(document.activeElement&&document.activeElement.tagName))"
                                    "e.preventDefault();},true);return true;})()"),
                                "cold_start_tab",
                                "is never kept with nothing done"),
    # Row 370: owns cold_start_tab's first arm, the page AS LOADED (the app
    # root holds focus). Keeps a Tab while the root is focused.
    "root_tab_swallowed": Fault(lambda p: p.cdp.evaluate(
                                    "(()=>{window.addEventListener('keydown',e=>{if(e.key==='Tab'"
                                    "&&document.activeElement&&document.activeElement.id==='jas-app-root')"
                                    "e.preventDefault();},true);return true;})()"),
                                "cold_start_tab",
                                "a Tab as loaded walks focus on"),
    # Row 738: owns dialog_tab_round. The app never hears a Tab, as before the
    # rule: the browser's own step stands everywhere, the dialog's edges too.
    "dialog_tab_unheard": Fault(lambda p: p.cdp.evaluate(
                                    "(()=>{window.addEventListener('keydown',e=>{if(e.key==='Tab')"
                                    "e.stopImmediatePropagation();},true);return true;})()"),
                                "dialog_tab_round",
                                "nothing behind the dialog is focused"),
    # Row 747: owns tab_stops_named. Takes the role and the name off the app's
    # root and the Layers tree, the two boxes that were `generic` stops.
    "generic_tab_stop": Fault(lambda p: p.cdp.evaluate(
                                  "(()=>{const t=[...document.querySelectorAll('#jas-app-root,#lp_tree')];"
                                  "for(const e of t){e.removeAttribute('role');e.removeAttribute('aria-label');}"
                                  "return t.length===2;})()"),
                              "tab_stops_named",
                              "every Tab stop has a role and a name"),
}


# ---------------------------------------------------------------------------
# Shared scene setup
# ---------------------------------------------------------------------------

# Canvas-local geometry of the probe stroke. Horizontal so a single vertical
# scanline crosses it perpendicularly and `longest` IS the rendered thickness.
LINE_Y = 300
LINE_X0, LINE_X1 = 300, 500
SCAN_X = 400
SCAN_Y0, SCAN_SPAN = LINE_Y - 25, 50
# A calligraphic band is far taller than a plain stroke, so the brush-promotion
# check scans a generous vertical strip centred on the line.
BAND_SCAN_Y0, BAND_SCAN_SPAN = LINE_Y - 90, 180


def _click_by_text(p: GuiProbe, selector: str, text: str) -> bool:
    """Trusted-click the first element matching `selector` whose textContent
    contains `text`, and return True; False when none matches.

    The top-level menu TITLES render as text with no id, so a menu is opened by
    its title text. (Menu ITEMS do carry their spec id since MENUADDRESSED, so
    prefer `p.click("menu_layers")` for those.) `selector` is a raw CSS selector
    (a leading `css:` handle, as elsewhere in the harness, is stripped).
    """
    if selector.startswith("css:"):
        selector = selector[4:]
    center = p.cdp.evaluate(
        f"(()=>{{const els=[...document.querySelectorAll({json.dumps(selector)})];"
        f"const e=els.find(x=>x.textContent && x.textContent.includes({json.dumps(text)}));"
        "if(!e)return null;const r=e.getBoundingClientRect();"
        "return [r.x+r.width/2, r.y+r.height/2];})()")
    if not center:
        return False
    p.click_xy(center[0], center[1])
    return True


def deselect(p: GuiProbe):
    """Select > Deselect, so the selection overlay never pollutes a pixel read."""
    p.focus_app()
    p.key("a", "KeyA", mods=CTRL | SHIFT)
    time.sleep(0.3)


def select_all(p: GuiProbe):
    p.focus_app()
    p.key("a", "KeyA", mods=CTRL)
    time.sleep(0.3)


def draw_probe_line(ctx: Ctx, weight: str) -> float:
    """Set the stroke weight, draw one horizontal line, return its thickness."""
    p = ctx.p
    if ctx.inject("thin_stroke"):
        weight = "1"
        ctx.note("fault: the probe stroke will be drawn at 1pt, not 5pt")
    got = p.set_field("stk_weight", weight)
    ctx.want(got.strip().startswith(weight),
             f"stroke weight field committed {got!r} for input {weight!r}")
    p.click("btn_line")
    ctx.want(p.checked("btn_line"), "line tool is the active tool")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    deselect(p)
    span = p.ink_span(SCAN_X, SCAN_Y0, SCAN_SPAN)
    ctx.note(f"scanline x={SCAN_X}: thickness={span['longest']}px "
             f"ink={span['ink']}px pattern={span['pattern']}")
    return span["longest"]


# ---------------------------------------------------------------------------
# The checks
# ---------------------------------------------------------------------------

@check("stroke_width_invariance",
       "a fat stroke stays fat after an unrelated Stroke-panel edit")
def stroke_width_invariance(ctx: Ctx):
    """JYH's bug: a 5pt stroke came back 1pt after touching the panel.

    Asserts a RENDERED property (ink thickness on the canvas), never the
    widget's own value — so it catches the reset no matter which layer caused
    it. Invariance, not an absolute: anti-aliasing shifts the number by a
    pixel, but T-before and T-after are the same measurement.
    """
    p = ctx.p
    t_before = draw_probe_line(ctx, "5")
    ctx.want(t_before >= 4.0,
             f"a 5pt stroke renders thick: {t_before}px (a 1pt stroke measures ~2px)")
    ctx.shot("stroke_before")

    # Reselect: the bug shows up while the object is selected and the user
    # fiddles with the panel.
    select_all(p)
    # The UNRELATED edit. Linking arrowhead scales cannot change the width of
    # a plain line by any legitimate reading of the spec.
    p.click("stk_link_arrowhead_scale")
    ctx.note("unrelated edit: clicked stk_link_arrowhead_scale (arrowhead-scale link)")
    ctx.inject("width_reset")
    # Before trusting any pixel read, confirm the app is still servicing work:
    # a wedged main thread would otherwise surface as a socket timeout inside
    # the scanline probe and read like a harness bug.
    ctx.note(f"app responsive after the unrelated edit "
             f"({p.heartbeat(6.0, 'the app')}s round trip)")
    deselect(p)

    span = p.ink_span(SCAN_X, SCAN_Y0, SCAN_SPAN)
    t_after = span["longest"]
    ctx.note(f"after unrelated edit: thickness={t_after}px pattern={span['pattern']}")
    ctx.shot("stroke_after")
    ctx.want(t_after == t_before,
             f"stroke thickness is INVARIANT across the unrelated edit "
             f"({t_before}px -> {t_after}px)")


def _set_end_arrow(p, shape):
    """Pick the END arrowhead shape the way its onchange fires. The <select>'s
    change routes production set_stroke_field + apply, so a drawn line inherits
    the shape from the new-element default."""
    p.cdp.evaluate(
        "(()=>{const e=document.getElementById('stk_end_arrowhead');"
        f"e.value='{shape}';"
        "e.dispatchEvent(new Event('change',{bubbles:true}));return e.value;})()")
    time.sleep(0.4)


def _head_height(p):
    """Vertical ink extent of the END head, scanned a few px back from the tip
    at (LINE_X1, LINE_Y). The stroke body is trimmed by the arrow setback so
    these scanlines see only the head; the longest contiguous run rises toward
    the head's base, so its max over the sweep IS the head's rendered size."""
    best = 0.0
    for xoff in (7, 10, 13, 16, 19):
        span = p.ink_span(LINE_X1 - xoff, LINE_Y - 22, 44)
        if span["longest"] > best:
            best = span["longest"]
    return best


@check("arrowhead_reflects_scale",
       "an arrowhead's rendered size matches the scale the panel field shows")
def arrowhead_reflects_scale(ctx: Ctx):
    """JYH's bug (2026-07-25): a drawn line's arrowhead rendered a size the
    Stroke-panel Scale field never showed, and committing the shown value then
    JUMPED it. The Scale field did not reflect the selection (unlike
    weight/cap/join), so it could claim a scale the canvas did not have.

    Asserts a RENDERED property (head ink extent) against the panel's OWN
    reported scale: a simple_arrow head is 4 x weight x scale% / 100 px. The
    two agree only when the display tells the truth about the selection — so
    this catches both a stale display and a mis-scaled draw, whichever caused
    the divergence, exactly as JYH saw it by eye."""
    p = ctx.p
    weight = 5.0
    got = p.set_field("stk_weight", "5")
    ctx.want(got.strip().startswith("5"), f"weight committed {got!r}")
    deselect(p)
    _set_end_arrow(p, "simple_arrow")           # new-element default end shape
    p.click("btn_line")
    ctx.want(p.checked("btn_line"), "line tool active")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    select_all(p)                               # the bug shows while selected
    ctx.inject("arrow_scale_lie")
    raw = (p.value("stk_end_arrowhead_scale") or "").strip()
    scale = float(raw) if raw else 0.0
    ctx.note(f"panel end-scale field reads {raw!r} -> {scale}%")
    deselect(p)                                 # keep handles out of the pixels
    h = _head_height(p)
    expected = round(4.0 * weight * scale / 100.0, 1)
    ctx.note(f"rendered head {h}px; field {scale}% expects ~{expected}px")
    ctx.shot("arrow_reflects")

    ctx.want(scale > 0, f"the end-scale field read a real number ({raw!r})")
    ctx.want(h >= 4.0, f"an arrowhead actually rendered ({h}px)")
    ctx.want(abs(h - expected) <= 4.0,
             f"the rendered head (~{h}px) matches the panel's Scale field "
             f"({scale}% -> ~{expected}px); a mismatch means the panel claims a "
             f"scale the canvas never rendered — JYH's half-size head")


@check("chain_visible",
       "a checked icon-button is VISUALLY distinguishable from unchecked")
def chain_visible(ctx: Ctx):
    """The invisible-highlight class, caught by asserting the PAIR.

    Declared state (`data-checked`, what the interpreter believes) is compared
    against rendered state (computed style + the actual pixel crop). Either
    side alone is green during the bug; only their DIVERGENCE names it.
    """
    p = ctx.p
    target = "stk_link_arrowhead_scale"
    ctx.want(p.hit_target(target) == target,
             f"{target} is the topmost element at its own centre "
             f"(nothing is intercepting the click)")
    ctx.inject("invisible_highlight")

    off_declared = p.checked(target)
    off_bg = p.css(target, "background-color")
    off_shadow = p.css(target, "box-shadow")
    off_px = p.region_stats(target)
    ctx.want(off_declared is False, "starts unchecked (declared)")
    ctx.note(f"unchecked: bg={off_bg} shadow={off_shadow} "
             f"mean={off_px['mean']} digest={off_px['digest']}")
    ctx.shot("chain_unchecked", target)

    p.click(target)

    on_declared = p.checked(target)
    on_bg = p.css(target, "background-color")
    on_shadow = p.css(target, "box-shadow")
    on_px = p.region_stats(target)
    ctx.note(f"checked:   bg={on_bg} shadow={on_shadow} "
             f"mean={on_px['mean']} digest={on_px['digest']}")
    ctx.shot("chain_checked", target)

    ctx.want(on_declared is True,
             "the click flipped the DECLARED state (data-checked true)")
    style_moved = (on_bg != off_bg) or (on_shadow != off_shadow)
    ctx.want(style_moved,
             f"the RENDERED style moved too: background {off_bg} -> {on_bg}, "
             f"box-shadow {off_shadow!r} -> {on_shadow!r}")
    dist = p.stats_distance(off_px, on_px)
    ctx.want(dist >= 10.0,
             f"the pixel crop is measurably different: mean distance {dist} "
             f"(>=10 required; 0 would mean the highlight is invisible)")
    ctx.want(on_px["digest"] != off_px["digest"],
             f"crop digests differ ({off_px['digest']} -> {on_px['digest']})")


def _none_diagonal(p: GuiProbe, target: str) -> dict | None:
    """The no-paint indicator inside `target`, as {stroke, x1, y1, x2, y2} —
    None when the swatch carries no indicator at all."""
    return p.cdp.evaluate(
        "(()=>{const e=document.getElementById(%s);if(!e)return null;"
        "const l=e.querySelector('svg line');if(!l)return null;"
        "return {stroke:l.getAttribute('stroke'),x1:l.getAttribute('x1'),"
        "y1:l.getAttribute('y1'),x2:l.getAttribute('x2'),"
        "y2:l.getAttribute('y2')};})()" % json.dumps(target))


@check("none_indicator_visible",
       "a no-paint swatch must LOOK like no paint, not like a colour")
def none_indicator_visible(ctx: Ctx):
    """The unrendered-fact class: a state the app KNOWS and never draws.

    `state.fill_color == null` has to become a white face with a red diagonal
    across it. Nothing else on the gate could see that: `color_panel_content` is
    Path-B-excluded so no widget_tree golden covers this widget, and until this
    check existed reverting the whole `explicit_none` plumbing left every unit
    test, every golden and 8/8 gui_drive checks GREEN (COLORTIERS).

    The fill is painted BLACK first, deliberately: the launch default is already
    white, so "no paint" and "unchanged" would otherwise look identical, and a
    check that cannot fail on a no-op is not a check.
    """
    p = ctx.p
    swatch = "cp_fill_swatch"
    ctx.want(p.exists(swatch), f"{swatch} is present in the live DOM")

    # Paint it black, so the no-paint face has somewhere to move FROM.
    p.click("cp_black_swatch")
    painted = p.attr(swatch, "style")
    ctx.note(f"painted style: ...{painted[-70:]}")
    ctx.want("rgb(0, 0, 0)" in painted or "#000000" in painted,
             "the swatch starts on a real colour (black)")
    ctx.want(_none_diagonal(p, swatch) is None,
             "a PAINTED swatch carries no indicator")
    painted_px = p.region_stats(swatch)
    ctx.shot("none_indicator_painted", swatch)

    ctx.inject("none_indicator_flat")

    p.click("cp_none_swatch")
    none_style = p.attr(swatch, "style")
    diag = _none_diagonal(p, swatch)
    none_px = p.region_stats(swatch)
    ctx.note(f"no-paint style: ...{none_style[-70:]}")
    ctx.note(f"indicator: {diag}")
    ctx.shot("none_indicator_none", swatch)

    ctx.want(diag is not None and diag.get("stroke") == "red",
             "the no-paint swatch carries the red DIAGONAL indicator; without "
             "it a None fill is indistinguishable from a painted one")
    ctx.want((diag["x1"], diag["y1"], diag["x2"], diag["y2"])
             == ("0", "100", "100", "0"),
             f"the diagonal runs corner to corner, bottom-left to top-right "
             f"(got {diag['x1']},{diag['y1']} -> {diag['x2']},{diag['y2']})")
    ctx.want("#fff" in none_style or "rgb(255, 255, 255)" in none_style,
             f"the no-paint FACE is white so the diagonal reads against it "
             f"(style tail: ...{none_style[-40:]})")
    dist = p.stats_distance(painted_px, none_px)
    ctx.want(dist >= 10.0,
             f"and the pixels actually moved: mean distance {dist} from the "
             f"painted state (>=10 required)")


@check("tile_click_responds",
       "a declared-clickable tile responds to a click at all")
def tile_click_responds(ctx: Ctx):
    """The dead-brush-tile class.

    Two independent observations, because either alone can lie: the DOM must
    move at all (generic liveness), and the tile's own DECLARED effect must
    land (here `set_active_color #000000`, observable as the fill swatch
    turning black).
    """
    p = ctx.p
    tile = "cp_black_swatch"
    ctx.want(p.exists(tile), f"{tile} is present in the live DOM")
    ctx.want(p.hit_target(tile) == tile, f"{tile} is clickable at its own centre")
    ctx.inject("dead_tile")

    before = p.attr("cp_fill_swatch", "style")
    ctx.note(f"fill swatch before: ...{before[-60:]}")
    p.watch_start()
    p.click(tile)
    meaningful = p.watch_meaningful(tile)
    incidental = p.watch_incidental()
    p.watch_stop()
    after = p.attr("cp_fill_swatch", "style")
    ctx.note(f"fill swatch after:  ...{after[-60:]}")
    ctx.note(f"DOM mutations: {len(meaningful)} meaningful, {incidental} "
             f"decoration-only [{p.describe_records(meaningful)}]")
    ctx.shot("tile_clicked")

    ctx.want(len(meaningful) > 0,
             f"the click moved the DOM meaningfully ({len(meaningful)} "
             f"mutations beyond focus/hover decoration); 0 means the widget "
             f"declares a click behavior that is not wired")
    ctx.want("rgb(0, 0, 0)" in after or "#000000" in after,
             "the tile's DECLARED effect landed: the fill swatch is now black")


@check("menu_tick_matches_screen",
       "a Window-menu tick means the panel is on screen, and ONE click reaches it")
def menu_tick_matches_screen(ctx: Ctx):
    """MENULIES (JYH's board, 2026-07-29): the Window menu ticked six panels at
    startup that the dock was not drawing. The dock renders ONE panel per group
    and the stock layout stacks panels in tabbed groups, so Layers was a group
    MEMBER sitting behind Artboards — and the tick was computed from membership.
    Worse, the toggle routed on the same predicate, so clicking the ticked row
    ran the CLOSE branch: the artist asked to see Layers and it silently left
    the workspace. A second click summoned it back, visible this time.

    Two properties, because either alone can be satisfied by a lie: the tick
    AGREES with the DOM, and one click flips both together.
    """
    p = ctx.p
    LAYERS_ROOT = "lp_root"   # the Layers panel's root; verified live
    COLOR_BODY = "cp_content"  # the Color panel's body; verified live

    def open_window_menu():
        _click_by_text(p, "css:.jas-menu-title", "Window")
        time.sleep(0.3)

    def ticked(row: str) -> bool:
        return "\u2713" in (p.cdp.evaluate(
            f"(document.getElementById({json.dumps(row)})||{{}}).textContent") or "")

    open_window_menu()
    ctx.want(p.exists("menu_layers"), "the Window menu lists a Layers row")
    ctx.inject("menu_tick_lies")

    # A background tab: a member of a group, drawn nowhere.
    layers_ticked, layers_drawn = ticked("menu_layers"), p.exists(LAYERS_ROOT)
    ctx.note(f"Layers: tick={layers_ticked} drawn={layers_drawn}")
    ctx.want(layers_ticked == layers_drawn,
             f"the Layers tick ({layers_ticked}) agrees with what is on screen "
             f"({layers_drawn}); a tick on an undrawn panel is the menu lying "
             f"about a tab it is not showing")

    # A front tab, for contrast — otherwise a menu that ticks NOTHING passes.
    color_ticked, color_drawn = ticked("menu_color"), p.exists(COLOR_BODY)
    ctx.note(f"Color: tick={color_ticked} drawn={color_drawn}")
    ctx.want(color_ticked == color_drawn,
             f"the Color tick ({color_ticked}) agrees with what is on screen "
             f"({color_drawn})")
    ctx.want(color_ticked and not layers_ticked,
             "the stock layout ticks its front tab (Color) and not its "
             "background tab (Layers) — if both read alike this check is blind")

    # ONE click must reach the panel. This is what the shipped build failed:
    # the first click deleted Layers instead of raising it.
    p.click("menu_layers")
    time.sleep(0.4)
    reached = p.exists(LAYERS_ROOT)
    ctx.shot("after_one_click_on_layers")
    ctx.note(f"after one click: Layers drawn={reached}")
    ctx.want(reached,
             "ONE click on Window ▸ Layers puts the Layers panel on screen; "
             "if it takes two, the first click ran the close branch on a panel "
             "the artist could not see")

    open_window_menu()
    ctx.want(ticked("menu_layers"),
             "and the tick followed the panel onto the screen")


@check("workspace_switch_keeps_chrome",
       "switching to the Default workspace keeps the toolbar and dock drawn")
def workspace_switch_keeps_chrome(ctx: Ctx):
    """PANESNIL (JYH at the canvas, 2026-08-25): in JasSwift, picking the
    Default workspace dropped the toolbar and every panel, the Window menu kept
    the panels ticked, and the pane toggles went silently dead -- one nil read
    three ways. Both ports construct the Default layout with pane_layout=None
    (workspace.rs:345 / WorkspaceLayout.swift:346) and NEITHER switch path
    repairs it (app_state.rs:1617 / ContentView.swift:250). Dioxus survives
    only because the app loop re-creates a missing pane layout on every pass
    (app.rs:847) -- immune by construction, where Swift repaired per call site
    and the switch site forgot.

    This check pins the RESCUE on the port that has it: remove or reorder the
    app-loop repair and the toolbar and dock vanish exactly as Swift's did.
    The Swift twin is unwritable until that lane grows read-back
    (GUI_EYES.md section Swift); when it does, port this check first.
    """
    p = ctx.p
    TOOL = "btn_selection"   # first toolbar tool button (workspace/layout.yaml)
    DOCK = "cp_content"      # Color panel body, stock front tab; verified live

    ctx.want(p.exists(TOOL), "baseline: the toolbar is drawn before the switch")
    ctx.want(p.exists(DOCK), "baseline: the dock is drawn before the switch")

    def open_workspace_submenu():
        _click_by_text(p, "css:.jas-menu-title", "Window")
        time.sleep(0.3)
        ok = _click_by_text(p, "css:.jas-menu-item", "Workspace")
        time.sleep(0.3)
        return ok

    ctx.want(open_workspace_submenu(), "the Window menu lists a Workspace submenu")

    # EXACT match, not contains: "Reset to Default" lives in the same submenu,
    # and a contains-match on "Default" reaches the right row only by document
    # order -- correctness by luck is the class this file exists to kill.
    clicked = p.cdp.evaluate(
        "(()=>{const els=[...document.querySelectorAll('.jas-menu-item')];"
        "const e=els.find(x=>{const t=(x.textContent||'').trim();"
        "return t==='Default'||t==='\u2713 Default';});"
        "if(!e)return null;const r=e.getBoundingClientRect();"
        "return [r.x+r.width/2, r.y+r.height/2];})()")
    ctx.want(bool(clicked),
             "the Workspace submenu lists the Default layout (exact match)")
    if clicked:
        p.click_xy(clicked[0], clicked[1])
    time.sleep(0.6)
    ctx.inject("chrome_drop")

    # The switch must have HAPPENED -- a check that examines nothing returns
    # green (the vacuity class). Re-open and require the tick on Default.
    open_workspace_submenu()
    ticked = p.cdp.evaluate(
        "(()=>{const els=[...document.querySelectorAll('.jas-menu-item')];"
        "return els.some(e=>(e.textContent||'').trim()==='\u2713 Default');})()")
    ctx.note(f"Default ticked after switch: {ticked}")
    ctx.want(bool(ticked),
             "the switch actually happened: Default carries the tick")
    _click_by_text(p, "css:.jas-menu-title", "Window")  # toggle the menu shut
    time.sleep(0.3)

    ctx.shot("after_switch_to_default")
    ctx.want(p.exists(TOOL),
             "the toolbar is still drawn after the switch -- in Swift this "
             "exact step dropped it (nil pane layout, saved)")
    ctx.want(p.exists(DOCK),
             "the dock is still drawn after the switch")


@check("brush_promotes_line",
       "applying a brush to a Line thickens its ink (Line→Path promotion)")
def brush_promotes_line(ctx: Ctx):
    """LINEPROMOTE (JYH 2026-07-25): a brush applied to a selected Line PROMOTES
    it to a Path that renders the calligraphic band — the "upgrade naturally"
    convention. The only end-to-end visible proof: a plain thin line stroke
    becomes a fat band. The pre-convention behavior silently no-op'd (a Line had
    no `stroke_brush` field to write), leaving the thin stroke unchanged; this
    check would go red on that build exactly as it does under the owned fault.
    """
    p = ctx.p
    tile = 'css:[data-id-template^="bp_tile_"] > *'

    # Open the Brushes panel via Window ▸ Brushes (the title is text-addressed;
    # the item could now use its id, left as-is deliberately). Opened BEFORE
    # drawing so the canvas layout — and the doc→screen mapping the ink reads
    # depend on — is stable across the before/after measurements. Skip if already
    # open.
    if not p.exists(tile):
        _click_by_text(p, "css:.jas-menu-title", "Window")
        time.sleep(0.3)
        ctx.want(_click_by_text(p, "css:.jas-menu-item", "Brushes"),
                 "Window ▸ Brushes toggles the Brushes panel open")
        time.sleep(0.3)
    ctx.want(p.exists(tile),
             "a brush tile is rendered in the open Brushes panel")

    # Draw a THIN horizontal line, then switch to the Selection tool and
    # select-all so the line is really in doc.selection (the line tool's
    # just-drawn highlight is NOT a document selection) —
    # apply_brush_to_selection acts on doc.selection.
    got = p.set_field("stk_weight", "1")
    ctx.want(got.strip().startswith("1"),
             f"stroke weight committed {got!r} for input '1'")
    p.click("btn_line")
    ctx.want(p.checked("btn_line"), "line tool is the active tool")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    p.click("btn_selection")
    select_all(p)
    # A horizontal line's bounding box is degenerate (zero height), so its
    # selection handles sit at the two ENDPOINTS (x=LINE_X0 / LINE_X1), never at
    # the mid-span SCAN_X — the thickness read there is pure stroke ink whether
    # or not the line is selected.
    before = p.ink_span(SCAN_X, BAND_SCAN_Y0, BAND_SCAN_SPAN)["longest"]
    ctx.note(f"before brush: plain line thickness = {before}px")

    # Click a wide (10 pt round) brush tile. The tile id template reads an
    # outer loop (`bp_tile_{{lib.id}}_{{brush.slug}}`), so no tile carries an id
    # (row 302) and every tile is named by the same template on its wrapper, so
    # a specific brush is reached by INDEX, not id. Index 5
    # is the 10 pt round calligraphic. In regress mode the tile handler is
    # severed here so the brush never applies.
    def _click_nth(sel, n):
        c = p.cdp.evaluate(
            f"(()=>{{const els=document.querySelectorAll({json.dumps(sel)});"
            f"const e=els[{n}];if(!e)return null;"
            "e.scrollIntoView({block:'center',inline:'center'});"
            "const r=e.getBoundingClientRect();"
            "return [r.x+r.width/2, r.y+r.height/2];})()")
        if not c:
            return False
        p.click_xy(c[0], c[1])
        return True
    ctx.inject("dead_brush_tile")
    ctx.want(_click_nth('[data-id-template^="bp_tile_"] > *', 5),
             "the 10 pt round brush tile is clickable")
    p.heartbeat(6.0, "the app after clicking the brush tile")
    after = p.ink_span(SCAN_X, BAND_SCAN_Y0, BAND_SCAN_SPAN)["longest"]
    ctx.note(f"after brush:  calligraphic band thickness = {after}px")
    ctx.shot("brush_promoted_line")

    ctx.want(after > before + 5,
             f"the brushed line renders a THICKER band ({after}px vs {before}px) "
             f"— the Line→Path promotion fired end-to-end; an unchanged thickness "
             f"means the brush apply was a silent no-op")


@check("behavior_liveness",
       "generic sweep: every declared-clickable widget live in the DOM responds")
def behavior_liveness(ctx: Ctx):
    """The gate that would have caught the dead tile without anyone naming it.

    Spec-derived: the clickable set comes from `workspace/workspace.json`
    (214 behavior blocks / 198 `event: click`), so it grows with the YAML
    instead of needing a hand-written check per widget. For each such widget
    that is present, enabled and on-screen, a trusted click must move the DOM.

    This can never be a headless gate — `widget_tree.rs` is a projection of
    the same bundle and cannot observe wiring.
    """
    ids, templated = declared_clickable_ids()
    scope = ctx.opts.get("sweep_scope")
    if scope == "all":
        scopes, label = None, "ALL prefixes (triage run — expect untriaged DEADs)"
    elif scope:
        scopes, label = (scope,), f"scope {scope!r}"
    else:
        scopes, label = SWEEP_DEFAULT_SCOPES, \
            f"triaged prefixes {list(SWEEP_DEFAULT_SCOPES)}"
    if scopes:
        ids = [i for i in ids if i.startswith(scopes)]
    ctx.note(f"{len(ids)} of the declared-clickable widget ids match {label}; "
             f"{len(templated)} more are templated (NOT sweepable — the id is "
             f"resolved per instance at render time)")

    # Which of them the default scene actually renders. Read once, from a
    # throwaway instance, so the per-widget runs below stay pristine.
    present = [w for w in ids if w not in SWEEP_SKIP and ctx.p.exists(w)]
    ctx.note(f"{len(present)} of them are present in the default scene "
             f"({len(ids) - len(present)} live in panels this scene does not open, "
             f"or are skipped by SWEEP_SKIP)")

    live, dead, skipped, wedged = [], [], [], []
    for wid in present:
        # ONE PRISTINE APP PER WIDGET. Serial clicking in a shared instance
        # accumulates state; a verdict reached that way names the wrong widget.
        p = ctx.new_probe()
        try:
            if p.disabled(wid):
                skipped.append((wid, "disabled (correctly inert)"))
                continue
            try:
                hit = p.hit_target(wid)
            except ProbeFailure as e:
                skipped.append((wid, f"unreachable: {str(e)[:60]}"))
                continue
            if hit != wid:
                skipped.append((wid, f"occluded by {hit}"))
                continue
            # `--regress dead_sweep`: unwire the ONE in-scope target IN THIS
            # widget's own probe, right before it is clicked, so the sweep must
            # report exactly this widget DEAD. The teeth assertion below names
            # it, so the red is attributable — not "some widget failed".
            if wid == DEAD_SWEEP_TARGET:
                ctx.inject("dead_sweep", probe=p)
            pre = SWEEP_PRECONDITION.get(wid, [])
            for pre_wid in pre:
                p.click(pre_wid)
            was_checked = p.checked(wid)
            p.watch_start()
            p.click(wid)
            meaningful = p.watch_meaningful(wid)
            raw = p.watch_incidental()
            p.watch_stop()
            try:
                p.heartbeat(6.0, f"the app after clicking {wid}")
            except ProbeFailure as e:
                wedged.append((wid, str(e)))
                continue
            rec = (wid, len(meaningful), raw,
                   p.describe_records(meaningful, 3)
                   + (f" [after precondition {pre}]" if pre else ""))
            if meaningful:
                live.append(rec)
            elif was_checked:
                # An already-checked radio (`align_to_selection_button` is the
                # default target) is asked to enter the state it is already in.
                # Changing nothing is CORRECT, not dead. Coverage limit, stated
                # in the recipes doc: this sweep cannot prove the wiring of a
                # control that starts active.
                skipped.append((wid, "already checked — an idempotent re-click "
                                     "has nothing to change (wiring unproven)"))
            else:
                dead.append(rec)
        finally:
            p.shutdown()

    ctx.note(f"LIVE {len(live)} | DEAD {len(dead)} | WEDGED {len(wedged)} "
             f"| skipped {len(skipped)}")
    for wid, why in skipped:
        ctx.note(f"  skip {wid}: {why}")
    for wid, n, raw, desc in live:
        ctx.note(f"  live {wid}: {n} meaningful (+{raw} decoration) [{desc}]")
    for wid, n, raw, desc in dead:
        ctx.note(f"  DEAD {wid}: 0 meaningful mutations ({raw} decoration-only) "
                 f"— declared clickable, not wired")
    for wid, why in wedged:
        ctx.note(f"  WEDGED {wid}: {why}")
    ctx.want(len(live) > 0, f"the sweep actually exercised widgets ({len(live)} live)")
    ctx.want(not dead,
             f"no declared-clickable widget is click-dead "
             f"(dead: {[w for w, _, _, _ in dead] or 'none'})")
    ctx.want(not wedged,
             f"no declared-clickable widget wedges the app on a single click "
             f"(wedged: {[w for w, _ in wedged] or 'none'})")


# Widgets the sweep must not click blind, each with its reason. Keep this list
# SHORT and justified: every entry is a hole in the gate.
SWEEP_SKIP = {
    "ap_delete": "destructive — removes an appearance row",
    "ap_new": "mutates the appearance stack, shifting every later target",
    "ap_options": "opens a menu that swallows the next click",
    "ap_rearrange": "enters a modal drag mode",
    "cp_hex": "text field, not a button",
    # A state-dependent identity operation in the stock scene: it swaps the
    # start and end arrowheads, and the stock document has None at both ends
    # with equal scales, so a correct implementation changes nothing. Unlike
    # stk_reset_profile below it cannot be un-no-op'd by clicking another
    # button — it needs a combo-box selection first, which the sweep has no
    # generic way to drive. Documented hole; a Stroke-panel scenario check
    # is the right home for it.
    "stk_swap_arrowheads": "identity op in the stock scene (both arrowheads "
                           "None, equal scales); needs a combo-box precondition",
}

# Widgets whose declared effect is an identity operation in the stock scene, and
# which the sweep can make non-trivial by clicking something else FIRST. This
# turns an untestable skip into real coverage, so prefer a precondition over a
# SWEEP_SKIP entry whenever one exists.
SWEEP_PRECONDITION = {
    # Reset-to-uniform does nothing when the profile is already uniform, so
    # flip it first; the reset must then be observable.
    "stk_reset_profile": ["stk_flip_profile"],
}

# Which id prefixes the sweep gates BY DEFAULT.
#
# Deliberately incremental. A `DEAD` verdict is not self-interpreting: it can
# mean "declared clickable and never wired" (the bug we want) or "a correct
# identity operation in the stock scene" (clicking `cp_recent_3` when the
# recent-colour list is empty). Separating those needs a human once per widget,
# after which the widget earns either a precondition (preferred), a SWEEP_SKIP
# reason, or a bug report. Only TRIAGED prefixes belong here, so the gate stays
# trustworthy; run `--sweep-scope all` to triage the rest.
#
# TRIAGED:   align_ (9), stk_ (18)
# UNTRIAGED: cp_ (21 — 16 report DEAD, mostly empty recent-colour slots and
#            already-active modes, but cp_gradient_btn / cp_none_btn /
#            cp_none_swatch look like genuine suspects), btn_, ap_,
#            distribute_, and the single-widget prefixes.
SWEEP_DEFAULT_SCOPES = ("align_", "stk_")


#  A YAML id may be a TEMPLATE (`${id_prefix}fill_swatch`, `bp_tile_{{lib}}_...`)
#  resolved per instance at render time. Those are not addressable as literal
#  selectors, so the sweep cannot target them; `declared_clickable_ids` reports
#  how many it dropped so the coverage hole stays visible instead of silent.
LITERAL_ID = re.compile(r"^[A-Za-z_][A-Za-z0-9_-]*$")


def declared_clickable_ids() -> tuple[list[str], list[str]]:
    """Widget ids declaring `event: click`, split into (literal, templated)."""
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        bundle = json.load(f)
    found: list[str] = []

    def walk(node):
        if isinstance(node, dict):
            beh = node.get("behavior")
            wid = node.get("id")
            if isinstance(beh, list) and isinstance(wid, str):
                if any(isinstance(h, dict) and h.get("event") == "click"
                       for h in beh):
                    found.append(wid)
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for v in node:
                walk(v)

    walk(bundle)
    uniq = sorted(set(found))
    literal = [i for i in uniq if LITERAL_ID.match(i)]
    templated = [i for i in uniq if not LITERAL_ID.match(i)]
    return literal, templated


# ---------------------------------------------------------------------------
# Runner
# ---------------------------------------------------------------------------
# WEDGESTORM (resolved 2026-07-25): the canvas transform must stay balanced
# ---------------------------------------------------------------------------

def _fault_leaked_ctx_save(p: GuiProbe):
    """Reintroduce the WEDGESTORM leak class: push one un-restored save()
    onto the live canvas context and apply a small transform, exactly what
    render.rs's brushed-path early `return` used to leak (the save/restore
    imbalance whose compounding produced the receding-artboard cascade).
    Subsequent repaints then run on the leaked state and the at-rest
    transform diverges from its baseline."""
    p.cdp.evaluate(
        "(()=>{const c=document.getElementById('jas-canvas');"
        "if(!c)return false;const x=c.getContext('2d');"
        "x.save();x.translate(30,25);x.scale(0.9,0.9);return true;})()")


@check("canvas_transform_balance",
       "a brushed repaint leaves the canvas transform exactly where it found it")
def canvas_transform_balance(ctx: Ctx):
    """WEDGESTORM's honest pin. The bug: draw_element_body's brushed-path
    branch `return`ed between the per-element ctx.save() and the epilogue
    ctx.restore(), leaking one save per brushed frame; every subsequent
    repaint compounded the view transform on the leaked state, re-drawing
    the whole scene smaller/offset each frame (JYH's receding-artboard
    cascade, which followed mouse movement because mousemoves trigger
    repaints). Heartbeats never died — earlier "livelock" verdicts were a
    separate headless-CDP keydown artifact — so the ONLY honest observable
    is the context's at-rest transform: it must be IDENTICAL before and
    after a brushed render plus further repaints. Reads the real 2D
    context's getTransform() (the same context the wasm draws through)."""
    p = ctx.p
    xform = ("(()=>{const c=document.getElementById('jas-canvas');"
             "if(!c)return 'NOCANVAS';const t=c.getContext('2d').getTransform();"
             "return JSON.stringify([t.a,t.b,t.c,t.d,t.e,t.f]);})()")

    # Scene: a line with a brush applied (the exact leaking render), via the
    # same steps brush_promotes_line uses.
    tile = 'css:[data-id-template^="bp_tile_"] > *'
    if not p.exists(tile):
        _click_by_text(p, "css:.jas-menu-title", "Window")
        time.sleep(0.3)
        ctx.want(_click_by_text(p, "css:.jas-menu-item", "Brushes"),
                 "Window ▸ Brushes toggles the Brushes panel open")
        time.sleep(0.3)
    p.click("btn_line")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    p.click("btn_selection")
    select_all(p)

    before = p.cdp.evaluate(xform)
    ctx.want(before != "NOCANVAS", "the canvas context is readable")

    # The leaking render: apply a brush to the selected line...
    p.click(tile)
    time.sleep(0.4)
    ctx.inject("leaked_ctx_save")
    # ...then force several more repaints, the way mouse movement does live.
    # Each repaint on a leaked stack compounds the transform.
    cx0, cy0, cw, chh = p.canvas_rect()
    for i in range(4):
        p._mouse("mouseMoved", cx0 + 60 + 40 * i, cy0 + 80 + 10 * i)
        time.sleep(0.15)
    time.sleep(0.3)

    after = p.cdp.evaluate(xform)
    ctx.note(f"transform before={before} after={after}")
    ctx.want(after == before,
             "the canvas transform is balanced after a brushed render + "
             "repaints (an unbalanced save/restore would compound here — "
             "the receding-artboard cascade)")


# ---------------------------------------------------------------------------
# Row 316 (309d): a container with a summary is a named group to a screen reader
# ---------------------------------------------------------------------------

BRUSH_TILES = '[data-id-template^="bp_tile_"] > *'
# The Artboards panel renders on Path B: a row's leaves sit in the iteration
# layer `ap_list#<k>` (row 290), and the row CONTAINER is a chrome entry drawn
# behind them, outside the layer. So the row is found by its name in the
# accessibility tree, and the name it should have is read from its own leaf.
ARTBOARD_LAYERS = '[id^="ap_list#"]'
DEFAULT_BRUSHES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..",
                               "workspace", "brushes", "default_brushes", "library.json")


def _fault_unnamed_container(p: GuiProbe):
    """Strip what `render_container`'s row-316 wiring adds (`role="group"` and
    `aria-label`) from every element that carries the pair, in the DOM the
    check reads: the brush tiles and the Artboards row's chrome entry."""
    p.cdp.evaluate(
        "(()=>{for(const e of document.querySelectorAll('[role=\"group\"][aria-label]')){"
        "e.removeAttribute('role');e.removeAttribute('aria-label');}return true;})()")


def _groups_named(p: GuiProbe, name: str) -> list[dict]:
    """The non-ignored accessibility nodes with role `group` and computed name
    `name` anywhere in the page, as Chrome computes them."""
    root = p.cdp.call("DOM.getDocument", depth=0)["root"]["nodeId"]
    nodes = p.cdp.call("Accessibility.queryAXTree", nodeId=root,
                       accessibleName=name, role="group").get("nodes") or []
    return [n for n in nodes if not n.get("ignored")]


def _ax_of(p: GuiProbe, selector: str) -> list[dict]:
    """Chrome's COMPUTED accessibility node for every element `selector`
    matches, in document order: `{role, name, ignored}`, what a screen reader
    is given. Read through the DevTools Accessibility domain, never from the
    DOM attribute it is computed from."""
    root = p.cdp.call("DOM.getDocument", depth=0)["root"]["nodeId"]
    ids = p.cdp.call("DOM.querySelectorAll", nodeId=root, selector=selector)["nodeIds"]
    out = []
    for nid in ids:
        nodes = p.cdp.call("Accessibility.getPartialAXTree", nodeId=nid,
                           fetchRelatives=False).get("nodes") or [{}]
        n = nodes[0]
        out.append({"role": (n.get("role") or {}).get("value", ""),
                    "name": (n.get("name") or {}).get("value", ""),
                    "ignored": bool(n.get("ignored"))})
    return out


@check("container_summary_named",
       "a container with a summary reaches a screen reader as a NAMED GROUP "
       "(the brush tiles and the Artboards row; row 316)")
def container_summary_named(ctx: Ctx):
    """The brush tiles and the Artboards row carry `summary: "{{brush.name}}"`
    and `"{{ab.name}}"`. Each must reach the accessibility tree as a group
    named by its row, as the Windows hit surface does (row 309b). The
    expectations are derived, never typed: the tiles' names are the shipped
    default library's brush names in order (library.json), and a row's name
    is the text of its own `ap_name` leaf, which the renderer resolves by a
    different path (text content, not the summary). Artboards is open by
    default; Brushes is opened by its menu item only when no tile is drawn
    (an item on a panel already shown would close it)."""
    p = ctx.p
    with open(DEFAULT_BRUSHES, encoding="utf-8") as f:
        want = [b["name"] for b in json.load(f)["brushes"]]
    ctx.want(len(want) > 0, f"the default library names {len(want)} brushes")
    ctx.want(p.exists("css:" + ARTBOARD_LAYERS),
             "the Artboards panel is drawn at launch (its row layers exist)")
    row_text = p.cdp.evaluate(
        "[...document.querySelectorAll(" + json.dumps(ARTBOARD_LAYERS) + ")]"
        ".map(r=>{const t=r.querySelector('#ap_name');return t?t.textContent.trim():null;})")
    ctx.want(bool(row_text) and all(row_text),
             f"every Artboards row shows its name ({row_text!r})")
    if not p.exists("css:" + BRUSH_TILES):
        _click_by_text(p, "css:.jas-menu-title", "Window")
        time.sleep(0.3)
        p.click("menu_brushes")
        time.sleep(0.4)
    ctx.want(p.exists("css:" + BRUSH_TILES), "the Brushes panel's tiles are drawn")
    ctx.want(p.exists("css:" + ARTBOARD_LAYERS),
             "the Artboards panel is still drawn beside Brushes")
    ctx.inject("unnamed_container")

    tiles = _ax_of(p, BRUSH_TILES)
    ctx.note(f"tiles: {[(t['role'], t['name']) for t in tiles]}")
    ctx.want(len(tiles) == len(want),
             f"{len(tiles)} brush tiles in the DOM, the library names {len(want)}")
    bad = [n for n in tiles if n["role"] != "group" or n["ignored"] or not n["name"]]
    ctx.want(not bad, "every brush tile is a NAMED GROUP to a screen reader "
                      f"(role group, not ignored, a name); {len(bad)} are not: {bad[:3]!r}")
    raw = [t["name"] for t in tiles if "{{" in t["name"]]
    ctx.want(not raw, f"no brush tile is named by a raw template ({raw[:3]!r})")
    ctx.want([t["name"] for t in tiles] == want,
             "the tiles are named by the library's brushes, in order")

    found = {name: len(_groups_named(p, name)) for name in row_text}
    ctx.note(f"Artboards rows, groups per shown name: {found}")
    missing = [n for n, c in found.items() if c != 1]
    ctx.want(not missing, "every Artboards row is a NAMED GROUP to a screen reader, "
                          f"exactly one group per shown name; not so for {missing!r}")


LEAF_NAME_KINDS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..",
                               "workspace", "tests", "leaf_name_kinds.yaml")


def _summary_named_leaves(ws: dict) -> dict:
    """id -> (kind, summary) for every leaf in the bundle's panels and dialogs
    that the spec names by its summary: a kind the fixture marks
    `takes_summary` (leaf_name_kinds.yaml, row 321), a LITERAL summary (a
    template is the row rule's, row 316's check), and not a checkbox, toggle or
    radio that shows a label. An id spelled twice keeps no entry (ambiguous)."""
    import yaml
    with open(LEAF_NAME_KINDS, encoding="utf-8") as f:
        kinds = {r["kind"] for r in yaml.safe_load(f)["kinds"] if r["takes_summary"]}
    found: dict = {}
    seen: dict = {}

    def walk(n):
        if isinstance(n, list):
            for v in n:
                walk(v)
        elif isinstance(n, dict):
            i, t, s = n.get("id"), n.get("type"), n.get("summary")
            if isinstance(i, str) and i:
                seen[i] = seen.get(i, 0) + 1
                labelled = t in ("checkbox", "toggle", "radio") and bool(n.get("label"))
                if t in kinds and isinstance(s, str) and s and "{{" not in s and not labelled:
                    found[i] = (t, s)
            for v in n.values():
                walk(v)

    for sec in ("panels", "dialogs"):
        walk(ws.get(sec) or {})
    return {i: v for i, v in found.items() if seen[i] == 1}


@check("decoration_kinds_hidden",
       "every drawn node of a decoration kind reaches a screen reader as nothing, "
       "element and content (row 335)")
def decoration_kinds_hidden(ctx: Ctx):
    """Row 332 hid every decoration kind on the web (`decoration_hidden`), and
    `the_web_hides_exactly_the_decoration_kinds` proves each renderer asks for
    the attribute; only a live read proves Chrome honours it on each kind's
    DOM shape. The population is every DRAWN node a renderer marked
    `data-decoration` (`decoration_mark`, set at the same site as
    `aria-hidden`), counted by kind; its kinds must be in the fixture's
    `decoration` column (read here). The floor is one icon and one separator
    drawn at launch (the Layers magnifier; Character's separators, measured
    11-29). Each node and every element under it must be `ignored`."""
    import yaml
    p = ctx.p
    with open(LEAF_NAME_KINDS, encoding="utf-8") as f:
        deco = sorted(r["kind"] for r in yaml.safe_load(f)["kinds"] if r.get("decoration"))
    ctx.inject("planted_separator")
    marks = p.cdp.evaluate(
        "[...document.querySelectorAll('[data-decoration]')]"
        ".filter(e=>e.getClientRects().length>0).map(e=>e.getAttribute('data-decoration'))") or []
    by_kind = {k: marks.count(k) for k in sorted(set(marks))}
    ctx.note(f"drawn decoration nodes by kind: {by_kind}; the fixture's decoration column: {deco}")
    ctx.want(set(marks) <= set(deco), f"every marked kind is in the fixture's decoration column ({by_kind})")
    ctx.want(by_kind.get("icon", 0) >= 1 and by_kind.get("separator", 0) >= 1,
             f"the floor: at least one icon and one separator are drawn at launch ({by_kind})")
    # Each drawn marked node, then everything under it, through Chrome's AX.
    p.cdp.evaluate("(()=>{let n=0;for(const e of document.querySelectorAll('[data-decoration]')){"
                   "if(e.getClientRects().length>0)e.setAttribute('data-deco335',String(n++));}return n;})()")
    nodes = _ax_of(p, "[data-deco335]")
    inner = _ax_of(p, "[data-deco335] *")
    shown = [n for n in nodes + inner if not n["ignored"]]
    ctx.note(f"{len(nodes)} marked node(s), {len(inner)} element(s) under them; reaching a reader: {shown[:4]!r}")
    ctx.want(len(nodes) == len(marks) and not shown,
             f"every drawn decoration node is hidden from a screen reader, element and content "
             f"({len(nodes)} read of {len(marks)} drawn; {len(shown)} reach it)")


def _window_panel_items(ws: dict) -> list[tuple[str, str]]:
    """`(panel, item id)` for every Window-menu item whose action is
    `toggle_panel`, in menu order, from the spec's own menubar."""
    out: list[tuple[str, str]] = []

    def walk(n):
        if isinstance(n, dict):
            panel = (n.get("params") or {}).get("panel") if n.get("action") == "toggle_panel" else None
            if isinstance(panel, str) and isinstance(n.get("id"), str):
                out.append((panel, n["id"]))
            for v in n.values():
                walk(v)
        elif isinstance(n, list):
            for v in n:
                walk(v)

    walk(ws.get("menubar") or {})
    return out


# Row 344: the leaf kinds whose control opens a popup. Each is "a combo box" in
# leaf_name_kinds.yaml's own words, so a screen reader must meet it as a popup
# CONTROL: a native `<select>` (Chrome 158 computes `combobox`) or a
# `role=button` with `aria-haspopup` (Chrome 158 computes `button`). The
# web census (row 334) found the Layers filter drawn as a named `group` whose
# opener had no role and no name.
POPUP_KINDS = ("select", "icon_select", "combo_box", "dropdown")
POPUP_ROLES = {"combobox", "button"}
# The census's rule for an image that is NOT a stop: it sits inside a node that
# is named and is a control or an image. Any other drawn, unignored, unnamed
# `svg` or `img` inside a leaf is a stop with nothing to say.
NAMING_ROLES = {"button", "checkbox", "combobox", "link", "menuitem",
                "menuitemcheckbox", "radio", "slider", "spinbutton", "switch", "tab",
                "textbox", "image", "img"}
LEAF_MARKS = ("data-leaf318", "data-popup344", "data-leafroot344", "data-ax344")


@check("leaf_summary_named",
       "every leaf the spec names by its summary, in every panel the Window menu "
       "opens, reaches a screen reader with that name; a popup leaf as a popup "
       "control; and no leaf holds an unnamed image (rows 318, 344)")
def leaf_summary_named(ctx: Ctx):
    """The population is DERIVED: every element whose id is a summary-named
    leaf in the bundle (`_summary_named_leaves`), drawn inside a panel's root
    `<panel>_panel_content`, with EVERY panel opened by its own Window item
    (`_window_panel_items`) when it is not already drawn. Before row 344 the
    population was what was drawn at launch, so Paragraph's leaves were never
    read; that launch population is kept as a floor the walk must cover.

    For each leaf, the control a screen reader names is the element itself
    when it is an input, a select or has a role, else its first such
    descendant. Its COMPUTED name must be the spec's summary and it must not be
    ignored; a drawn leaf with no such control fails by name, never skipped.
    Row 344 adds two arms: a leaf of a popup kind (`POPUP_KINDS`) computes a
    popup role (`POPUP_ROLES`), and no `svg` or `img` drawn inside any leaf is
    unignored and unnamed outside a named control or image (`NAMING_ROLES`),
    the web census's "free unnamed image"."""
    p = ctx.p
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        ws = json.load(f)
    spec = _summary_named_leaves(ws)
    ctx.want(len(spec) > 0, f"the bundle names {len(spec)} leaves by their summary")
    items = _window_panel_items(ws)
    suffix = "_panel_content"
    declared = sorted(k[:-len(suffix)] for k in (ws.get("panels") or {}) if k.endswith(suffix))
    ctx.note(f"Window panel items: {len(items)}; panels the bundle declares: {len(declared)}")
    ctx.want(sorted(pn for pn, _ in items) == declared and len(declared) > 0,
             f"the Window menu opens every panel the bundle declares "
             f"(menu {sorted(pn for pn, _ in items)!r}, bundle {declared!r})")

    def drawn_ids(scope: str) -> list:
        return p.cdp.evaluate(
            "(()=>{const r=" + scope + ";if(!r)return [];return [...new Set([...r.querySelectorAll('[id]')]"
            ".filter(e=>e.getClientRects().length>0).map(e=>e.id))];})()") or []

    def root_drawn(root: str) -> bool:
        return bool(p.cdp.evaluate(
            f"(()=>{{const e=document.getElementById({json.dumps(root)});"
            "return !!e && e.getClientRects().length>0;})()"))

    # DRAWN means rendered: an element with no client rect (another Color
    # mode's channel input, a collapsed page) computes no name for anyone and
    # is not this check's subject. The hidden ones are counted, never dropped
    # silently (the first run read 15 of them as unnamed).
    launch = [i for i in drawn_ids("document") if i in spec]
    ctx.note(f"drawn at launch: {len(launch)} summary-named leaves")
    ctx.want(len(launch) >= 5, f"at least 5 summary-named leaves are drawn at launch ({len(launch)})")

    checked: dict = {}   # leaf id -> panel
    unreached, no_control, miscount, unnamed, not_popup, free = [], [], [], [], [], []
    roles_seen: dict = {}
    images = 0
    for panel, item in items:
        root = f"{panel}{suffix}"
        if not root_drawn(root):
            _click_by_text(p, "css:.jas-menu-title", "Window")
            time.sleep(0.3)
            if p.exists(item):
                p.click(item)
                time.sleep(0.6)
        if not root_drawn(root):
            unreached.append(panel)
            ctx.note(f"{panel}: NOT DRAWN after its Window item {item!r}")
            continue
        p.cdp.evaluate("(()=>{for(const a of " + json.dumps(LEAF_MARKS) + ")"
                       "for(const e of document.querySelectorAll('['+a+']'))e.removeAttribute(a);return true;})()")
        ids = [i for i in drawn_ids(f"document.getElementById({json.dumps(root)})")
               if i in spec and i not in checked]
        popup = [i for i in ids if spec[i][0] in POPUP_KINDS]
        miss = p.cdp.evaluate(
            "(()=>{const miss=[];const pop=new Set(" + json.dumps(popup) + ");"
            "for(const id of " + json.dumps(ids) + "){"
            "const e=document.getElementById(id);"
            "const t=e.matches('input,select,[role]')?e:e.querySelector('input,select,[role]');"
            "if(!t){miss.push(id);continue;}"
            "t.setAttribute('data-leaf318',id);"
            "if(pop.has(id)){t.setAttribute('data-popup344',id);e.setAttribute('data-leafroot344',id);}}"
            "return miss;})()") or []
        no_control += miss
        ctx.inject("unnamed_leaf")
        ctx.inject("popup_as_group")
        ctx.inject("exposed_leaf_glyph")
        order = p.cdp.evaluate("[...document.querySelectorAll('[data-leaf318]')]"
                               ".map(e=>e.getAttribute('data-leaf318'))") or []
        ax = _ax_of(p, "[data-leaf318]")
        if not (len(ax) == len(order) == len(ids) - len(miss)):
            miscount.append((panel, len(ax), len(order), len(ids) - len(miss)))
        for i, n in zip(order, ax):
            checked[i] = panel
            if n["name"] != spec[i][1] or n["ignored"]:
                unnamed.append((i, spec[i][0], spec[i][1], n["name"]))
            if spec[i][0] in POPUP_KINDS:
                roles_seen[i] = n["role"]
                if n["role"] not in POPUP_ROLES or n["ignored"]:
                    not_popup.append((i, spec[i][0], n["role"]))
        # The free-image arm: every drawn svg/img inside a leaf, with its
        # ancestors up to the leaf, each read once through Chrome's AX.
        chains = p.cdp.evaluate(
            "(()=>{let n=0;const out=[];for(const id of " + json.dumps(ids) + "){"
            "const r=document.getElementById(id);"
            "for(const img of r.querySelectorAll('svg,img')){"
            "if(img.parentElement&&img.parentElement.closest('svg'))continue;"
            "if(img.getClientRects().length===0)continue;"
            "const chain=[];let e=img;"
            "while(e){if(!e.hasAttribute('data-ax344'))e.setAttribute('data-ax344',String(n++));"
            "chain.push(e.getAttribute('data-ax344'));if(e===r)break;e=e.parentElement;}"
            "out.push([id,chain]);}}return out;})()") or []
        images += len(chains)
        if chains:
            keys = p.cdp.evaluate("[...document.querySelectorAll('[data-ax344]')]"
                                  ".map(e=>e.getAttribute('data-ax344'))") or []
            byk = dict(zip(keys, _ax_of(p, "[data-ax344]")))
            for leaf, chain in chains:
                img = byk.get(chain[0], {})
                held = any(byk.get(a, {}).get("name") and byk.get(a, {}).get("role") in NAMING_ROLES
                           and not byk.get(a, {}).get("ignored") for a in chain[1:])
                if not img.get("ignored") and not img.get("name") and not held:
                    free.append((leaf, img.get("role")))
        ctx.note(f"{panel}: {len(ids)} leaf(s) checked "
                 f"({sorted({spec[i][0] for i in ids})}), {len(chains)} image(s) read")

    ctx.note(f"checked {len(checked)} leaves over {len(items) - len(unreached)} panel(s); "
             f"popup roles {roles_seen!r}; images read {images}; free unnamed images {free!r}")
    ctx.want(not unreached, f"every panel is drawn after its Window item; not reached: {unreached!r}")
    lost = [i for i in launch if i not in checked]
    ctx.want(not lost, f"the walk checks every leaf drawn at launch; it missed {lost!r}")
    ctx.want(not no_control, f"every drawn leaf has a control to name; none for {no_control!r}")
    ctx.want(not miscount, f"one computed node per marked control, in every panel: {miscount!r}")
    ctx.want(not unnamed, f"every drawn leaf is named by its summary; {len(unnamed)} of "
                          f"{len(checked)} are not: {unnamed[:4]!r}")
    ctx.want(len(roles_seen) > 0, f"the walk checks at least one popup leaf ({len(roles_seen)})")
    ctx.want(not not_popup, f"every popup leaf reaches a screen reader as a popup control "
                            f"({sorted(POPUP_ROLES)}); {len(not_popup)} do not: {not_popup!r}")
    ctx.want(images > 0, f"the walk reads at least one image inside a leaf ({images})")
    ctx.want(not free, f"no leaf holds an unnamed image a screen reader stops on; "
                       f"{len(free)} do: {free!r}")


TREE_ROWS = '[id^="lp_row_"]'
TREE_SQUARES = '[id^="lp_row_"] > :last-child'
# Row 338: each row's thumbnail, by the box render_tree_view draws it in (no id:
# the anti-vacuity arm counts one per row, so a selector that misses reds).
TREE_THUMBS = '[id^="lp_row_"] > div[style*="width:24px;height:24px"]'
LEAF_NAME_KINDS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..",
                               "workspace", "tests", "leaf_name_kinds.yaml")
WORKSPACE_JSON = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..",
                              "workspace", "workspace.json")


def _fault_unnamed_tree_row(p: GuiProbe):
    """Strip what `render_tree_view`'s row-316 wiring adds (`role`,
    `aria-label`) from every Layers row and its select square."""
    p.cdp.evaluate(
        "(()=>{for(const sel of " + json.dumps([TREE_ROWS, TREE_SQUARES]) + "){"
        "for(const e of document.querySelectorAll(sel)){"
        "e.removeAttribute('role');e.removeAttribute('aria-label');}}return true;})()")


def _spec_node(node, want: str):
    """The first spec node (depth first) whose `id` is `want`."""
    if isinstance(node, dict):
        if node.get("id") == want:
            return node
        return next((r for r in map(lambda v: _spec_node(v, want), node.values()) if r), None)
    if isinstance(node, list):
        return next((r for r in map(lambda v: _spec_node(v, want), node) if r), None)
    return None


@check("search_icon_decorative",
       "the Layers search magnifier is drawn, and reaches a screen reader as "
       "nothing: no control, no name (row 323)")
def search_icon_decorative(ctx: Ctx):
    """`lp_search_bar`'s first child is the magnifier beside the search field.
    It has no action, so it is a DECORATION (a plain `icon`, like the
    Character panel's field icons), and a screen reader must not meet it: no
    role that is a control, and no name. Before row 323 it was an
    `icon_button` with `bind.disabled: "true"`, so every screen reader
    announced a disabled "Search" button that did nothing. The glyph must
    still be drawn: an SVG of at least 10 px a side inside the bar."""
    p = ctx.p
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        bar = _spec_node(json.load(f), "lp_search_bar")
    first = ((bar or {}).get("children") or [{}])[0]
    ctx.note(f"spec: lp_search_bar's first child is {first.get('type')!r} {first.get('name') or first.get('icon')!r}")
    if not p.exists("css:#lp_search_bar"):
        p.click("layers_panel_content_tab")
        time.sleep(0.5)
    ctx.want(p.exists("css:#lp_search_bar > *"), "the Layers search bar is drawn")
    ctx.shot("layers_search_bar", "css:#lp_search_bar")
    glyph = p.cdp.evaluate(
        "(()=>{const e=document.querySelector('#lp_search_bar > *');"
        "const s=e&&e.querySelector('svg');if(!s)return null;"
        "const r=s.getBoundingClientRect();return [r.width,r.height];})()")
    ctx.note(f"magnifier svg: {glyph!r}")
    ctx.want(bool(glyph) and min(glyph) >= 10,
             f"the magnifier glyph is drawn, at least 10 px a side ({glyph!r})")
    ctx.inject("announced_magnifier")
    ax = _ax_of(p, "#lp_search_bar > :first-child")
    ctx.note(f"magnifier AX: {ax!r}")
    controls = {"button", "checkbox", "combobox", "link", "menuitem", "radio",
                "slider", "spinbutton", "switch", "tab", "textbox"}
    node = ax[0] if ax else {}
    ctx.want(bool(ax) and (node.get("ignored") or (node.get("role") not in controls and not node.get("name"))),
             f"the magnifier reaches a screen reader as nothing: no control role and no name ({node!r})")
    # Row 331: a plain `icon` is decoration (leaf_name_kinds.yaml), so it is not
    # an element at all: hidden, with its glyph. An unnamed `generic` or an
    # unnamed image is still a stop for a screen reader walking the page.
    ctx.inject("exposed_decoration")
    ax = _ax_of(p, "#lp_search_bar > :first-child")
    glyph_ax = _ax_of(p, "#lp_search_bar > :first-child svg")
    ctx.note(f"magnifier AX: {ax!r}; its svg: {glyph_ax!r}")
    ctx.want(bool(ax) and bool(glyph_ax) and all(n.get("ignored") for n in ax + glyph_ax),
             f"the magnifier is hidden from a screen reader, element and glyph (row 331) ({ax + glyph_ax!r})")


@check("tree_rows_named",
       "each native Layers row and its select square reach a screen reader as "
       "a NAMED GROUP, in the spec's words (row 316)")
def tree_rows_named(ctx: Ctx):
    """The web's Layers tree is native: it draws rows from the document, and
    names them from the spec's templates (`lp_tree`'s `do.summary`,
    `lp_select`'s summary). The expectations are derived: a row's name from
    the text it SHOWS (`<Line>` for an unnamed element shows its type in
    brackets; the name carries none), the square's from the spec's own
    `lp_select` template with that name in it. A Line is drawn first, so the
    tree holds both a named row (the layer) and an unnamed one."""
    p = ctx.p
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        sel = _spec_node(json.load(f), "lp_select")
    tmpl = (sel or {}).get("summary", "")
    ctx.want(tmpl.count("{{") == 1 and "{{node.name_or_type}}" in tmpl,
             f"the spec's lp_select summary names the row once ({tmpl!r})")
    p.click("btn_line")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    p.click("btn_selection")
    if not p.exists("css:" + TREE_ROWS):
        p.click("layers_panel_content_tab")
        time.sleep(0.5)
    shown = p.cdp.evaluate(
        "[...document.querySelectorAll(" + json.dumps(TREE_ROWS) + ")].map(r=>r.textContent.trim())")
    ctx.note(f"rows shown: {shown!r}")
    unnamed = [t for t in shown if t.startswith("<") and t.endswith(">")]
    ctx.want(len(shown) >= 2 and unnamed and len(unnamed) < len(shown),
             f"the tree shows a named row and an unnamed one ({shown!r})")
    want_rows = [t[1:-1] if t in unnamed else t for t in shown]
    want_squares = [tmpl.replace("{{node.name_or_type}}", n) for n in want_rows]
    ctx.inject("unnamed_tree_row")

    rows = _ax_of(p, TREE_ROWS)
    squares = _ax_of(p, TREE_SQUARES)
    ctx.note(f"rows: {[(r['role'], r['name']) for r in rows]}")
    ctx.note(f"squares: {[(s['role'], s['name']) for s in squares]}")
    for what, nodes in (("Layers row", rows), ("select square", squares)):
        bad = [n for n in nodes if n["role"] != "group" or n["ignored"] or not n["name"]]
        ctx.want(len(nodes) == len(shown) and not bad,
                 f"every {what} is a NAMED GROUP to a screen reader ({len(nodes)} read, "
                 f"{len(shown)} shown; {len(bad)} not: {bad[:3]!r})")
    ctx.want([r["name"] for r in rows] == want_rows,
             f"each row is named by what it shows, without brackets ({want_rows!r})")
    ctx.want([s["name"] for s in squares] == want_squares,
             f"each square is named by the spec's lp_select template ({want_squares!r})")


@check("tree_row_buttons_named",
       "each native Layers row's eye, lock and twirl reach a screen reader as a "
       "button named in the spec's words, icon hidden (row 343)")
def tree_row_buttons_named(ctx: Ctx):
    """The web's Layers tree is native; each row draws an eye, a lock and (on a
    container) a twirl. The spec makes all three `icon_button`s (`lp_eye`,
    `lp_lock`, `lp_twirl`), and their names are the spec's summaries, read
    here, never pinned. The three are found by POSITION in the row (its first
    three `div`s; a twirl holds an svg, a leaf's gap does not), not by the
    attributes under test. A Line is drawn first, so the tree holds a layer (a
    container, with a twirl) and a leaf."""
    p = ctx.p
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        ws = json.load(f)
    want = {k: (_spec_node(ws, f"lp_{k}") or {}).get("summary") for k in ("eye", "lock", "twirl")}
    ctx.want(all(isinstance(v, str) and v for v in want.values()), f"the spec names all three ({want!r})")
    p.click("btn_line")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    p.click("btn_selection")
    if not p.exists("css:" + TREE_ROWS):
        p.click("layers_panel_content_tab")
        time.sleep(0.5)
    tagged = p.cdp.evaluate(
        "(()=>{const out={rows:0,eye:0,lock:0,twirl:0};for(const r of document.querySelectorAll(" + json.dumps(TREE_ROWS) + ")){"
        "out.rows++;const d=[...r.children].filter(e=>e.tagName==='DIV');"
        "if(d[0]){d[0].setAttribute('data-rb343','eye');out.eye++;}if(d[1]){d[1].setAttribute('data-rb343','lock');out.lock++;}"
        "if(d[2]&&d[2].querySelector('svg')){d[2].setAttribute('data-rb343','twirl');out.twirl++;}}return out;})()") or {}
    ctx.note(f"tagged by position: {tagged!r}")
    ctx.want(tagged.get("rows", 0) >= 2 and tagged.get("eye") == tagged.get("rows") == tagged.get("lock")
             and tagged.get("twirl", 0) >= 1,
             f"one eye and one lock per row, and a twirl on the layer ({tagged!r})")
    ctx.inject("unnamed_row_buttons")
    for kind in ("eye", "lock", "twirl"):
        nodes = _ax_of(p, f'[data-rb343="{kind}"]')
        icons = _ax_of(p, f'[data-rb343="{kind}"] svg')
        bad = [n for n in nodes if n["role"] != "button" or n["ignored"] or n["name"] != want[kind]]
        ctx.note(f"{kind}: {[(n['role'], n['name']) for n in nodes]}; icons ignored: {[n['ignored'] for n in icons]}")
        ctx.want(nodes and not bad, f"every row's {kind} is a named button, \"{want[kind]}\" ({len(bad)} of {len(nodes)} not: {bad[:2]!r})")
        ctx.want(icons and all(n["ignored"] for n in icons), f"every {kind} icon is hidden ({icons[:2]!r})")


@check("tree_thumbnails_hidden",
       "each native Layers row's thumbnail is drawn and reaches a screen reader "
       "as nothing, as the spec's lp_preview says (row 338)")
def tree_thumbnails_hidden(ctx: Ctx):
    """The web's Layers tree is native, and each row draws a thumbnail of its
    element beside the name text that names the row. The spec's `lp_preview`
    is that thumbnail; its kind is a DECORATION kind in the leaf-name fixture
    (read here, never pinned), so the box and the picture inside it are hidden
    from a screen reader. A Line is drawn first, so the tree holds two rows."""
    import yaml  # the .venv carries PyYAML; a host without it reds by name
    p = ctx.p
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        prev = _spec_node(json.load(f), "lp_preview") or {}
    with open(LEAF_NAME_KINDS, encoding="utf-8") as f:
        deco = sorted(r["kind"] for r in yaml.safe_load(f)["kinds"] if r.get("decoration"))
    ctx.want(prev.get("type") in deco and not prev.get("summary"),
             f"the spec's lp_preview is of a decoration kind {deco!r} and carries no summary ({prev!r})")
    p.click("btn_line")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    p.click("btn_selection")
    if not p.exists("css:" + TREE_ROWS):
        p.click("layers_panel_content_tab")
        time.sleep(0.5)
    rows = p.cdp.evaluate("document.querySelectorAll(" + json.dumps(TREE_ROWS) + ").length")
    ctx.inject("exposed_thumbnail")
    boxes = _ax_of(p, TREE_THUMBS)
    pics = _ax_of(p, TREE_THUMBS + " svg")
    ctx.note(f"{rows} rows; thumbnails: {boxes!r}; their pictures: {pics!r}")
    ctx.want(isinstance(rows, int) and rows >= 2 and len(boxes) == rows,
             f"one thumbnail per Layers row ({len(boxes)} read, {rows} rows)")
    ctx.want(len(pics) == rows, f"each thumbnail draws its picture ({len(pics)} svg, {rows} rows)")
    shown = [n for n in boxes + pics if not n["ignored"]]
    ctx.want(not shown,
             f"every thumbnail is hidden from a screen reader, element and picture (row 338) "
             f"({len(shown)} reach it: {shown[:3]!r})")


# The web's `role=button` divs that are not native buttons (row 347), each
# found by POSITION, never by the attributes under test: the layer row's first
# three divs (eye, lock, twirl, as `tree_row_buttons_named` reads them) and the
# Layers filter's first child (its opener, row 344).
_KB347_FIND = (
    "const kb347=k=>{if(k==='opener')return document.querySelector('#lp_filter_button > div');"
    "const r=document.querySelector(" + json.dumps(TREE_ROWS) + ");if(!r)return null;"
    "const d=[...r.children].filter(e=>e.tagName==='DIV');"
    "return {eye:d[0],lock:d[1],twirl:d[2]}[k]||null;};")


@check("tree_buttons_keyboard",
       "each native Layers row's eye, lock and twirl, and the Layers filter's "
       "opener, takes keyboard focus by Tab and activates on Enter and on "
       "Space, which stays the button's (row 347)")
def tree_buttons_keyboard(ctx: Ctx):
    """Rows 343 and 344 made four divs named buttons to a screen reader; a
    keyboard user must be able to reach and press them too.

    For each, on the layer row (a container, so it has a twirl):
      * FOCUS: `el.focus()` must land, and Shift+Tab then Tab must come back
        to it, which only holds for an element in the sequential Tab order (a
        `tabindex=-1` element takes `focus()` and is skipped by Tab);
      * ENTER, then SPACE, each a trusted key: each must change the button's
        own markup (the eye cycles three states and the twirl or the opener
        flips, so a press is read as a CHANGE, never a round trip), and each
        must arrive exactly ONCE (a focusable div nobody consumes makes Chrome
        re-queue the key thousands of times; see gui_probe.KEY_TEXT);
      * SPACE STAYS THE BUTTON'S: the active tool is still Selection after it.
        The app's own Space arm (the Hand tool's spacebar pass-through) must
        not also take a Space the button handled.

    Focus is re-placed with `el.focus()` before Space, because a press may
    re-render the row; what Tab reaches is pinned separately, before any press.
    """
    p = ctx.p
    p.click("btn_line")
    p.drag([(LINE_X0, LINE_Y), (LINE_X1, LINE_Y), (LINE_X1, LINE_Y)])
    p.click("btn_selection")
    if not p.exists("css:" + TREE_ROWS):
        p.click("layers_panel_content_tab")
        time.sleep(0.5)
    kinds = ("eye", "lock", "twirl", "opener")
    found = p.cdp.evaluate(
        "(()=>{" + _KB347_FIND + "const out={};for(const k of " + json.dumps(list(kinds)) + "){"
        "const e=kb347(k);out[k]=!!e;if(e)e.setAttribute('data-kb347',k);}"
        "out.twirl_svg=!!(kb347('twirl')&&kb347('twirl').querySelector('svg'));return out;})()") or {}
    ctx.note(f"found by position: {found!r}")
    ctx.want(all(found.get(k) for k in kinds) and found.get("twirl_svg"),
             f"the layer row draws an eye, a lock and a twirl, and the filter an opener ({found!r})")
    ctx.inject("untabbable_buttons")
    p.cdp.evaluate(
        "(()=>{window.__kb347={};document.addEventListener('keydown',e=>{"
        "window.__kb347[e.key]=(window.__kb347[e.key]||0)+1;},true);return true;})()")
    sig = "(()=>{" + _KB347_FIND + "const e=kb347(%s);return e?e.outerHTML:null;})()"
    focus = ("(()=>{" + _KB347_FIND + "const e=kb347(%s);if(!e)return null;e.focus();"
             "return [document.activeElement===e,e.tabIndex];})()")
    is_focused = "(()=>{" + _KB347_FIND + "return document.activeElement===kb347(%s);})()"
    for kind in kinds:
        k = json.dumps(kind)
        got = p.cdp.evaluate(focus % k) or [False, None]
        ctx.want(got[0], f"the {kind} takes keyboard focus (tabIndex={got[1]})")
        p.key("Tab", mods=SHIFT)
        p.key("Tab")
        ctx.want(p.cdp.evaluate(is_focused % k) is True,
                 f"the {kind} is reached by Tab from the element before it (tabIndex={got[1]})")
        for key, code, text in (("Enter", "Enter", None), (" ", "Space", " ")):
            p.cdp.evaluate(focus % k)
            before = p.cdp.evaluate(sig % k)
            p.cdp.evaluate("(()=>{window.__kb347={};return true;})()")
            p.key(key, code, text=text)
            time.sleep(0.4)
            after = p.cdp.evaluate(sig % k)
            seen = (p.cdp.evaluate("window.__kb347") or {}).get(key)
            name = "Space" if key == " " else key
            ctx.note(f"{kind} {name}: {seen} keydown(s); markup {'changed' if after != before else 'UNCHANGED'}")
            ctx.want(seen == 1, f"one {name} reached the page on the {kind} ({seen} keydowns)")
            ctx.want(after is not None and after != before,
                     f"{name} on the focused {kind} activates it (its markup changed)")
            tool = p.cdp.evaluate("(()=>{const b=document.getElementById('btn_selection');"
                                  "return b?b.getAttribute('data-checked'):null;})()")
            ctx.want(tool == "true",
                     f"{name} on the focused {kind} stays the button's: Selection is still the tool ({tool!r})")
    ctx.shot("tree_buttons_keyboard")


@check("toolbar_buttons_keyboard",
       "each toolbar tool button, focused, selects its tool on Enter and on "
       "Space; Space stays the button's (row 352)")
def toolbar_buttons_keyboard(ctx: Ctx):
    """A focused toolbar tool button is pressed by Enter AND by Space, the two
    keys a button takes. Measured on main 89c442fa/c01e41a9: Enter selected the
    tool and Space did not. The button clicked itself, and the same Space bubbled
    on to the app's keydown, whose Space arm (the Hand tool's spacebar
    pass-through) saved the old tool as `prior` and restored it on keyup.

    Every `btn_` icon button but Selection, each from Selection active: focus it,
    press the key once (trusted), and read which `btn_` button is checked. Exactly
    one keydown must arrive per press.
    """
    p = ctx.p
    tools = p.cdp.evaluate("(()=>[...document.querySelectorAll('.jas-icon-button')]"
                           ".map(b=>b.id).filter(i=>i.startsWith('btn_')))()") or []
    ctx.note(f"toolbar tool buttons: {tools!r}")
    picks = [t for t in tools if t != "btn_selection" and t != "btn_hand_slot"]
    ctx.want(len(picks) >= 5, f"the toolbar draws its tool buttons ({len(picks)} besides Selection and Hand)")

    def active():
        return [i for i in (p.cdp.evaluate(
            "(()=>[...document.querySelectorAll('.jas-icon-button')]"
            ".filter(b=>b.getAttribute('data-checked')==='true').map(b=>b.id))()") or []) if i.startswith("btn_")]

    p.cdp.evaluate("(()=>{window.__tb352={};document.addEventListener('keydown',e=>{"
                   "window.__tb352[e.key]=(window.__tb352[e.key]||0)+1;},true);return true;})()")
    ctx.inject("space_swallowed")
    for target in picks:
        for key, code, text in (("Enter", "Enter", None), (" ", "Space", " ")):
            name = "Space" if key == " " else key
            p.click("btn_selection")
            time.sleep(0.3)
            ctx.want(active() == ["btn_selection"], f"Selection is active before {name} on {target} ({active()!r})")
            focused = p.cdp.evaluate("(()=>{const b=document.getElementById(%s);if(!b)return false;b.focus();"
                                     "return document.activeElement===b;})()" % json.dumps(target))
            ctx.want(focused, f"{target} takes focus")
            p.cdp.evaluate("(()=>{window.__tb352={};return true;})()")
            p.key(key, code, text=text)
            time.sleep(0.6)
            seen = (p.cdp.evaluate("window.__tb352") or {}).get(key)
            after = active()
            ctx.note(f"{target} {name}: {seen} keydown(s); active {after!r}")
            # The user-visible fact first, so a red names the behaviour; the
            # count is evidence (it bounds the KEY_TEXT re-queue storm).
            ctx.want(after == [target],
                     f"{name} on the focused {target} selects its tool (active {after!r})")
            ctx.want(seen == 1, f"one {name} reached the page on {target} ({seen})")


DOCK_TAB_SUFFIX = "_panel_content_tab"


def _spec_dock_tabs(ws: dict) -> list[str]:
    """The dock tab ids the spec's main dock (`dock_main`) gives, one per panel
    of each group: `<panel>_panel_content_tab`, the id both apps derive."""
    node = _spec_node(ws, "dock_main") or {}
    return [f"{p}{DOCK_TAB_SUFFIX}" for g in node.get("groups") or [] for p in g.get("panels") or []]


@check("dock_tabs_keyboard",
       "every dock panel tab takes keyboard focus by Tab, is a button named by "
       "its panel's label, and shows its panel on Enter and on Space, which "
       "stays the tab's (row 358)")
def dock_tabs_keyboard(ctx: Ctx):
    """layout.yaml's dock_view: each panel tab is a button to the keyboard as
    well as to the pointer. Measured on main 0b97cdf8 by code read: the tab is
    a draggable div with an onclick and no tabindex and no role.

    The population is the page's own (every id ending `_panel_content_tab`),
    and the spec's main dock must be inside it, so a page that drew no tabs, or
    other tabs, cannot pass. For each tab:
      * FOCUS: `el.focus()` lands, and Shift+Tab then Tab comes back to it (a
        `tabindex=-1` element takes `focus()` and is skipped by Tab);
      * NAME: Chrome's computed role is `button` and its name is the label the
        tab draws (its first span), without the close mark.
    Then for each group, each tab X other than the one active at the start (O),
    four trusted presses: Enter on X, Space on O, Space on X, Enter on O. Each
    must show the pressed tab's panel (its body, the element whose id is the
    content id, is drawn) and hide the other's, arrive exactly once, and leave
    Selection the tool (Space is the tab's, not the Hand tool's).
    """
    p = ctx.p
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        spec_tabs = _spec_dock_tabs(json.load(f))
    ctx.want(len(spec_tabs) >= 2, f"the spec's main dock gives tabs ({spec_tabs!r})")
    p.click("btn_selection")
    time.sleep(0.3)
    groups = p.cdp.evaluate(
        "(()=>{const sfx=" + json.dumps(DOCK_TAB_SUFFIX) + ";const bars=new Map();"
        "for(const e of document.querySelectorAll('[id$=\"'+sfx+'\"]')){"
        "e.setAttribute('data-kb358','1');const b=e.parentElement;"
        "if(!bars.has(b))bars.set(b,[]);bars.get(b).push(e.id);}"
        "return [...bars.values()];})()") or []
    page_tabs = [t for g in groups for t in g]
    ctx.note(f"dock tabs by tab bar: {groups!r}")
    missing = [t for t in spec_tabs if t not in page_tabs]
    ctx.want(not missing and len(set(page_tabs)) == len(page_tabs),
             f"the page draws each of the spec's {len(spec_tabs)} main-dock tabs once ({missing!r} missing)")
    ctx.inject("untabbable_dock_tabs")
    p.cdp.evaluate("(()=>{window.__kb358={};document.addEventListener('keydown',e=>{"
                   "window.__kb358[e.key]=(window.__kb358[e.key]||0)+1;},true);return true;})()")
    focus = ("(()=>{const e=document.getElementById(%s);if(!e)return null;e.focus();"
             "return [document.activeElement===e,e.tabIndex];})()")
    is_focused = "(()=>document.activeElement===document.getElementById(%s))()"
    for tab in page_tabs:
        t = json.dumps(tab)
        got = p.cdp.evaluate(focus % t) or [False, None]
        ctx.want(got[0], f"the dock tab {tab} takes keyboard focus (tabIndex={got[1]})")
        p.key("Tab", mods=SHIFT)
        p.key("Tab")
        ctx.want(p.cdp.evaluate(is_focused % t) is True,
                 f"the dock tab {tab} is reached by Tab from the element before it")
        label = p.cdp.evaluate("(()=>{const s=document.querySelector('#'+CSS.escape(%s)+' > span');"
                               "return s?s.textContent:null;})()" % t)
        ax = _ax_of(p, "#" + tab)
        ctx.note(f"{tab}: label {label!r}, computed {ax!r}")
        ctx.want(bool(label) and len(ax) == 1 and ax[0]["role"] == "button" and not ax[0]["ignored"]
                 and ax[0]["name"] == label,
                 f"the dock tab {tab} is a button named {label!r} ({ax!r})")

    def shown(tab):
        body = tab[: -len("_tab")]
        return p.cdp.evaluate("(()=>!!document.getElementById(%s))()" % json.dumps(body))

    def press(tab, key, code, text, other):
        name = "Space" if key == " " else key
        p.cdp.evaluate(focus % json.dumps(tab))
        p.cdp.evaluate("(()=>{window.__kb358={};return true;})()")
        p.key(key, code, text=text)
        time.sleep(0.5)
        seen = (p.cdp.evaluate("window.__kb358") or {}).get(key)
        now, was = shown(tab), shown(other)
        ctx.note(f"{tab} {name}: {seen} keydown(s); its panel {'shown' if now else 'NOT shown'}, {other} {'shown' if was else 'hidden'}")
        ctx.want(now and not was, f"{name} on the focused dock tab {tab} shows its panel and hides {other}'s")
        ctx.want(seen == 1, f"one {name} reached the page on the dock tab {tab} ({seen} keydowns)")
        tool = p.cdp.evaluate("(()=>{const b=document.getElementById('btn_selection');"
                              "return b?b.getAttribute('data-checked'):null;})()")
        ctx.want(tool == "true", f"{name} on the dock tab {tab} stays the tab's: Selection is still the tool ({tool!r})")

    pressed = 0
    for group in groups:
        start = [t for t in group if shown(t)]
        ctx.want(len(start) == 1, f"one panel of the group {group!r} is shown at the start ({start!r})")
        orig = start[0]
        for x in (t for t in group if t != orig):
            press(x, "Enter", "Enter", None, orig)
            press(orig, " ", "Space", " ", x)
            press(x, " ", "Space", " ", orig)
            press(orig, "Enter", "Enter", None, x)
            pressed += 4
    ctx.want(pressed >= 4, f"at least one group has two tabs to press between ({pressed} presses)")
    ctx.shot("dock_tabs_keyboard")


# ---------------------------------------------------------------------------
# KEYCLEAN (2026-07-25): a focused native button keeps its Enter activation
# ---------------------------------------------------------------------------

def _fault_enter_default_stolen(p: GuiProbe):
    """Re-inject the over-broad Enter suppression this check exists to forbid.

    KEYCLEAN's first cut called preventDefault for Enter/Escape from the root
    keydown handler whenever a TEXT FIELD did not hold focus — and a focused
    <button> is not a text field, so Enter's NATIVE activation died with it
    (measured: Document Setup's OK button reported defaultPrevented=true and
    fired no click, and the dialog stayed open). A capturing document-level
    keydown listener that prevents Enter regardless of what holds focus is that
    same claim at the same layer — Dioxus delegates the app's keydown from the
    document root — so the check must go red on it.
    """
    p.cdp.evaluate(
        "(()=>{document.addEventListener('keydown',e=>{"
        "if(e.key==='Enter')e.preventDefault();},true);return true;})()")


@check("button_enter_activates",
       "a focused native button still activates on Enter (its default action "
       "is left to it)")
def button_enter_activates(ctx: Ctx):
    """KEYCLEAN (2026-07-25): the app may claim a key's DEFAULT ACTION only
    where the focused element has no default action of its own.

    Enter on a focused <button> is a browser-native activation — it is how the
    keyboard clicks a dialog's OK, a dialog's close X, the pane Restore button. A
    root keydown handler that calls preventDefault for Enter on the strength of
    "no text field is focused" takes that away from every button in the app
    subtree, and the only visible symptom is the one a user reports: the dialog
    will not close from the keyboard.

    Asserts the END-TO-END user-visible fact (the dialog commits and closes),
    not the mechanism, so it catches the loss whichever layer causes it — a
    root suppression, a swallowed keypress, a handler that stops propagation.
    The `defaultPrevented` reading below is evidence, asserted after the
    behavior so a red always names the behavior first.

    Coverage note: focus is placed with `el.focus()` rather than by walking Tab
    into the modal. Tab order inside a freshly opened dialog is its own check
    (`dialog_tab_round`); what this check pins is what happens to Enter ONCE a
    native button holds focus.
    """
    p = ctx.p

    # File ▸ Document Setup — a modal with a real <button> footer. Menu titles
    # and items render as TEXT (the menu bar emits no per-item DOM id), so both
    # are text-addressed; the mnemonic markers are stripped by the renderer, so
    # "Document Set&up..." reads as "Document Setup...".
    _click_by_text(p, "css:.jas-menu-title", "File")
    time.sleep(0.3)
    ctx.want(_click_by_text(p, "css:.jas-menu-item", "Document Setup"),
             "File ▸ Document Setup is present in the File menu")
    time.sleep(0.4)
    # The dialog's own fields carry spec ids; the footer buttons do not, so the
    # dialog's OPEN/CLOSED state is read from a field and OK is found by text.
    ctx.want(p.exists("ds_bleed_top"),
             "the Document Setup dialog is open (its Bleed Top field is live)")

    focused = p.cdp.evaluate(
        "(()=>{const b=[...document.querySelectorAll('button')]"
        ".find(e=>(e.textContent||'').trim()==='OK');if(!b)return null;"
        "b.focus();const a=document.activeElement;"
        "return [a.tagName,(a.textContent||'').trim(),a.id||''];})()")
    ctx.want(focused is not None, "the dialog renders an OK <button>")
    ctx.note(f"focused element: <{focused[0]}> text={focused[1]!r} "
             f"id={focused[2]!r}")
    ctx.want(focused[0] == "BUTTON" and focused[1] == "OK",
             "the dialog's OK <button> holds DOM focus")

    # Evidence instrument: a passive bubble-phase listener, so it reads
    # defaultPrevented AFTER the app's own handler has had the event. It also
    # counts the keydowns, which pins the KEY_TEXT storm class (a textless
    # Enter re-queued thousands of trusted keydowns) at the same time.
    p.cdp.evaluate(
        "(()=>{window.__jasEnter={n:0,prevented:null,trusted:null};"
        "document.addEventListener('keydown',e=>{if(e.key!=='Enter')return;"
        "window.__jasEnter.n++;if(window.__jasEnter.prevented===null){"
        "window.__jasEnter.prevented=e.defaultPrevented;"
        "window.__jasEnter.trusted=e.isTrusted;}});return true;})()")

    ctx.inject("enter_default_stolen")
    p.key("Enter")                      # trusted, and carrying its "\r" text
    time.sleep(0.5)
    ev = p.cdp.evaluate("window.__jasEnter") or {}
    ctx.note(f"Enter: {ev.get('n')} keydown(s) trusted={ev.get('trusted')} "
             f"defaultPrevented={ev.get('prevented')}")
    still_open = p.exists("ds_bleed_top")
    ctx.note(f"dialog after Enter: {'STILL OPEN' if still_open else 'closed'}")
    ctx.shot("button_enter_activates")

    ctx.want(ev.get("n") == 1 and ev.get("trusted") is True,
             f"exactly one TRUSTED Enter reached the page "
             f"({ev.get('n')} keydown(s) seen; thousands would mean the "
             f"KEY_TEXT re-queue storm would show here as key='Unidentified' — this\n"
             f"             counter watches key=='Enter' only, so it bounds THIS key, not\n"
             f"             that class; the activation assertion is what reds on a storm)")
    ctx.want(not still_open,
             "the focused OK button ACTIVATED on Enter — the dialog committed "
             "and closed; a handler that claims Enter's default action while a "
             "<button> has focus kills native activation and the dialog stays "
             "open with no click ever firing")
    ctx.want(ev.get("prevented") is False,
             f"Enter's default action was left to the element that owns it "
             f"(defaultPrevented={ev.get('prevented')})")

    # The OTHER half of the same law, so this check also pins the suppression
    # itself rather than only its limit: on the app's OWN surface — the root
    # wrapper, where focus lands from a canvas click — nothing else owns Enter,
    # and the app does claim it. Asserted last so a red always reports the
    # user-visible loss (above) before the mechanism.
    p.focus_app()
    surface = p.cdp.evaluate(
        "(()=>{window.__jasEnter={n:0,prevented:null,trusted:null};"
        "const a=document.activeElement;return [a.tagName,a.id||''];})()")
    ctx.note(f"app surface focused: <{surface[0]}> id={surface[1]!r}")
    ctx.want(surface[1] == "jas-app-root",
             "the root keyboard wrapper holds focus (its id is the surface "
             "the app matches on)")
    p.key("Enter")
    time.sleep(0.3)
    ev2 = p.cdp.evaluate("window.__jasEnter") or {}
    ctx.note(f"Enter on the app surface: defaultPrevented={ev2.get('prevented')}")
    ctx.want(ev2.get("prevented") is True,
             "with the app's own surface focused the app DOES claim Enter's "
             "default (nothing else owns it there) — the suppression is gated, "
             "not removed")


@check("enter_leaves_the_box",
       "Enter in a panel's box enters the word and gives the keys back to the "
       "drawing")
def enter_leaves_the_box(ctx: Ctx):
    """WIDGET_EVENTS.md, "Using them on the page". The Color panel's hex box kept
    the keys: the next tool's letter was typed into it, and the words typed after
    a click on the drawing ran as commands.
    """
    p = ctx.p
    p.key("m")
    p.drag([(200, 200), (260, 240), (320, 280)])
    for word, entered in (("12ab34", "12ab34"), ("56cd78", "56cd78"), ("zz", "56cd78")):
        p.click("cp_hex")
        p.cdp.evaluate("document.getElementById('cp_hex').select()")
        for ch in word:
            p.key(ch)
        p.key("Enter")
        time.sleep(0.3)
        p.key("l")
        time.sleep(0.2)
        at, shown = p.cdp.evaluate(
            "[document.activeElement.id, document.getElementById('cp_hex').value]")
        ctx.note(f"{word} + Enter + l: focus={at!r} box={shown!r}")
        ctx.want(at == "jas-app-root", f"after {word} and Enter the app has the keys")
        ctx.want(shown == entered, f"the box shows {entered}, and not the tool's letter")


@check("a_list_and_a_slider_give_the_keys_back",
       "a list or a slider of a panel, used with the mouse, lets go of the "
       "keys; used by keys it keeps them")
def a_list_and_a_slider_give_the_keys_back(ctx: Ctx):
    """WIDGET_EVENTS.md, "Using them on the page". The keys stayed in the list: the
    next tool's letter was dead, or chose another font.
    """
    p = ctx.p
    for box, pick in (("ch_font_family", "e.selectedIndex = 1;"), ("cp_s", "e.value = 40;")):
        for modality, want in (("mouse", "BODY"), ("keyboard", box)):
            at = p.cdp.evaluate(
                f"(() => {{ const e = document.getElementById('{box}'); e.focus(); {pick}"
                f" document.documentElement.setAttribute('data-input-modality', '{modality}');"
                " e.dispatchEvent(new Event('change', {bubbles: true}));"
                " const a = document.activeElement; return a.id || a.tagName; })()")
            ctx.want(at == want, f"{box} used by {modality}: the keys are with {at}, wanted {want}")
            time.sleep(0.2)


@check("cold_start_tab",
       "a Tab pressed at a cold start (focus on the page body) is never kept "
       "with nothing done: its default runs and focus walks into the app "
       "(row 370)")
def cold_start_tab(ctx: Ctx):
    """Row 370 (from flask §1146). keyboard.rs's `Key::Tab` arm prevents the
    browser's Tab and runs `focus_next_panel` only while focus is on BODY or
    HTML, and that sets `focused_panel`, which no view draws. #1241's contract
    is that the app never keeps a Tab it does nothing with. This reads what a
    cold-start Tab does in the live app.

    MEASURED ON MAIN cb49c84f (12-01): green. As loaded, the app root
    (`jas-app-root`) holds focus; a Tab walks to `btn_selection`. With focus
    taken to BODY, a Tab is not prevented and walks to `btn_selection` too. The
    arm never fired: the key handler is on the app root, which a BODY-focused
    keydown never passes through, and with the root focused
    `focus_on_widget()` reads the DIV as a widget. So the arm went (row 370's
    fork: "the browser walks").

    TWO COLD STARTS. First the page AS LOADED: one Tab must walk focus on.
    Then focus taken away (`document.activeElement.blur()`), so it is on BODY;
    the control asserts it. A WINDOW BUBBLE listener, which runs after every handler on the
    event's path, records each Tab keydown's `defaultPrevented`. One trusted
    Tab (`Input.dispatchKeyEvent`). Then the keydown arrived exactly once (else
    nothing was measured), its default was NOT prevented, and focus left BODY
    for an element of the page: the browser walked.

    The fault `cold_tab_swallowed` plants the observable the arm would give if
    a BODY-focused press reached it: a capturing listener that prevents Tab
    while focus is on BODY or HTML.
    """
    p = ctx.p
    where = "(()=>{const a=document.activeElement;return a?[a.tagName,a.id||'',a.tabIndex]:null;})()"
    loaded = p.cdp.evaluate(where)
    ctx.note(f"as loaded, focus is on {loaded!r}")
    # THE COLD START AS LOADED (measured 12-01: the app root holds focus, not
    # the body). One Tab from there must walk too: its default runs and focus
    # moves to another element.
    p.cdp.evaluate("(()=>{window.__t370=[];window.addEventListener('keydown',e=>{if(e.key==='Tab')"
                   "window.__t370.push(e.defaultPrevented);},false);return true;})()")
    ctx.inject("root_tab_swallowed")
    p.key("Tab")
    time.sleep(0.5)
    seen0 = p.cdp.evaluate("window.__t370") or []
    after0 = p.cdp.evaluate(where) or [None, "", None]
    ctx.note(f"one Tab as loaded: keydown(s) {seen0!r}; focus now on {after0!r}")
    ctx.want(seen0 == [False] and after0[:2] != loaded[:2] and after0[0] not in ("BODY", "HTML", None),
             f"a Tab as loaded walks focus on ({loaded!r} -> {after0!r}, prevented {seen0!r})")
    cold = p.cdp.evaluate(
        "(()=>{if(document.activeElement&&document.activeElement.blur)document.activeElement.blur();"
        "window.__t370=[];return document.activeElement?document.activeElement.tagName:null;})()")
    ctx.want(cold in ("BODY", "HTML"), f"CONTROL: the cold start has focus on the page body ({cold!r})")
    ctx.inject("cold_tab_swallowed")
    p.key("Tab")
    time.sleep(0.5)
    seen = p.cdp.evaluate("window.__t370") or []
    after = p.cdp.evaluate(where) or [None, "", None]
    ctx.note(f"one Tab at a cold start: keydown(s) {seen!r} (defaultPrevented each); focus now on {after!r}")
    ctx.want(len(seen) == 1, f"the Tab keydown arrived exactly once ({seen!r}): otherwise nothing was measured")
    ctx.want(seen == [False] and after[0] not in ("BODY", "HTML", None),
             f"a cold-start Tab is never kept with nothing done: its default ran and focus walked "
             f"into the app (prevented {seen!r}, focus on {after!r})")


@check("dialog_tab_round",
       "Tab and Shift+Tab go round inside an open dialog: every control of it, "
       "and nothing behind it (row 738)")
def dialog_tab_round(ctx: Ctx):
    """Row 738. SCHEMA.md, "Keys While a Dialog Is Open": past a dialog's last
    control comes its first, and with Shift before the first comes the last.

    MEASURED BEFORE THE RULE (12-22): Tab walked from the last control to the
    app's root and on through the toolbar and the panels, and Shift+Tab from a
    dialog just opened went to the panels and never came to the dialog.

    File > Document Setup, whose box has the focus when it opens. Trusted Tabs
    until the first stop comes again, then from the box Shift+Tab the same way.
    The expected number of stops is read from the dialog as it is drawn, not
    typed. The browser tests of `keyboard.rs` hold the rule's edges (a disabled
    control, a group of radio buttons); this holds that the app asks it.
    """
    p = ctx.p
    _click_by_text(p, "css:.jas-menu-title", "File")
    time.sleep(0.3)
    ctx.want(_click_by_text(p, "css:.jas-menu-item", "Document Setup"),
             "File > Document Setup is present in the File menu")
    time.sleep(0.4)
    box = "document.querySelector('[role=dialog]')"
    at = (f"(()=>{{const d={box},a=document.activeElement;if(!window.__t738)window.__t738=[];"
          "let i=window.__t738.indexOf(a);if(i<0)i=window.__t738.push(a)-1;"
          "return [i,!!d&&d.contains(a),a===d,a.id||a.tagName];})()")
    ctx.want(p.cdp.evaluate(at)[2], "CONTROL: the dialog's box has the focus when it opens")
    stops = p.cdp.evaluate(
        f"[...{box}.querySelectorAll('button,input,select,textarea,a[href],[tabindex]')]"
        ".filter(e=>e.tabIndex>=0&&!e.disabled&&e.offsetWidth>0).length")
    ctx.want(stops >= 5, f"CONTROL: the dialog has controls to go round ({stops})")
    ctx.inject("dialog_tab_unheard")
    ways = []
    for mods, name in ((0, "Tab"), (8, "Shift+Tab")):
        p.cdp.evaluate(f"{box}.focus()")
        way = []
        for _ in range(stops + 1):
            p.key("Tab", mods=mods)
            way.append(p.cdp.evaluate(at))
        out = [w[3] for w in way if not w[1]]
        ctx.note(f"{name}: {[w[3] for w in way]}")
        ctx.want(not out, f"{name}: nothing behind the dialog is focused ({out!r})")
        ctx.want(len({w[0] for w in way}) == stops and way[0][0] == way[-1][0],
                 f"{name}: all {stops} controls, and then the first of them again")
        ways.append([w[0] for w in way[:-1]])
    ctx.want(ways[1] == ways[0][::-1], "Shift+Tab goes the same way back")


@check("tab_stops_named",
       "each place where Tab stops in the app, with no dialog open, has a role "
       "and a name of its own for a screen reader (row 747)")
def tab_stops_named(ctx: Ctx):
    """Row 747. A round of trusted Tabs from the app's root, with the Layers
    panel shown, and Chrome's own computed role and name at every stop.

    MEASURED BEFORE THE CURE (12-23, main d68617997): 101 stops, and two of
    them were `generic`, the root and the Layers tree. A box with no role is
    named by ALL its text, so the root "had a name", the whole window's: that
    a stop has a name is no test alone, and the role is asked too. The words
    are the spec's: the root's is `app.name`, the tree's its `summary`.
    """
    p = ctx.p
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        ws = json.load(f)
    want = {"jas-app-root": ws["app"]["name"], "lp_tree": (_spec_node(ws, "lp_tree") or {}).get("summary")}
    if not p.exists("css:#lp_tree"):
        p.click("layers_panel_content_tab")
        time.sleep(0.5)
    ctx.want(p.exists("css:#lp_tree"), "the Layers tree is drawn")
    ctx.inject("generic_tab_stop")
    p.focus_app()
    who = ("(()=>{const a=document.activeElement;if(!window.__t747)window.__t747=[];"
           "let i=window.__t747.indexOf(a);if(i<0)i=window.__t747.push(a)-1;return [i,a.id||a.tagName];})()")
    first = p.cdp.evaluate(who)
    ctx.want(first[1] == "jas-app-root", f"CONTROL: the round begins at the app's root ({first!r})")
    stops, closed = {}, False
    for _ in range(400):
        i, tag = p.cdp.evaluate(who)
        if i in stops:
            closed = i == first[0]
            break
        at = p.cdp.call("Runtime.evaluate", expression="document.activeElement")["result"]["objectId"]
        node = (p.cdp.call("Accessibility.getPartialAXTree", objectId=at, fetchRelatives=False).get("nodes") or [{}])[0]
        stops[i] = (tag, (node.get("role") or {}).get("value", ""), (node.get("name") or {}).get("value", "").strip(),
                    bool(node.get("ignored")))
        p.key("Tab")
    # Past the last stop the browser may give the page itself (BODY) the focus.
    seen = [s for s in stops.values() if s[0] not in ("BODY", "HTML")]
    ctx.note(f"{len(seen)} stops; the first and last: {seen[:1]!r} {seen[-1:]!r}")
    ctx.want(closed, "CONTROL: the round comes back to the root")
    ctx.want(len(seen) >= 50 and set(want) <= {s[0] for s in seen},
             f"CONTROL: a whole round, the root and the tree in it ({len(seen)} stops)")
    bad = [s for s in seen if s[3] or not s[2] or s[1] in ("", "generic", "none")]
    ctx.want(not bad, f"every Tab stop has a role and a name of its own ({len(bad)} of {len(seen)} not: "
                      f"{[(b[0], b[1], b[2][:40]) for b in bad[:4]]!r})")
    got = {s[0]: (s[1], s[2]) for s in seen if s[0] in want}
    ctx.want(got == {k: ("group", v) for k, v in want.items()}, f"the two are groups in the spec's words ({got!r})")


# ---------------------------------------------------------------------------

def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="append", default=None,
                    help="run only this check (repeatable); default = all")
    ap.add_argument("--list", action="store_true", help="list checks and exit")
    ap.add_argument("--serve-port", type=int, default=8097)
    ap.add_argument("--cdp-port", type=int, default=9333)
    ap.add_argument("--headed", action="store_true",
                    help="show the browser window (debugging)")
    ap.add_argument("--shot-dir", default=None,
                    help="write evidence screenshots here")
    ap.add_argument("--regress", choices=sorted(FAULTS), default=None,
                    help="inject a known fault; verdicts INVERT (see module doc)")
    ap.add_argument("--sweep-scope", default=None, metavar="PREFIX",
                    help="behavior_liveness: only widgets whose id starts with "
                         "PREFIX (e.g. stk_), or 'all' for every prefix (a "
                         "triage run — untriaged prefixes report DEADs that "
                         "still need a human). Default: the triaged prefixes.")
    args = ap.parse_args()

    if args.list:
        for name, fn in sorted(CHECKS.items()):
            print(f"{name:26s} {fn.about}")
        return 0

    # A fault mode owns exactly ONE check. `--regress MODE` with no `--check`
    # auto-selects that check; pairing MODE with any other `--check` is a usage
    # error (exit 2), so a non-matching combination can never masquerade as a
    # red. Without `--regress`, `--check` selects normally (default: all).
    if args.regress:
        owner = FAULTS[args.regress].check
        if args.check is None or args.check == [owner]:
            names = [owner]
        else:
            print(f"usage: --regress {args.regress} exercises only its owning "
                  f"check {owner!r}, but --check {args.check} was given. Omit "
                  f"--check to auto-select it, or pass exactly "
                  f"--check {owner}.", file=sys.stderr)
            return 2
    else:
        names = args.check or sorted(CHECKS)

    unknown = [n for n in names if n not in CHECKS]
    if unknown:
        print(f"unknown check(s): {unknown}; try --list", file=sys.stderr)
        return 2
    if args.shot_dir:
        os.makedirs(args.shot_dir, exist_ok=True)

    if args.regress:
        fault = FAULTS[args.regress]
        print(f"FAULT INJECTION {args.regress!r} -> check {fault.check!r}: it "
              f"must fail carrying the marker {fault.marker!r}.\n")

    results = []
    for name in names:
        fn = CHECKS[name]
        print(f"[{name}] {fn.about}", flush=True)
        # A fresh app instance per check: no check may inherit another's
        # document, tool, panel state or injected fault.
        def make_probe(_n=[0]):
            """A pristine app instance on its own DevTools port.

            Distinct ports so a previous instance still shutting down can never
            be attached to by mistake.
            """
            _n[0] += 1
            pr = GuiProbe(serve_port=args.serve_port,
                          cdp_port=args.cdp_port + _n[0],
                          headless=not args.headed, verbose=False)
            pr.launch()
            return pr

        probe = GuiProbe(serve_port=args.serve_port, cdp_port=args.cdp_port,
                         headless=not args.headed)
        ctx = Ctx(probe, args.shot_dir, args.regress, new_probe=make_probe,
                  opts={"sweep_scope": args.sweep_scope})
        try:
            probe.launch()
            fn(ctx)
            failure = None
        except Exception as e:
            # Broad on purpose: a wedged app surfaces as a DevTools socket
            # timeout, not a ProbeFailure, and "the app stopped answering"
            # is a check result, not a harness crash.
            failure = f"{type(e).__name__}: {e}"
        finally:
            probe.shutdown()

        if args.regress:
            marker = FAULTS[args.regress].marker
            if failure is None:
                status = "teeth_missing"
                detail = (" — the check PASSED with the fault injected, so it "
                          "is blind to the defect it claims to catch")
            elif marker in failure:
                status = "teeth_ok"
                detail = f" (failed as intended, carrying {marker!r}: {failure})"
            else:
                # A red for the wrong reason, or the harness itself broke (no
                # Chrome, dev server down, a CDP timeout, a launch failure). A
                # caught fault and a broken host MUST NOT look alike.
                status = "harness_error"
                detail = (f" — teeth UNPROVEN: failed WITHOUT the expected "
                          f"marker {marker!r} (broken host, or a red for the "
                          f"wrong reason): {failure}")
        else:
            status = "pass" if failure is None else "fail"
            detail = "" if failure is None else f": {failure}"
        print(f"  => {TAGS[status]}{detail}\n", flush=True)
        results.append((name, status))

    print("=" * 68)
    for name, status in results:
        print(f"  {TAGS[status]:14s} {name}")
    good = sum(1 for _, s in results if s in ("pass", "teeth_ok"))
    print(f"{good}/{len(results)} ok")

    # Exit codes: 3 (harness error / teeth unproven) dominates 1 (a real
    # failure, or a gate blind to its own fault); 0 only when every selected
    # check is good. A caught fault (0) is never confused with a broken host (3).
    statuses = {s for _, s in results}
    if "harness_error" in statuses:
        return 3
    if "fail" in statuses or "teeth_missing" in statuses:
        return 1
    return 0


TAGS = {"pass": "PASS", "fail": "FAIL", "teeth_ok": "TEETH ok",
        "teeth_missing": "TEETH MISSING", "harness_error": "HARNESS ERROR"}


if __name__ == "__main__":
    sys.exit(main())
