# The specification of jas

jas is a vector drawing program that runs in a browser. A person draws shapes, paths and texts with tools, arranges them in layers and groups, gives them fills, strokes, gradients and masks, and saves the drawing as an SVG file that other programs can show and jas can open again without loss. These pages say what jas does, so exactly that somebody who has never seen it can build it.

**This folder is the specification of jas.** Where an older text in this repository says something else, these pages are right: the notes in `transcripts/`, the design texts at the root, and the comments and descriptions in the YAML are history, or have fallen behind. An older page whose subject is treated here says so in its first lines.

The pages are read together with three things that they do not repeat: `workspace/`, jas's own YAML for tools, panels, dialogs, menus, actions and state, which the program reads as it is; `schema/`, which says what that YAML may hold; and `assets/`. Most pages end with a list of places where the YAML's words and the program part.

**They say what is right**, which is nearly always what jas does. Where the program has a known bug, or does not follow a decision yet, the page gives the rule and then says so, in a paragraph of its own that begins "Not so yet":

> **Not so yet (bug N).** What jas does today.

BUGS.md lists all these places. What has been wished for and does not exist is in NOT_BUILT.md.

**They describe the web app**, which is built from `jas_dioxus/`. The Mac app in `JasSwift/` follows the same YAML and the same shared tests. How far it agrees with every sentence here has not been surveyed; BUGS.md says of each bug whether the Mac app has it too, as far as that is known.

**A change to what jas does changes its page**, in the same pull request. `CONTRIBUTING.md` says how.

## What jas is made of

**The document** is a tree: layers at the top, in them groups and elements, each element with its geometry, paint, transform and opacity. Beside the tree the document has a selection, one layer into which new things go, masters of symbols, artboards, a page setup and print settings. All lengths are points and y grows downward. See DOCUMENT.md.

**Live elements** are elements that jas works out again whenever they are needed: an instance of a symbol, a shape joined out of others, a figure made from a few numbers, a scaled element. See LIVE.md.

**Operations** are the only way in which a document changes. An operation is a verb with finished values. A person's deed is one operation or several, bound into one undo step. See OP_LOG.md.

**Expressions, actions and effects** are the language in which the YAML says what a button, a menu item, a key or a tool does. An action is a list of effects; an effect writes state, opens a dialog, or starts an operation; every condition and value is an expression. See SCHEMA.md and EFFECTS.md.

**The window** has a menu bar, tabs for the open documents, a toolbar, the canvas, and docks with panels. Dialogs stand over it. All widgets come from the YAML and follow one set of rules. See WIDGET_EVENTS.md, WORKSPACE.md and APP.md.

So a press on a button of the Align panel goes this way: the widget names an action; the action's effects are run over the state and the document; they ask for a move of the selected elements; the document changes, one undo step is made; the canvas and all panels show the new document.

## The pages

| page | what it answers |
|---|---|
| **The drawing** | |
| DOCUMENT.md | what a document holds; ids, tree paths, control points, boxes, transforms, colours, gradients |
| LIVE.md | instances and symbols, compound shapes, concepts, transformed and recorded elements |
| TEXT.md, TEXT_LAYOUT.md | what a text is made of; where its lines break and its letters stand |
| DATA.md | the document, and the arrangement of the window, written as JSON |
| **Files** | |
| SVG_READING.md | from any SVG text to a document |
| CSS.md | which value each property ends up with; all colour syntax |
| SVG_TEXT.md | texts in files, read and written |
| SVG_WRITING.md | the file that jas writes, and its own attributes |
| LEFT_OUT.md | what jas tells the person it could not take over |
| EXPORT.md | PDF, and what a browser keeps between two visits |
| **Changing the drawing** | |
| OP_LOG.md | every operation, its parameters and refusals; undo steps |
| SELECTION.md | what a click, a marquee and Select All take |
| EDITING.md | moving, grouping, transforming, painting, simplifying, masks, symbols, dropping rows |
| BOOLEAN.md, ALIGN.md, CLIPBOARD.md | joining and cutting shapes; aligning and distributing; copy and paste |
| ARTBOARDS_PRINT.md | artboards, document setup, print settings |
| **Tools and picture** | |
| BOX.md | the box with handles round the selection: pulling, turning, and back to the drawn shape |
| SNAPPING.md | what catches on the edges, middles and points around, and how it is turned off |
| TOOLS.md | how a tool runs; selecting, transforming, viewing, artboard, eyedropper and gradient tools |
| TOOLS_DRAWING.md | the tools that make and reshape shapes and paths |
| TYPING.md | the two type tools and the editing of a text |
| STROKES.md | dashes, arrowheads, width profiles, brushes |
| CANVAS.md | how the document becomes a picture |
| **Language and window** | |
| SCHEMA.md, EFFECTS.md | expressions; state, actions and effects |
| WIDGET_EVENTS.md, DIALOGS.md | widgets, what they take and show; dialogs |
| PANELS.md, LAYERS.md, TEXT_PANELS.md | each panel: what it shows and what it does |
| WORKSPACE.md | panes, docks, saved workspaces |
| APP.md | start, documents, menus, keys, what is kept |
| **What is missing** | |
| BUGS.md | where jas is not yet as these pages say |
| NOT_BUILT.md | what older texts ask for and nobody has built |

## In what order to build

The parts lean on each other in this order. Each step can be tried by itself.

1. **The document** in memory and as JSON, with its boxes and transforms: DOCUMENT.md, DATA.md, the easy half of LIVE.md.
2. **Files:** the XML, units, structure, shapes and paint of SVG_READING.md, then CSS.md, then SVG_WRITING.md, SVG_TEXT.md and LEFT_OUT.md. From here on a drawing can be opened, and everything after it can be tried on one.
3. **Operations:** OP_LOG.md, SELECTION.md, EDITING.md, ALIGN.md, CLIPBOARD.md, then BOOLEAN.md and the rest of LIVE.md.
4. **Expressions** and the reading of the YAML: SCHEMA.md.
5. **Tools:** TOOLS.md, BOX.md, SNAPPING.md, TOOLS_DRAWING.md, the dashes of STROKES.md.
6. **Actions, widgets, dialogs, panels:** EFFECTS.md, WIDGET_EVENTS.md, DIALOGS.md, PANELS.md, LAYERS.md, ARTBOARDS_PRINT.md; menus and keys in APP.md; the arrangement of the window in WORKSPACE.md.
7. **Text:** TEXT.md, TEXT_LAYOUT.md, TYPING.md, TEXT_PANELS.md.
8. **The page:** CANVAS.md, the rest of STROKES.md, and what APP.md, WORKSPACE.md and WIDGET_EVENTS.md say of the page and its names.

## Rules that hold everywhere

- **Points and pixels.** The document is in points, a file in user units, by plain size 0.75 pt each. The canvas is in pixels: at zoom 1 one point is one pixel.
- **Nothing there is not the same as zero.** `fill` null is no fill. A name that is not there is null.
- **"Does nothing"** means: no change, no undo step, no message. **"Refused"** means: nothing is changed, and the refusal has a name.
- **What cannot be read is passed over** and costs only itself. A bad colour, number or path data never stops the rest.
- **No undo step without a change.** A deed that leaves the document as it was adds nothing to Undo.
- **State is not document.** Undo does not bring back the state of panels, tools or dialogs.
- **Numbers** are ordinary double precision numbers and are not rounded, unless a page says where and how.
- **Order.** Index 0 is the undermost child and is painted first; "topmost" is the last. The Layers panel shows the topmost first.
- **New ids** have eight letters or digits, by chance. The operations take them as they are given.

## The words

| word | meaning |
|---|---|
| element | anything in the tree. A **container** is a layer or a group; a **leaf** has no children |
| tree path | the place of an element, `[0, 2, 1]`; **path** alone is the shape |
| anchor, handle, control point | an anchor lies on the path, its handles steer the curve; control points are the numbered points of any element that a partial selection names |
| selected whole, partly selected | kind `all`; kind `partial` |
| marquee | the rectangle dragged to select |
| geometric box, painted box, evaluated box | without the stroke; with it; the geometric box as it lies on the page under all transforms |
| paint | fill and stroke together |
| master, original, instance | a symbol in `symbols`; what an instance shows, a master or any element with an id; the live element that shows it |
| piece, marker piece | a run of a text with its own attributes (`tspan`); the empty piece that carries the attributes of a paragraph |
| point text, area text, text on a path | without a box, with a box, along a path |
| caret, range | the place, or the letters selected, while typing |
| operation, undo step | a verb with its parameters; what one Undo takes back |
| action, effect | a name in `actions.yaml`; one entry of an `effects` list |
| state, panel state, dialog state, tool state | the four stores of what is not document |
| widget, bind, commit, press | a node of a panel or dialog; its tie to a value; a value handed over; a click on it |
| pane, dock, group of panels, panel | the toolbar, canvas and dock areas; a dock holds groups; a group shows one of its panels at a time |

## How these pages were made

AI models wrote them in December 2026 from the program itself: its source, its YAML, and what its core answered to many random questions. Other models, who had only the pages, then foretold what jas does with things they had not seen, and what they got wrong was mended. Known bugs, the maintainer's decisions and what is not built were put in afterwards, and tried in the web app. Much of what is seen only on the screen was written from reading the source and has been tried only in part. So a page can still be wrong. Whoever finds a sentence that is not so should mend it, or open an issue.
