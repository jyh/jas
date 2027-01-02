# The three apps keep together

The web app, the Mac app and the Windows app share the files of `workspace/`. Each app has a check that uses **every menu command, every shortcut, every panel and every dialog** that those files name, and that turns red when one does nothing in its app.

| App | The check | What it drives |
|---|---|---|
| web | `scripts/three_apps_web.py`, job "The web app has every entry of the shared file" | the live app in a headless browser: mouse and keys, the page before and after; a dialog is opened through the page's test hook |
| Mac | `JasSwift/Tests/Menu/ThreeAppsTests.swift`, job "Swift tests" | the menu's own lines (`MenuLine`), the canvas's `keyDown`, the panels and dialogs drawn in a window |
| Windows | `jas_dioxus/src/ffi_three_apps.rs`, the two jobs with `--features ffi` | the engine's doors that the shell uses; what the shell does itself, and which controls it can draw, is read from its source |

The files are in `test_fixtures/three_apps/`. Each entry starts on `start.svg` with the round shape selected. `before.json` names what comes first where that is not enough for a command or its shortcut, by the id of the command (Redo needs an Undo). "Does something" means that the drawing, the view, the tool, a panel, a dialog, the clipboard, a file or a question to the person changed.

## When a check is red

- **You added a command, shortcut, panel or dialog:** build it in the app that lacks it. If that has to wait, add a row to `known_gaps.json`: the app (`web`, `mac`, `windows`), the kind (`menu`, `key`, `panel`, `dialog`), the id (for a shortcut its chord), and the reason.
- **It says that a gap is closed:** take the row out.
- **It needs something first:** add it to `before.json`; all three apps read it.

Each check has a run with planted entries that it must name. What the checks do not see: whether a command does the right thing (the corpora do that), the buttons and fields inside a panel, and behaviour that no shared file names.
