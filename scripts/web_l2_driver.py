#!/usr/bin/env python3
"""The web app's level-2 driver (docs/TESTING.md section 6).

It drives every input script in test_fixtures/input_scripts/ through the LIVE
web app in a headless browser. Pointer and key steps go in as trusted input
(Playwright's mouse and keyboard, which use CDP Input.dispatch*). Panel steps
act on the DOM element whose id is the widget id, inside the element whose id
is the panel content id. Menu steps open the menubar's menus by their titles.
The read-back is `window.__jasTest.read()`, which is `document_to_test_json`.

The PLAN is the Mac driver's (scripts/mac_l2_plan.py: the act list, its
refusals, the document-to-screen mapping and the open's artboard), so the two
channels refuse the same shapes for the same reasons. This file adds only what
a browser needs. Two choices differ from the Mac driver, both on purpose:
  * a select's commit chooses its option by VALUE (the DOM <option> value),
    never by its label;
  * each script runs in a FRESH browser context, so no stored session leaks
    from one script into the next.

The app installs `window.__jasTest` only when the page's query carries
`jas_test=1` (jas_dioxus/src/workspace/test_hook.rs). The run checks both
directions before any script: the hook is ABSENT without the flag and PRESENT
with it.

The first line of its output, and of --receipt FILE, is the board's receipt:
  UI-NIGHTLY v1 suite=web.live verdict=GREEN|RED(...) items=P/N panels=- head=<sha8> scope=full date=<iso>

Two more checks guard against a read-back that cannot move. jas, 2026-11-06:
on the Mac, a route that dropped doc.op silently read every document back as
its setup.
  * For --witness (default align.left), the run REFUSES unless that script's
    read-back is byte-equal to its .expected.json, which is the Rust engine's
    read-back, AND differs from the read taken right after the open.
  * Every PASS whose read equals its own opening read is counted and printed
    as `unmoved=K`. That is a vacuity tell, never a failure: a script may
    expect no change.

Usage:
  python3 scripts/web_l2_driver.py --self-test         (no browser; CI)
  python3 scripts/web_l2_driver.py --url URL [--receipt FILE] [--head SHA]
                                   [--only NAME ...] [--artifacts DIR] [--dock]
"""
import argparse
import datetime
import glob
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mac_l2_plan as _plan  # noqa: E402

REPO = _plan.REPO
SCRIPTS = os.path.join(REPO, "test_fixtures", "input_scripts")
# Row 291: scripts PROPOSED for the corpus, run by --proposed into one receipt
# BODY line (outside line 1's count), so a PR shows whether the web passes
# them before an admission PR moves them into SCRIPTS.
PROPOSED = os.path.join(REPO, "test_fixtures", "input_scripts_proposed")
SVGS = os.path.join(REPO, "test_fixtures", "svg")
SUITE = "web.live"
WITNESS = "align.left"
VIEWPORT = {"width": 1400, "height": 900}
HOOK_TIMEOUT_MS = 30000
# The key corpus's named tokens (test_fixtures/keys/) that Playwright names the same.
KEYNAME = {k: k for k in ("Delete", "Backspace", "Escape", "Enter", "Tab",
                          "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown")}
MODKEY = {"shift": "Shift", "alt": "Alt", "ctrl": "Control"}


def script_paths(only=None):
    paths = sorted(p for p in glob.glob(os.path.join(SCRIPTS, "*.json"))
                   if not p.endswith(".expected.json"))
    if only:
        names = {os.path.basename(p)[:-5]: p for p in paths}
        missing = [n for n in only if n not in names]
        if missing:
            raise SystemExit(f"--only names no script: {missing}")
        paths = [names[n] for n in only]
    return paths


def menu_ids_by_path(menubar):
    """Title path -> menu id, the inverse of the planner's menu_paths, so a
    menu act (a title path) clicks the DOM element whose id is the menu id."""
    return {tuple(p): mid for mid, p in _plan.menu_paths(menubar).items() if p}


def key_chord(key, mods):
    """A script key step -> Playwright's chord. `ctrl` is Control: the web app
    takes Ctrl, not Cmd. Raises Refused for a key this driver has no name for."""
    name = KEYNAME.get(key)
    if name is None:
        if len(key) == 1 and key.isalnum():
            name = key.lower() if not mods else key.upper()
        else:
            raise _plan.Refused(f"key {key!r} has no name in this driver")
    return "+".join([MODKEY[m] for m in mods] + [name])


def receipt(results, head, date, not_run=None):
    """The receipt line, in the ONE grammar every channel writes: mac_l2_plan.receipt_line with suite=web.live.
    `results` is [(name, status, detail)]; items count passes over the scripts RUN, and scope is full only
    when every corpus script ran."""
    corpus = [os.path.basename(p) for p in script_paths()]
    outcomes = {n + ".json": s for n, s, _ in results}
    return _plan.receipt_line(outcomes, corpus, (head or "unknown")[:8], date, not_run=not_run, suite=SUITE)


# ---------------------------------------------------------------------------
# The browser half (imports Playwright only when it runs).

class Browser:
    def __init__(self, url):
        from playwright.sync_api import sync_playwright
        self.url = url
        self._pw = sync_playwright().start()
        self._b = self._pw.chromium.launch(headless=True)

    def close(self):
        self._b.close()
        self._pw.stop()

    def page(self, with_flag=True):
        ctx = self._b.new_context(viewport=VIEWPORT, device_scale_factor=1)
        page = ctx.new_page()
        sep = "&" if "?" in self.url else "?"
        page.goto(self.url + (sep + "jas_test=1" if with_flag else ""))
        return ctx, page

    def hook_present(self, with_flag):
        """True if window.__jasTest exists once the app has mounted. The app is
        mounted when its menubar has rendered."""
        ctx, page = self.page(with_flag)
        try:
            page.wait_for_selector(".jas-menu-title", timeout=HOOK_TIMEOUT_MS)
            return page.evaluate("typeof window.__jasTest !== 'undefined'")
        finally:
            ctx.close()


def expected_name(script):
    """The file with what the web app answers: `expected_json_curves` where the
    script has one (its booleans keep the curves, BOOLEAN.md; an app that makes
    corners reads `expected_json`), as in the Rust suite."""
    return script.get("expected_json_curves", script["expected_json"])


def run_script(br, path, menubar, menu_ids, artifacts=None, scripts_dir=SCRIPTS):
    """-> (status, detail, moved). status is PASS, FAIL or REFUSED. The
    expected JSON is read from `scripts_dir` (the corpus, or PROPOSED)."""
    with open(path, encoding="utf-8") as f:
        script = json.load(f)
    name = os.path.basename(path)[:-5]
    try:
        acts = _plan.plan(script, menubar, _plan.load_spec(script))
    except _plan.Refused as e:
        return "REFUSED", str(e), None
    with open(os.path.join(scripts_dir, expected_name(script)), encoding="utf-8") as f:
        want = f.read().strip()
    ctx, page = br.page(True)
    try:
        # The wasm app mounts after the page loads; the hook exists only then.
        page.wait_for_function("() => window.__jasTest !== undefined", timeout=HOOK_TIMEOUT_MS)
    except Exception:
        ctx.close()
        return "REFUSED", f"window.__jasTest did not appear within {HOOK_TIMEOUT_MS} ms", None
    held = set()
    st = {"origin": None, "view": None, "opened": None, "misreads": []}

    def sync_mods(mods):
        for m in sorted(held - set(mods)):
            page.keyboard.up(MODKEY[m]); held.discard(m)
        for m in sorted(set(mods) - held):
            page.keyboard.down(MODKEY[m]); held.add(m)

    def release_mods():
        sync_mods(())

    def menu_click(path):
        """Open the top menu titled path[0], then click the item whose DOM id
        is the menubar.yaml id of that title path."""
        mid = menu_ids.get(tuple(path))
        if mid is None:
            raise _plan.Refused(f"menu path {list(path)} has no id")
        tops = page.locator(".jas-menu-title")
        exact = [i for i in range(tops.count()) if tops.nth(i).inner_text().strip() == path[0]]
        if len(exact) != 1:
            raise _plan.Refused(f"{len(exact)} menubar titles read {path[0]!r}")
        tops.nth(exact[0]).dispatch_event("mousedown")
        item = page.locator(f"#{mid}")
        item.wait_for(timeout=5000)
        item.click()
        page.wait_for_timeout(200)

    def show_panel(pid, tab, wpath):
        """Show panel `pid` as a person does when it is not drawn: its dock
        tab, or, for a panel in no dock group, its Window menu item."""
        if page.locator(f"#{pid}").count() != 0:
            return
        tabs = page.locator(f"#{tab}")
        if tabs.count() > 1:
            raise _plan.Refused(f"{tabs.count()} dock tabs carry id {tab!r}")
        if tabs.count() == 1:
            try:
                tabs.click()
            except Exception as e:
                try:
                    where = tabs.evaluate(HIT_JS)
                except Exception:
                    where = "unreadable"
                raise _plan.Refused(f"show {pid}: its tab {tab!r} did not take the click: {type(e).__name__} ({where})")
        elif wpath:
            menu_click(wpath)
        else:
            raise _plan.Refused(f"panel {pid!r} has no dock tab and no unique Window item")
        page.wait_for_timeout(300)

    def canvas_origin():
        loc = page.locator("#jas-canvas")
        if loc.count() != 1:
            raise _plan.Refused(f"{loc.count()} elements carry id jas-canvas; the run needs exactly one")
        box = loc.bounding_box()
        return (box["x"], box["y"])

    def do_act(act):
        why = undelivered(act)
        if why:
            raise _plan.Refused(why)
        k = act[0]
        if k == "open":
            # act[2], the reset workspace (row 254), holds by construction here:
            # every case runs in a new browser context, so its storage is fresh.
            with open(os.path.join(SVGS, act[1]), encoding="utf-8") as f:
                svg = f.read()
            if not page.evaluate("([t, n]) => window.__jasTest.open(t, n)", [svg, act[1]]):
                raise _plan.Refused("window.__jasTest.open returned false")
            page.wait_for_selector("#jas-canvas", timeout=HOOK_TIMEOUT_MS)
            page.evaluate("() => window.__jasTest.view(1, 0, 0)")
            page.wait_for_timeout(300)
            view = _plan.parse_view_report(page.evaluate("() => window.__jasTest.view()"))
            if view != (1.0, 0.0, 0.0):
                raise _plan.Refused(f"the app reports view {view} after view(1, 0, 0)")
            st["view"], st["origin"] = view, canvas_origin()
            st["opened"] = page.evaluate("() => window.__jasTest.read()").strip()
        elif k == "tool":
            got = page.evaluate("(id) => window.__jasTest.tool(id)", act[1])
            if got != act[1]:
                raise _plan.Refused(f"tool {act[1]!r} selected {got!r}")
        elif k == "pointer":
            _, kind, x, y, dragging, mods = act
            sx, sy = _plan.doc_to_screen(st["view"], st["origin"], x, y)
            sync_mods(mods)
            if kind == "press":
                page.mouse.move(sx, sy); page.mouse.down()
            elif kind == "move":
                page.mouse.move(sx, sy)
            else:
                page.mouse.move(sx, sy); page.mouse.up()
        elif k == "key":
            _, key, mods = act
            release_mods()
            page.keyboard.press(key_chord(key, mods))
            page.wait_for_timeout(100)
        elif k == "panel":
            release_mods()
            pid, tab, wpath, widget, event, value, iterations = panel_fields(act)
            show_panel(pid, tab, wpath)
            panels = page.locator(f"#{pid}")
            if panels.count() != 1:
                raise _plan.Refused(f"{panels.count()} panels carry id {pid!r}")
            root, where = scoped_root(panels, iterations, pid)
            ws = root.locator(f"#{widget}")
            if ws.count() != 1:
                raise _plan.Refused(f"{ws.count()} widgets carry id {widget!r} in {where!r}")
            w = ws.first
            if w.is_disabled() or w.get_attribute("aria-disabled") == "true":
                raise _plan.Refused(f"widget {widget!r} is disabled")
            tag = w.evaluate("e => e.tagName.toLowerCase()")
            if event == "click":
                w.click()
            elif tag == "select" or w.locator("select").count() == 1:
                sel = w if tag == "select" else w.locator("select")
                sel.select_option(value=str(value))
            else:
                fields = w if tag in ("input", "textarea") else w.locator("input, textarea")
                if fields.count() != 1:
                    raise _plan.Refused(f"widget {widget!r} holds {fields.count()} text fields; a commit needs one")
                fields.first.fill(str(value))
                fields.first.press("Enter")
            page.wait_for_timeout(200)
        elif k == "seed":
            # Row 291: the script's app_state, through the hook's seed (the
            # engine's ruled check, then the app's set_panel_state route).
            r = seed_reply(page.evaluate("(j) => window.__jasTest.seed(j)", act[1]))
            if r is not None:
                raise _plan.Refused(r)
            page.wait_for_timeout(200)
        elif k == "panel_menu":
            # Row 291: the person's route. Show the panel, press its group's
            # hamburger (the identity the plan names), pick the item by the
            # title a person reads.
            release_mods()
            pid, tab, wpath, menu_id, label = panel_menu_fields(act)
            show_panel(pid, tab, wpath)
            btn = page.locator(f'[id="{menu_id}"]')
            if btn.count() != 1:
                raise _plan.Refused(f"{btn.count()} panel menu buttons carry id {menu_id!r}")
            # The hamburger opens on mousedown at the press point, as a
            # menubar title does (menu_click), so the press carries one. A
            # person sees the button first: scroll it into view, and refuse a
            # press point outside the window (live, the Artboards group sat
            # below it and its menu opened off screen).
            btn.scroll_into_view_if_needed()
            box = btn.bounding_box()
            cx, cy = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
            if not (0 <= cx < VIEWPORT["width"] and 0 <= cy < VIEWPORT["height"]):
                raise _plan.Refused(f"panel_menu {menu_id}: the button's centre ({cx:.0f},{cy:.0f}) is outside the window")
            btn.dispatch_event("mousedown", {"bubbles": True, "clientX": cx, "clientY": cy})
            flyout = page.locator(f'[id="{menu_id}_items"]')
            flyout.wait_for(timeout=5000)
            items = flyout.get_by_role("menuitem", name=label, exact=True)
            if items.count() != 1:
                raise _plan.Refused(f"{items.count()} items of {menu_id!r} read {label!r}")
            if items.first.get_attribute("aria-disabled") == "true":
                raise _plan.Refused(f"the item {label!r} of {menu_id!r} is disabled")
            # _act: a failure names this act and what lies under its point.
            _act(f"panel_menu {menu_id}: pick {label!r}", items.first)
            page.wait_for_timeout(300)
        elif k == "dialog":
            # Row 291: a widget of the OPEN dialog, found inside that dialog's
            # box (`<dialog id>_dialog`), after the hook confirms which is open.
            release_mods()
            did, box_id, wid, event, value = dialog_fields(act)
            open_id = dialog_open(page.evaluate("() => window.__jasTest.dialog()"))
            if open_id != did:
                raise _plan.Refused(f"a dialog step for {did!r}, but the open dialog is {open_id!r}")
            boxes = page.locator(f'[id="{box_id}"]')
            if boxes.count() != 1:
                raise _plan.Refused(f"{boxes.count()} dialog boxes carry id {box_id!r}")
            ws = boxes.locator(f'[id="{wid}"]')
            if ws.count() != 1:
                raise _plan.Refused(f"{ws.count()} widgets carry id {wid!r} in {box_id!r}")
            w = ws.first
            if w.is_disabled() or w.get_attribute("aria-disabled") == "true":
                raise _plan.Refused(f"widget {wid!r} is disabled")
            tag = w.evaluate("e => e.tagName.toLowerCase()")
            # _act: a failure names this act and what lies under its point.
            if event == "click":
                _act(f"dialog {did}: click {wid}", w)
            elif tag == "select" or w.locator("select").count() == 1:
                _act(f"dialog {did}: commit {wid}={value}", w if tag == "select" else w.locator("select"),
                     how="select_option", value=str(value))
            else:
                fields = w if tag in ("input", "textarea") else w.locator("input, textarea")
                if fields.count() != 1:
                    raise _plan.Refused(f"widget {wid!r} holds {fields.count()} text fields; a commit needs one")
                _act(f"dialog {did}: fill {wid}", fields.first, how="fill", value=str(value))
                fields.first.press("Enter")
            page.wait_for_timeout(300)
        elif k == "read" and act[1] == "dialog":
            # Row 291: the open dialog, by the hook, against the plan's id.
            release_mods()
            page.wait_for_timeout(150)
            ok, g, w = _plan.compare_read(act, page.evaluate("() => window.__jasTest.dialog()"), None)
            if not ok:
                st["misreads"].append(f"read dialog: the open dialog is {g}, not {w}")
        elif k == "menu":
            release_mods()
            menu_click(act[1])
        elif k == "read":
            release_mods()
            page.wait_for_timeout(150)
            return _plan.read_back(page.evaluate("() => window.__jasTest.read()").strip(), want)
        return None

    def refused_shot():
        """Row 291: a PROPOSED script's refusal keeps a screenshot too, since
        nothing else shows what the page held at the refused act."""
        if artifacts and scripts_dir != SCRIPTS:
            try:
                os.makedirs(artifacts, exist_ok=True)
                page.screenshot(path=os.path.join(artifacts, name + ".refused.png"))
            except Exception:
                pass

    try:
        got = None
        for act in acts:
            r = do_act(act)
            if r is not None:
                got = r
        opened = _plan.set_aside_the_opens_artboard(st["opened"], want) if st["opened"] else None
        moved = got != opened
        if st["misreads"]:
            return "FAIL", "; ".join(st["misreads"]), moved
        if got == want:
            return "PASS", "", moved
        if artifacts:
            os.makedirs(artifacts, exist_ok=True)
            page.screenshot(path=os.path.join(artifacts, name + ".png"))
            with open(os.path.join(artifacts, name + ".got.json"), "w", encoding="utf-8", newline="\n") as f:
                f.write(got or "")
        return "FAIL", "read-back differs from the expected", moved
    except _plan.Refused as e:
        refused_shot()
        return "REFUSED", str(e), None
    except Exception as e:  # a driver crash is this script's result, never the run's end
        refused_shot()
        return "REFUSED", f"driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}", None
    finally:
        try:
            release_mods()
        except Exception:
            pass
        ctx.close()


# ---------------------------------------------------------------------------
# --dock: R1-2's live arm (seat design brief 2026-11-10, option A-prime).
# The edge-dock LAW is pinned by the shared corpus in
# test_fixtures/workspace_operations/. This check witnesses what that corpus
# cannot see: a dock tab dragged in the browser reaches that law, AND the
# snapped dock is drawn. It runs OUTSIDE the input-script corpus on purpose:
# every channel replays that corpus, and a dock script would break the
# engine replays and move every channel's item count.
# Each case passes only if BOTH halves hold: the engine's layout puts the
# panel in the dock anchored at the edge, and the DOM node for that edge's
# dock holds the panel's tab. Either half alone could agree with itself.
# The cases, the band, the layout reader, the verdict and the DOCK line are
# mac_l2_plan's, so the web and Mac channels read a dock by one law.
DOCK_EDGES, DOCK_CASES = _plan.DOCK_EDGES, _plan.DOCK_CASES
snap_distance, dock_point, dock_line = _plan.snap_distance, _plan.dock_point, _plan.dock_line

APP_RS = os.path.join(REPO, "jas_dioxus", "src", "workspace", "app.rs")


def snap_preview_style(text=None):
    """(width px, computed colour) of the root's snap preview, read from the
    three `let snap_<edge> = if snap_edge == ...` lines in app.rs. The preview
    is drawn exactly while the drop target is an Edge, so reading it mid-drag
    tells the drop target the dragend handler will read (R1-2h, flask's 775)."""
    import re
    if text is None:
        with open(APP_RS, encoding="utf-8") as f:
            text = f.read()
    hits = re.findall(r'let snap_(left|right|bottom) = if snap_edge == Some\(DockEdge::\w+\) '
                      r'\{ "([0-9]+)px solid (#[0-9a-fA-F]{6})" \}', text)
    if sorted(h[0] for h in hits) != ["bottom", "left", "right"] or len({h[1:] for h in hits}) != 1:
        raise _plan.Refused(f"app.rs's snap preview lets read {hits!r}; the preview probe needs three alike")
    return int(hits[0][1]), hex_to_rgb(hits[0][2])


def hex_to_rgb(h):
    return "rgb({}, {}, {})".format(int(h[1:3], 16), int(h[3:5], 16), int(h[5:7], 16))


# Which root edges draw the snap preview right now. Any element may carry it,
# so every element is read; the side names are getComputedStyle's.
PREVIEW_JS = """([w, rgb]) => {
  const out = [];
  for (const el of document.querySelectorAll('*')) {
    const cs = getComputedStyle(el);
    for (const side of ['left', 'right', 'bottom'])
      if (cs['border-' + side + '-width'] === w + 'px' && cs['border-' + side + '-style'] === 'solid'
          && cs['border-' + side + '-color'] === rgb) out.push(side);
  }
  return out;
}"""


def preview_label(sides):
    return "+".join(sorted(set(sides))) or "none"


# R1-2h positive control (flask's 779). A passing stroke->left read up=none,
# so a single read before the release cannot tell "never drawn" from "drawn
# late" or "drawn only by the release's own dragover". This instrument is
# installed before the press and logs, by phase, every change in which root
# edges draw the preview (a MutationObserver on style attributes), and counts
# the dragover events the window saw. In the release phase it also logs the
# release's own first dragover, its drop and its dragend into the same
# sequence, so the order names the event that drew (or cleared) the preview. `ctl` plants an element carrying the
# preview's exact style and reads it back: the reader's own positive control.
INSTRUMENT_JS = """([w, rgb]) => {
  const sides = () => {
    const out = [];
    for (const el of document.querySelectorAll('*')) {
      const cs = getComputedStyle(el);
      for (const side of ['left', 'right', 'bottom'])
        if (cs['border-' + side + '-width'] === w + 'px' && cs['border-' + side + '-style'] === 'solid'
            && cs['border-' + side + '-color'] === rgb) out.push(side);
    }
    return [...new Set(out)].sort().join('+') || 'none';
  };
  const p = {phase: 'drag', over: 0, start: 0, muts: [], last: sides()};
  window.addEventListener('dragstart', () => { p.start++; }, true);
  window.addEventListener('dragover', () => {
    p.over++;
    if (p.phase === 'release' && !p.relOver) { p.relOver = true; p.muts.push([p.phase, 'over']); }
  }, true);
  for (const ev of ['drop', 'dragend'])
    window.addEventListener(ev, () => { p.muts.push([p.phase, ev]); }, true);
  new MutationObserver(() => {
    const now = sides();
    if (now !== p.last) { p.muts.push([p.phase, now]); p.last = now; }
  }).observe(document.documentElement, {subtree: true, attributes: true, attributeFilter: ['style']});
  window.__jasPreviewProbe = p;
  const el = document.createElement('div');
  el.style.cssText = 'position:absolute;left:-99px;width:9px;height:9px;border-left:' + w + 'px solid ' + rgb;
  document.body.appendChild(el);
  const ctl = getComputedStyle(el)['border-left-width'] === w + 'px'
    && getComputedStyle(el)['border-left-color'] === rgb ? 'left' : 'none';
  el.remove();
  return ctl;
}"""


def seen_label(muts):
    """The phase-tagged preview transitions, in order, repeats dropped."""
    out = []
    for ph, lab in muts:
        t = f"{ph}:{lab}"
        if not out or out[-1] != t:
            out.append(t)
    return ",".join(out) or "none"


PREVIEW_FIELDS = ("hit", "start", "via", "viaw", "up", "upw", "over", "seen", "ctl", "src")

# How long after a move the preview is read a second time (viaw, upw), before
# the release: long enough for a render a frame or two late to land.
SETTLE_MS = 150


# R1-2h press reading (flask's 781). layers->bottom saw no dragover at all, so
# the question moves to the press: what element is under the point the mouse
# goes down on, and did a dragstart follow. The point is the tab's bounding-box
# centre, which Playwright does not scroll into view, so a tab below the fold
# is pressed at a point outside the viewport.
PRESS_JS = """([id, x, y]) => {
  const tab = document.getElementById(id);
  if (x < 0 || y < 0 || x >= innerWidth || y >= innerHeight)
    return {where: 'offscreen', y: y, vh: innerHeight};
  const el = document.elementFromPoint(x, y);
  if (el === tab) return {where: 'tab'};
  if (el && tab && tab.contains(el)) return {where: 'child', tag: el.tagName};
  return {where: 'other', tag: el ? el.tagName : null, id: el && el.id ? el.id : ''};
}"""


def press_label(d):
    """One whitespace-free token for what the press point hit."""
    import re
    w = d.get("where")
    if w == "tab":
        return "tab"
    if w == "child":
        return "child:" + str(d.get("tag")).lower()
    if w == "offscreen":
        return f"offscreen:y{round(d['y'])}/vh{round(d['vh'])}"
    if w == "other":
        tag = (d.get("tag") or "null").lower()
        el_id = re.sub(r"\s+", "_", d.get("id") or "")
        return f"other:{tag}#{el_id}" if el_id else f"other:{tag}"
    raise _plan.Refused(f"the press reading {d!r} names no known place")


# --fit: row 66's live arm. WORKSPACE.md "A Group's Tab Bar", and a dock that
# never scrolls sideways, read under BOTH scrollbar conditions: overlay bars
# (macOS, and Chromium's headless default) and classic 16-px bars (Windows and
# Linux browsers), injected before the first paint because the app measures
# its scrollbar once. Row 66 was closed once on overlay-only reads, which
# cannot see a 228-px body beside a 16-px bar.
FIT_CONDITIONS = ("overlay", "classic")
CLASSIC_BARS_JS = """(() => { const css = '*{scrollbar-width:auto !important} *::-webkit-scrollbar{width:16px !important;height:16px !important;background:#888}';
  const add = () => { const st = document.createElement('style'); st.textContent = css; (document.head || document.documentElement).appendChild(st); };
  if (document.documentElement) add(); else document.addEventListener('DOMContentLoaded', add); })()"""
# Row 193: every input/select/textarea in a dock cell, on the dock tab now
# shown, that draws past its Path B cell (the cell's overflow:hidden cuts it).
CUT_READ_JS = r"""() => { const out = [];
  for (const e of document.querySelectorAll('input,select,textarea')) {
    const r = e.getBoundingClientRect(); if (r.width === 0) continue;
    let p = e.parentElement; while (p && getComputedStyle(p).position !== 'absolute') p = p.parentElement;
    if (!p || !p.closest('[id^="dock_group_"]')) continue;
    const pr = p.getBoundingClientRect();
    if (r.right > pr.right + 0.5) out.push(`${e.tagName.toLowerCase()}#${e.id} ${r.width.toFixed(0)}/${pr.width.toFixed(0)}`);
  } return out; }"""
FIT_READ_JS = r"""() => {
  const bars = [...document.querySelectorAll('[id^="dock_group_"] > div')].filter(b => b.querySelector('[id$="_tab"]'));
  let bad = 0, n = 0;
  for (const b of bars) {
    if (b.getBoundingClientRect().width === 0) continue;
    n += 1;
    let a = b.parentElement, box = null;
    while (a) { if (getComputedStyle(a).overflowX !== 'visible') { box = a; break; } a = a.parentElement; }
    const lim = box ? box.getBoundingClientRect().left + box.clientWidth : window.innerWidth;
    const over = [...b.children].slice(-2).some(k => k.getBoundingClientRect().right > lim + 0.5);
    if (over || b.scrollWidth > b.clientWidth + 1) bad += 1;
  }
  let hscroll = 0, vbar = 0; const who = [];
  for (const e of document.querySelectorAll('*')) {
    const c = getComputedStyle(e);
    if ((c.overflowX === 'auto' || c.overflowX === 'scroll') && e.scrollWidth > e.clientWidth + 1) {
      hscroll += 1;
      if (who.length < 3) {
        // name the scroller and its widest overrunning child, so a RED names its subject
        const lim = e.getBoundingClientRect().left + e.clientWidth; let wide = null, wr = lim;
        for (const k of e.querySelectorAll('*')) { const r = k.getBoundingClientRect(); if (r.width > 0 && r.right > wr + 0.5) { wr = r.right; wide = k; } }
        const nm = el => el ? `${el.tagName.toLowerCase()}${el.id ? '#' + el.id : ''}` : '-';
        who.push(`${nm(e)}[${e.scrollWidth}/${e.clientWidth}] by ${nm(wide)}+${(wr - lim).toFixed(0)}`);
      }
    }
    if ((c.overflowY === 'auto' || c.overflowY === 'scroll') && e.querySelector('[id^="dock_group_"]')) vbar = Math.max(vbar, e.offsetWidth - e.clientWidth);
  }
  return {bars: n, bad, hscroll, vbar, who};
}"""


def fit_line(readings):
    """readings: {condition: {bars, bad, hscroll, vbar}} -> one receipt line.
    NOT RUN when a condition found no tab bar (the needle missed), or when the
    classic condition's dock shows no scrollbar width (the bars did not take,
    so it would be an overlay read wearing the classic label)."""
    if not readings:
        return "FIT NOT RUN (no condition read)"
    for c in FIT_CONDITIONS:
        r = readings.get(c)
        if r is None:
            return f"FIT NOT RUN ({c}: not read)"
        if "error" in r:
            return f"FIT NOT RUN ({c}: {r['error']})"
        if r["bars"] == 0:
            return f"FIT NOT RUN ({c}: no tab bar found, so the tab-bar law was not read)"
        if c == "classic" and r["vbar"] <= 0:
            return f"FIT NOT RUN (classic: the dock shows no scrollbar width, so the classic bars did not take)"
    ok = [c for c in FIT_CONDITIONS
          if readings[c]["bad"] == 0 and readings[c]["hscroll"] == 0 and not readings[c].get("cut")]
    if len(ok) == len(FIT_CONDITIONS):
        return f"FIT {len(ok)}/{len(FIT_CONDITIONS)}"
    bad = "; ".join(f"FAIL {c}: bad={readings[c]['bad']} hscroll={readings[c]['hscroll']}"
                    + (f" cut={len(readings[c]['cut'])}" if readings[c].get("cut") else "")
                    + (f" [{', '.join(readings[c]['who'])}]" if readings[c].get("who") else "")
                    + (f" [{', '.join(readings[c]['cut'][:4])}]" if readings[c].get("cut") else "")
                    for c in FIT_CONDITIONS if c not in ok)
    return f"FIT RED {len(ok)}/{len(FIT_CONDITIONS)} ({bad})"


def run_fit(br):
    """-> {condition: reading}. Each condition is its own browser launch: the
    classic one without Chromium's --hide-scrollbars, with 16-px bars injected
    before the app's first paint."""
    out = {}
    for c in FIT_CONDITIONS:
        b = None
        try:
            b = br._pw.chromium.launch(headless=True, **({"ignore_default_args": ["--hide-scrollbars"]} if c == "classic" else {}))
            page = b.new_context(viewport=VIEWPORT, device_scale_factor=1).new_page()
            if c == "classic":
                page.add_init_script(CLASSIC_BARS_JS)
            page.goto(br.url)
            page.wait_for_selector(".jas-menu-title", timeout=HOOK_TIMEOUT_MS)
            page.wait_for_timeout(1500)
            out[c] = page.evaluate(FIT_READ_JS)
            if c == "overlay":
                # Show every dock tab in turn: a panel's controls exist only
                # while its tab is the active one (row 193 sat on a tab the
                # default layout does not show).
                cut = []
                for t in page.evaluate("() => [...document.querySelectorAll('[id$=\"_tab\"]')].map(t => t.id)"):
                    page.locator(f"#{t}").scroll_into_view_if_needed()
                    page.locator(f"#{t}").click()
                    page.wait_for_timeout(300)
                    cut += [w for w in page.evaluate(CUT_READ_JS) if w not in cut]
                out[c]["cut"] = cut
        except Exception as e:
            out[c] = {"error": f"driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}"}
        finally:
            if b is not None:
                b.close()
    return out


# --menus: rows 296 and 298's live arm. The tallest panel menu (Brushes, its
# hamburger in the right dock) and its `items_from` submenu must stay in the
# window: in a wide window the flyout ran 18 px past the right edge (it was
# placed as if 180 px wide; it is 211), and in a short one its bottom ran off
# with no scroll, so its last item could not be reached. Each condition is a
# window size; a reading the arm could not take is NOT RUN, never a PASS.
MENUS_SIZES = ((1400, 900), (900, 560))
MENUS_HAMBURGER = "brushes_panel_content_menu"
MENUS_TAB = "brushes_panel_content_tab"
MENUS_SUBMENU_ITEM = "Open Brush Library"


def _box_outside(b, vw, vh):
    """The edges a rect crosses, as text ("" when it is inside)."""
    out = []
    if b["x"] < -0.5:
        out.append(f"left {-b['x']:.0f}")
    if b["y"] < -0.5:
        out.append(f"top {-b['y']:.0f}")
    if b["x"] + b["width"] > vw + 0.5:
        out.append(f"right {b['x'] + b['width'] - vw:.0f}")
    if b["y"] + b["height"] > vh + 0.5:
        out.append(f"bottom {b['y'] + b['height'] - vh:.0f}")
    return " ".join(out)


def menus_line(readings):
    """The MENUS line from {(w, h): reading}. A reading is a dict with the
    rects `flyout`, `last` (the last item, after scrolling it into view) and
    `submenu` (or None when hovering its item opened no menu beside the
    flyout), `held` (the submenu still open after the mouse moved into it),
    or `error`. A missing condition, an error or an unread rect is NOT RUN."""
    if not readings:
        return "MENUS NOT RUN (no condition read)"
    fails = []
    for vw, vh in MENUS_SIZES:
        tag = f"{vw}x{vh}"
        r = readings.get((vw, vh))
        if r is None:
            return f"MENUS NOT RUN ({tag}: not read)"
        if "error" in r:
            return f"MENUS NOT RUN ({tag}: {r['error']})"
        if r.get("flyout") is None or r.get("last") is None:
            return f"MENUS NOT RUN ({tag}: the flyout or its last item has no rect)"
        bad = []
        for name in ("flyout", "last"):
            o = _box_outside(r[name], vw, vh)
            if o:
                bad.append(f"{name} off {o}")
        if r.get("submenu") is None:
            bad.append("no submenu beside the flyout")
        else:
            o = _box_outside(r["submenu"], vw, vh)
            if o:
                bad.append(f"submenu off {o}")
            if not r.get("held"):
                bad.append("submenu closed when the mouse moved into it")
        if bad:
            fails.append(f"{tag}: " + ", ".join(bad))
    n = len(MENUS_SIZES)
    if not fails:
        return f"MENUS {n}/{n}"
    return f"MENUS RED {n - len(fails)}/{n} (" + "; ".join(fails) + ")"


def run_menus(br):
    """-> {(w, h): reading}, one fresh page per window size, by the person's
    route: show the Brushes tab, press its hamburger, scroll to the last item,
    hover the submenu item, then move into the submenu."""
    out = {}
    for vw, vh in MENUS_SIZES:
        page = None
        try:
            page = br._b.new_context(viewport={"width": vw, "height": vh}, device_scale_factor=1).new_page()
            page.goto(br.url)
            page.wait_for_selector(".jas-menu-title", timeout=HOOK_TIMEOUT_MS)
            page.wait_for_timeout(1500)
            tab = page.locator(f'[id="{MENUS_TAB}"]')
            if tab.count() != 1:
                out[(vw, vh)] = {"error": f"{tab.count()} elements carry id {MENUS_TAB}"}
                continue
            tab.scroll_into_view_if_needed()
            tab.click()
            page.wait_for_timeout(400)
            ham = page.locator(f'[id="{MENUS_HAMBURGER}"]')
            hb = ham.bounding_box() if ham.count() == 1 else None
            if hb is None:
                out[(vw, vh)] = {"error": f"no rect for {MENUS_HAMBURGER}"}
                continue
            ham.dispatch_event("mousedown", {"bubbles": True,
                                             "clientX": hb["x"] + hb["width"] / 2,
                                             "clientY": hb["y"] + hb["height"] / 2})
            flyout = page.locator(f'[id="{MENUS_HAMBURGER}_items"]')
            flyout.wait_for(timeout=5000)
            r = {"flyout": flyout.bounding_box()}
            items = flyout.locator(".jas-menu-item")
            last = items.nth(items.count() - 1)
            last.scroll_into_view_if_needed()
            page.wait_for_timeout(200)
            r["last"] = last.bounding_box()
            flyout.evaluate("e => { e.scrollTop = 0; }")
            page.wait_for_timeout(200)
            item = flyout.locator(".jas-menu-item", has_text=MENUS_SUBMENU_ITEM)
            ib = item.bounding_box() if item.count() == 1 else None
            if ib is None:
                out[(vw, vh)] = {"error": f"{item.count()} items read {MENUS_SUBMENU_ITEM!r}"}
                continue
            page.mouse.move(ib["x"] + ib["width"] / 2, ib["y"] + ib["height"] / 2)
            page.wait_for_timeout(400)
            subs = [m for m in page.locator('[role="menu"]').all()
                    if m.get_attribute("id") != f"{MENUS_HAMBURGER}_items" and m.is_visible()]
            r["submenu"] = subs[0].bounding_box() if subs else None
            r["held"] = False
            if r["submenu"] is not None:
                sb = r["submenu"]
                page.mouse.move(sb["x"] + sb["width"] / 2, sb["y"] + min(10, sb["height"] / 2))
                page.wait_for_timeout(400)
                r["held"] = any(m.get_attribute("id") != f"{MENUS_HAMBURGER}_items" and m.is_visible()
                                for m in page.locator('[role="menu"]').all())
            out[(vw, vh)] = r
        except Exception as e:
            out[(vw, vh)] = {"error": f"driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}"}
        finally:
            if page is not None:
                page.context.close()
    return out


def dock_summary(cases):
    """The DOCK line for cases that carry a preview dict after the four
    fields _plan.dock_line reads (kind, edge, status, detail)."""
    return dock_line([c[:4] for c in cases])


def preview_line(cases):
    """Every case's preview readings, PASS included: a PASS that floated with
    the preview still lit is itself a finding."""
    if not cases:
        return "DOCK PREVIEW NOT RUN"
    parts = []
    for k, e, _s, _d, *rest in cases:
        pv = rest[0] if rest else {}
        parts.append(f"{k}->{e or 'float'}[" + " ".join(f"{p}={pv[p]}" for p in PREVIEW_FIELDS if p in pv) + "]")
    return "DOCK PREVIEW " + " ".join(parts)


DRAG_STEPS = 12


def drag_to(page, x, y):
    """Move a held mouse to (x, y) in DRAG_STEPS steps, then once more to the
    same point. Chromium delivers a drag's dragover for the LAST mouse move
    only when the next input event arrives (flask's 787, then driven on this
    bundle: the dragovers stop at the second-to-last step, and the target's
    own arrives with the release). Without the extra move the app never sees
    the target mid-drag, so a preview read there measures the driver."""
    page.mouse.move(x, y, steps=DRAG_STEPS)
    page.mouse.move(x, y)




def run_dock_case(br, kind, edge, via=None):
    """-> (status, detail, preview). preview maps "via"/"up" to the snap
    preview read just after the band pass and just before the release, and
    "src" to whether the pressed tab node is still in the DOM then. Drags `kind`'s dock tab into `edge`'s snap band,
    or, with edge None, through `via`'s band and then to the viewport's
    centre, where it must float."""
    ctx, page = br.page(True)
    pv = {}
    try:
        return run_dock_drag(page, kind, edge, via, pv) + (pv,)
    finally:
        ctx.close()


def run_dock_drag(page, kind, edge, via, pv):
    try:
        page.wait_for_function("() => window.__jasTest !== undefined", timeout=HOOK_TIMEOUT_MS)
        if not page.evaluate("() => typeof window.__jasTest.layout === 'function'"):
            return "REFUSED", "window.__jasTest has no layout()"
        before = page.evaluate("() => window.__jasTest.layout()")
        why = _plan.dock_start_refusal(before, kind)
        if why:
            return "REFUSED", why
        tab_id = kind + _plan.PANEL_SUFFIX + _plan.TAB_SUFFIX
        tab = page.locator(f"#{tab_id}")
        if tab.count() != 1:
            return "REFUSED", f"{tab.count()} elements carry id {tab_id!r}"
        vw, vh = page.evaluate("() => [window.innerWidth, window.innerHeight]")
        band = snap_distance()
        px, py = dock_point(edge, vw, vh, band) if edge else (vw / 2, vh / 2)
        # The dock scrolls: a tab in its lowest group can sit below the fold
        # (flask's 784: layers at y 1087 of 900), and the mouse cannot press it there.
        tab.scroll_into_view_if_needed()
        box = tab.bounding_box()
        src = tab.element_handle()
        bx, by = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
        style = list(snap_preview_style())
        # Installed before the press, so the press's own dragstart is counted.
        pv["ctl"] = page.evaluate(INSTRUMENT_JS, style)
        pv["hit"] = press_label(page.evaluate(PRESS_JS, [tab_id, bx, by]))
        page.mouse.move(bx, by)
        page.mouse.down()
        if via:
            drag_to(page, *dock_point(via, vw, vh, band))
            pv["via"] = preview_label(page.evaluate(PREVIEW_JS, style))
            page.wait_for_timeout(SETTLE_MS)
            pv["viaw"] = preview_label(page.evaluate(PREVIEW_JS, style))
        drag_to(page, px, py)
        pv["up"] = preview_label(page.evaluate(PREVIEW_JS, style))
        page.wait_for_timeout(SETTLE_MS)
        pv["upw"] = preview_label(page.evaluate(PREVIEW_JS, style))
        # A source node replaced mid-drag fires its dragend detached, so the
        # event never bubbles to the root's ondragend (app.rs's comment).
        pv["src"] = "kept" if src.evaluate("el => el.isConnected") else "gone"
        pv["over"], pv["start"] = page.evaluate(
            "() => { const p = window.__jasPreviewProbe; p.phase = 'release'; return [p.over, p.start]; }")
        page.mouse.up()
        page.wait_for_timeout(300)
        pv["seen"] = seen_label(page.evaluate("() => window.__jasPreviewProbe.muts"))
        after = page.evaluate("() => window.__jasTest.layout()")
        drawn = {e: page.locator(f"#{_plan.edge_dock_id(e)} #{tab_id}").count() for e in DOCK_EDGES}
        return _plan.dock_verdict(before, after, kind, edge, drawn)
    except _plan.Refused as e:
        return "REFUSED", str(e)
    except Exception as e:
        return "REFUSED", f"driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}"


# ── --layers: the Mac harness's `layers` check (rows 256/264) on the web
# channel (row 266), by the SAME verdicts (mac_l2_plan.layers_*). The app is
# read by window.__jasTest.read() and .state(), whose reply is the Mac FIFO
# `state` verb's form; the open row menu by #lp_row_menu and each item's
# data-enabled; rows by renderer.rs's `lp_row_<path joined by _>`. Each case
# gets a fresh page, as each dock case does.
def menu_reply(items):
    """[(text, data-enabled)] read from #lp_row_menu's children -> the Mac
    FIFO `menu` reply's form. A child with no text and no data-enabled is a
    separator and is dropped."""
    menu = [{"title": t, "enabled": e == "true"} for t, e in items if t or e is not None]
    return {"open": bool(menu), "menu": menu}


def row_dom_id(path):
    return "lp_row_" + "_".join(str(i) for i in path)


def _web_state(page, name):
    return json.loads(page.evaluate("n => window.__jasTest.state(n)", name) or "null")


def _web_layers(page):
    return _plan.layers_reduce(json.loads(page.evaluate("() => window.__jasTest.read()")),
                               _web_state(page, "panel.layers.layers_panel_selection"))


def _web_row(page, path):
    loc = page.locator("#" + row_dom_id(path))
    if loc.count() != 1:
        raise _plan.Refused(f"{loc.count()} elements carry id {row_dom_id(path)!r}")
    loc.scroll_into_view_if_needed()
    return loc


HIT_JS = """el => { const b = el.getBoundingClientRect(); const x = b.x + b.width / 2, y = b.y + b.height / 2;
  const h = document.elementFromPoint(x, y);
  return `box=${Math.round(b.x)},${Math.round(b.y)},${Math.round(b.width)}x${Math.round(b.height)} vh=${innerHeight} `
    + `under=${h ? h.tagName.toLowerCase() + (h.id ? '#' + h.id : '') + (el.contains(h) ? '(inside)' : '(OTHER)') : 'none'}`; }"""


def _act(label, loc, how="click", **kw):
    """One labelled pointer act with a short timeout; a failure names the act
    and what lies under its point, so a red says which step and why."""
    try:
        getattr(loc, how)(timeout=5000, **kw)
    except Exception as e:
        try:
            where = loc.evaluate(HIT_JS)
        except Exception:
            where = "unreadable"
        raise _plan.Refused(f"{label}: {type(e).__name__} ({where})")


def _web_layers_open(page):
    page.wait_for_function("() => window.__jasTest !== undefined", timeout=HOOK_TIMEOUT_MS)
    if not page.evaluate("() => typeof window.__jasTest.state === 'function'"):
        raise _plan.Refused("window.__jasTest has no state()")
    svg = open(os.path.join(REPO, _plan.LAYERS_FIXTURE), encoding="utf-8").read()
    if not page.evaluate("([s, n]) => window.__jasTest.open(s, n)", [svg, os.path.basename(_plan.LAYERS_FIXTURE)]):
        raise _plan.Refused("window.__jasTest.open returned false")
    page.wait_for_timeout(300)
    tab = page.locator("#layers_panel_content_tab")
    if tab.count() != 1:
        raise _plan.Refused(f"{tab.count()} elements carry id 'layers_panel_content_tab'")
    tab.scroll_into_view_if_needed()
    _act("show the Layers tab", tab)
    page.wait_for_timeout(300)
    return _web_layers(page)


def _web_key(page, key):
    page.keyboard.press(key)
    page.wait_for_timeout(300)


def _web_r1(page, before):
    _act("R1 click the top layer", _web_row(page, [len(before["layers"]) - 1]))
    _act("R1 right-click the bottom layer's shape", _web_row(page, [0, 0]), button="right")
    page.wait_for_timeout(300)
    items = page.locator("#lp_row_menu > div")
    reply = menu_reply([(items.nth(i).inner_text().strip(), items.nth(i).get_attribute("data-enabled"))
                        for i in range(items.count())])
    dup = page.locator("#lp_row_menu > div[data-enabled='true']", has_text="Duplicate")
    if dup.count() == 1:
        _act("R1 choose Duplicate", dup)
    else:
        _web_key(page, "Escape")
    page.wait_for_timeout(300)
    return _plan.layers_r1_verdict(before, reply, _web_layers(page), (0, 0))


def _web_r4(page, before):
    n = len(before["layers"])
    _act("R4 click the top layer's shape", _web_row(page, [n - 1, 0]))
    _web_key(page, "Delete")
    control = _web_layers(page)
    if control["layers"][-1] != (before["layers"][-1][0], before["layers"][-1][1][1:]):
        return _plan.layers_r4_verdict(before, control, control, control)
    _web_key(page, "ControlOrMeta+z")
    _act("R4 click the top layer", _web_row(page, [n - 1]))
    for i in reversed(range(n - 1)):
        _act(f"R4 add layer {i}", _web_row(page, [i]), modifiers=["ControlOrMeta"])
    selected = _web_layers(page)
    _web_key(page, "Delete")
    return _plan.layers_r4_verdict(before, control, selected, _web_layers(page))


def _web_r5(page, before):
    _act("R5 click the top layer", _web_row(page, [len(before["layers"]) - 1]))
    clicked = _web_layers(page)
    _web_key(page, "ArrowDown")
    down = _web_layers(page)
    _web_key(page, "ArrowUp")
    return _plan.layers_r5_verdict(before, clicked, down, _web_layers(page))


def _web_r6(page, before):
    _act("R6 click the top layer", _web_row(page, [len(before["layers"]) - 1]))
    clicked = _web_layers(page)
    _web_key(page, "ControlOrMeta+a")
    return _plan.layers_r6_verdict(before, clicked, _web_layers(page))


def _web_r7(page, before):
    typed = "x"
    ren = lambda: _web_state(page, "panel.layers.renaming_element")
    names = lambda: [n for n, _ in _web_layers(page)["layers"]]
    _act("R7 double-click the top layer", _web_row(page, [len(before["layers"]) - 1]), how="dblclick")
    page.wait_for_timeout(300)
    dbl = ren()
    _web_key(page, typed)
    _web_key(page, "Escape")
    dbl_esc, dbl_names = ren(), names()
    _act("R7 click the bottom layer", _web_row(page, [0]))
    _web_key(page, "Enter")
    enter = ren()
    _web_key(page, typed)
    _web_key(page, "Enter")
    return _plan.layers_r7_verdict(before, typed, dbl, dbl_esc, dbl_names, enter, ren(), names())


WEB_LAYERS_RUN = {"R1": _web_r1, "R4": _web_r4, "R5": _web_r5, "R6": _web_r6, "R7": _web_r7}


def run_layers_case(br, case):
    ctx, page = br.page(True)
    try:
        return WEB_LAYERS_RUN[case](page, _web_layers_open(page))
    except _plan.Refused as e:
        return "REFUSED", str(e)
    except Exception as e:
        return "REFUSED", f"driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}"
    finally:
        ctx.close()


# ── --artboard-fill (row 270): Artboard Options' Fill dropdown (`ao_fill_dropdown`,
# a `select` whose bind is a computed expression) by the person's route: the
# Artboards tab, the row's Options button, White in the dropdown, OK; then the
# document's artboard fill by __jasTest.read().
ARTBOARD_FILL_WANT = "#ffffff"


def artboard_fill_verdict(before, after, want=ARTBOARD_FILL_WANT, what="fill", widget="the Fill dropdown's pick"):
    if before == want:
        return "REFUSED", f"the artboard's {what} is already {want!r}; the pick cannot be read"
    if after == before:
        return "FAIL", f"{widget} wrote nothing (the {what} stayed {before!r})"
    if after != want:
        return "FAIL", f"the {what} reads {after!r}, want {want!r}"
    return "PASS", ""


def artboard_fill_line(verdict, cases=None):
    """The fill case's verdict first; `cases` [(name, (status, detail))] add
    the control (a typed width, a `dialog.` bind) and the Size preset. The
    fill and the preset prove nothing about their selects unless the control
    passed: the line says CONTROL FAILED instead of FAIL then."""
    st, why = verdict
    line = f"ARTBOARDFILL {st}" + (f" ({why})" if why else "")
    for name, (cst, cwhy) in cases or []:
        line += f"; {name} {cst}" + (f" ({cwhy})" if cwhy else "")
    if cases and dict(cases).get("control", ("PASS", ""))[0] != "PASS":
        line = "ARTBOARDFILL CONTROL FAILED: " + line[len("ARTBOARDFILL "):]
    return line


def _artboard_fill(page, case="fill"):
    key = {"fill": "fill", "control": "width", "preset": "width"}[case]
    ab = lambda: (json.loads(page.evaluate("() => window.__jasTest.read()")).get("artboards") or [{}])[0].get(key)
    page.wait_for_function("() => window.__jasTest !== undefined", timeout=HOOK_TIMEOUT_MS)
    svg = open(os.path.join(REPO, _plan.LAYERS_FIXTURE), encoding="utf-8").read()
    if not page.evaluate("([s, n]) => window.__jasTest.open(s, n)", [svg, "artboard_fill.svg"]):
        raise _plan.Refused("window.__jasTest.open returned false")
    page.wait_for_timeout(300)
    before = ab()
    tab = page.locator("#artboards_panel_content_tab")
    if tab.count() != 1:
        raise _plan.Refused(f"{tab.count()} elements carry id 'artboards_panel_content_tab'")
    tab.scroll_into_view_if_needed()
    _act("show the Artboards tab", tab)
    page.wait_for_timeout(300)
    opt = page.locator("#ap_options")
    if opt.count() < 1:
        raise _plan.Refused("no artboard row has an Options button (#ap_options)")
    _act("open Artboard Options", opt.first)
    page.wait_for_timeout(400)
    if case == "control":
        w = page.locator("#ao_width input, input#ao_width").first
        try:
            w.fill("300", timeout=5000); w.press("Tab", timeout=5000)   # Enter would press OK itself (row 733)
        except Exception as e:
            raise _plan.Refused(f"type 300 into Width: {type(e).__name__}")
        want, what, widget = 300.0, "width", "the typed Width"
    else:
        wid, val = ("ao_fill_dropdown", "white") if case == "fill" else ("ao_preset", "letter")
        dd = page.locator("#" + wid)
        if dd.count() != 1:
            raise _plan.Refused(f"{dd.count()} elements carry id {wid!r}")
        try:
            dd.select_option(val, timeout=5000)
        except Exception as e:
            raise _plan.Refused(f"choose {val} in {wid}: {type(e).__name__}")
        want, what, widget = ((ARTBOARD_FILL_WANT, "fill", "the Fill dropdown's pick") if case == "fill"
                              else (612.0, "width", "the Size preset's pick (Letter)"))
    page.wait_for_timeout(300)
    _act("press OK", page.get_by_role("button", name="OK", exact=True).last)
    page.wait_for_timeout(400)
    after = ab()
    if isinstance(want, float):
        before, after = (float(before) if before is not None else None), (float(after) if after is not None else None)
    return artboard_fill_verdict(before, after, want, what, widget)


# ── --at (row 290): a panel step scoped to one foreach iteration, live. Two
# artboards (the fixture's, then New Artboard), Options pressed INSIDE
# iteration k of `ap_list`, Fill ▸ White, OK. Iteration k's artboard must turn
# white and the other must not; k=0 is the control for k=1. A subject already
# white could not show the step at all, so it is refused, not passed.
def at_verdict(before, after, k, want=ARTBOARD_FILL_WANT):
    if not isinstance(before, list) or not isinstance(after, list) or len(before) != 2 or len(after) != 2:
        return "REFUSED", f"expected two artboards before and after, read {before!r} -> {after!r}"
    if before[k] == want:
        return "REFUSED", f"artboard {k} was already {want} before the step: the subject cannot show it"
    other = 1 - k
    if after[k] != want:
        return "FAIL", f"artboard {k} read {after[k]!r}, not {want}"
    if after[other] != before[other]:
        return "FAIL", f"artboard {other} moved too ({before[other]!r} -> {after[other]!r}): the step was not scoped"
    return "PASS", ""


def at_line(cases):
    """`AT PASS` only when iteration 1 and its control, iteration 0, both pass."""
    sts = dict((k, st) for k, st, _ in cases)
    why = "; ".join(f"k={k}: {st}" + (f" ({d})" if d else "") for k, st, d in cases)
    ok = sts.get(1) == "PASS" and sts.get(0) == "PASS"
    return ("AT PASS" if ok else "AT " + ("REFUSED" if "REFUSED" in sts.values() else "FAIL")) + f" -- {why}"


def _at_check(page, k):
    fills = lambda: [a.get("fill") for a in (json.loads(page.evaluate("() => window.__jasTest.read()")).get("artboards") or [])]
    page.wait_for_function("() => window.__jasTest !== undefined", timeout=HOOK_TIMEOUT_MS)
    svg = open(os.path.join(REPO, _plan.LAYERS_FIXTURE), encoding="utf-8").read()
    if not page.evaluate("([s, n]) => window.__jasTest.open(s, n)", [svg, "at_check.svg"]):
        raise _plan.Refused("window.__jasTest.open returned false")
    page.wait_for_timeout(300)
    tab = page.locator("#artboards_panel_content_tab")
    if tab.count() != 1:
        raise _plan.Refused(f"{tab.count()} elements carry id 'artboards_panel_content_tab'")
    tab.scroll_into_view_if_needed()
    _act("show the Artboards tab", tab)
    page.wait_for_timeout(300)
    new = page.locator("#artboards_panel_content #ap_new")
    if new.count() != 1:
        raise _plan.Refused(f"{new.count()} New Artboard buttons (#ap_new)")
    _act("press New Artboard", new)
    page.wait_for_timeout(400)
    before = fills()
    root, where = scoped_root(page.locator("#artboards_panel_content"), [("ap_list", k)], "artboards_panel_content")
    opt = root.locator("#ap_options")
    if opt.count() != 1:
        raise _plan.Refused(f"{opt.count()} Options buttons in {where!r}")
    _act(f"open Artboard Options in {where}", opt)
    page.wait_for_timeout(400)
    dd = page.locator("#ao_fill_dropdown")
    if dd.count() != 1:
        raise _plan.Refused(f"{dd.count()} elements carry id 'ao_fill_dropdown'")
    try:
        dd.select_option("white", timeout=5000)
    except Exception as e:
        raise _plan.Refused(f"choose white in ao_fill_dropdown: {type(e).__name__}")
    page.wait_for_timeout(300)
    _act("press OK", page.get_by_role("button", name="OK", exact=True).last)
    page.wait_for_timeout(400)
    return at_verdict(before, fills(), k)


def run_at_check(br, k):
    ctx, page = br.page(True)
    try:
        return _at_check(page, k)
    except _plan.Refused as e:
        return "REFUSED", str(e)
    except Exception as e:
        return "REFUSED", f"driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}"
    finally:
        ctx.close()


# ── --fields: what a panel's field shows after a commit. A document read
# cannot see it: a refused word writes nothing, and the box went on showing it.
# A rect with a stroke is selected, then each row is typed and ended with
# Enter: (panel, widget, typed, shown), in this order. A number beyond its
# limits is moved to the limit; what is no number gives the box its value back.
FIELDS = [("gradient", "grad_angle_combo", "370", "180"),
          ("gradient", "grad_angle_combo", "abc", "180"),
          ("gradient", "grad_angle_combo", "", "180"),
          ("gradient", "grad_angle_combo", "45", "45"),
          ("gradient", "grad_aspect_combo", "0", "1"),
          ("stroke", "stk_weight", "3", "3 pt"),
          ("stroke", "stk_weight", "abc", "3 pt"),
          ("opacity", "op_opacity", "500", "100"),
          ("opacity", "op_opacity", "", "100")]


def fields_line(rows):
    """`FIELDS n/n` when every row showed what it should; a row is (its spec, shown)."""
    bad = [f"{p}.{w} {t!r} shows {got!r}, not {want!r}" for (p, w, t, want), got in rows if got != want]
    return f"FIELDS {len(rows) - len(bad)}/{len(FIELDS)}" + ("" if not bad else " -- " + "; ".join(bad))


def run_fields(br):
    ctx, page = br.page(True)
    try:
        page.wait_for_function("() => window.__jasTest !== undefined", timeout=HOOK_TIMEOUT_MS)
        with open(os.path.join(SVGS, "rect_with_stroke.svg"), encoding="utf-8") as f:
            if not page.evaluate("([s, n]) => window.__jasTest.open(s, n)", [f.read(), "fields.svg"]):
                raise _plan.Refused("window.__jasTest.open returned false")
        page.wait_for_timeout(300)
        page.evaluate("() => window.__jasTest.view(1, 0, 0)")
        page.wait_for_timeout(300)
        box = page.locator("#jas-canvas").bounding_box()
        page.mouse.click(box["x"] + 36, box["y"] + 18)
        page.wait_for_timeout(300)
        rows = []
        for row in FIELDS:
            panel, widget, typed, _ = row
            pid = f"{panel}_panel_content"
            if page.locator(f"#{pid}").count() == 0:
                tab = page.locator(f"#{pid}_tab")
                if tab.count() == 0:   # in no dock group: the Window menu opens it
                    page.get_by_text("Window", exact=True).and_(page.locator(".jas-menu-title")).dispatch_event("mousedown")
                    tab = page.locator(f"#menu_{panel}")
                _act(f"show the {panel} panel", tab)
                page.wait_for_timeout(300)
            field = page.locator(f"#{pid} input#{widget}, #{pid} #{widget} input")
            if field.count() != 1:
                raise _plan.Refused(f"{field.count()} fields {widget!r} in {pid}")
            _act(f"type into {widget}", field, how="fill", value=typed)
            field.press("Enter")
            page.wait_for_timeout(300)
            rows.append((row, page.locator(f"#{pid} input#{widget}, #{pid} #{widget} input").input_value()))
        return fields_line(rows)
    except _plan.Refused as e:
        return f"FIELDS REFUSED -- {e}"
    except Exception as e:
        return f"FIELDS REFUSED -- driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}"
    finally:
        ctx.close()


def run_artboard_fill(br, case="fill"):
    ctx, page = br.page(True)
    try:
        return _artboard_fill(page, case)
    except _plan.Refused as e:
        return "REFUSED", str(e)
    except Exception as e:
        return "REFUSED", f"driver error: {type(e).__name__}: {str(e).splitlines()[0] if str(e) else ''}"
    finally:
        ctx.close()


def run(args):
    menubar = _plan.load_menubar()
    menu_ids = menu_ids_by_path(menubar)
    paths = script_paths(args.only)
    br = Browser(args.url)
    lines = []
    dock = dock_cases = fit = layers = abfill = at = proposed = menus = fields = None
    try:
        absent, present = br.hook_present(False), br.hook_present(True)
        lines.append(f"HOOK without-flag={'PRESENT' if absent else 'absent'} with-flag={'present' if present else 'ABSENT'}")
        not_run = None
        if absent or not present:
            results, unmoved = [], 0
            not_run = "the hook check failed: " + lines[-1]
        else:
            results, unmoved, moved_by = [], 0, {}
            for p in paths:
                name = os.path.basename(p)[:-5]
                status, detail, moved = run_script(br, p, menubar, menu_ids, args.artifacts)
                results.append((name, status, detail))
                moved_by[name] = moved
                if status == "PASS" and moved is False:
                    unmoved += 1
                lines.append(f"{status} {name}" + (f" -- {detail}" if detail else ""))
            if WITNESS in [r[0] for r in results]:
                ws = dict((n, (s, d)) for n, s, d in results)[WITNESS]
                ok = ws[0] == "PASS" and moved_by.get(WITNESS) is True
                lines.append(f"WITNESS {WITNESS} {ws[0]} moved={moved_by.get(WITNESS)}")
                if not ok:
                    results = [(n, "REFUSED" if s == "PASS" else s, d) for n, s, d in results]
                    lines.append(f"WITNESS REFUSED: {WITNESS} did not pass with a moved read-back, so no PASS in this run is counted")
        if args.dock:
            dock_cases = [(k, e) + run_dock_case(br, k, e, v) for k, e, v in DOCK_CASES] if not not_run else []
            dock = dock_summary(dock_cases)
        if args.fit:
            fit = fit_line(run_fit(br)) if not not_run else "FIT NOT RUN (" + not_run + ")"
        if args.menus:
            menus = menus_line(run_menus(br)) if not not_run else "MENUS NOT RUN (" + not_run + ")"
        if args.fields:
            fields = run_fields(br) if not not_run else "FIELDS NOT RUN (" + not_run + ")"
        if args.layers:
            layer_cases = [] if not_run else [(c,) + run_layers_case(br, c) for c in _plan.LAYERS_CASES]
            for c, st, d in layer_cases:
                lines.append(f"{st} layers {c}" + (f" -- {d}" if d else ""))
            layers = _plan.layers_line(layer_cases)
        if args.proposed:
            if not_run:
                proposed = "PROPOSED NOT RUN (" + not_run + ")"
            else:
                pres = []
                for p in sorted(glob.glob(os.path.join(PROPOSED, "*.json"))):
                    if p.endswith(".expected.json"):
                        continue
                    st_, d_, _m = run_script(br, p, menubar, menu_ids, args.artifacts, scripts_dir=PROPOSED)
                    pres.append((os.path.basename(p)[:-5], st_, d_))
                proposed = proposed_line(pres)
        if args.at:
            at = ("AT NOT RUN (" + not_run + ")" if not_run else
                  at_line([(k,) + run_at_check(br, k) for k in (1, 0)]))
        if args.artboard_fill:
            abfill = ("ARTBOARDFILL NOT RUN (" + not_run + ")" if not_run else
                      artboard_fill_line(run_artboard_fill(br, "fill"),
                                         [(c, run_artboard_fill(br, c)) for c in ("control", "preset")]))
    finally:
        br.close()
    date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    first = receipt(results, args.head, date, not_run=not_run)
    body = [first, f"unmoved={unmoved} (PASSes whose read equals their opening read; a vacuity tell, not a failure)"]
    if dock is not None:
        body.append(dock + " (the --dock check: R1-2's live edge-dock arm; outside items=P/N on purpose)")
        body.append(preview_line(dock_cases) + " (the press and the snap preview the root draws mid-drag: hit = the element under the press point (tab, child:<tag>, other:<tag>#<id>, or offscreen:y<y>/vh<h>); start = dragstart events the window saw; via = after the band pass, up = just before the release, viaw/upw = the same read again after a settle wait; over = dragover events the window saw before the release; seen = each change in which edges draw it, by phase, with the release's own over/drop/dragend in order; ctl = a planted element with the preview style, read back (the reader's positive control); src = the pressed tab node still in the DOM at the release)")
    if abfill is not None:
        body.append(abfill + " (the --artboard-fill check: Artboard Options' Fill dropdown by the person's route, row 270)")
    if at is not None:
        body.append(at + " (the --at check: Options pressed inside iteration k of ap_list, Fill > White; k=0 is k=1's control, row 290)")
    if proposed is not None:
        body.append(proposed + " (the --proposed check: the scripts in test_fixtures/input_scripts_proposed, outside items=P/N on purpose, row 291)")
    if layers is not None:
        body.append(layers + " (the --layers check: the Mac harness's `layers` cases on the web, rows 256/264/266)")
    if fit is not None:
        body.append(fit + " (the --fit check: row 66's live arm; the dock's tab bars and sideways scroll under overlay and classic 16-px scrollbars)")
    if menus is not None:
        body.append(menus + " (the --menus check: rows 296/298; the Brushes panel menu, its last item and its submenu inside the window, wide and short)")
    if fields is not None:
        body.append(fields + " (the --fields check: what a panel's field shows after a commit)")
    body += lines
    print("\n".join(body))
    if args.receipt:
        with open(args.receipt, "w", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(body) + "\n")
    if args.advisory and args.receipt:
        return 0   # the verdict rides in the receipt; only a run that wrote none fails the step (jas, #836 review)
    dock_ok = dock_cases is None or (bool(dock_cases) and all(c[2] == "PASS" for c in dock_cases))
    fit_ok = fit is None or fit == f"FIT {len(FIT_CONDITIONS)}/{len(FIT_CONDITIONS)}"
    menus_ok = menus is None or menus == f"MENUS {len(MENUS_SIZES)}/{len(MENUS_SIZES)}"
    fields_ok = fields is None or fields == f"FIELDS {len(FIELDS)}/{len(FIELDS)}"
    return 0 if " verdict=GREEN " in first and dock_ok and fit_ok and menus_ok and fields_ok else 1


# ---------------------------------------------------------------------------
# The acts this channel delivers. A toolbar press, a state read and a dialog
# read (TESTING.md, row 50) have no web hook yet; they are refused by name,
# because answering a state read with the document, or skipping a press, would
# read as measured.
WEB_ACTS = {"open", "tool", "pointer", "key", "panel", "menu", "seed", "panel_menu", "dialog"}
WEB_READS = {"document", "dialog"}


def panel_menu_fields(act):
    """A planned panel_menu act (mac_l2_plan._plan_panel_menu) as (pid, tab,
    wpath, menu button id, item title), or Refused by name."""
    if len(act) != 6:
        raise _plan.Refused(f"a panel_menu act has 6 fields, not {len(act)}: {act!r}")
    _, pid, tab, wpath, menu_id, label = act
    return pid, tab, wpath, menu_id, label


def dialog_fields(act):
    """A planned dialog act (mac_l2_plan._plan_dialog) as (dialog id, its box's
    DOM id, widget, event, value), or Refused by name."""
    if len(act) != 8:
        raise _plan.Refused(f"a dialog act has 8 fields, not {len(act)}: {act!r}")
    _, did, box_id, wid, event, value, _label, _wtype = act
    return did, box_id, wid, event, value


def seed_reply(text):
    """None when the hook's seed answered {"seeded": n}; else the refusal."""
    try:
        r = json.loads(text or "")
    except ValueError:
        return f"the app's seed answered {text!r}, not JSON"
    if isinstance(r, dict) and isinstance(r.get("refused"), str):
        return "seed REFUSED " + r["refused"]
    if isinstance(r, dict) and set(r) == {"seeded"} and isinstance(r["seeded"], int):
        return None
    return f"the app's seed answered {text!r}"


def dialog_open(text):
    """The open dialog's id (or None) from the hook's dialog reply, or Refused."""
    try:
        r = json.loads(text or "")
    except ValueError:
        r = None
    if not (isinstance(r, dict) and set(r) == {"dialog"}):
        raise _plan.Refused(f"the app's dialog read is {text!r}, not {{\"dialog\": <id or null>}}")
    return r["dialog"]


def panel_fields(act):
    """A planned panel act as (pid, tab, wpath, widget, event, value), read
    by its plan's shape (mac_l2_plan.plan's docstring), or Refused by name.
    The one place this channel reads that shape, so the self-test drives it
    over every planned act of the corpus: on 11-26 the plan grew a field
    (row 281's `scope`) and an unpack inline in the run raised on all 116."""
    _, pid, tab, wpath, widget, event, value, _label, _wtype, scope = act
    return pid, tab, wpath, widget, event, value, parse_scope(scope)


FOREACH_ID = re.compile(r"[A-Za-z0-9_-]+")


def parse_scope(scope):
    """A panel act's `scope` (row 281: `["<foreach id>#<k>", ...]`, outermost
    first) as [(foreach id, k)], or Refused by name for any entry that is not
    exactly one id (letters, digits, `_`, `-`: it goes into a CSS selector),
    one `#`, and a non-negative integer."""
    out = []
    for entry in scope or []:
        name, sep, k = str(entry).partition("#")
        if not sep or not FOREACH_ID.fullmatch(name) or not k.isdigit():
            raise _plan.Refused(f"scope entry {entry!r} is not '<foreach id>#<k>'")
        out.append((name, int(k)))
    return out


def layer_selector(foreach_id, k):
    """Row 290: iteration k of an identified foreach drawn by Path B
    (`render_panel_absolute`), which draws it as a layer whose id is
    `<foreach id>#<k>`, Swift's scheme (row 281). The `#` is why it is an
    attribute selector and not `#id`."""
    return f'[id="{foreach_id}#{k}"]'


def iteration_selector(foreach_id, k):
    """Iteration k of an identified foreach drawn by the flow renderer
    (`render_repeat`), which draws the foreach as div#<id> and each iteration
    as that div's direct child, so the k-th iteration is its (k+1)-th child."""
    return f"#{foreach_id} > :nth-child({k + 1})"


def scoped_root(root, iterations, where):
    """Narrow `root` (a Playwright locator) to the iteration a step's `at`
    names, one level per enclosing foreach. The web draws an iteration one of
    two ways, and each is read by its own structure, never by layout: a Path B
    layer `<foreach id>#<k>` (row 290), else the flow renderer's container
    `#<foreach id>` and its (k+1)-th child. Refused by name: a layer drawn
    twice, both forms at once, a container that is not exactly one, and an
    iteration that is not drawn."""
    for name, k in iterations:
        layers = root.locator(layer_selector(name, k))
        conts = root.locator(f"#{name}")
        nl, nc = layers.count(), conts.count()
        if nl > 1:
            raise _plan.Refused(f"{nl} iteration layers carry id '{name}#{k}' in {where!r}")
        if nl == 1 and nc > 0:
            raise _plan.Refused(f"{name!r} in {where!r} is drawn both as a layer and as {nc} container(s)")
        if nl == 1:
            it = layers
        else:
            if nc != 1:
                raise _plan.Refused(f"{nc} foreach containers and no layer '{name}#{k}' carry {name!r} in {where!r}")
            it = root.locator(iteration_selector(name, k))
            if it.count() != 1:
                raise _plan.Refused(f"iteration {k} of {name!r} in {where!r} is not drawn")
        root, where = it, f"{name}#{k}"
    return root, where


def proposed_line(results):
    """Row 291: the --proposed body line over [(name, status, detail)]:
    `PROPOSED PASS` only when there is at least one script and every one
    passed; else FAIL, or REFUSED when any was refused, naming each. An empty
    directory (every proposed script admitted) is `PROPOSED NONE`, never a
    pass."""
    if not results:
        return "PROPOSED NONE -- the proposed directory holds no script"
    sts = [st for _, st, _ in results]
    v = "PASS" if all(st == "PASS" for st in sts) else ("REFUSED" if "REFUSED" in sts else "FAIL")
    return f"PROPOSED {v} -- " + "; ".join(f"{n}: {st}" + (f" ({d})" if d else "") for n, st, d in results)


def undelivered(act):
    """None if this channel delivers `act`, else the refusal naming it."""
    if act[0] in WEB_ACTS or (act[0] == "read" and act[1] in WEB_READS):
        return None
    return f"the web channel does not deliver a {' '.join(map(str, act[:2]))} act yet"


def self_test():
    fails = []

    def check(cond, what):
        if not cond:
            fails.append(what)

    # The web runs every SHARED layers case, and only those (row 359: R8 and R9
    # once joined the shared list and the web lane read KeyError 'R8' in CI).
    check(set(WEB_LAYERS_RUN) == set(_plan.LAYERS_CASES),
          f"the web's layers cases {sorted(WEB_LAYERS_RUN)} are the shared list {sorted(_plan.LAYERS_CASES)}")
    # The layers check (row 266): the web's open row menu, reduced to the Mac
    # FIFO `menu` reply's form, which mac_l2_plan.layers_r1_verdict reads.
    check(menu_reply([("Options for Layer...", "false"), ("Duplicate", "true")]) ==
          {"open": True, "menu": [{"title": "Options for Layer...", "enabled": False},
                                  {"title": "Duplicate", "enabled": True}]},
          "menu_reply keeps order, titles and enabled")
    check(menu_reply([]) == {"open": False, "menu": []}, "no items read is a closed menu, never an open empty one")
    check(menu_reply([("", None)])["menu"] == [], "a separator (no text, no data-enabled) is dropped")
    check(row_dom_id([1, 0]) == "lp_row_1_0" and row_dom_id([0]) == "lp_row_0",
          "the row id is renderer.rs's lp_row_<path joined by _>")
    # --artboard-fill (row 270): Artboard Options' Fill dropdown, by the person's route.
    check(artboard_fill_verdict("transparent", "#ffffff") == ("PASS", ""), "white written: PASS")
    check(artboard_fill_verdict("transparent", "transparent") ==
          ("FAIL", "the Fill dropdown's pick wrote nothing (the fill stayed 'transparent')"), "nothing written: FAIL by name")
    check(artboard_fill_verdict("#ffffff", "#ffffff")[0] == "REFUSED", "a start already white cannot test the pick")
    check(artboard_fill_verdict("transparent", "#000000")[0] == "FAIL", "the wrong preset: FAIL")
    check(artboard_fill_line(("FAIL", "x"), [("control", ("PASS", "")), ("preset", ("FAIL", "y"))])
          == "ARTBOARDFILL FAIL (x); control PASS; preset FAIL (y)", "the line carries the control and the preset")
    check(artboard_fill_line(("FAIL", "x"), [("control", ("FAIL", "z"))]).startswith("ARTBOARDFILL CONTROL FAILED: FAIL (x)"),
          "a failed control voids the reading, by name")
    check(artboard_fill_line(("PASS", "")) == "ARTBOARDFILL PASS"
          and artboard_fill_line(("FAIL", "x")) == "ARTBOARDFILL FAIL (x)", "the line names its verdict")

    menubar = _plan.load_menubar()
    paths = script_paths()
    check(len(paths) > 0, "the corpus is not empty")
    planned = refused = panel_acts = 0
    for p in paths:
        with open(p, encoding="utf-8") as f:
            s = json.load(f)
        try:
            acts = _plan.plan(s, menubar, _plan.load_spec(s))
            planned += 1
            for a in acts:
                if a[0] == "open":
                    check(os.path.exists(os.path.join(SVGS, a[1])), f"{p}: setup {a[1]} exists")
                if a[0] == "key":
                    try:
                        key_chord(a[1], a[2])
                    except _plan.Refused as e:
                        fails.append(f"{p}: {e}")
                if a[0] == "panel":
                    panel_acts += 1
                    try:
                        panel_fields(a)
                    except Exception as e:  # noqa: BLE001 - any raise is the defect
                        fails.append(f"{p}: the panel act does not read: {type(e).__name__}: {e}")
            check(os.path.exists(os.path.join(SCRIPTS, expected_name(s))), f"{p}: expected exists")
        except _plan.Refused:
            refused += 1
    check(WITNESS in [os.path.basename(p)[:-5] for p in paths], f"the witness {WITNESS} is in the corpus")
    check(expected_name({"expected_json": "a", "expected_json_curves": "b"}) == "b" and expected_name({"expected_json": "a"}) == "a",
          "the web app's own expected values win where a script has them")
    # The floor: the corpus reaches the reader (a count of 0 would make the
    # arm above vacuous), and a scope the web cannot find is refused by name.
    check(panel_acts > 0, f"the corpus plans panel acts for panel_fields to read ({panel_acts})")
    pa = ("panel", "p_panel", "p_panel_tab", None, "w", "click", None, None, "button")
    try:
        check(panel_fields(pa + ([],)) == ("p_panel", "p_panel_tab", None, "w", "click", None, []),
              "a panel act with no scope reads as its six fields and no iterations")
        # Row 290: the web delivers `at`. A foreach renders as div#<foreach id>
        # with each iteration as its direct child, so iteration k is that
        # div's (k+1)-th child; nested foreaches chain, outermost first.
        check(panel_fields(pa + (["outer#1", "inner#2"],))[6] == [("outer", 1), ("inner", 2)],
              "a scoped panel act reads its iterations, outermost first")
        check(iteration_selector("ap_list", 0) == "#ap_list > :nth-child(1)"
              and iteration_selector("ap_list", 3) == "#ap_list > :nth-child(4)",
              "iteration k is the foreach container's (k+1)-th direct child")
        check(layer_selector("ap_list", 1) == '[id="ap_list#1"]',
              "a Path B iteration is the layer whose id is <foreach id>#<k> (row 290)")

        # scoped_root's choice between the two forms, over a fake locator that
        # answers count() per selector (each nested root keys on its path).
        class Fake:
            def __init__(self, counts, path=""):
                self.counts, self.path = counts, path

            def locator(self, sel):
                return Fake(self.counts, self.path + " " + sel)

            def count(self):
                return self.counts.get(self.path.strip(), 0)

        def scoped(counts, its):
            try:
                r, where = scoped_root(Fake(counts), its, "p")
                return f"{where} @{r.path.strip()}"
            except _plan.Refused as e:
                return f"REFUSED: {e}"

        L1, C, N1 = '[id="ap_list#1"]', "#ap_list", "#ap_list > :nth-child(2)"
        check(scoped({L1: 1}, [("ap_list", 1)]) == f"ap_list#1 @{L1}", "a Path B layer is the iteration")
        check(scoped({C: 1, N1: 1}, [("ap_list", 1)]) == f"ap_list#1 @{N1}", "no layer: the flow container's child")
        check(scoped({L1: 2}, [("ap_list", 1)]).startswith("REFUSED: 2 iteration layers"), "a layer drawn twice is refused")
        check(scoped({L1: 1, C: 1}, [("ap_list", 1)]).startswith("REFUSED: 'ap_list' in 'p' is drawn both"),
              "both forms at once is refused, never a choice")
        check(scoped({}, [("ap_list", 1)]).startswith("REFUSED: 0 foreach containers and no layer 'ap_list#1'"),
              "neither form is refused by name")
        check(scoped({C: 1}, [("ap_list", 1)]).startswith("REFUSED: iteration 1 of 'ap_list'"),
              "a flow iteration that is not drawn is refused")
        nested = {'[id="o#0"]': 1, '[id="o#0"] [id="i#2"]': 1}
        check(scoped(nested, [("o", 0), ("i", 2)]) == 'i#2 @[id="o#0"] [id="i#2"]',
              "nested layers narrow outermost first, the inner looked up inside the outer")
    except Exception as e:  # noqa: BLE001
        fails.append(f"a panel act does not read: {type(e).__name__}: {e}")
    w, t = ARTBOARD_FILL_WANT, "transparent"
    check(at_verdict([t, t], [t, w], 1) == ("PASS", ""), "--at: iteration 1 turns white and iteration 0 does not")
    check(at_verdict([t, t], [w, t], 1)[0] == "FAIL", "--at: the WRONG iteration turning white fails")
    check(at_verdict([t, t], [w, w], 1)[0] == "FAIL", "--at: both turning white fails (the step was not scoped)")
    check(at_verdict([t, t], [t, t], 1)[0] == "FAIL", "--at: nothing turning white fails")
    check(at_verdict([t, w], [t, w], 1)[0] == "REFUSED", "--at: a subject already white is refused, never passed")
    check(at_verdict([t], [t, w], 1)[0] == "REFUSED", "--at: not two artboards is refused")
    right = [(r, r[3]) for r in FIELDS]
    check(fields_line(right) == f"FIELDS {len(FIELDS)}/{len(FIELDS)}"
          and "'abc' shows 'abc', not '180'" in fields_line([right[0], (FIELDS[1], "abc")] + right[2:])
          and not fields_line(right[1:]).startswith(f"FIELDS {len(FIELDS)}/"),
          "fields: every row is judged by what the box shows, and a row that did not run is not a pass")
    check(at_line([(1, "PASS", ""), (0, "PASS", "")]).startswith("AT PASS")
          and at_line([(1, "PASS", ""), (0, "FAIL", "x")]).startswith("AT FAIL")
          and at_line([(1, "REFUSED", "y"), (0, "PASS", "")]).startswith("AT REFUSED"),
          "--at: the line passes only when both iterations pass, and names a refusal")
    for bad in (["ap_list"], ["ap_list#"], ["ap_list#x"], ["ap_list#-1"], ["#1"], ["a#1#2"], ['a"]#1'], ["a b#1"]):
        try:
            parse_scope(bad)
            fails.append(f"a malformed scope {bad} is refused by name")
        except _plan.Refused as e:
            check(bad[0] in str(e), f"the refusal names the malformed scope {bad} ({e})")
        except Exception as e:  # noqa: BLE001
            fails.append(f"a malformed scope {bad} raises {type(e).__name__}, not a refusal: {e}")
    ids = menu_ids_by_path(menubar)
    check(ids.get(tuple(_plan.menu_paths(menubar)["menu_group"])) == "menu_group", "a menu path maps back to its id")
    for a in (("toolbar", "btn_arrow_slot", 400), ("read", "state", ("active_tool",), "{}")):
        check(undelivered(a) is not None and str(a[1]) in undelivered(a), f"{a[:2]} is refused by name")
    check(undelivered(("read", "document")) is None, "a document read is delivered")
    # Row 291: seed, panel_menu, the dialog step and the dialog read are
    # delivered, and both Artboard Options scripts (admitted in row 284) plan
    # to acts the web delivers, each of the four kinds at least once.
    check(undelivered(("read", "dialog", None)) is None, "a dialog read is delivered")
    kinds = set()
    for fp in ("fill_white", "preset_a4"):
        sp = os.path.join(SCRIPTS, f"artboard_options.{fp}.json")
        with open(sp, encoding="utf-8") as fh:
            sc = json.load(fh)
        try:
            pa = _plan.plan(sc, menubar, _plan.load_spec(sc))
            bad = [a[:2] for a in pa if undelivered(a)]
            check(not bad, f"{fp}: every act is delivered (undelivered: {bad})")
            kinds |= {a[0] if a[0] != "read" else "read " + a[1] for a in pa}
        except _plan.Refused as e:
            fails.append(f"{fp} is refused by the plan: {e}")
    check({"seed", "panel_menu", "dialog", "read dialog"} <= kinds, f"the Artboard Options scripts exercise all four ({sorted(kinds)})")
    check(proposed_line([("a", "PASS", ""), ("b", "PASS", "")]) == "PROPOSED PASS -- a: PASS; b: PASS",
          "--proposed passes only when every proposed script passes")
    check(proposed_line([("a", "PASS", ""), ("b", "FAIL", "x")]).startswith("PROPOSED FAIL -- a: PASS; b: FAIL (x)"),
          "--proposed names a failing script and its reason")
    check(proposed_line([("a", "FAIL", ""), ("b", "REFUSED", "y")]).startswith("PROPOSED REFUSED"),
          "--proposed reads REFUSED when any script was refused")
    check(proposed_line([]).startswith("PROPOSED NONE"), "--proposed with no script reads NONE, never a pass")
    check(seed_reply('{"seeded": 1}') is None, "a seeded reply passes")
    check(seed_reply('{"refused": "UndeclaredPanelKey p.k"}') == "seed REFUSED UndeclaredPanelKey p.k",
          "a refused seed is refused by name, carrying the app's reason")
    for odd in ("", "x", '{"seeded": "1"}', '{"seeded": 1, "x": 2}', "[]"):
        check(seed_reply(odd) is not None, f"an odd seed reply {odd!r} is never a pass")
    check(dialog_open('{"dialog": "artboard_options"}') == "artboard_options" and dialog_open('{"dialog": null}') is None,
          "the dialog read gives the open id or None")
    for odd in ("", '{"dialog": 1, "x": 2}', '"artboard_options"'):
        try:
            dialog_open(odd)
            fails.append(f"an odd dialog reply {odd!r} is refused by name")
        except _plan.Refused:
            pass
    check(panel_menu_fields(("panel_menu", "p_c", "p_c_tab", None, "p_c_menu", "Options..."))
          == ("p_c", "p_c_tab", None, "p_c_menu", "Options..."), "a panel_menu act reads as its five fields")
    check(dialog_fields(("dialog", "d", "d_dialog", "w", "commit", "white", "White", "select"))
          == ("d", "d_dialog", "w", "commit", "white"), "a dialog act reads as its five fields")
    for short in (("panel_menu", "p"), ("dialog", "d", "d_dialog")):
        try:
            (panel_menu_fields if short[0] == "panel_menu" else dialog_fields)(short)
            fails.append(f"a short {short[0]} act is refused by name")
        except _plan.Refused:
            pass
    check(undelivered(("pointer", "press", 0, 0, False, ())) is None, "a pointer act is delivered")
    check(key_chord("Z", ("ctrl",)) == "Control+Z", "ctrl is Control")
    check(key_chord("Delete", ()) == "Delete", "named keys pass through")
    check(key_chord("v", ()) == "v", "a bare letter is lower case")
    try:
        key_chord("F13", ())
        fails.append("an unnamed key is refused")
    except _plan.Refused:
        pass
    # The read-back over each REAL expected that names minted ids: the app's
    # read is that file with a fresh id at each token, built from the file's
    # bytes, never typed. Where the file names no artboards (boolean.divide) the
    # read also carries the open's, in front; where it names its own
    # (artboard.alt_drag_duplicates) the open added none.
    import re as _re
    minted_files = sorted(ef for ef in glob.glob(os.path.join(SCRIPTS, "*.expected.json"))
                          if '"id":"<minted>"' in open(ef, encoding="utf-8").read())
    check(len(minted_files) >= 1, "the corpus has an expected that names a minted id (boolean.divide)")
    tokens = []
    for mf in minted_files:
        mwant = open(mf, encoding="utf-8").read().strip()
        k = [0]

        def fresh(_m):
            k[0] += 1
            return '"id":"%s"' % ("m%07d" % k[0])
        app_read = _re.sub(r'"id":"<minted>"', fresh, mwant)
        if '"artboards":' not in mwant:
            app_read = '{"artboards":[{"fill":"transparent","id":"pfj2j82z","name":"Artboard 1","x":0.0}],' + app_read[1:]
        tokens.append(k[0])
        check(app_read != mwant, f"{os.path.basename(mf)}: the synthetic read differs from the expected")
        try:
            check(_plan.read_back(app_read, mwant) == mwant, f"{os.path.basename(mf)}: fresh ids read back as the expected")
        except _plan.Refused as e:
            fails.append(f"{os.path.basename(mf)}: fresh ids refused: {e}")
    check(max(tokens, default=0) >= 2, "some expected names two minted ids, so their being distinct is read")
    D = "2026-11-06T00:00:00Z"
    names = [os.path.basename(p)[:-5] for p in paths]
    allpass = [(n, "PASS", "") for n in names]
    check(receipt(allpass, "7f78b29c0000", D) == f"UI-NIGHTLY v1 suite=web.live verdict=GREEN items={len(names)}/{len(names)} panels=- "
          f"head=7f78b29c scope=full date={D}", "every script passing is GREEN over the full corpus, in the shared grammar")
    mixed = [(names[0], "PASS", ""), (names[1], "FAIL", ""), (names[2], "REFUSED", "")]
    check(" verdict=RED(fail=1 refused=1) items=1/3 " in receipt(mixed, "7f78b29c", D) and " scope=partial " in receipt(mixed, "7f78b29c", D),
          "a partial run is RED with its counts and scope=partial")
    check(" verdict=NOT RUN(the hook check failed] x) " in receipt([], "7f78b29c", D, not_run="the hook check failed) x")
          and f" items=0/{len(names)} " in receipt([], "7f78b29c", D, not_run="x"), "a refused run is NOT RUN over the corpus, never 0/0")
    try:
        receipt([], "7f78b29c", D)
        fails.append("an empty run with no reason is refused")
    except ValueError:
        pass
    # --dock (R1-2's live arm): its reader, cases and verdict are mac_l2_plan's
    # and self-test there. Here, only that the drop points fit this viewport.
    band = snap_distance()
    for e in DOCK_EDGES:
        px, py = dock_point(e, VIEWPORT["width"], VIEWPORT["height"], band)
        check(0 < px < VIEWPORT["width"] and 0 < py < VIEWPORT["height"], f"the {e} drop point is inside the viewport")
    # R1-2h (flask's 787): Chromium holds back the dragover for a drag's LAST
    # mouse move until the next input event, so a stepped move must end with
    # one more move to the same point, or the app never sees the target mid-drag.
    class _Mouse:
        def __init__(self):
            self.calls = []

        def move(self, x, y, steps=1):
            self.calls.append((x, y, steps))

    class _Page:
        def __init__(self):
            self.mouse = _Mouse()
    fake = _Page()
    drag_to(fake, 4, 450)
    check(fake.mouse.calls == [(4, 450, DRAG_STEPS), (4, 450, 1)],
          f"drag_to steps to the point, then moves to it once more (calls {fake.mouse.calls})")
    # R1-2h: the snap preview, read mid-drag from the DOM (flask's 775).
    w, rgb = snap_preview_style()
    check(w > 0 and rgb.startswith("rgb("), f"the preview style reads from app.rs ({w}px {rgb})")
    check(hex_to_rgb("#4a90d9") == "rgb(74, 144, 217)", "hex_to_rgb writes the computed-style form")
    check(preview_label([]) == "none" and preview_label(["left", "left"]) == "left"
          and preview_label(["bottom", "left"]) == "bottom+left", "preview_label: none, dedup, sorted")
    five = [("stroke", "left", "PASS", "", {"up": "left", "src": "kept"}),
            ("layers", "bottom", "FAIL", "x", {"up": "none", "src": "gone"}),
            ("align", None, "PASS", "", {"via": "left", "up": "left"})]
    check(dock_summary(five) == "DOCK RED 2/3 (FAIL layers->bottom: x)", "dock_summary reads cases that carry a preview")
    # --fit (row 66): the reader refuses a read that could not have failed.
    good = {"bars": 5, "bad": 0, "hscroll": 0, "vbar": 0}
    goodc = {"bars": 5, "bad": 0, "hscroll": 0, "vbar": 16}
    check(fit_line({"overlay": good, "classic": goodc}) == "FIT 2/2", "both conditions fitting is FIT 2/2")
    check(fit_line({"overlay": good, "classic": dict(goodc, hscroll=1)}) == "FIT RED 1/2 (FAIL classic: bad=0 hscroll=1)",
          "a classic-bar sideways scroll is RED and names its condition")
    check(fit_line({"overlay": dict(good, bad=2), "classic": goodc}) == "FIT RED 1/2 (FAIL overlay: bad=2 hscroll=0)",
          "a tab bar past the dock is RED")
    check(fit_line({"overlay": dict(good, bars=0), "classic": goodc}).startswith("FIT NOT RUN (overlay: no tab bar found"),
          "no tab bar found is NOT RUN, never a pass over nothing")
    check(fit_line({"overlay": good, "classic": dict(goodc, vbar=0)}).startswith("FIT NOT RUN (classic: the dock shows no scrollbar width"),
          "classic bars that did not take are NOT RUN, never an overlay read under the classic label")
    check(fit_line({}) == "FIT NOT RUN (no condition read)", "no readings is NOT RUN")
    # --menus (rows 296/298). The rects are the probe's own readings: main
    # be311876 (the defect) and the fix's local build, 11-27.
    def _bx(x, y, w, h):
        return {"x": x, "y": y, "width": w, "height": h}
    mgood = {(1400, 900): {"flyout": _bx(1176, 59, 211, 623), "last": _bx(1181, 650, 201, 28),
                           "submenu": _bx(1001, 586, 180, 38), "held": True},
             (900, 560): {"flyout": _bx(676, 0, 211, 560), "last": _bx(681, 528, 201, 28),
                          "submenu": _bx(501, 522, 180, 38), "held": True}}
    check(menus_line(mgood) == "MENUS 2/2", f"the fix's readings are MENUS 2/2 ({menus_line(mgood)})")
    mmain = {(1400, 900): {"flyout": _bx(1207, 59, 211, 623), "last": _bx(1212, 650, 201, 28),
                           "submenu": None, "held": False},
             (900, 560): {"flyout": _bx(707, 0, 211, 623), "last": _bx(712, 590, 201, 28),
                          "submenu": None, "held": False}}
    check(menus_line(mmain) == "MENUS RED 0/2 (1400x900: flyout off right 18, last off right 13, no submenu beside the flyout; "
                               "900x560: flyout off right 18 bottom 63, last off right 13 bottom 58, no submenu beside the flyout)",
          f"main's readings are RED and name every edge ({menus_line(mmain)})")
    check(menus_line({**mgood, (900, 560): dict(mgood[(900, 560)], held=False)})
          == "MENUS RED 1/2 (900x560: submenu closed when the mouse moved into it)",
          "a submenu that closes on the way into it is RED")
    check(menus_line({**mgood, (1400, 900): dict(mgood[(1400, 900)], submenu=_bx(1300, 586, 180, 38))})
          == "MENUS RED 1/2 (1400x900: submenu off right 80)", "a submenu past the right edge is RED")
    check(menus_line({(1400, 900): mgood[(1400, 900)]}) == "MENUS NOT RUN (900x560: not read)",
          "a missing window size is NOT RUN, never a PASS of the one read")
    check(menus_line({**mgood, (1400, 900): {"error": "no rect for x"}}) == "MENUS NOT RUN (1400x900: no rect for x)",
          "an error is NOT RUN and names itself")
    check(menus_line({**mgood, (900, 560): dict(mgood[(900, 560)], last=None)})
          == "MENUS NOT RUN (900x560: the flyout or its last item has no rect)", "an unread rect is NOT RUN")
    check(menus_line({}) == "MENUS NOT RUN (no condition read)", "no readings is NOT RUN")
    check(fit_line({"overlay": dict(good, cut=["input#prop_x 131/90"]), "classic": goodc})
          == "FIT RED 1/2 (FAIL overlay: bad=0 hscroll=0 cut=1 [input#prop_x 131/90])",
          "a control drawn past its cell on ANY dock tab is RED and named (row 193)")
    check(fit_line({"overlay": dict(good, hscroll=1, who=["div#x[245/238] by input#y+7"]), "classic": goodc})
          == "FIT RED 1/2 (FAIL overlay: bad=0 hscroll=1 [div#x[245/238] by input#y+7])", "a RED names the scroller and what overruns it")
    check(preview_line(five) == "DOCK PREVIEW stroke->left[up=left src=kept] layers->bottom[up=none src=gone] align->float[via=left up=left]",
          "preview_line names every case, PASS included, in the order via, up, src")
    check(preview_line([]) == "DOCK PREVIEW NOT RUN", "no case is NOT RUN")
    # R1-2h positive control (flask's 779: a PASSING snap read up=none). The
    # instrument fields ride in a fixed order after via/up, before src.
    six = [("stroke", "left", "PASS", "", {"src": "kept", "seen": "release:left", "ctl": "left", "over": 11, "up": "none"})]
    check(preview_line(six) == "DOCK PREVIEW stroke->left[up=none over=11 seen=release:left ctl=left src=kept]",
          "preview_line orders up, over, seen, ctl, src whatever the dict order")
    check(seen_label([]) == "none", "seen_label: no preview mutation at all is none")
    check(seen_label([["drag", "left"], ["release", "none"]]) == "drag:left,release:none",
          "seen_label keeps every transition, phase first, in order")
    check(seen_label([["drag", "left"], ["drag", "left"]]) == "drag:left",
          "seen_label drops a repeat of the same phase and label")
    # R1-2h press reading (flask's 781: layers->bottom saw over=0, no drag
    # session at all). hit names what the press point lands on; start counts
    # dragstart. Both lead the case, because nothing after them counts when
    # the press missed the tab.
    seven = [("layers", "bottom", "FAIL", "x", {"src": "kept", "start": 0, "hit": "offscreen:y1012/vh900", "over": 0})]
    check(preview_line(seven) == "DOCK PREVIEW layers->bottom[hit=offscreen:y1012/vh900 start=0 over=0 src=kept]",
          "preview_line leads with hit and start, then the drag fields")
    # flask's 784: layers' press point was 187 px below the viewport. The tab
    # is scrolled into view BEFORE its box is read, so the press lands on it.
    import inspect
    drag_src = inspect.getsource(run_dock_drag)
    si, bi = drag_src.find("tab.scroll_into_view_if_needed()"), drag_src.find("tab.bounding_box()")
    check(0 <= si < bi, "run_dock_drag scrolls the tab into view before it reads the tab's box")
    # flask's 784: stroke's preview drew only on the release's own dragover.
    # viaw/upw re-read the preview SETTLE_MS after the move, before the release,
    # so "drawn late" and "not drawn by a drag-phase dragover" read apart.
    eight = [("align", None, "PASS", "", {"upw": "none", "viaw": "left", "up": "none", "via": "none", "hit": "tab"})]
    check(preview_line(eight) == "DOCK PREVIEW align->float[hit=tab via=none viaw=left up=none upw=none]",
          "preview_line puts each settled read right after its immediate one")
    check(0 < SETTLE_MS <= 500, "the settle wait is a fraction of a second")
    check(press_label({"where": "tab"}) == "tab", "press_label: the tab itself")
    check(press_label({"where": "child", "tag": "SPAN"}) == "child:span", "press_label: a descendant, by tag")
    check(press_label({"where": "other", "tag": "DIV", "id": "pane-3"}) == "other:div#pane-3",
          "press_label: another element, by tag and id")
    check(press_label({"where": "other", "tag": "DIV", "id": ""}) == "other:div", "press_label: another element with no id")
    check(press_label({"where": "offscreen", "y": 1012.4, "vh": 900}) == "offscreen:y1012/vh900",
          "press_label: a press point outside the viewport names its y and the height")
    check(press_label({"where": "other", "tag": None, "id": ""}) == "other:null", "press_label: no element at the point")
    for bad in ({}, {"where": "nowhere"}):
        try:
            press_label(bad)
            check(False, f"press_label refuses {bad!r}")
        except _plan.Refused:
            pass
    check(" " not in press_label({"where": "other", "tag": "DIV", "id": "a b"}),
          "press_label keeps the token whitespace-free (the line is split on spaces)")
    try:
        snap_preview_style("let snap_left = 1;")
        check(False, "a source with no preview lets refuses")
    except _plan.Refused:
        pass
    print(f"web_l2_driver self-test: {len(paths)} scripts, {planned} planned, {refused} refused by the plan; "
          f"{len(fails)} failure(s)")
    for f in fails:
        print("  FAIL", f)
    return 1 if fails else 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--url")
    ap.add_argument("--receipt")
    ap.add_argument("--head")
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--artifacts")
    ap.add_argument("--dock", action="store_true",
                    help="also drag two dock tabs into the left and bottom snap bands (R1-2)")
    ap.add_argument("--fit", action="store_true",
                    help="also read the dock's fit under overlay and classic scrollbars (row 66)")
    ap.add_argument("--at", action="store_true",
                    help="also drive a panel step scoped to one foreach iteration (Artboards Options in row k) and read it (row 290)")
    ap.add_argument("--proposed", action="store_true",
                    help="also run the PROPOSED scripts into one receipt body line, outside the corpus count (row 291)")
    ap.add_argument("--artboard-fill", action="store_true",
                    help="also pick White in Artboard Options' Fill dropdown and read the artboard (row 270)")
    ap.add_argument("--layers", action="store_true",
                    help="also run the Layers tree cases R1 R4-R7 on the shared verdicts (row 266)")
    ap.add_argument("--menus", action="store_true",
                    help="also read the Brushes panel menu and its submenu against a wide and a short window (rows 296/298)")
    ap.add_argument("--fields", action="store_true",
                    help="also type numbers beyond their limits and words into panel fields, and read what they show")
    ap.add_argument("--advisory", action="store_true",
                    help="exit 0 once the receipt is written; the verdict rides in the receipt")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    if not args.url:
        ap.error("--url is required unless --self-test")
    return run(args)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
