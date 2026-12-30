# The app: documents, menus, keys, and what is kept

This page says how the page starts, how documents are opened, saved and closed, what the menus show and do, which command a pressed key gives, and what a browser keeps between two visits. It leans on EFFECTS.md for actions, DIALOGS.md for the dialogs named here, TOOLS.md for keys and wheel inside a tool, WORKSPACE.md for panes and docks, and SVG_READING.md and SVG_WRITING.md for the file itself. The PDF and the stored form of a document are in EXPORT.md.

## The page at its start

The menu bar stands at the top. Under it lies the area of the panes: toolbar, canvas, docks (WORKSPACE.md). The window sizes in `app.yaml` have no effect in a browser.

**With nothing kept from before there is no document.** No tab and no canvas is shown, only the logo, pale, in the canvas pane. Whatever needs a document does nothing. The first one comes with New or Open.

**With a session kept** its documents come back in their order, and the one that was in front is in front again. If its place no longer exists, the last document is in front. What comes back and what does not is under *What is kept between visits*.

In both cases the tool is Selection, the fill is on top, the paint in hand is a white fill and a black stroke of 1 pt, and the Color panel is in HSB. The libraries of swatches, brushes and gradients are those of the workspace files.

## Documents and their tabs

### Names

| how the document came | its name |
|---|---|
| New | `Untitled-1`, then `Untitled-2` and so on |
| Open | the file's name, with its ending |
| Save As | the name that was chosen |

The counter only goes up: closing `Untitled-1` does not free the name. After a session came back it goes on after the greatest number among the names of the form `Untitled-N`.

**A document has a file name** (`active_document.has_filename`) when its name is not empty and does not begin with `Untitled-`. So a file that is itself called `Untitled-plan.svg` counts as never saved.

### New

New needs no dialog. It puts a document with one empty layer called `Layer` and one artboard of 612 by 792 at the end of the row of tabs, in front. It is unmodified and has nothing to undo.

**The first view** of a new, opened or brought-back document is told in CANVAS.md. It is made when the size of the canvas on the screen is known; until then a canvas of 888 by 900 is assumed. A later change of the window's size leaves the view alone.

### The row of tabs

- Tabs stand in the order in which the documents were opened. They cannot be moved.
- A tab shows the name, with a blank and `*` after it while the document is modified: `plan.svg *`.
- A click on a tab brings its document to the front; a click on its × closes it.
- The tabs have the DOM ids `canvas_tab_0`, `canvas_tab_1` and so on, their × `canvas_tab_close_0` and so on, counted from the left. When a tab closes, those after it move up. Tab does not stop at them.

**Each document has its own** selection, undo steps, view, saved version, tool options, selection in the Layers and Artboards panels, isolation, and started gesture or text. A new one begins with the plain tool options. **Shared by all** are the tool in use, the fill and stroke in hand, the panels' other state, the arrangement of the window, the clipboard and the libraries. Bringing a document to the front gives it the fill and stroke in hand for what is drawn next; nothing in it changes.

### Closing

The × and Ctrl+W ask for the same thing. The menu has no Close.

1. **Not modified:** the tab goes at once.
2. **Modified:** the document comes to the front, if it was behind, and the dialog `save_changes_tab` asks. After Cancel it stays in front.

When a document is modified is told in OP_LOG.md, *Saved and modified*: whenever it is not as it was last saved. The star on the tab and the question go by that rule.

> **Not so yet (bug 1).** jas compares only how many steps are applied. After Save, one Undo and another edit the number is the same again: the star is gone, and closing the tab asks nothing and loses the edit. After a nudge, Save and another nudge it is the same: the second nudge joins the step that was saved.

After the tab in front has closed, the one to its left comes to the front, or, if it was the first, the new first one. If another tab was closed, the one in front stays. The last document can be closed too.

The buttons: **Cancel** changes nothing. **Discard** removes the tab. **Save** saves the document as File ▸ Save does, and then removes the tab.

> **Not so yet (bug 3).** Save only closes the dialog. No file is written, and the tab stays, modified as before; a person has to save first and then close.

### Quit and leaving the page

**Quit, from the menu or with Ctrl+Q, asks about unsaved work.** With no modified document there is nothing to ask. Otherwise the dialog `save_changes_window` opens; its buttons are in DIALOGS.md. A page cannot close its own window, so after the answer the browser's tab is still there, and the person closes it.

> **Not so yet (bug 12).** On the page Quit in the menu does nothing, whether documents are modified or not, and no question appears. Ctrl+Q is left to the browser.

When a person closes the browser's tab, jas does not warn: it stores the session (below), and the documents are there at the next visit.

## Open

Open (menu, Ctrl+O) shows the browser's own file chooser, which offers `.svg` files. **One file is opened at a time**; of several only the first. Breaking off does nothing.

1. A text that is not well-formed XML gives no tab. The notice `open_refused_notice` names the file. A well-formed file that is no drawing opens as an empty one.
2. Else a new tab opens at the end, in front, with the file's name. It is not modified, and has nothing to undo. If the file had no page, it gets one (ARTBOARDS_PRINT.md).
3. The file's text is kept as the version for Revert.
4. If something in the file could not be kept, `open_unread_notice` opens once over the new document, naming the parts (LEFT_OUT.md). It does not say anything about saving over the file, since a page cannot do that.

A file that is open already is opened a second time in a tab of its own, under the same name, though the YAML speaks of going to the first.

## Save, Save As, Revert

A page cannot write into the file it opened. So Save hands a new file to the browser, which puts it among the downloads. What is written is told in SVG_WRITING.md. An open drag or text is ended first and is part of it (OP_LOG.md, *Saved and modified*).

### Save

Save (menu, Ctrl+S, and on the page Ctrl+Shift+S too) never asks for a name, not even for an untitled document, whatever the YAML says.

- The file's name is the document's, with `.svg` added unless it ends in exactly `.svg`: `Untitled-1` gives `Untitled-1.svg`, and `PLAN.SVG` gives `PLAN.SVG.svg`.
- The document's own name does not change. An untitled one stays untitled.
- The document counts as saved from here on, even if the browser or the person then stops the download. jas is not told.
- The written text is the version for Revert from here on, whether Save came from the menu or from Ctrl+S.

> **Not so yet (bug 7).** Ctrl+S does not renew the version for Revert. Revert then goes back to the version before that save, as it was opened or last saved from the menu.

### Save As

Only the menu gives it. The suggested name is the document's without the blanks around it, or `drawing` if nothing is left, with `.svg` added unless it ends so in small or capital letters.

| the browser | what happens |
|---|---|
| has a system dialog for saving (Chromium) | the person picks place and name; the file is written there |
| has none | the browser's own prompt `Save as` asks for the name; the file goes to the downloads |

Broken off, an empty name, or a failure in writing: nothing changes. Otherwise the document takes the chosen name (with `.svg`), counts as saved, and what was written is the version for Revert. Later Saves still go to the downloads under this name.

There is no Save a Copy.

### Revert

Revert can be chosen when the document is modified and has a file name. The browser asks `Revert to the saved version of "plan.svg"?` and on a second line `All current modifications will be lost.` With OK the document is as if the saved text had been opened just now: nothing is selected, it has at least one artboard, and it is not modified. **This is one undo step**; Undo brings the changes back.

A document without a saved version does nothing at Revert, although the menu offers it: this is so for one that came back with the session, until it is saved. An untitled one cannot be reverted, even after Save, because the menu greys Revert out.

*Example.* A square is saved at 30,0 and then moved right by 1. Revert gives the square at 30,0, an empty selection, one artboard, a document that is not modified, and an Undo that brings back the moved square.

## Print and Export to PDF

- **Print…** opens the dialog `print`. Its button Print makes the PDF; nothing is ever sent to a printer.
- **Export to PDF…** makes the PDF at once, with the print settings the document has.
- **Document Setup…** opens its dialog (ARTBOARDS_PRINT.md).

The PDF goes to the downloads. Its name: the document's name without the blanks around it; an ending `.svg`, `.pdf` or `.jas` in small letters is replaced by `.pdf`, else `.pdf` is added. A blank name gives `Untitled.pdf`. `plan.svg` gives `plan.pdf`; `plan.v2` gives `plan.v2.pdf`.

If the drawing has text, the browser may ask for permission to read the computer's fonts, and a notice waits at the foot of the window (EXPORT.md, *The letters*).

## What is kept between visits

All is kept in the browser's local storage of the site. Nothing goes to a server. Another browser, another profile or an emptied storage starts afresh.

| key | what |
|---|---|
| `jas_session` | `{"version": 1, "active_tab": n, "tabs": [{"filename", "key"}]}` |
| `jas_doc:0`, `jas_doc:1` … | each document in its stored form (EXPORT.md), as base64 text |
| `jas_app_config`, `jas_layout:…` | the arrangement of the window, with the appearance and the five Boolean options (WORKSPACE.md) |
| `jas_preference_overrides` | preferences that differ from the YAML's (EFFECTS.md) |

**When the documents are stored:** every 30 seconds, and when the page is left. All open documents are written each time, modified or not. With none open the session is taken away. A browser that crashes thus costs at most 30 seconds.

**When it fails** (storage full or forbidden) nothing is said and work goes on. A document that no longer fits keeps the copy that was stored before.

**When it is read back:**

- A session with a version above 1, or one that cannot be read, counts as none.
- A document that is missing or cannot be read is left out; the others come back.
- A document without an artboard gets one.

**Kept** of a document: all that is in it, its selection, its name, and whether it is modified: what was not saved to a file comes back marked as unsaved. **Not kept:** the undo steps, the version for Revert, the view, a half-typed text's session. Not kept of the app: the tool, the fill and stroke in hand, the state of the panels, the clipboard. Libraries that a person changed or saved come back only by loading their file.

> **Not so yet (bug 2).** The modified mark is not kept. Every document comes back unmodified, though it was never saved to a file; closing its tab then asks nothing, and the drawing is gone.

## The menu bar

### Opening and choosing

The titles are File, Edit, Object, View, Window, after the logo. In titles and items a `&` of the YAML is not shown and `&&` is one `&`; it does nothing else, for menus cannot be worked by keyboard.

- **A press on a title opens its menu**, a press on the open one closes it, a press on another opens that one. Moving over other titles does nothing.
- A press on the canvas or the toolbar closes the menu. A press in a dock does not. Escape does not.
- **An item acts on the press**, not on the release, and the menu closes.
- A greyed item is dim, does nothing, and the menu stays open.
- The bar's menu and a panel's menu are never open together.

An item shows its label and at the right the shortcut as the YAML writes it, `Ctrl+N`, on a Mac too. If any state is checked for it, `✓` stands before the label; items that are not checked are indented likewise.

DOM ids: the items of the YAML have their `id`. Separators, the titles of submenus and the rows that a submenu makes by itself have none.

### What can be chosen

`enabled_when` and `checked_when` are asked each time the menu is drawn. They see:

| name | value |
|---|---|
| `state.tab_count` | the number of open documents |
| `active_document.has_selection`, `selection_count` | something selected; how many elements |
| `active_document.can_undo`, `can_redo` | of the document; while a text is typed, of the typing session |
| `active_document.is_modified`, `has_filename` | as above |
| `active_document.active_layer_locked` | the layer that takes new elements is locked |
| `workspace.has_saved_layout` | the active workspace is not `Workspace` |
| `panels.<id>` | the panel is on the screen, for each of the sixteen |
| `panes.toolbar`, `panes.dock` | the pane is on the screen |

With no document the facts of `active_document` are false and 0. An item without a condition can always be chosen.

### What items do beyond their action

- **While a text is typed,** Undo, Redo, Cut, Copy, Paste and Select All go to the text, as their keys would. Any other item works on the document (OP_LOG.md, *Gestures and live edits*).
- **Cut** asks first when instances would lose their original (DIALOGS.md, *Questions before something is lost*).
- **A panel of the Window menu** that is brought up is also scrolled into view in its dock.
- **Tile** ends a maximised canvas and counts 36 px for a collapsed dock (WORKSPACE.md).

### Submenus of the Window menu

**Workspace** and **Appearance** open to the right when the pointer comes over them and close when it leaves. Workspace lists the saved workspaces, then a separator, Save As…, a separator, Reset to Default, Revert to Saved. Appearance lists the appearances only; the YAML's Save As… is not there. The rows, their order and what they do are in WORKSPACE.md. There is no list of recent files.

## The menus of the panels

The button ≡ of a group opens the menu of its active panel, on the press. A collapsed group has none. The menu stands with its upper right corner at the pointer, is moved so far that it lies inside the window, and scrolls if it is higher than that. A press anywhere else closes it.

- **Items act on the click**, that is on the release, and the menu closes.
- A plain item has the role `menuitem` and `aria-disabled` `true` or `false`; one that is greyed does nothing. An item with a check mark and one with a list have neither.
- A label that depends on the panel's state takes the wording for "nothing known" when no document is open: the Layers menu then says Show All Layers, Preview All Layers and Unlock All Layers.
- **An item with `checked_when`** has a check mark when that is true. On the page it can always be chosen: its `enabled_when` is not asked. Several items with one action are told apart by their `params`.
- An item with `items_from` shows ▶ and opens its list beside it when the pointer comes over it: at the right if 200 px are free there, else at the left. The list is made anew each time, stays until the pointer goes to another item, and does not open when it is empty. Opened from elsewhere in the panel (the effect `open_menu`), it stands at the pointer, and an empty one says `(none)`.
- Close … closes the panel (WORKSPACE.md).

The conditions see `panel`, the panel's state as its widgets show it: the Character and Paragraph menus thus show what the selected text has, the Gradient menu what the selection's gradient has. They also see `state`, `active_document`, `preferences` and the libraries under `data`.

## Which command a chord gives

A chord is a key with the modifiers `ctrl`, `shift`, `alt` and `meta`. The core of jas looks it up in `shortcuts.yaml`; the page and the open dialogs use the same table, with the differences told under *Keys on the page*. The table is asked from the top, and the first entry that fits counts. It fits when the key and all four modifiers agree.

- One letter from a to z is the same in small and capital letters. With `shift` it is another chord: `v` takes the Selection tool, `v` with `shift` the Interior Selection.
- Every other key must be written exactly as the browser names it: `Delete`, `ArrowLeft`, `\`. `delete` finds nothing.
- **`ctrl` means Ctrl, and `meta` is never taken for it** in the table: a chord with `meta` finds nothing. The page hands Cmd over as Ctrl.
- A key with one modifier too many finds nothing: Shift+Delete, Alt+ArrowUp, Ctrl+Shift+A.
- `=` and `+` are two keys: Ctrl+`=` zooms in, Ctrl+`+` finds nothing.
- Escape, Enter, Tab, the blank and Ctrl+W are no shortcuts. An empty key finds nothing.

What is found is an action with its `params`, which are empty when the entry has none. Whether the command can be used just now is not asked.

*Examples.* Ctrl+`z` is `undo`, with Shift too `redo`. Shift+`ArrowUp` is `nudge_selection` with `{"dx": 0, "dy": -10}`. `x` is `toggle_fill_on_top`, with Shift `swap_fill_stroke`. Ctrl+Shift+`s` is `save_as`.

### The keys of a panel

A panel's own keys stand in lists called `keyboard`, at the panel or at any widget in it. An object's own list comes before those of what it holds; what it holds is gone through in the alphabetical order of the names (`bind` before `content`, whatever the YAML's order), a list in its own order. The first row counts whose key fits, by the rules above, and whose `enabled_when` is true; a row whose condition fails is passed over, and a later one for the same key can count. So is a row without an `action` or with an empty one. An `enabled_when` that is not a text is not asked.

In a row's `key` the words before the last `+` are the modifiers, in any order, small or capital: Ctrl or Control, Shift, Alt or Option, Meta, Cmd, Command or Super. An unknown word there is ignored. The key `+` cannot be given in a row.

The `action` is filled in if it has `{{ }}`. A text among the `params` is an expression, asked with what the panel's conditions see; a single word that means nothing stays as that word, any other text that means nothing gives null. What is not a text stays as it is, a list or an object with all that is in it.

*Example.* A panel's one widget has the rows `{"key": "Delete", "action": "wipe", "enabled_when": "panel.n > 1"}` and `{"key": "Delete", "action": "clear_{{panel.kind}}", "params": {"a": "panel.n", "b": "plain", "c": "two words"}}`. With the panel's state `{"n": 1, "kind": "rows"}` the key Delete gives `clear_rows` with `{"a": 1, "b": "plain", "c": null}`; with `n` 2 it gives `wipe` with `{}`.

The keys of a dialog are in DIALOGS.md.

## Keys on the page

The page follows the same table with some ways of its own. **Ctrl and Cmd are one and the same here**; "Ctrl" below means either. A key pressed while nothing has the focus belongs to the app.

### Who gets a key

The first of these that wants the key has it:

1. **An open dialog** has all keys (DIALOGS.md). The app's chords are kept from the browser and do nothing.
2. **A field with the focus** (one line, several lines, a `<select>`) has every key without Ctrl. With Ctrl it has those that edit its text: A, C, X without Shift, V and Z with or without Shift, Backspace, Delete, Home, End and the arrows. So Ctrl+Z in a field takes back typing, not a change of the drawing. All other chords go to the app: Ctrl+S saves from inside a field. A slider and a radio button keep the keys without Ctrl for themselves too, and leave all chords to the app. A checkbox and a toggle never take the focus. A button, a tool's button and a dock tab keep only Enter, the space bar and Tab; every other key goes on to the app.
3. **A waiting pick** of a colour from the canvas for a gradient stop: Escape breaks it off and does nothing else.
4. **A text being typed on the canvas** has every letter, Enter, Escape, Tab, Backspace, Delete, the arrows, Home and End, with and without modifiers, and the chords it knows (TYPING.md). No letter changes the tool, no arrow nudges, and a chord with a letter that it does not know does nothing at all. Ctrl+S is not among those: it should save as ever, and does not yet (TYPING.md). Ctrl+V pastes into the text, or into the document if the clipboard holds a drawing.
5. **The tree of the Layers panel, with the focus,** has the keys of its `keyboard` rows, and the bar of the Gradient panel keys of its own (PANELS.md). A click on a row of the Artboards panel should give that panel its `keyboard` rows in the same way; it does not yet (bug 5, in PANELS.md), and Delete pressed there deletes the selection of the drawing.
6. **The tool in use:** Escape, Enter, bare modifiers, and the keys it claims (TOOLS.md, *Keys*).
7. **The app:** the table below.

### What the app does with them

| key | what it does |
|---|---|
| Ctrl+Z; Ctrl+Shift+Z | undo; redo |
| Ctrl+X, C, V; Ctrl+Shift+V | cut, copy, paste; paste in place (CLIPBOARD.md) |
| Ctrl+A, with or without Shift | selects all |
| Ctrl+2; Ctrl+Alt+2 | locks the selection; unlocks all |
| Ctrl+3; Ctrl+Alt+3 | hides the selection; shows all |
| Ctrl+G; Ctrl+Shift+G | groups; ungroups |
| Ctrl+N, O, S, W | New, Open, Save, close the tab |
| Ctrl+`=` or `+`; Ctrl+`-` or `_` | zooms in; out |
| Ctrl+0; Ctrl+Alt+0; Ctrl+1 | fits the current artboard; all artboards; actual size |
| Delete, Backspace, with any modifiers | deletes the selection, after the question about orphans; not when the tool claims the key |
| arrows | nudge the selection by 1 pt, with Shift by 10 |
| `d`; `x`; Shift+`x` | plain fill and stroke; changes which is on top; exchanges the two |
| the letters of tools | take the tool |
| the space bar, held | lends the Hand (TOOLS.md) |

- **Chords go by the character that the keyboard gives**, not by the place of the key. On a layout where Alt makes another sign out of 2, Ctrl+Alt+2 is not found. (For 0 the sign `º` is taken as well.)
- Where the table names neither Shift nor Alt, a chord with a letter does the same with them: Ctrl+Shift+N is New.
- With caps lock on, `x` gives the capital letter and so exchanges fill and stroke.
- `d` works with Shift, and with Ctrl as well, where the browser then also does what it has for the chord.
- **Ctrl+P** opens the dialog `print`, as Print… in the menu does; it is kept from the browser. **Ctrl+Q** is Quit (*Quit and leaving the page*, above).
- Ctrl+Shift+S saves as Ctrl+S does, though the YAML gives it to Save As.
- **Arrows** nudge only when the focus is on the canvas or on nothing in particular, something is selected, and neither Ctrl nor Alt is held. On a button, a tab or in a panel they do what the browser does there. How nudges join into one undo step is in OP_LOG.md.
- With nothing selected, Delete, the arrows, Ctrl+G and the like do nothing and leave no undo step.
- **Escape** goes to the tool. After that it leaves the view of a mask alone, if there is one; else it ends the editing of a mask. Enter goes to the tool as Escape does, and stops there.
- **A key held down** repeats: nudges, deleting, undo, zoom. The space bar lends once.
- A tool's letter pressed while the space bar is down does nothing.
- Keys that are in no table, F5 or Ctrl+R, are the browser's. Some chords a browser keeps for itself, and the page never sees them: in a common window of Chromium Ctrl+N and Ctrl+W.

> **Not so yet (bug 13).** On the page Ctrl+P is left to the browser, which opens its own print window.

### Focus

Tab goes from control to control as the browser does it. The outermost element is a stop too, with the role `group` and the app's name; the canvas is none. Enter or the space bar presses the button or dock tab that has the focus; the space bar does not lend the Hand there. A ring around the control with the focus is shown only after a key was used, never after a press of the mouse.

A click on the canvas, or on anything that cannot have the focus, gives it to the outermost element, and so does the closing of the last dialog. **A click on a tool's button leaves the focus on that button:** letters, Delete and chords work from there, but the arrows nudge only after a click on the canvas.

## The commands of the view

Zoom In, Zoom Out, Actual Size, Fit Active Artboard, Fit All Artboards are actions whose effects are in EFFECTS.md, *Changing the view*. From menu and keys, Zoom In and Zoom Out work about the middle of the canvas. None of them changes the document or makes an undo step, and each document keeps its own view while others are in front.

## The page under a test

jas's own browser tests drive the page with real pointer and keys, and ask it what it holds through `window.__jasTest`. **That object is there only when the query holds the parameter `jas_test` with the value `1`**, exactly and as a parameter of its own: `?jas_test=1` or `?a=b&jas_test=1`, not `?jas_test=10`. Without it nothing is added to the page. Its functions:

| Function | What it does and gives |
|---|---|
| `open(text, name)` | Opens the text of a file as Open does, in a new tab in front, under this name, and gives true. No notice is shown, and a text that is no XML gives an empty document. Both arguments must be texts |
| `view(zoom, x, y)` | Sets the zoom and the offsets of the document in front, if all three are numbers, exactly as given: the limits of the zoom are not applied. Gives `view <zoom> <x> <y>`, also when called without arguments; `""` with no document |
| `tool(id)` | Takes the tool as its button would, and gives the id of the tool now in use. An unknown id changes nothing |
| `read()` | The document in front as JSON text (DATA.md), `""` with no document |
| `layout()` | The arrangement of the window as JSON text (DATA.md; WORKSPACE.md) |
| `state(name)` | One value of a panel's state as the panel shows it: `state("panel.stroke.weight")` gives `{"panel.stroke.weight": 1.0}`. The panel is named by its short name or its content id |
| `seed(json)` | Sets panel state. The text is `{"panels": {content id: {key: value}}}`; the answer is `{"seeded": how many keys}` |
| `dialog()` | `{"dialog": id}` for the topmost open dialog, `{"dialog": null}` when none is open |

All answers but that of `open` are texts. A name that `state` does not know, and a seed that is not in this form, give `{"refused": why}`. All keys of a seed are checked before any is written, so a refused one sets nothing. Refused are: a panel that is not there, a key that the panel's state does not declare, a text as a value, and the Stroke panel.

### Names in the page

| What | How it is found |
|---|---|
| the outermost element, the area of the panes, the canvas | the ids `jas-app-root`, `jas-pane-area`, `jas-canvas`. One CSS pixel of the canvas is one unit of the view's offsets, and its top left corner is their origin |
| a widget of a panel, a dialog or the toolbar | the `id` that it has in the YAML. A widget that is repeated (`foreach`) has it once in each repeat, in their order |
| a panel | its content id, `align_panel_content`; its tab in the dock that id and `_tab`; the button ≡ of its menu that id and `_menu`; the open menu that id and `_menu_items` |
| a dialog | its id and `_dialog`, `print_dialog` |
| the toolbar's tools | they stand in `tool_grid` |
| the titles of the menu bar | the class `jas-menu-title`; they open on the press |
| an item of the menu bar | its `id` in `menubar.yaml` |
| the tabs of the documents | `canvas_tab_0` and `canvas_tab_close_0`, as told above |

**A drag goes on outside the canvas:** from the press on, the canvas gets all moves and the release, wherever the pointer is.

## Messages

jas has no passing messages yet. Where one is called for, the pages say so: EDITING.md, *Ungrouping*; LIVE.md, *What depends on what*; TOOLS_DRAWING.md. It speaks through dialogs, through the browser's own questions (Revert, a name for Save As), and through one notice at the foot of the window while fonts are read for a PDF (EXPORT.md).

## Where the YAML says otherwise

| the YAML | jas on the page |
|---|---|
| Save asks for a name when there is none | downloads under the name `Untitled-N.svg` |
| Open goes to the tab in which the file is open already | opens it again |
| Ctrl+Shift+S is Save As | Save |
| Save As… under Appearance | is not shown |
| `enabled_when` of a panel menu's item that can be checked | is not asked |
