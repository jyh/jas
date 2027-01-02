# The panels for paint, geometry and libraries

This page says, panel by panel, what the Color, Swatches, Gradient, Brushes, Stroke, Opacity, Properties, Align, Boolean, Artboards, Symbols, Concepts and Magic Wand panels show and what each field, button, tile and menu item does. How a widget takes a typed value, when it is refused and how it looks is in WIDGET_EVENTS.md; how an action runs, what `set` and `set_panel_state` write and what the library effects do is in EFFECTS.md; what paint, masks and strokes become in the document is in EDITING.md and STROKES.md. The Layers panel has its own page, LAYERS.md.

## What holds for all panels

**A field shows one of three things:** a value of the selection, the value for new elements, or a value of the panel itself.

| panel | nothing selected | something selected | the elements differ |
|---|---|---|---|
| Color, and the fill and stroke squares | the paint for new elements | the common paint of all leaves | the paint for new elements |
| Gradient | the panel's own values | the common gradient, or a proposal made from the colour | the stops of the first; every other field by itself, blank where they differ |
| Stroke | the stroke for new elements | the common stroke | every field by itself, blank where they differ |
| Opacity: mode and opacity | the panel's own values | the common mode and opacity | each by itself, blank where they differ |
| Opacity: mask | no mask | the mask of the first, if all have one | |
| Properties | 0, opacity 100, `normal` | the box of all; the rest is what they share | the box of all; every other field by itself, blank where they differ |
| Swatches, Brushes, Align, Boolean, Artboards, Symbols, Magic Wand | their own state | their own state | |
| Concepts | the list | the list; the parameters, if it is a single generated element | the list |

"First" is the first entry of the selection (SELECTION.md). Fields for paint look into groups and layers at every depth: a selected group stands for its leaves. Opacity, blend mode, box, rotation and masks belong to the selected element itself, so for a group they are the group's own. Partly selected elements count like wholly selected ones.

**A blank field** says that the selected elements differ in it. Entering it and leaving it again changes nothing. A value typed or picked in it goes to every selected element, and the other fields keep each element's own value. A box that can be ticked looks unticked while it is blank, and a click ticks it.

**Commit and undo.** A commit that changes the document is one undo step. One that leaves every element as it was makes none. An edit of the panel's own state, of a library, or of the paint for new elements never makes one. An edit reaches all selected elements unless this page says otherwise.

**Two edits at once.** An edit of a colour, or of a field of the Stroke panel, changes the selection *and* the paint for new elements. After it, a newly drawn element looks like the one just edited. The edits that work on each element's own colour (invert, complement, swap) leave the paint for new elements alone while something is selected.

## The active colour

The **active side** is the fill while `state.fill_on_top` is true, else the stroke. A click on the fill square or the stroke square (toolbar, Color, Swatches) brings that side to the top and changes nothing else. A double click opens the colour picker for it (DIALOGS.md).

The **active colour** is the colour of the active side as the panels show it:

1. All leaves of the selection have the same paint on that side: that colour. All have none: none. In a text each piece that is not empty counts by itself. **The whole paint is compared, not only its colour:** two fills are the same if colour and opacity are, two strokes if also width, cap, join, limit, dashes, alignment and arrowheads are. So two strokes of one colour and different widths differ.
2. They differ, or nothing is selected: the paint for new elements. For the expressions `state.fill_color` and `state.stroke_color` in an action a selection that differs reads as `#ffffff` for the fill and `#000000` for the stroke.
3. While a range of a text is being edited, that range stands for the selection.

A gradient does not count: the solid colour under it is shown, or none.

**Choosing a colour**, by a swatch, a recent colour, black, white, hex, a channel or the bar:

- Every leaf of the selection gets it on the active side. The opacity of the side stays, and so does everything else of a stroke. A leaf without a stroke gets one of 1 pt, `butt`, `miter`, without dashes. Which leaves are reached, and that a gradient stays above the new colour, is in EDITING.md, *Fill and stroke*.
- The paint for new elements gets it too.
- It goes to the front of the recent colours.
- `#abc` is read as `#aabbcc`. A string that is no colour does nothing.

**While a text is edited** and the fill is active, the colour goes to the selected range, or, with only a caret, to the letters typed next. Invert and Complement go the same way: in the range each piece's own fill is changed, a piece without a fill keeps none, and the result goes to the recent colours only if the whole range then has one colour; with only a caret the fill of the letters typed next is changed. The paint for new elements stays.

**None** takes the paint of the active side away from the selection and from the paint for new elements. It is not a recent colour. A gradient on that side stays and is still painted, now without a colour under it. The None button under the squares does the same for the side that is on top.

**Recent colours** are kept for each document, ten at most, the newest first. The same list serves fill and stroke, and the Color and the Swatches panel. A colour that is chosen again moves to the front and is not listed twice. An empty place is disabled.

### The buttons beside the squares

- **Swap:** with a selection each leaf swaps its own paints (EDITING.md) and the paints for new elements stay. With none, the two paints for new elements change places, a none included.
- **Default** (`reset_fill_stroke`): white fill, black stroke of 1 pt, for the selection and for new elements. The fill comes to the top. All fields of the Stroke panel go back to their plain values, except Align dashes to corners, which stays as it is in the panel and is written with the strokes. On the selected leaves dashes, caps, arrowheads and width points go. The opacities of fill and stroke stay, and **so do gradients**, which now lie above white and black. A leaf without a stroke gets one with the opacity of the first selected element's stroke, or else of the first stroke in the selection. One undo step.
- **Color** (`set_fill_type_solid`): every selected leaf with a gradient on the active side loses it and takes the colour of its first stop. If the active colour was none when the button was pressed, black is then chosen. So an element whose gradient has no solid colour under it ends black, whatever its stops. *Example.* A red rectangle is given a gradient and then the colour green; Color makes it red again, the first stop.
- **Gradient** (`set_fill_type_gradient`): every selected leaf without a gradient on the active side gets one from its own colour C: C at 0, white at 100, linear, angle 0. From none it is black to white. The colour under it stays. Leaves that have one keep it.
- With nothing selected, Color changes a none to black and nothing else, and Gradient does nothing.

## The Color panel

**Pick from Screen**, in the panel's menu, lets the person take the colour of any place on the screen, also outside the window, with the picker that the system lends: on the Mac its own, in a browser the `EyeDropper` of browsers that have one; on Windows, which lends none, the app shows one: a picture of the screen with a magnifying glass at the pointer. The colour is then chosen like one of the panel's. Broken off (Escape), nothing changes. Where the browser has none, the row is grey (`host.picks_screen_color` is false).

### Modes and channels

The panel's menu picks one of five modes. A change of mode changes no colour. The mode starts as HSB, holds for all documents and is not stored.

| mode | sliders and fields |
|---|---|
| Grayscale | K 0–100 |
| HSB | H 0–359, S and B 0–100 |
| RGB | R, G, B 0–255 |
| CMYK | C, M, Y, K 0–100 |
| Web Safe RGB | R, G, B 0–255; the sliders move in steps of 51, the fields take every number |

All channels and the hex field are derived from the active colour. First each part (0 to 1) is multiplied by 255, rounded and held in 0 to 255; then the whole numbers are converted by the formulas below. In every formula "rounded" means to the nearest whole number, a half upwards.

When the active colour is none, the sliders and the bar are disabled; None, Black, White and the recent colours can be pressed. The fields beside the sliders are disabled with them. The hex field is declared disabled too, but on the page it still takes what is typed (WIDGET_EVENTS.md, *Parts of a widget*), and the element then gets that colour.

**RGB to HSB.** r, g, b are the parts divided by 255, max and min the largest and smallest, d = max − min.
- B = 100·max; S = 100·d/max, or 0 when max is 0.
- H = 0 when d = 0. Else h = (g − b)/d, plus 6 if g < b, when max is r; else (b − r)/d + 2 when max is g; else (r − g)/d + 4. H = 60·h rounded, and 360 becomes 0.

**HSB to RGB.** H is first held in 0 to 360, S and B in 0 to 100. With s = S/100 and v = B/100: c = v·s, x = c·(1 − |(H/60 mod 2) − 1|), m = v − c. The triple is (c, x, 0) for H below 60, (x, c, 0) below 120, (0, c, x) below 180, (0, x, c) below 240, (x, 0, c) below 300, (c, 0, x) from 300; H = 360 counts as 0. Each part is 255·(value + m), rounded.

**RGB to CMYK.** Black (0, 0, 0) is 0, 0, 0, 100. Else K′ = min(1 − r, 1 − g, 1 − b), C = 100·(1 − r − K′)/(1 − K′), M and Y alike, K = 100·K′, all rounded.

**Hex** is six small letters or digits without `#`.

*Examples.* (200, 90, 30) is H 21, S 85, B 78 and C 0, M 55, Y 85, K 22. H 210, S 40, B 75 is (115, 153, 191). The parts 0.5, 0.2501, 0 show as 128, 64, 0, `804000`, H 30, S 100, B 50, and C 0, M 50, Y 100, K 50.

### Editing a channel

A channel's new value is put beside the *shown* values of the others in the same mode, and the colour is computed from these:

- HSB: by the formula above.
- RGB and Web Safe RGB: the three numbers over 255.
- CMYK: red = (1 − C/100)·(1 − K/100), green with M, blue with Y.
- Grayscale: all three are 1 − K/100.

**The mode decides the formula, not the field.** A field of another mode than the panel's takes nothing from what is typed, though the colour is still computed anew from the shown channels of the panel's own mode.

The result is rounded to whole parts of 255. Since the other channels are the rounded ones, a colour can shift a little in the channels that were not touched. *Example.* `#c85a1e` shows S 85. S 50 gives `#c78663`: red has gone from 200 to 199, because B 78 is not quite 200. In CMYK M 20 gives `#c79f1e`.

K 25 in Grayscale is `#bfbfbf`. A slider that is let go where it was, and any channel, hex or place on the bar that gives the colour already shown, does nothing. That also holds when the selected elements differ: the shown colour is then that of the paint for new elements, and typing just that changes nothing, while the swatch of the same colour paints them all.

**Hex:** blanks around it and one `#` are allowed. Six hex digits are taken, large or small; anything else changes nothing, three digits too. In Web Safe RGB each part is then moved to the nearest multiple of 51: `a0b0c0` becomes `#9999cc`.

### The colour bar

The bar is 64 px high and as wide as the panel. A place is u = x/width, v = y/64, both held in 0 to 1. H = 360·u.
- v ≤ 0.5: t = 2v, S = 100·t, B = 100 − 20·t.
- v > 0.5: t = 2v − 1, S = 100, B = 80·(1 − t).

H, S and B go unrounded into the HSB formula. *Examples.* u 0.25, v 0.25: `#ace673`. u 0.6, v 0.8: `#002152`. u 1, v 0.5: `#cc0000`.

### Dragging

A drag on a slider or on the bar paints the selection at every move, together with the paint for new elements. These writes make no undo steps and no recent colours. Letting go chooses the colour once more as a commit: one undo step that leads back to the colour before the drag, and one recent colour. A press on the bar without a move is such a commit.

### The menu

- **Invert:** 255 minus each part. **Complement:** H + 180 modulo 360 with S and B as they are; a grey stays and is not pushed to the recent colours. With a selection each leaf's own colour is changed. The recent colours get the result for the *active* colour, one entry: when three differently coloured elements are inverted, that is black, the opposite of white. With nothing selected the paint for new elements is changed. Both are greyed out while the active colour is none.
- **Create New Swatch…** does nothing. The YAML greys it out always, but in the menu it looks like the others, and a click on it only closes the menu.

## The Swatches panel

The squares at the top are those of the toolbar. A recent colour is chosen by a click; a double click opens Swatch Options to make a swatch of it.

**Tiles** are 16, 32 or 64 px (`small`, `medium`, `large`), in the order of the library, row by row, with 1 px between them. Below each other stand the open libraries, `panel.open_libraries`, each with a header; a click on the header folds or unfolds it. A library that is opened from the menu comes last, unfolded; chosen again it goes. Closing the library that holds the selection does not end the selection. The folding, the size, the selection and the selected library are the panel's own, the same for all documents.

**A click on a tile** does two things: it selects the tile, and it chooses its colour as the active colour.

| click | selection of tiles |
|---|---|
| plain | this one alone; its library becomes the selected one |
| Shift | all from the first member of the list to this one, in rising order; that first member of the *new* list is the start of the next Shift click |
| Ctrl or Cmd | added at the end of the list, or taken out |
| Shift, Ctrl or Cmd in another library than the selected one | as plain |

*Example.* 7 is selected. Shift and 4 gives 4, 5, 6, 7; Shift and 9 then gives 4 to 9.

A double click opens Swatch Options for that tile. As the first click of the two has already chosen the colour, the selection is painted all the same.

**The menu** works on `selected_library` and `selected_swatches`. The effects are in EFFECTS.md, *Libraries of swatches, brushes and gradients*; for the person that means:

| item | what happens |
|---|---|
| New Swatch | Swatch Options opens with the active colour (white or black where the elements differ), mode RGB, no name. OK adds the swatch at the end. It does not become selected |
| Duplicate | copies right after their originals; the copies are selected. 0 and 1 selected gives 1 and 3 |
| Delete | gone, without a question and without undo; nothing is selected. Places that do not exist are skipped |
| Select All Unused | the tiles of the *selected* library whose colour no fill and no stroke of the document has. The colours of gradient stops do not count as used |
| Add Used Colors | the colours of all fills and strokes that the library lacks, in the order of their hex values |
| Sort by Name | by code points; nothing is selected |
| Swatch Options… | for the **first member** of the list, which need not be the lowest: with 2, 1 selected it is swatch 2 |
| Save Swatch Library | the dialog opens with the library's name |

Editing a swatch does not change elements that wear its colour.

## The Gradient panel

The panel edits the gradient of the active side. What a gradient is made of is in DOCUMENT.md, *Gradients*.

### What it shows

The selected leaves are compared on the active side. Texts take part with none.

1. **All have the same gradient:** its fields.
2. **None has a gradient:** a proposal from the colour C of the first leaf: C at 0 and white at 100, both with opacity 100 and midpoint 50, `linear`, angle 0, aspect 100, `classic`, no dither, `within`. From none it is black to white. `preview_state` is true, and **the strip of stops is pale**: no element has this gradient until the first edit.
3. **Some have one, or they differ:** the stops of the first leaf (its own, or its proposal). Each other field shows the value that all leaves share, and is blank where they differ; a leaf without a gradient counts with its proposal. A Dither that differs is a dash in its box. `preview_state` is false. `stops_differ` is true when the leaves do not all have the same stops. *Example.* Beside a red rectangle without a gradient stands one with a linear gradient at 45 degrees: the angle is blank, and Linear is lit.
4. **Nothing is selected:** the panel's own state, plainly black at 0 to white at 100, `linear`, angle 0, aspect 100, `classic`.

Stop 0 is selected at first and no midpoint (−1). A selected stop that the gradient now shown does not have, because a longer one was shown before, becomes stop 0. A selected stop and a selected midpoint exclude each other.

### What an edit writes

| before the edit (as above) | after it |
|---|---|
| 1 | each leaf has this gradient with the one field changed |
| 2 | **every leaf gets the proposal of the first**, with the one field changed. A red and a green rectangle both go from red to white |
| 3 | each leaf keeps its own gradient, or gets the proposal of its *own* colour, and only the one field is changed; an edit of the stops gives all leaves the same stops |
| 4 | no document change. Angle, aspect, method and dither are remembered in the panel; the type buttons only set `state.gradient_type`, and the panel goes on showing its old type; the fields of the stops do nothing |

The colour under a gradient stays as it was. Lines have no fill, and texts take no gradient; they are passed over. While nothing but texts is selected, alone or in groups, the type buttons, the fields and the tiles are grey and cannot be used.

- **Linear, Radial** set the type and nothing else; no centre or radius is written.
- **Angle** −180 to 180. It goes round: 370 gives 10, −190 gives 170 (WIDGET_EVENTS.md, *A number that goes round*). **Aspect** 1 to 1000 per cent; a number beyond is moved to the limit. A radial gradient without a `radius` whose aspect is not 100 gets `radius` 100.
- **Method** `classic` or `smooth`; **Dither** on or off. They are stored; CANVAS.md says what is painted. A gradient whose file says `points` or `lines`, which belong to freeform ones, keeps that, and the list is blank.
- **Within, Along, Across** are about a stroke: all three are grey while the fill is edited. Within sets `within`, which is what is painted in any case. Along and Across are always grey, for nothing draws them.
- **Freeform** and **Add to Swatches** do nothing.

**A tile** gives the whole gradient of the library to every selected leaf, on the active side, in one undo step: type, angle, placement and all. Without a selection the panel shows it from then on. The first list picks the library, the second the size of the tiles; both change nothing else.

### The stops

Stops are counted from 0 in the order of their locations. The gestures on the slider are in WIDGET_EVENTS.md. The numbers behind them:

- **Opacity and Location** of the selected stop take 0 to 100 and are held there. **A new location sorts the stops again;** equal ones stay in the order they had, and the selection goes with its stop. Every stop whose next neighbour is now another one gets the midpoint 50. *Example.* Stops at 0, 40, 60, 100; the first is set to 50: 40, 50, 60, 100, and stop 1 is selected.
- **With a midpoint selected,** Location shows and takes its place on the whole bar: a + (b − a)·m/100 between the stops at a and b. A typed place L gives m = 100·(L − a)/(b − a), held in 0 to 100. When a = b nothing changes.
- **Adding** a stop at L between neighbours a and b with the midpoint m: t = (L − a)/(b − a), p = m/100; u = 0.5·t/p when t < p, else 0.5 + 0.5·(t − p)/(1 − p). Each part of the colour (0 to 255) is the left one plus u times the difference, rounded, a half upwards; the opacity likewise, unrounded. Left of the first and right of the last stop it is a copy of that stop. The new stop stands after all with a location up to L, has the midpoint 50 and is selected.
- **Deleting** with the trash button: disabled with two stops left, with no stop selected, and when the selected elements have different stops (`stops_differ`), for then the one that is shown is the first one's alone. The stop to its left is selected next, or stop 0.
- **The eyedropper** waits for the next press on the canvas and takes the colour of the topmost element there, also inside groups: its solid fill, or its stroke if the stroke is active. Where there is none, or a gradient, nothing is written, but the waiting ends. Escape ends it too. The press does not reach the tool.
- A double click on a stop opens the colour picker for it.

### The menu

All three need a selection, a gradient that is really there (`preview_state` false), and are one undo step.

- **Reverse Gradient:** the stops in the opposite order, at 100 − location. The midpoint between two stops becomes 100 − m; the last stop gets 50.
- **Distribute Stops Evenly:** the i-th of n stops goes to 100·i/(n − 1), in the order of their locations, all midpoints 50. Needs more than two stops.
- **Reset Midpoints:** all 50.
- **Open Gradient Library** picks the library shown, as the list does; **Save Gradient Library** opens a dialog for the name.

## The Brushes panel

The panel shows the libraries in `open_libraries` like the Swatches panel, as tiles of 48×16, 72×24 or 96×32 px or, in List View, as rows with an icon for the type and the name. Brushes whose type is not in `category_filter` are left out; a type that is switched on again goes to the end of that list. The sizes can be chosen only in Thumbnail View. The pictures are in CANVAS.md, the brushes themselves in STROKES.md. When the open libraries hold brushes and all of them are left out, the panel says above the libraries: No brushes match current filter.

**A click on a tile or a row**
1. selects it as in the Swatches panel. **With Shift, Ctrl or Command held that is all**: the brushes are picked for Delete, Duplicate and the like, and nothing is painted. Shift takes all from the first member of the list to this one in the order in which the panel shows them, so a type that is switched off is passed over; if the first member is not shown, it selects only the clicked one;
2. makes it the brush for new strokes (`state.stroke_brush` is `library/slug`, overrides null). Selecting an element does not change this key;
3. gives it to the selection, as one undo step. Which elements take it is in EDITING.md, *Fill and stroke*: paths, lines and polylines, also inside groups; a path without a stroke gets a black one of 1 pt. A brush the library lacks is written all the same.

A double click opens Brush Options for the brush in the library.

| button or item | can be used | what it does |
|---|---|---|
| Brush Libraries | always | opens the submenu of the libraries |
| Remove Brush Stroke | a selected path has a brush; one inside a selected group does not count | takes brush and overrides from the selection and from new strokes. The stroke stays |
| Brush Options for Selection | exactly one element is selected, a path with a brush | the dialog edits its own angle, roundness and size |
| New Brush | something is selected | Brush Options opens with plain values and a name (DIALOGS.md). **The selection is not used** as the artwork. After OK the new brush is the one that is selected in the panel |
| Duplicate, Delete, Brush Options… | brushes are selected in the panel | on the selected library; Options for the first of them. If the brush for new strokes is deleted, new strokes have no brush, in every open document |
| Select All Unused | always | all brushes of the selected library that no stroke names |
| Sort by Name | a library is selected | the selection stays |
| Show … Brushes | always | switches a type on or off |
| Make Persistent | always | the library is opened when the program starts |

## The Stroke panel

What each field writes into the document is in STROKES.md, *What an edit of the stroke writes*: only its own part of each stroke. Here is what the panel shows and how its fields hang together.

### What it shows

- **With a selection:** what the strokes of all selected elements share, one field at a time. A field in which they differ is blank: a line of 5 pt and one of 1 pt, both with round caps, show Round Cap and no weight. The members of a group count each for itself, and a group without members does not count. If one element has a stroke and another has none, every field is blank. If none of them has a stroke, the stroke for new elements is shown.
- **In a text** each piece with letters counts by itself in the same way.
- **Nothing selected:** the stroke for new elements; plainly 1 pt, `butt`, `miter`, limit 10, `center`, no dashes, no arrowheads, scales 100.
- **Never from the selection:** the link of the arrow scales, the profile and its flip. These are the panel's own. An element with a profile shows `uniform` if that was chosen last.

**Dashes.** A stroke with a pattern shows it in the six fields, first dash, first gap and so on. A pattern of odd length is shown twice in a row: 6, 3, 1.5 shows 6, 3, 1.5, 6, 3, 1.5. Fields beyond the pattern are blank. A stroke without a pattern shows Dashed off and the lengths the panel holds, plainly 12 and 12. For several strokes the six lengths are compared one by one: 6, 3, 1.5, 3 beside 6, 1.5, 3, 3 shows the first dash 6, the second gap 3 and four blanks. When one stroke is dashed and another is not, all six are blank and Dashed shows a dash.

### The fields

| field | takes |
|---|---|
| Weight | 0 to 1000 pt; a length with a unit. 0 leaves a stroke of width 0 |
| Limit | 1 to 500; only with a mitre join |
| Dash and gap 1 | 0 to 1000 pt; not blank |
| Dash and gap 2, 3 | 0 to 1000 pt, or blank, which clears them |
| the two arrow scales | at least 1 per cent, no upper limit |

A larger or smaller number is moved to the limit. The Limit is disabled without a mitre join, the lengths while Dashed is off or blank.

- **Dashed and the lengths.** An edit of any of them first takes over the lengths that are shown, changes one, and writes the whole pattern to every selected leaf. Where the first dash or the first gap is blank, the panel's own length is written; any other blank is no length. *Examples.* One element has 6, 3, 1.5, 3, the other 6, 1.5, 3, 3. The first dash is set to 7: both have 7, 12. One element has dashes and the other none, and Dashed is clicked: both have 12, 12. Clearing dash 2 when three pairs are set leaves only the first pair.
- **Even Dash** and **Dash-Dot** switch Dashed on and set all six lengths, whatever they were: 12, 12 and four blanks, or 12, 6, 0, 6 and two blanks. The dash of 0 is a dot with round caps and a square with square ones; with butt caps it paints nothing. The caps stay as they are. It is one undo step, and an ordinary pattern afterwards: each length can be changed.
- **Preserve exact dashes / Align dashes to corners** write only that switch, also without dashes.
- **Arrowheads** are given to each leaf. **Swap** exchanges start and end with their scales, for each selected leaf; with nothing selected, for new elements and in the panel's stored state.
- **Scales.** While the link is on, a commit of one is copied to the other, and both are written. Switching the link on copies nothing.
- **Profile** and **Flip** write width points to lines and paths only. **Reset** sets `uniform` and no flip.
- **The menu** has the three caps and the three joins, with a tick at the ones shown, and none where the field is blank.

**With a brush.** A brush draws a stroke by itself (STROKES.md, *In which order a stroke is drawn*). While every stroke of the selection is drawn by its brush, all that a brush passes over is disabled: the caps, the joins, the Limit, the alignment, all of the dashes, the arrowheads with their scales, link and alignment, the profile with Flip and Reset, and the caps and joins of the menu. The weight stays, and what the disabled fields show does too. Elements without a stroke do not count. One stroke that is drawn plainly, because it has no brush or one that is not found, leaves everything usable. With nothing selected nothing is disabled by a brush: the brush for new strokes is the paintbrush's alone.

A field with nothing selected changes only the stroke for new elements. When that is none, it stays none, and a colour chosen afterwards makes a plain stroke of 1 pt, whatever weight was typed in between.

## The Opacity panel

**Blend mode and Opacity** show what the selected elements share, each by itself, and are blank where they differ. For a group it is the group's own opacity, not that of its members. With nothing selected they show the panel's own values, at first `normal` and 100: what was last given in this panel, with a selection or without. New elements do not get them. A commit writes to every selected element: `opacity` = value/100, held in 0 to 1, or the mode. The members of a group keep theirs.

The arrow button shows or hides the slider below, which goes in whole per cents.

### The mask

The panel has a mask to show only when **every** selected element has one. Clip, Invert and the chain show the mask of the first. Without a mask they stand at off, off and linked, and are disabled, as is the mask's picture.

| part | what it does |
|---|---|
| Make Mask / Release | Release when all have a mask; else each one without gets one. Clip and invert are taken from New Opacity Masks Are Clipping (plainly on) and … Are Inverted (plainly off) |
| Clip, Invert Mask | written on every selected mask |
| chain | the opposite of the first mask's link, on all |
| picture of the element | drawing goes to the element again |
| picture of the mask | a click: drawing goes into the mask of the first element. Shift: switches all masks off or on by the first. Alt: only this mask is seen on the canvas, or no longer |

All but the last two rows are one undo step each; switching masks off with Shift is one as well. Which picture is being edited shows by an outline of 2 px in `#4a90d9`; a picture that cannot be used is dimmed to half. EDITING.md, *Masks*, says what each step does to the document.

**The menu.** Hide Thumbnails hides the row with the pictures and the mask's buttons. Show Options only keeps its tick; it shows nothing. Make, Release, Disable and Unlink Opacity Mask do what their names say; Disable and Unlink turn round what the first mask has, so a second time they enable and link again. While the first mask is unlinked the item reads **Link Opacity Mask**. The two switches for new masks change no mask that exists and are kept for each document. **Page Isolated Blending** and **Page Knockout Group** are fields of the document's setup (ARTBOARDS_PRINT.md): one undo step each, with or without a selection.

## The Properties panel

### What it shows

- **X, Y, W, H:** the box round the evaluated boxes of all selected elements, on the page, without the stroke (DOCUMENT.md, *The evaluated box*). X and Y are its top left corner. There is no reference point here; only Artboard Options has one.
- **R, Sh, Opacity, Blend:** what the selected elements share, each field by itself, and blank where they differ. They are taken from each element's own transform {a, b, c, d}, its own opacity times 100 and its own mode.
  - R = −atan2(b, a) in degrees: positive is counterclockwise. −180 is shown as 180.
  - Sh = −atan(k) in degrees, k = (a·c + b·d)/(a·d − b·c); 0 when the divisor is 0. Positive leans the top to the right.
- X, Y, W, H, R and Sh are rounded to two decimals.
- With nothing selected all fields are disabled and show 0, opacity 100, `normal`.

### What an edit does

Each commit is one undo step, and none when nothing moves. The new numbers are measured against the exact box, not against the rounded ones.

**X, Y** move the selection by the difference, as a drag does (EDITING.md, *Moving*): the element's own coordinates change, and for a transformed element the distance is turned back through its transform, so that its box lands at the typed place.

**W, H, one element.** r = typed number / side of the box. The element's transform M becomes M · scale(r, 1) for W and M · scale(1, r) for H, then it is moved so that the top left corner of its box stays. So **the element's own axis is stretched**; for a turned element the box does not get the typed width. *Example.* A rectangle of 30 by 15 turned by 30 degrees has a box 33.480762 wide. W = 60 stretches it by 1.792074 along its own long side.

**W, H, several elements.** The whole selection is scaled about the top left corner of the box, in the axes of the page, and the box gets the typed side. The scale is put before each element's own transform.

**The chain** (`prop_constrain`, off at first, kept while the program runs) makes the factor the same in both directions.

A side of 0 cannot be stretched, so H on a level line does nothing. A typed 0 flattens the element, and a negative number mirrors it; its corner stays in both cases. After W = 0 a further R writes the four numbers a, b, c and d as 0, and Sh changes nothing.

**In a container with a transform** the typed number is still compared with the box on the page, but the change is made in the container's own axes: one element keeps the corner or centre of its box *in the container*, and several are scaled, turned or sheared about the page's numbers for the corner or centre, taken as they are for the container's coordinates. So in a turned or scaled container the result is not the typed one. X and Y alone are turned back rightly.

**R, one element.** The transform is taken apart into rotation, shear k and scale: s = √(a² + b²), t = (a·d − b·c)/s. With φ = −R it is put together again: a = s·cos φ, b = s·sin φ, c = t·(k·cos φ − sin φ), d = t·(k·sin φ + cos φ). The centre of the box stays where it is. R is taken as it is, 400 like 40.

**Sh, one element.** The same with the old angle and k = −tan(Sh).

*Examples.* A rectangle at 7.5, 15, 30 by 60, without a transform. R = 30: {0.866025, −0.5, 0.5, 0.866025, −19.485572, 17.278857}. Sh = 20: {1, 0, −0.363970, 1, 16.378661, 0}.

**R and Sh, several elements.** The selection is turned as one piece about the centre of its box, by the typed angle minus that of the first element, which is the one that was selected first, not the undermost; also when the field was blank; the shear likewise by the difference of the two angles, along the page's x. *Example.* The first element stands at 0, the second at −30; R = 40 leaves them at 40 and 10.

**Opacity** (0 to 100) and **Blend** are written on every selected element.

## The Align panel

The operations, their boxes and the key object are in ALIGN.md. For the panel:

- The six align buttons need two selected elements, the distribute and spacing buttons three. That holds also when aligning to an artboard, where one would do: with one element all are disabled. With `key_object` chosen all are disabled until there is a key.
- **Align To** is one of three buttons; the choice stays when the selection changes. Choosing another forgets the key.
- The gap can be typed only with a key, 0 to 1296 pt in the field. Without a key it does not matter.
- Every operation is one undo step; one that moves nothing makes none. Use Preview Bounds, Align To and Reset Panel make none.

## The Boolean panel

The nine buttons need two selected elements. Alt with one of the first four makes a compound shape. The button **Expand** needs a compound shape that is itself in the selection; Expand Compound Shape in the menu also reaches one inside a selected group. In the menu, Make Compound Shape needs two selected elements; Release and Expand a compound shape that they would take apart, selected or in a selected group and not locked (`selection_holds_compound_shape`); Repeat a remembered operation and two selected elements. What lacks what it needs is grey. Repeat, the options and the results are in BOOLEAN.md. `state.last_boolean_op` holds the last one, such as `union` or `union_compound`; undo does not bring back the one before.

## The Artboards panel

ARTBOARDS_PRINT.md has the selection, the actions and the names. For the panel:

- A row is 24 px high: number, name, options button. The number always selects its row alone, whatever keys are held; the name takes Shift, Ctrl and Cmd. The button opens the options of its own row and leaves the selection.
- Up and Down, buttons and keys, are disabled when they would move nothing: without a selection, and when the selected ones all stand at that end of the list. *Example.* Of 1 2 3, with 1 and 3 selected both are live, with 1 and 2 only Down. Delete is disabled without a selection or when all are selected. Delete, Duplicate and Rename in the menu follow the same rule; Rename needs exactly one. Delete Empty Artboards is disabled when it would delete none (`deletable_empty_artboard_ids` is empty).
- A double click on the name renames, as does the menu.
- Rearrange, button and menu, needs two artboards; Convert to Artboards needs a selected element on the canvas. Move Artwork with Artboard is a tick for the Artboard tool (TOOLS.md). The mark `rearrange_dirty`, which the YAML means as a dot on Rearrange and jas does not draw, is set by the first New, Duplicate, Delete, Up or Down, also when that changed nothing, and by Delete Empty Artboards, Convert to Artboards or a drag of rows when it changed something. Opening Rearrange takes it away; else it stays, also after an undo and after Reset Panel. Renaming does not set it.
- Reset Panel ends the selection and sets the reference point to `center`.
- For the action `artboards_panel_select` the `modifier` is `none`, `shift` or `meta`; any other word does nothing. With `none` an id that does not exist is selected all the same.
- Undoing New or Duplicate leaves the id of the artboard that has gone in the selection, if it was selected.
- **Artboard Options…** of the menu opens for the selected one that was selected first.
- **Rows are dragged to another place.** A drag begins when the main button is pressed on a row, outside a name that is being edited, and the pointer leaves the row. A row that is not selected becomes the only selected one; all selected rows go together and keep their order. A line, 2 px high, stands where they would go: above a row while the pointer is in its upper half, below it in the lower one, at the end below them all. *Example.* Of 1 2 3 4 5, with 1 and 5 selected and the line below 3, the list becomes 2 3 1 5 4. The selection stays on the same artboards. One undo step, and none when the list stays as it is. Escape ends the drag, and so does letting go outside the panel.
- After a click on a row (on the page: anywhere in the panel but on a button) the panel has the keys, until a click elsewhere: Delete and Backspace delete the selected artboards, F2 and Enter rename, Ctrl+A selects all, Alt with Up and Down moves. The arrows Up and Down alone select the artboard above or below the one that was selected last, alone, as a plain click does; without a selection Up takes the last and Down the first, and at the end of the list nothing happens. These make no undo step. A key of these that can do nothing just now, as Delete with all artboards selected, does nothing in the drawing either.
- The field for a new name has the keys as soon as it appears, on the page with the old name selected. After it the panel has them again.

## The Symbols panel

LIVE.md, *Symbols and masters*, has the operations. A row shows a picture of the master, its name and the number of instances. A click anywhere in the row selects the master; the choice goes by id.

- **The picture** is that of a row in the Layers panel (CANVAS.md, *Thumbnails*), with two differences: an instance inside the master shows what it refers to, and a master that is hidden itself is shown, as its instances are. After 1000 parts a picture shows no more instances, so that a few masters that hold each other many times over do not stop the app. A master without extent has an empty square.

- **New Symbol** needs exactly one selected element, wholly selected. The new master becomes the selected one in the panel, the instance stays selected on the canvas. It works on a layer too, and an instance then stands among the layers.
- **Redefine Symbol** needs a selected master and exactly one selected element, wholly selected, that is no layer. The element becomes the master, and an instance of it stands in its place, so there the page looks the same. All other instances show the new drawing, with its middle where the middle of the old one was. The symbol keeps its name, and no name if it had none. It is disabled when the element shows the master or a part of it, directly or through other instances: the symbol would have to contain itself, or lose that part.
- **Duplicate Symbol** needs a selected master. The copy stands right after it, without instances, with the name as the panel showed it and `copy` after it: `Star copy`, `Symbol 2 copy`. The copy becomes the selected master.
- **Detach Instance** needs at least one instance, wholly selected on the canvas, that shows something. Every such instance becomes an ordinary drawing that looks the same (LIVE.md, *Detaching*) and stays selected; other selected elements stay as they are. The master need not be selected in the panel.
- **Place Instance** and **Delete Symbol** need a selected master. Delete asks first when there are instances; afterwards no master is selected.
- Each is one undo step. All are in the panel's menu, and as buttons at its foot.
- Undo takes the master away again but leaves its id selected in the panel. Place Instance would then place an instance that shows nothing; Redefine, Duplicate and Delete do nothing.

## The Concepts panel

- **The list** is shown unless exactly one element is selected and that is a generated one. A click selects a concept, and Place Instance puts it on the canvas (LIVE.md, *What the Concepts panel does*).
- **The parameters.** For one generated element the panel shows the concept's name, a field for each parameter in the order of the YAML, a button for each operation, and in orange the message of each constraint that does not hold. A parameter that the element lacks shows the plain value of the concept.
- The fields hold a number between the parameter's `min` and `max` before they hand it on, as every number field does. The action `set_concept_param` itself does not: a `sides` of 2 given that way is stored, and so is a name the concept does not have.
- Each change of a parameter and each operation is one undo step, and none when the numbers stay as they were: Remove Tooth at three teeth, the value that is there already. A text that is a number counts as that number; anything else that is no number does nothing.
- An element whose concept is unknown shows the list.

## The Magic Wand panel

Five switches and four tolerances for the tool of that name (TOOLS.md). The plain values are 32, 32, 5 pt and 5 per cent, with all on but Blending Mode. A tolerance is disabled while its switch is off. Colour tolerances are held in 0 to 255, the others in 0 to 100. Each edit is written to the panel and to the key `state.magic_wand_…`, which the tool reads, so the next click with the wand goes by it; the document does not change. **Reset** in the panel's menu brings all nine back to their plain values.

## Where the YAML says something else

| the YAML | jas |
|---|---|
| `opacity.yaml`: Show Options reveals two switches | nothing appears |
| `brushes.yaml`: Select All Unused looks at every brush in the panel | at the selected library |
| `brushes.yaml`: New Brush takes the selection as its artwork | the dialog starts empty |
| `gradient.yaml`: Linear and Radial set `gradient_type` | without a selection the key `state.gradient_type` is set, but the panel's own type stays |
| `artboards.yaml`: click and wait on a name renames it | a double click does |
| `artboards.yaml`: Artboard Options… opens for the topmost selected artboard | for the one that was selected first |
