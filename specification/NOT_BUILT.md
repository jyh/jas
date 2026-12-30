# Not built yet

What older pages of jas ask for and jas does not have. Nothing here is a rule, and nothing here is promised: the other pages say what jas does, and where one of them and this page seem to disagree, jas does what the other page says. What jas has and does wrongly is not here but in BUGS.md.

"Asked in" names the older page, in `transcripts/` when no folder is given. When something here is built, its row goes, and the page that treats the matter says how it works.

## Small things a panel or a dialog lacks

| No. | Wanted | Today | Asked in |
|---|---|---|---|
| 1 | **Character:** Reset Panel, No Break and Fractional Widths in the panel's menu | not in the menu | CHARACTER.md |
| 2 | The whole panel grey while no text is selected | its fields stay live | CHARACTER.md |
| 3 | Lists of common values for size, leading and tracking; Auto, Optical and Metrics by name for the kerning | plain fields; the kerning is a number | CHARACTER.md |
| 4 | **Paragraph:** lists of common values for the five number fields | plain fields | PARAGRAPH.md |
| 5 | Hanging Punctuation grey for a text without a box | always live | PARAGRAPH.md |
| 6 | **Align:** a list of common values for the spacing | a plain field | ALIGN.md |
| 7 | **Stroke:** two buttons that turn dashing on with set values, an even dash and a dash-dot | none | STROKE.md |
| 8 | With a brush on the stroke, cap, join, dashes, arrowheads and profile all grey | a brush greys none of them | STROKE.md, BRUSHES.md |
| 9 | **Gradient:** Add to Swatches puts the gradient into the library | the button does nothing | GRADIENT.md |
| 10 | An angle goes round: 370 is stored as 10 | the field is meant to stop at −180 and 180, and 370 is stored as 370 (bug 46) | GRADIENT.md |
| 11 | Within, Along and Across grey while the fill is edited; Within works | never grey for that; Within does nothing | GRADIENT.md |
| 12 | The list of methods follows the type | always all four | GRADIENT.md |
| 13 | The bin grey while the selected gradients differ | live | GRADIENT.md |
| 14 | A sign that the gradient shown is only a proposal | none | GRADIENT.md |
| 15 | **Opacity:** "Unlink Opacity Mask" reads "Link Opacity Mask" when the mask is unlinked | the words never change | OPACITY.md |
| 16 | No link picture where there is no mask | it is there, greyed | OPACITY.md |
| 17 | A caption that names the kind of the selected element | none | OPACITY.md |
| 18 | The artwork's picture dragged onto the mask's picture makes the mask | no such drag | OPACITY.md |
| 19 | **Color, Swatches, Gradient:** a double click on the fill and stroke squares opens nothing | it opens the colour picker | COLOR.md, SWATCHES.md, GRADIENT.md |
| 20 | **Swatch Options:** `°` and `%` after the numbers, the hue to 359 | no units, the hue to 360 | SWATCHES.md |
| 21 | Preview in Swatch Options shows the colour before OK | the box changes nothing | `workspace/dialogs/swatch_options.yaml` |
| 22 | A global swatch: change it, and all that wears it changes; spot colours | both boxes are grey | SWATCHES.md |
| 23 | **Boolean:** the four menu items about compound shapes grey when they cannot act | always live | BOOLEAN.md |
| 24 | A Defaults button in Boolean Options | none | BOOLEAN.md |
| 25 | A word on what an operation passed over or deleted (a text or a line among the shapes) | nothing is said | BOOLEAN.md |
| 26 | **Brushes:** "No brushes match current filter" in an empty panel | an empty panel | BRUSHES.md |
| 27 | Shift and Command clicks only pick brushes | every click paints the selection too | BRUSHES.md |
| 28 | The dialog's title names the brush or its type; a new brush has a name to begin with | "Brush Options"; no name, so OK is grey | BRUSH_OPTIONS_DIALOG.md |
| 29 | In the choices for size and roundness Rotation is grey; OK keeps every setting of the tip | it can be chosen; only the plain numbers are kept | BLOB_BRUSH_TOOL.md |
| 30 | **Artboards:** the arrows grey at the ends of the list | grey only with nothing selected | ARTBOARDS.md, which also has an example against it |
| 31 | Delete Empty Artboards grey when there is none | always live | ARTBOARDS.md |
| 32 | Artboard Options opens the topmost of several selected | the one that was clicked first | ARTBOARDS.md |
| 33 | A new artboard stands above the selected one and has the size of the topmost | it stands at the end and has the size of the selected one | ARTBOARDS.md |
| 34 | The preset in the dialog follows width and height | it opens at Custom | ARTBOARDS.md |
| 35 | Another size in the dialog keeps the chosen reference point in its place | the artboard grows from its top left corner | ARTBOARDS.md |
| 36 | **Layers:** Duplicate, Delete Selection, Delete Hidden Layers and Options in the panel's menu | not there; three are in the menu of the right button | LAYERS.md |
| 37 | New Layer asks first, with the next colour proposed | a layer at once, without a colour | LAYERS.md |
| 38 | No lock picture on an unlocked row; eyes and locks in straight columns | a pale open lock; they move in with the depth | LAYERS.md |
| 39 | Layer Options: the list of colours follows the colour that was picked | it is right only on opening | LAYERS.md |
| 40 | Template and Print of a layer | both boxes are grey | LAYERS.md |
| 41 | Shift click on the square that selects a row's artwork takes in the rows between | it is a plain click | LAYERS.md |
| 42 | **Save Workspace As** opens with the arrangement's name filled in | empty | `WORKSPACE.md` at the root |

## Tools

| No. | Wanted | Today | Asked in |
|---|---|---|---|
| 43 | **Scale, Rotate, Shear:** OK grey with nothing selected, and no reference point left behind | always live | SCALE_TOOL.md, ROTATE_TOOL.md, SHEAR_TOOL.md |
| 44 | Alt at the end of the drag makes a copy | it does not | SCALE_TOOL.md |
| 45 | A choice of nine places for the reference point | a click on the canvas | SCALE_TOOL.md |
| 46 | Transform Again; Transform Each, every element about its own middle | none | SHEAR_TOOL.md, ROTATE_TOOL.md |
| 47 | A box with handles round the selection, to scale and turn it | none | TRANSFORM_BOX.md, a sketch |
| 48 | **Shapes:** Alt draws from the middle | Alt does nothing | RECT_TOOL.md, ELLIPSE_TOOL.md |
| 49 | Shift holds a line, a segment of the pen and a move to steps of 45° | Shift does not | LINE_TOOL.md, PEN_TOOL.md, `TOOLS.md` at the root |
| 50 | Shift keeps a polygon or a star upright; the arrow keys change its points while it is drawn | neither; five points each | POLYGON_TOOL.md, STAR_TOOL.md |
| 51 | The radius of the rounded rectangle and the shape of the star can be set | they are fixed | RECT_TOOL.md, STAR_TOOL.md |
| 52 | The line tool shows a dashed line while it is dragged | a solid one | LINE_TOOL.md |
| 53 | **Pen:** a handle placed earlier can be dragged again while the path is drawn | not until it is done | PEN_TOOL.md |
| 54 | **Anchor Point:** the handles are seen while they are pulled | at the release | ANCHOR_POINT_TOOLS.md |
| 55 | **Paintbrush, Blob Brush:** the pressure, tilt and bearing of a stylus | these choices act like a fixed value | PAINTBRUSH_TOOL.md, BLOB_BRUSH_TOOL.md |
| 56 | Redrawing across the start of a closed path replaces the shorter of the two ways round | the way that does not cross the start | PAINTBRUSH_TOOL.md |
| 57 | Alt acts on the picture at once in the Paintbrush and the Artboard tool | at the next move of the pointer | PAINTBRUSH_TOOL.md, ARTBOARD_TOOL.md |
| 58 | An eraser for elements of every kind | the Blob Brush erases only its own blobs, the Path Eraser cuts lines | BLOB_BRUSH_TOOL.md |
| 59 | A circle that shows the reach of the Path Eraser and the Smooth tool | none | PATH_ERASER_TOOL.md, `TOOLS.md` at the root |
| 60 | A **Width tool**, which pulls a stroke wider or narrower at a point | the profiles in the Stroke panel only | WIDTH_TOOL.md |
| 61 | A **Touch Type tool**, which moves, scales and turns single letters | none | CHARACTER.md, `TOOLS.md` at the root |
| 62 | A **Vertical Type tool** | none | CHARACTER.md |
| 63 | **Gradient tool:** the stops on the canvas; nodes of a freeform gradient | the handles only | GRADIENT_TOOL.md |
| 64 | **Eyedropper:** the colour of the point under it, also outside the window | the paint of the element | EYEDROPPER_TOOL.md |
| 65 | **Magic Wand:** a likeness between gradients | a gradient never makes two elements alike | MAGIC_WAND_TOOL.md |
| 66 | **Hand:** Shift keeps to one direction; turning the view | neither | HAND_TOOL.md |
| 67 | **Zoom:** steps that glide, a key that lends the tool for a moment, zoom to the selection | none | ZOOM_TOOL.md |
| 68 | **Artboard tool:** Shift and Alt while drawing one, several resized at once, a box to leave the artwork behind, its measures shown while dragging, renaming on the canvas | none | ARTBOARD_TOOL.md |
| 69 | Snapping to edges, middles, a grid or guides, in any tool | jas snaps nothing on the canvas | ARTBOARD_TOOL.md |

## Text

| No. | Wanted | Today | Asked in |
|---|---|---|---|
| 70 | The computer's own fonts and their styles, with a search, each name in its own face | nine fixed fonts, four styles | CHARACTER.md |
| 71 | Superscript and Subscript on a part of a text | nothing happens | CHARACTER.md |
| 72 | Kerning and the two scales on a part of a text | they belong to the whole text | CHARACTER.md |
| 73 | Snap to Glyph on the canvas, with a menu on selected text | the buttons in the panel do nothing | CHARACTER.md |
| 74 | An automatic value in parentheses, "(14.4 pt)" | the bare number | CHARACTER.md, PARAGRAPH.md |
| 75 | Tab stops, drop caps, styles of paragraphs, a list that goes on counting, a choice of how lines are broken | none | PARAGRAPH.md |
| 76 | Digits of other scripts in numbered lists | European digits | PARAGRAPH.md |

## Paint, strokes and shapes

| No. | Wanted | Today | Asked in |
|---|---|---|---|
| 77 | Freeform gradients | the type is stored, nothing is drawn; the button looks live and does nothing | GRADIENT.md |
| 78 | A library of gradients that belongs to the document | three fixed libraries | GRADIENT.md |
| 79 | A third state of a checkbox where the selection differs | on or off | PARAGRAPH.md, GRADIENT.md |
| 80 | Patterns as a fill; scaling them apart from the shape | none; both boxes in Scale Options are grey | SCALE_TOOL.md |
| 81 | Making Scatter, Art, Pattern and Bristle brushes in the dialog, with a sample stroke | Calligraphic only, no sample | BRUSH_OPTIONS_DIALOG.md |
| 82 | Brushes dragged into the panel and out of it | none | BRUSHES.md |
| 83 | Outline Stroke, the stroke as a shape of its own | none | `DASH_ALIGN.md` at the root |
| 84 | The Boolean operations Outline and Trap | none | BOOLEAN.md |
| 85 | Effects that stay live, such as a shadow | none | BOOLEAN.md, SCALE_TOOL.md |
| 86 | **Symbols:** pictures of the masters, Redefine, Duplicate and Detach in the panel; a change to a part of one instance | a list of names; New, Place and Delete | `SYMBOLS.md` at the root |

## Layers, artboards, pages and print

| No. | Wanted | Today | Asked in |
|---|---|---|---|
| 87 | Three buttons under the list of the Layers panel | none | LAYERS.md |
| 88 | Isolation hides the other layers and brings them back | it dims them | LAYERS.md |
| 89 | Dim Images is kept with the layer | the box is not kept | LAYERS.md |
| 90 | **Artboards panel:** the arrow keys move the selection; rows are dragged to another place, several together | neither; the buttons Up and Down move rows | ARTBOARDS.md |
| 91 | Convert to Artboards; Rearrange, with its dialog | both are grey | ARTBOARDS.md |
| 92 | The canvas is faded outside the artboards | the box is stored, nothing is faded | ARTBOARDS.md |
| 93 | The pixel shape for video changes the picture | the number is stored | ARTBOARDS.md |
| 94 | Show Options of the Opacity panel shows two boxes for the page | only its check mark changes; the menu has both | OPACITY.md |
| 95 | A grid, coloured paper and the two display switches of Document Setup | stored, nothing is seen | PRINT.md |
| 96 | **Print:** a choice of printer, Page Setup and Setup | grey | PRINT.md |
| 97 | A small picture of the page in the Print dialog | none | PRINT.md |
| 98 | Copies, ranges of artboards, paper size, tiling, screens, profiles and the other settings that EXPORT.md, *Which settings count*, names as without effect | stored, the PDF does not heed them | PRINT.md |
| 99 | Printing presets that a person saves | one built-in preset | PRINT.md |

## The large ideas

These are directions, not features with a form. They stand in `VISION.md` and `docs/ROADMAP.md`:

- a program or an assistant that proposes edits, which the artist sees and accepts or refuses (`docs/AGENT_API.md` has the part that exists);
- freehand ink on one layer with exact shapes beside it;
- relations between elements: a connector that follows its blocks, a pair of eyes that mirror each other, a figure that can be posed;
- fitting concepts to what is drawn by hand, beyond regular polygons, and one set of marks read as several things at once;
- named versions of a drawing, comments, working together;
- animation, which is put off until the maintainer asks for it.

`KEYBOARD_SHORTCUTS.md` lists the shortcuts of a much larger program, with tools that jas does not have (reflect, free transform, shape builder, perspective, mesh, blend, slices, scissors, and more), rulers, guides and a grid. `REQUIREMENTS.md` is the text the project began with. Both are kept as sources of ideas; that a thing is named there does not mean that it is wanted now.
