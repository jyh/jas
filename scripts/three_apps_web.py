#!/usr/bin/env python3
"""The web app's part of the check that keeps the three apps together
(docs/THREE_APPS.md).

Every menu command, shortcut, panel and dialog of the shared file is used in the
LIVE web app, in a headless browser, each in a fresh page: the start drawing is
opened, its round shape clicked, the entry used with a real mouse or keyboard
(a dialog through the page's test hook, since not every one has a menu line),
and something that a person sees, or is handed, must change. What does not
change must have a row in known_gaps.json, and a row whose gap is closed is red too.

  python3 scripts/three_apps_web.py --url URL             (the check)
  python3 scripts/three_apps_web.py --url URL --plant     (entries that nothing
      answers: the run must name all four, and fails if it does not)
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import web_l2_driver as _web  # noqa: E402

HERE = os.path.join(_web.REPO, "test_fixtures", "three_apps")
PLANTED = {
    "menubar": [{"label": "File", "items": [{"id": "menu_planted", "label": "Planted", "action": "planted"}]}],
    "shortcuts": [{"key": "Ctrl+Alt+J", "action": "planted"}],
    "panels": {"planted_panel_content": {}},
    "dialogs": {"planted": {}},
}


def text(name):
    with open(os.path.join(HERE, name), encoding="utf-8") as f:
        return f.read()


def commands(items, top, sub=None):
    """(id, action, the menu's title, the submenu's title, the line's words)."""
    for i in items:
        if not isinstance(i, dict):
            continue
        words = i.get("label", "").replace("&", "")
        if i.get("id") and i.get("action"):
            yield i["id"], i["action"], top, sub, words
        yield from commands(i.get("items") or [], top, words)


class App:
    """A fresh page with the start drawing, its round shape clicked."""

    def __init__(self, browser, items):
        self.items = {i[0]: i for i in items}
        self.ctx, self.page = browser.page(True)
        self.ctx.grant_permissions(["clipboard-read", "clipboard-write"])
        self.handed = []
        p = self.page
        p.on("download", lambda d: self.handed.append("download " + d.suggested_filename))
        p.on("filechooser", lambda c: self.handed.append("a file to choose"))
        p.on("dialog", lambda d: (self.handed.append(d.type + " " + d.message), d.accept()))
        p.wait_for_function("() => window.__jasTest !== undefined && window.__jasTest.dialog !== undefined",
                            timeout=_web.HOOK_TIMEOUT_MS)
        # A browser's own window for a place to save or a file to open is no part
        # of the page; that it is asked for is what the app does.
        p.evaluate("""() => { window.__asked = [];
            for (const k of ['showSaveFilePicker', 'showOpenFilePicker']) if (window[k])
                window[k] = async () => { window.__asked.push(k); throw new DOMException('', 'AbortError'); };
            const write = navigator.clipboard.writeText.bind(navigator.clipboard);
            navigator.clipboard.writeText = t => { window.__asked.push('clipboard ' + t); return write(t); }; }""")
        p.evaluate("s => window.__jasTest.open(s, 'start.svg')", text("start.svg"))
        p.wait_for_timeout(150)
        box = p.locator("#canvas_pane canvas, canvas").first.bounding_box()
        _, zoom, x, y = p.evaluate("() => window.__jasTest.view()").split()
        # The shape's middle is at 150 pt, which the file states as 200 px.
        p.mouse.click(box["x"] + 150 * float(zoom) + float(x), box["y"] + 150 * float(zoom) + float(y))
        p.wait_for_timeout(100)
        if len(json.loads(p.evaluate("() => window.__jasTest.read()"))["selection"]) != 1:
            raise SystemExit("the click on the start drawing did not take its round shape")

    def close(self):
        self.ctx.close()

    def press(self, chord):
        *mods, key = chord.split("+") if not chord.endswith("++") else (*chord[:-2].split("+"), "+")
        names = {"Ctrl": "Control"}
        key = key if "Shift" in mods or len(key) > 1 else key.lower()
        for m in mods:
            self.page.keyboard.down(names.get(m, m))
        self.page.keyboard.press(key)
        for m in reversed(mods):
            self.page.keyboard.up(names.get(m, m))

    def title(self, item):
        """The menu that the line stands in, if the app has it."""
        top = self.items[item][2]
        return next((t for t in self.page.locator(".jas-menu-title").all() if t.inner_text().strip() == top), None)

    def closed(self, item):
        """An open menu is no answer: it is closed before anyone looks."""
        if self.page.locator(".jas-menu-item").count():
            self.title(item).dispatch_event("mousedown")
            self.page.wait_for_timeout(60)

    def line(self, item, press=True):
        """Press a line of the menu, which takes one that is there."""
        _, _, _, sub, words = self.items[item]
        p = self.page
        top = self.title(item)
        if top is None:
            return
        top.dispatch_event("mousedown")
        p.wait_for_timeout(60)
        found = p.locator(f"#{item}")
        if sub:
            opens = p.locator(".jas-menu-item", has_text=sub)
            if opens.count():
                opens.first.hover()
                p.wait_for_timeout(60)
            # The submenu is drawn beside the line that opens it.
            found = opens.first.locator("xpath=..").get_by_text(words.replace("...", "\u2026"), exact=True)
        if press and found.count() == 1:
            found.click()
            p.wait_for_timeout(100)
        self.closed(item)

    def use(self, entry):
        if entry == "save workspace":
            self.line("menu_ws_save_as")
            self.page.locator("#ws_name_input").last.fill("Mine")
            self.page.locator("#ws_name_input").last.press("Tab")
            self.page.locator("#ws_save").click()
        elif entry.startswith("menu_"):
            self.line(entry)
        else:
            self.press(entry)
        self.page.wait_for_timeout(150)

    def sight(self):
        """All that a person sees of the page, and what the browser was asked for.
        Not where the pointer hovers: an entry's own press moves it."""
        self.page.mouse.move(700, 1)
        self.page.wait_for_timeout(50)
        read = self.page.evaluate("""() => [document.body.innerHTML, document.title,
            window.__jasTest.read(), window.__jasTest.layout(), window.__jasTest.view(),
            window.__jasTest.dialog(), ...window.__asked]""")
        return read + self.handed


def show(app, panel):
    """Bring a panel to the front: its tab, or its line in the Window menu."""
    p = app.page
    if p.locator(f"#{panel}").count() == 0 and p.locator(f"#{panel}_tab").count() == 1:
        p.locator(f"#{panel}_tab").click()
    elif p.locator(f"#{panel}").count() == 0 and "menu_" + panel.replace("_panel_content", "") in app.items:
        app.use("menu_" + panel.replace("_panel_content", ""))
    p.wait_for_timeout(100)
    body = p.locator(f"#{panel}")
    return body.count() == 1 and body.locator("*").count() > 0


def lacks(browser, shared):
    """[(kind, id, why)]: what the web app lacks of a shared file's entries."""
    before = json.loads(text("before.json"))
    items = [c for m in shared["menubar"] for c in commands(m["items"], m["label"].replace("&", ""))]
    of_action = {a: i for i, a, *_ in reversed(items)}
    out = []

    def check(kind, entry, body):
        app = App(browser, items)
        try:
            why = body(app)
        finally:
            app.close()
        print(f"{'LACKS' if why else 'has  '} {kind} {entry}" + (f": {why}" if why else ""), flush=True)
        if why:
            out.append((kind, entry, why))

    def used(entry, same):
        def body(app):
            for first in before.get(same, []):
                app.use(first)
            if entry in app.items:
                app.line(entry, press=False)
            a = app.sight()
            if a != app.sight():
                raise SystemExit(f"{entry}: the page changes by itself, so the check sees nothing")
            app.use(entry)
            return None if a != app.sight() else "nothing changes"
        return body

    for item, *_ in items:
        check("menu", item, used(item, item))
    for s in shared["shortcuts"]:
        check("key", s["key"], used(s["key"], of_action.get(s["action"], s["key"])))
    for panel in shared["panels"]:
        check("panel", panel, lambda app: None if show(app, panel) else "it is not drawn")
    for dialog in shared["dialogs"]:
        def opened(app):
            app.page.evaluate("id => window.__jasTest.open_dialog(id)", dialog)
            app.page.wait_for_timeout(100)
            box = app.page.locator(f"#{dialog}_dialog")
            return None if box.count() == 1 and box.locator("*").count() > 2 else "it does not open"
        check("dialog", dialog, opened)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--url", required=True)
    ap.add_argument("--plant", action="store_true")
    args = ap.parse_args()
    with open(os.path.join(_web.REPO, "workspace", "workspace.json"), encoding="utf-8") as f:
        shared = PLANTED if args.plant else json.load(f)
    browser = _web.Browser(args.url)
    try:
        found = lacks(browser, shared)
    finally:
        browser.close()
    if args.plant:
        told = [(k, i) for k, i, _ in found]
        want = [("menu", "menu_planted"), ("key", "Ctrl+Alt+J"), ("panel", "planted_panel_content"), ("dialog", "planted")]
        print("the planted gaps are told" if told == want else f"PLANTED GAPS MISSED: told {told}")
        return 0 if told == want else 1
    known = {(r["kind"], r["id"]) for r in json.loads(text("known_gaps.json")) if r["app"] == "web"}
    gaps = {(k, i) for k, i, _ in found}
    for k, i in sorted(gaps - known):
        print(f"RED: the web app lacks {k} {i}, and known_gaps.json has no row for it")
    for k, i in sorted(known - gaps):
        print(f"RED: known_gaps.json says the web app lacks {k} {i}; that gap is closed, take the row out")
    return 1 if gaps != known else 0


if __name__ == "__main__":
    sys.exit(main())
