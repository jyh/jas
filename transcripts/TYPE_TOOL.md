# Type tools

> **History.** What jas does is now written in [specification/TYPING.md](../specification/TYPING.md). Where the two disagree, that page is right.

Two tools place and edit text: the **Type** tool (point text
and area text) and the **Type on Path** tool (text flowed along
an existing path). Both are permanent-native per
`NATIVE_BOUNDARY.md` §6 — text editing involves IME, font
shaping, text-run segmentation, and caret geometry that don't
fit the YAML effect model.

| Tool          | Shortcut | Commits to                             |
|---------------|----------|----------------------------------------|
| Type          | T        | new `Text` element (point or area)     |
| Type on Path  | —        | new `TextPath` element using a path's d|

Both tools own in-place editing sessions while the text element
they just created (or re-entered) is under the caret.

**Cursor:** I-beam for both; switches to crosshair while
placing the initial rectangle / clicking the target path.

## Type tool

Two creation gestures:

- **Click** — places a **point-text** element at the cursor.
  The text flows freely; line breaks require explicit newlines.
  The element's `text_width` / `text_height` grow with content.
- **Click and drag** — places an **area-text** element inside
  the drag rectangle. The text wraps to the rectangle's width;
  additional lines extend the visible region up to the height.
  Overflow behavior depends on the `tspan` overflow rules;
  see `PARAGRAPH.md` for paragraph-level specifics.

Either gesture immediately opens an editing session with the
caret at the end of the (empty) text. The session owns all key
input until:

- The user clicks outside the element (commits edits, ends session).
- The user presses Escape (commits and ends).
- The user switches to another tool (commits and ends).

## Type on Path tool

Three gestures:

- **Click on a Path** — converts it into a `TextPath` with
  empty content, opens an edit session, and types along the
  path. Characters follow the curve at their baseline; the
  path's d is preserved verbatim, and the text starts at the
  point of the curve nearest the click.
- **Drag** — draws a curve from press to release and opens a
  session on it, its text starting at the beginning.
- **Drag the start handle** (the orange diamond on a selected
  text on a path) — moves where the text begins.

`start_offset` holds where on the path the text begins
(0 = start of d, 1 = end).
A path of several pieces is as long as its pieces together. A move draws
nothing: the jump to the next piece is 0 long, no letter stands on it, and
no press or start handle takes to it. A letter whose middle is past the end
of a piece stands on the next one, and one whose middle is that end stands
on the piece that ends there.

Each letter stands with its middle at its place along the path, turned
as the path is there: a letter that reaches over a corner is turned as
the side its middle is on, and on a curve each letter is turned as the
curve is. A range is in its own face and size, in its case, and spaced,
underlined and struck through as the Character panel says; each letter
has its piece of the line, turned with it. What would move a letter off
the path is not drawn: a baseline shift, a scale, a turn of its own. The
letters past either end of the path are not drawn: those whose own
middle is off it. The spacing after a letter is no part of the letter,
so it moves the next one and turns none (SVG 2, text on a path; a
browser may take the middle of both, and a widely spaced line leans
there). The tools go by the same middle: what is drawn is what is lit
and clicked, and the caret and the highlights reach over the spacing.

The curve is no part of the artwork: it is not drawn, printed or
exported. While Type on Path is the tool, each selected text on a
path shows its curve, as a faint line, and its start handle.

## What a click opens

A press with either tool opens the uppermost text it may type in
under the pointer: the Type tool a point or area text, by its box;
Type on Path a path or a text on a path, by its curve. Upper means
later in the document, across layers, and groups are searched at
every depth, as is a layer in a layer. What is typed is written
where the text stands.

Text that is hidden or locked is passed over, whether it is so by
itself or by a group or a layer above it, and the press reaches
what is under it. Locked is immutable (`LAYER_STRUCTURE.md` §15.1),
and letters typed into hidden text would go in unseen. When there
is nothing to open, the Type tool starts a new text in the active
layer and a click with Type on Path does nothing.

A text is where it is drawn: at any pan and zoom, and through
its own transform and those of the groups and layers it is in. A
text turned on the page is opened by a click on the turned
letters and by none where they used to be. The same holds for
everything the tools do with an open text: a press or a drag
reaches the letter under the pointer, the caret and the
highlights are drawn on the letters, turned and scaled with
them, and the start handle is drawn, pressed and dragged on its
curve. The caret's line alone keeps its width on screen.

A path that becomes a text on a path keeps its place and all that
it wears: its transform, opacity, blend, mask, name and id. How near
a press must be is measured on the screen: within 10 pixels of the
curve as it is drawn, at every zoom and at any scale the curve
itself wears, and the same for the start handle. What tells a drag
from a click, 4 pixels, is measured there too.

While a text on a path is open, a press within 20 pixels of its
curve stays in it; for the Type tool, a press in the text's box.

`test_fixtures/text_session/opening.json` holds the clicks, and
each port runs them at two views.

## How a text is drawn

The three apps and the printed page draw every look of the Character panel
beside every other, on a line, in a frame and along a path.
`test_fixtures/paint/text.json` holds one of each beside the same letters
put there as plain words, and each port draws both.

- **An underline** is 0.12 of the size below the baseline and a
  strikethrough 0.3 above it, each 0.07 of the size thick and never under
  1 pt. It is as long as the letters and the spacing after each, over the
  stretched spaces of a justified line and not over the space a line is
  broken at. It is raised and turned with its letters.
- **An anchored line** is measured with its spacing, the one after the last
  letter too.
- **A range moved along the line** (a tspan's `dx`, in its own size), or with a
  transform of its own, is drawn so on a text of one line. A text of several
  lines keeps its lines, and the step and the transform are not drawn.

## Where the lines and the caret are

The canvas, the caret, a press, the element's box and the saved file
all ask one layout, so they cannot disagree about where a letter is.

- **The first baseline is 0.8 of the font size below the element's
  `y`, whatever the leading.** It is the `y` the saved file gives the
  text, where any program draws it. Changing the leading moves the
  lines after the first.
- **Each later baseline is one leading further down.** Auto is 120%
  of the size (CHARACTER.md), or the paragraph's own Auto leading
  percent; a paragraph's space before and after is added between
  paragraphs. In superscript and subscript the size is the smaller
  one the letters have.
- **A point text's box** holds its letters where they are drawn: from
  its `y` to 0.2 of the size below its last baseline, and from where
  the first of its lines begins to where the last one ends, with the
  indents, the anchor, the tracking, each letter's own face and the
  two scales. A press anywhere in it opens the text.
- **The caret stands at the left edge of the letter it is before,**
  with everything that moves the letter: the line's indent and
  alignment, the point text's anchor, the tracking and kerning of
  the letters before it, each in its own face and size, a baseline
  shift, and the horizontal and vertical scale. It runs from 0.8 of
  the size above the baseline to 0.2 below. On a line with no letter
  it stands where the first one would.
- **A letter is as wide as the line grows by it.** Here a letter is an
  extended grapheme cluster (UAX #29) — a multi-codepoint conjunct
  (`क्षि`), ZWJ emoji (`👨‍👩‍👧`), Thai mark stack (`น้ำ`), or decomposed
  accent (`é`) is measured whole rather than by pairs of Unicode scalars,
  with its width standing on its first scalar, and it is drawn whole where
  letters are drawn one by one (turned, or along a path). Two clusters are
  one letter there, and take one letter spacing, when a virama ends the
  first and the face makes one sign of them (`ಕ್ಷ`, `ශ්‍රී`): the two
  together are not as wide as the two apart, by more than a thousandth.
  Which pairs can be one is the script's to say, for a face's kerning is
  no join: in Tamil `க்ஷ`, `ஸ்ரீ` and `ஶ்ரீ` alone, in Sinhala those with
  a joiner, in Gurmukhi a letter that has a form below; in Thai, Lao,
  Tibetan (U+0F84) and Myanmar (U+103A) none. The caret still stops
  between the clusters, and never inside one (Editing sessions, below). A
  face sets some pairs closer (AV) and some as one sign (fi), and a line
  is drawn so; a letter is measured with the one after it, less that one
  alone, so the letters of a line are together as wide as the line. The
  last letter of a range or before a line break is as wide as it is alone.
  Type along a path is set the same way. (Windows neither measures nor
  draws such pairs yet.)
- **A press goes to the nearest gap between two letters** of the line
  it is on. A line reaches down to the top of the next, and so does
  the highlight of its selected letters.
- **A range moved along one line** (`dx`, or a range's own transform)
  carries its box, its caret, its selection highlight and a press into
  that range's drawn frame; multi-line and area text keep their lines
  and ignore both.

`test_fixtures/text_session/lines.json` holds the lines of a text in
each of these, in points. A reader measures its own letters, puts the
caret before each one, and presses there.

## Editing sessions

Both tools delegate to the shared `TextEditSession` (native
code — per-language `text_edit.<ext>`). The session:

- Renders the caret with a blink timer owned by the canvas.
- Routes keyboard input via `capture_keyboard()` returning True. While typing, one letter is one extended
  grapheme cluster (UAX #29) for the keys too: Backspace removes the
  whole letter before the caret, Delete the whole letter after it,
  and Left and Right step over a whole one. No key leaves a part of
  a letter behind.
- Handles IME composition.
- Wraps text to the element's `text_width` when area mode.
- Maintains a per-tspan selection range for Character / Paragraph
  panel writes.

Panels that push attributes onto the selection (Character,
Paragraph, Stroke, Fill) route through the session when one is
active: writes go to `tspan` override fields on the current
selection range, and the element's `tspans` array is updated
on commit.

## Edit commands while typing

While a session is open, Undo, Redo, Cut, Copy, Paste and Select
All act on the text being typed, not on the document's objects:

- Undo and Redo step through the session's own edits, one letter
  or one paste at a time. When there is nothing left to undo in
  the session, Undo does nothing; it never reaches the edit made
  before the session.
- Select All selects the letters. Cut and Copy take the selected
  letters, and do nothing when none are selected. Paste puts the
  clipboard's text at the caret, in place of the selected
  letters.

It makes no difference how the command is given. An item of the
menu bar or of the canvas's right-click menu does exactly what
its key does: the app sends the item's
shortcut (`workspace/shortcuts.yaml`) to the tool first, and
only a command the tool declines (Save, Group) runs on the
document. The session stays open, so the next letter lands at
the caret the command left.

The Edit menu's Undo and Redo are enabled by the session's
history while it is open (`active_document.can_undo` and
`can_redo`), and by the document's again once it ends. The whole
session is one step of the document's undo, unless another command
runs in the middle of it (below).

`test_fixtures/text_session/edit_commands.json` holds the cases.
Each port runs every case twice, by key and by menu.

Every Paste item is the session's: Paste in Place and Paste,
Preserving Layers put the text at the caret too. Artwork on the
clipboard (a copied shape) is not letters, so the session declines
it and the paste is the document's, by the rule below: the shape is
pasted and selected, and typing ends. With no text on the
clipboard there is nothing to paste: the session takes it and
nothing changes, selected letters included.

## Other commands while typing

Every other command acts on the document: an Object menu item, a
panel's button or row, a dialog's OK, a script. It is an undo step
of its own. The text typed before it is the step before, so one
Undo takes back the command and leaves the text, and a second one
takes back the text.

Typing then goes on if there is still something to type in. It
ends when, after the command,

- the text is gone, or its letters are no longer the ones typed;
- something else is selected, or nothing is;
- the text is hidden or locked, itself or with its layer.

So Hide, Lock, Delete and Make Instance end it, as a click
outside the text does. Moving the text, giving it a colour or a
typeface, and adding an artboard do not: the caret stays, and what
is typed next is a third step. Zoom is no document command, so the
text typed on both sides of it stays one step. A document command
that finds nothing to do (Ungroup, on a text) adds no step, but the
text before it and the text after it are two.

Typing also ends with its document. When that is closed, or another
is opened in its place, nothing of the session goes with the tool
into the next one.

`test_fixtures/text_session/other_commands.json` holds the cases.

## Relationship to the Character / Paragraph panels

- The **Character panel** (see `CHARACTER.md`) controls
  font-family, size, weight, letter-spacing, etc. — properties
  that apply at the tspan level inside a Text element.
- The **Paragraph panel** (see `PARAGRAPH.md`) controls
  alignment, indents, hyphenation, and word-/letter-spacing
  justification controls.
- Both panels read from the current selection (tspan range) and
  write back through the edit session.

## Why these stay native

Unlike shape tools — which are essentially "capture two points,
compute geometry, commit" — text editing is a stateful
interaction with:

- Keyboard input (including IME for non-Latin scripts).
- Font shaping and kerning via platform font engines.
- Line-break calculation sensitive to locale and wrap width.
- Caret / cursor blink driven by a timer loop.
- Selection rendering that overlays glyph runs.
- Clipboard integration (plain text, rich text).

The `workspace/tools/*.yaml` grammar is expressive for the
draw-a-shape pattern but doesn't have primitives for any of
the above. Making the Type tools YAML-driven would mean either
expanding the grammar (large) or forwarding every keyboard
event to a native handler (defeats the purpose). The policy in
`NATIVE_BOUNDARY.md` §6 is to leave them native; all four
apps (Rust, Swift, OCaml, Python) keep hand-written
`type_tool.<ext>` and `type_on_path_tool.<ext>` files.

## Related tools

- **Selection tools** pick up committed Text / TextPath
  elements for moving, scaling, duplicating.
- **Anchor Point tools** on a TextPath element edit the path,
  which reflows the text.
