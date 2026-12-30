# Typing: the two type tools and a session of editing text

This page says what the Type tool (`type`) and the Type on a Path tool (`type_on_path`) do with a press, a drag and a release, what a new text looks like, and what happens while a text is being edited: keys, caret, range, clipboard, undo, and how the session becomes undo steps of the document. It leans on TEXT.md (pieces, and how typed letters find their piece), TEXT_LAYOUT.md (from a point to a position, Up and Down) and CLIPBOARD.md; what the Character panel does to a range or at a caret is in TEXT_PANELS.md.

The two tools have no file in `workspace/tools/`: all they do is on this page.

**Places and distances.** A pixel of the canvas is first taken back through the view: ((x − offset) / zoom, (y − offset) / zoom). So places and the sizes of texts are points of the document. **How near is near, and what tells a drag from a click, is measured in pixels of the screen**, and so is the same for the hand at every zoom: at zoom 2, 10 pixels are 5 pt.

## What a press does

A press is answered in this order; the first that fits takes it.

1. **While a text is being edited:** a press on that text moves the caret. "On it" means, with `type`, inside its box; with `type_on_path`, at most 20 pixels from the curve. Any other press ends the session, and is then treated as a new press by the rules below. So one press can leave one text and open the next.
2. **`type_on_path` only:** the start handle of a selected text on a path (see *Text on a path*).
3. **A text or path that the tool can open** (next section) is opened, and the caret goes to the place pressed.
4. **Else** the press waits for the release: it may become a new text. **On a locked or hidden active layer it does nothing**, with either tool: no outline follows the pointer, nothing is made or selected, and there is no undo step. Texts and paths in other layers can still be opened. (jas should say that the layer is locked: TOOLS_DRAWING.md, bug 41.)

Shift and Alt change nothing in a press.

**Dragging** with the button held after a press on a text extends the range: the place pressed stays, the caret follows the pointer. The release ends the dragging and changes nothing else.

**A double click** in a text being edited selects the **whole** content, not a word. There is no triple click: its third press is a plain press and sets the caret.

## Which element takes the press

The tool looks at the whole tree at every depth, topmost first, and takes the first element of a kind it can open that the point meets. **Everything else is passed over:** a rect that lies on top of a text does not protect it.

| tool | opens | the point meets it when |
|---|---|---|
| `type` | `text` | it lies in the text's box, edges included |
| `type_on_path` | `text_path` and `path` | it is at most 10 pixels from the curve as it is seen; 10.5 is too far |

- An element that is locked or hidden, itself or through anything above it, is not met. Nor is one whose transform cannot be turned back, nor a text inside a live element.
- The box of `type` is x, y, `width`, `height` for area text and that of TEXT_LAYOUT.md, *The box of any text*, for point text. The box of a point text is widened to at least 0.55 · size, so that an empty one can be met; every box is at least 1 pt wide and 1 pt high. The same box holds for a press on the text being edited. The test is made in the text's own frame, through its transform and all above it.
- `type` does not open a text on a path: such a press begins a new text. `type_on_path` opens neither `text` nor lines, polylines or rects; a press on them is one on empty canvas.
- Opening a text makes no undo step and changes nothing in it. The selection it makes lies before the steps of the session, so an undo of the document leaves the text selected.

**The selection** becomes what a plain click on the text would take (SELECTION.md, *What a click takes*). For a text inside groups that is the outermost group, selected whole, while the text inside is the one being edited. The active layer stays the same.

## A new text

With `type`, on a place where there is no text to open, **the release makes the new text**, not the press. Compare the release with the press:

- **More than 4 pixels apart in x or in y:** `x`, `y` are the lesser of the two, `width` and `height` the distances. Only the place of the release counts, not the way there.
- **Otherwise a click:** a point text at the place of the **press**, `width` and `height` 0.

A drag exactly along one axis gives a text with one side 0, which is therefore point text (TEXT.md, *What a text is*).

The place pressed is `x`, `y`: the **top** left corner of the text, not its baseline.

| the new text has | |
|---|---|
| font | `sans-serif`, 16, `normal`, `normal` |
| paint | black fill of opacity 1, no stroke |
| content | one empty piece, id 0 |
| name, id | none |

Neither the paint for new elements nor what the Character panel shows is used.

- It is put on top of the active layer, also while a mask is being edited: the mask gets nothing.
- **It appears where it was drawn**, under the pointer, also in a layer that has a transform of its own.

> **Not so yet (bug 26).** The layer's transform is not taken out: `x`, `y` are always the place on the page. In a layer scaled by 2 and moved by 75, a press at 300, 300 gives a text with `x` 300, `y` 300, which is seen from 675, 600 on, twice as large. A curve drawn with `type_on_path` lies as far off.

- It is selected whole and typing begins at once.
- It stays in the document when nothing is typed, or when all its letters are deleted: Escape does not take an empty text away. Making it is an undo step of its own if nothing else happens.

*Examples*, in an empty drawing: a press and a release at 40, 50 give `x` 40, `y` 50, `width` 0, `height` 0. A press at 90, 80 and a release at 50, 20 give `x` 50, `y` 20, `width` 40, `height` 60. At zoom 2 with offset 10, 0, a drag from pixel 90, 80 to 94, 84 is a click: `x` 40, `y` 40, no box. One from 90, 80 to 98, 88 is a drag: `x` 40, `y` 40, `width` 4, `height` 4.

## Text on a path

### Making one from a path

A press of `type_on_path` on a `path` turns it into a `text_path` **at the press**. It stands at the same tree path, with the same `d`, and keeps what every element has: name, id, opacity, blend mode, transform, lock, visibility, mask (not `tool_origin`). **The path's own paint is lost**: fill, stroke, widths, brush. The new text has the font, the black fill and the one empty piece of the table above.

`start_offset` is the place of the path nearest to the press, as a share of its length (DOCUMENT.md, *Length and places along a path*), worked out in the path's own frame. Undo gives the path back with its paint. Without a letter typed, the empty text on a path stays, one undo step.

*Example.* A path from 30, 30 to 330, 30, red with a blue stroke; a press at 130, 33. The result has `start_offset` 0.333333, a black fill and no stroke.

### Drawing one

A press on a place where there is nothing to open, and a drag, draw a new curve. Let p be the press.

1. If the release is not more than 4 pixels from p, neither in x nor in y, nothing happens.
2. **Every move** more than 4 pixels from p in a straight line sets a point c, with (dx, dy) the way from p to the pointer: c = p + (dx, dy)/2 + 0.3 · (−dy, dx). A nearer move leaves c as it was.
3. At the release r the text on a path gets `M p`, `C c c r`: both handles at c. If no move set c, it is a straight `L r`.

**The release itself does not move c.** Then: `start_offset` 0, the look and the place in the active layer as for any new text, selected, typing begins.

*Examples.* Press 20, 60, moves to 120, 60, release there: `M 20 60 C 70 90 70 90 120 60`. The same, but released at 120, 160: `M 20 60 C 70 90 70 90 120 160`.

### The start handle

While `type_on_path` is the tool, each selected element that **is itself** a `text_path` shows a handle where its `start_offset` lies on the curve. A text on a path inside a selected group shows none. A press at most 7 pixels from it in x and at most 7 in y takes the handle, before anything else; the first in the order of the selection wins. While its text is being edited, a press within 20 pixels of the curve goes to the text instead.

Each move shows the text with its start at the place of the curve nearest to the pointer. The release writes the last such place, as one undo step. The place of the release itself is not looked at, so a press without a move, or one that ends at the old value, changes nothing. Typing does not begin.

### What is different in typing on a path

There is one line. Enter does nothing, Up and Down do nothing, Home and End go to the start and the end of the whole text. A line end that is pasted is kept as a letter. A press sets the caret by the nearest place (TEXT_LAYOUT.md, *Text on a path*).

## The session

A session begins when a text is opened or made. It ends with

- Escape;
- a press outside the text (*What a press does*);
- the choice of another tool;
- Paste of a drawing, which goes to the document;
- a command that takes the text away, locks or hides it or something above it, changes its letters, or **changes the selection**. Delete, Lock, Hide, Deselect and Show All so end it. The text itself is found again when a command only moves it in the tree: after Group, New Layer, a nudge, a zoom or a change of colour typing goes on.

Ending a session never takes letters back; there is no way to cancel. The text stays selected as it was. Each open document has its own tool and its own session.

**Taking the same tool again**, and **saving**, do not end the session; they only close the undo step (below).

**An empty text** can be left at any time and stays.

## Keys

Positions and "letters" are as in TEXT.md, *Counting letters*: one step is one letter as a person sees it, also when it consists of several code points.

| key | does |
|---|---|
| Left, Right | one letter. From a range they start **at the caret**, the end that moves; the range does not first collapse to its edge |
| Up, Down, Home, End | TEXT_LAYOUT.md, *Up, down, start and end*. **No column is remembered**: a short line between two long ones brings the caret nearer to the start for good |
| Shift with any of these | the caret moves, the other end of the range stays |
| Backspace, Delete | take the range away, or the letter before or behind the caret. At the start or the end of the text: nothing, and no undo step |
| Enter | a line end; replaces the range |
| Escape | ends the session |
| Tab | nothing; no tab sign is inserted |
| a key that gives one letter | the letter goes to the caret, replaces the range; the caret stands behind it. With Shift or Alt it is the letter that the key brings then |
| Ctrl or Cmd with A, C, X, V, Z, Shift+Z | select all, copy, cut, paste, undo, redo of the session |
| Ctrl or Cmd with S | saves the document, as Save in the File menu does (APP.md). Typing goes on |
| Ctrl or Cmd with any other letter | nothing, and the app's command does not run either |
| any other key with a name (F5, Page Up, …) | nothing |

> **Not so yet (bug 8).** Ctrl+S does nothing while a text is typed: no file is written, no word is said, and the star stays on the tab. Save in the File menu does save.

- **Ctrl, Cmd and Alt change nothing in the arrows, Home, End, Backspace and Delete.** There are no steps by words.
- **Select all** sets the range from 0 to the end; the caret is at the end.
- While the session lasts, letters never pick a tool and arrows never nudge. A field of a panel or a dialog that has the focus gets its keys itself (APP.md, *Who gets a key*).
- One key can bring several code points: `e` with U+0301, or a flag. They go in together. A key whose name is longer than one letter is no letter: there is no help for composing with an input method.
- The view does not scroll after the caret, also when it leaves the window.

## What typed letters look like

The letters join a piece by the rules of TEXT.md, *Replacing the content*: normally the piece to the left.

**A pending style.** When a field of the Character panel or a colour is set while there is a caret and no range, the document does not change. The choice waits for the next letters.

- Several choices add up; each is worked out on what the left piece looks like together with what waits already.
- All letters typed from there on get it, from the caret's place at the time of the choice to the caret now. What says the same as the text is taken off again (TEXT.md, *Setting an attribute on a range*). A new choice in the middle of typing holds from there on; the letters before it keep theirs.
- It is forgotten when the caret goes to another place, by a key or by a press, and by the session's undo and redo. Typing does not end it, nor does a move with Shift.

*Example.* A plain text `ab`; caret behind `a`; Bold is picked, `x`, `y` typed, Bold Italic picked, `z` typed: `a`, `xy` (bold), `z` (bold, italic), `b`.

**Colour while typing.** With the fill on top, a colour goes to the letters of the range as each piece's own fill, keeping the piece's opacity; at a caret it waits as above; "none" is `"none"`. The stroke always goes to the whole text.

## Undo and redo inside the session

Undo and Redo belong to the session as long as it lasts.

- **Every key that changes the letters is one step:** each letter, Enter, Backspace, Delete; so is each cut and each paste. Nothing is joined to words or lines.
- Keys that change nothing make no step. Moves of the caret, and what is done in a panel, are no steps either.
- A step brings back **the letters, the caret and the range, not the looks.** Letters that come back are treated like typed ones.
- At most the last 200 steps are kept. A new change empties the redo.
- **At the first step Undo stops.** It does not go on into the document's undo steps while the session lasts.
- When the session ends, its steps are gone; a session that opens the same text again begins without any.
- **Undo and Redo of the Edit menu go by the session too.** Right after a text was made or opened neither can be chosen, whatever the document could undo.

*Example.* `red ` (plain), `car` (bold). End, three times Backspace, then three times Undo: `red car` is there again, all plain, as one piece.

*Example.* `red car` is opened; then

| step | the text | Undo | Redo |
|---|---|---|---|
| End, then `s` typed | `red cars` | yes | no |
| Home, Delete | `ed cars` | yes | no |
| Undo | `red cars` | yes | yes |
| Undo | `red car` | no | yes |
| Undo | `red car` | no | yes |
| Redo | `red cars` | yes | yes |
| Escape | `red cars` | yes, the document's | no |

## How a session becomes undo steps of the document

**All of a session is one undo step**, made when it ends: the making of the text or the conversion of the path, all letters, all that was typed and taken away again. If at the end the document is as it was before, there is none.

**Anything that makes an undo step of its own cuts it.** What was typed before becomes a step, then comes the command, then typing goes on in a new step. A cut is made by

- every command that changes the document;
- saving;
- taking the type tool again.

Zooming, copying, or a command that turns out to change nothing cuts nothing.

*Example.* In `red car` an `a` is typed, the document saved, a `b` typed, Escape. One Undo takes back only the `b`.

**When the document itself is undone during a session** (a person's Undo goes to the session), that first closes the step, then takes it back. The session ends if the letters of the text are thereby changed, and goes on if there was nothing to undo. **It also goes on when the step taken back or done again deleted, inserted, grouped or moved elements**, although the selection may then become another: typing stays in the same text, wherever that now stands. A change of the selection by any other step ends it.

*Example.* Of the texts `one`, `two`, `three` the first is deleted and `two` is opened. An undo of the document brings `one` back and selects it; a letter typed now goes into `two`.

## Copy, cut and paste

**Copy and Cut** put the letters of the range on the system's clipboard as plain text. Without a range they do nothing and leave the clipboard alone; they do not copy the element. Cut then deletes the range, one step.

**jas remembers the pieces.** Beside the plain text the app keeps the pieces of the last copy or cut made while typing, with their attributes (TEXT.md, *Taking pieces out and putting them in*). They outlive the session and serve every text and every document, until the next copy or cut while typing.

**Paste** looks at the clipboard's text:

| the clipboard has | what happens |
|---|---|
| null, empty text or nothing | nothing; the range stays |
| exactly the text that goes with the remembered pieces | the range is deleted, and **the pieces with their looks** are put in at the caret. What says the same as this text is not taken off |
| text that begins as a drawing (CLIPBOARD.md, *What Paste takes the clipboard for*) | the document's Paste takes it. The new elements are selected, so the session ends |
| anything else, HTML too | its letters are put in, as if typed at once, in the look of typed letters |

The caret stands behind what was put in. Line ends are made U+000A (TEXT.md, *What a text is*). The whole paste is one step. The text is not trimmed. When remembered pieces are pasted into a text that was emptied, they get their ids from 1 on, since the empty piece has 0.

*Example.* In `red ` (plain), `car` (bold): select all, copy, End, paste with `red car` on the clipboard gives `red `, `car` (bold), `red `, `car` (bold). A second paste, of `x`, CR, LF, `y`, adds `x⏎y` to the last piece.

Paste in Place and Paste, Preserving Layers do the same as Paste while one types. After the session all three make new elements (CLIPBOARD.md).

## What is drawn while typing

These marks are painted over the drawing and are no part of it.

**The caret** is a line 1.5 pixels wide on the screen at every zoom and under every transform. It goes from 0.8 of the letters' size above the baseline to 0.2 below it (the size after `super` or `sub`), turned and scaled with the text. Its colour is that of the text's fill, else of its stroke, else black. It is seen for 530 ms and hidden for 530 ms, and every key and press starts it anew, seen. It is drawn beside a range too, at the end that moves.

**The range** is a light blue veil, rgba(135, 206, 250, 0.45). If the text is nearly as light as that blue, it is yellow, rgba(255, 235, 80, 0.5): when 0.2126 r + 0.7152 g + 0.0722 b (parts from 0 to 1) of its fill or its stroke is within 0.15 of the same sum for (0.529, 0.808, 0.980).

| text | shape of the veil |
|---|---|
| in lines | for each line one rectangle, from the first to the last chosen letter, from the line's top, as high as the leading |
| moved text | for each piece a rectangle from −0.8 to 0.2 of its size, in the piece's frame |
| on a path | for each letter on the path (one that overflows has none) a rectangle turned with it, as wide as the letter and its spacing, from 0.8 of the size above the curve to 0.2 below |

**While a new text is dragged:** a dashed grey rectangle, rgb(100, 100, 100), 1 pixel, dashes of 4 and gaps of 4, once both sides are more than 1 pt. A new curve is shown as a grey line of 1 pixel.

**A selected text on a path under `type_on_path`:** its curve as a line of 1 pixel in rgba(180, 180, 180, 0.4), and the handle as a diamond that reaches 5 pixels from its middle, filled rgb(255, 200, 80), with an outline of 1.5 pixels in rgb(255, 140, 0).

**The pointer** is the `text` cursor while a text is edited, and an I-beam over an element the tool can open. Elsewhere it is the tool's own picture.
