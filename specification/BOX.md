# The box with handles

What the Selection tool shows round the selection, and what pulling it does. How a tool is run is in TOOLS.md, the element that remembers what was done to a shape in LIVE.md, the marks of the selection in CANVAS.md.

## When it is there

**With the Selection tool, a box lies round what is selected, beside the marks of the selection, which stay.** No other tool shows it. View > **Show Bounding Box** (Ctrl+Shift+B) shows and hides it for all documents; the tick is remembered with the other settings of the app and is on at first. Hidden, it takes no press either.

There is no box when nothing is selected, when the selection has no size at all (one point), and while a marquee is drawn or a move goes on. What is locked, or stands in something locked, is left out: the box lies round the rest, and pulling it changes the rest alone.

## Where it lies

**One element: along the element. Several: upright.**

F is the product of all transforms between the page and the coordinates in which the element was drawn: those of what holds it, its own, and, for a transformed element, its matrix and the transform of its child, down to the first child that is no transformed element.

- When F keeps right angles (the images of the two axes are at 90 degrees within 10⁻⁶ of their lengths), the box is the geometric box in those coordinates, carried to the page by F. So a turned rectangle has a box turned with it. For a group, an instance and the other live elements it is the box of what they hold or show, in their own coordinates.
- When F does not, or has no inverse, the box is the evaluated box (DOCUMENT.md), upright. So is that of several elements: the smallest box round their evaluated boxes.

The width of a stroke never counts. A text without a frame has the box of its lines, a text in a frame its frame.

*Example.* The rect 0, 0, 100 by 50 with the transform {0.8, 0.6, −0.6, 0.8, 200, 100} has a box with the corners 200, 100 – 280, 160 – 250, 200 – 170, 140.

**It is drawn** as four lines of 1 pixel and up to eight squares of 8 pixels, white with an outline of 1 pixel, all in the colour of the marks of the selection and over them. The squares are turned with the box and have the same size at every zoom. There is one at each corner and one at the middle of each side.

- A side shorter than 24 pixels on the screen has no square at its middle. When both sides are shorter than 12, no square is there, and nothing takes hold: the element can still be moved, and a person zooms in to pull it.
- A box without a height or without a width (a level or an upright line) has only the two squares at its ends. It can be made longer and turned, not higher.

## What a press takes

In this order, all distances in pixels of the screen:

1. **a square**, when the press is nearer than 8 to its middle; of two, the nearer one, and of two as near, a corner. Inside the box a square reaches no further than a quarter of a side that it pulls, so a bar of 12 pixels is still moved by its middle;
2. **the turn**, when it is outside the box and nearer than 24 to a corner. Not with Shift: a Shift+press there adds to the selection or draws a marquee as everywhere;
3. else what the Selection tool takes without a box.

So a press on another element that lies under a square pulls the box. The pointer says it before the press: over a square a double arrow along the way that it pulls, turned with the box; where a press would turn, a bent arrow.

**A click on a square does nothing. A click where one turns is a click like any other:** it selects what is hit there, or nothing. A double click on a group enters it also where a square lies over it. The drag begins with the first move of the pointer to another place, and is one undo step, whatever it goes through. The elements themselves change while the button is down, not an outline. Every move is worked out from the drawing as it was at the press. Escape, or another tool, puts all back.

## Pulling

Everything is reckoned along the box, not along the page. The way of the pointer since the press is added to the place of the square, so a press beside its middle counts for nothing.

**The square follows the hand, and the opposite side or corner stays where it is.** A corner changes both ways, a side only its own. With h the place of the square, a the fixed place and q the new place of the square, the factor along each axis of the box is (q − a)/(h − a), and 1 where the square does not pull.

- **Shift keeps the proportions.** At a corner both factors get the size √|sx·sy|, each with its own sign. At a side the other way gets the size of the factor of the side, and the fixed place is the middle of the opposite side.
- **Alt keeps the middle of the box**, and all sides grow alike: a is the middle.
- With both, the middle stays and the proportions too.
- The keys count as they are at the last move or at the release, and are seen while the pointer rests (TOOLS.md, *Shift and Alt in a drag*).

**Past the opposite side the shape is mirrored,** and goes on growing there. No side ever gets shorter than 0.01 pt: a factor that would make it so is held at that length, on the side where it was.

*Examples.* The rect 0, 0, 100 by 50. The corner at 100, 50 pulled to 150, 60: factors 1.5 and 1.2 about 0, 0. With Shift both are 1.341641. With Alt 2 and 1.4 about 50, 25: −50, −10, 200 by 70. The right side pulled to 160: 1.6 and 1; with Shift 1.6 and 1.6 about 0, 25. The right side pulled to −40: −0.4 and 1, the rect lies from −40 to 0.

*Example.* The turned rect above, its right side pulled by 40, 30 on the page, that is 50 along the box: it is 150 long, still turned, and 200, 100 has stayed.

## Turning

**About the middle of the box**, by the angle between the pointer at the press and now, both seen from there. Another middle is for the Rotate tool. **With Shift** the angle goes to the nearest multiple of 45 degrees, halves away from zero, as there. **With Alt at the release** the originals stay as they are and copies are turned and selected, as with the Rotate tool.

Several elements turn together about the one middle, and their box turns with them until the release. Then it is upright again, round them as they lie now. The box of one element stays turned, also when it is selected again later or the file has been closed in between.

## What it does to an element

**jas keeps the shape as it was drawn, and beside it what was done to it.** Each pulled or turned element is put into a transformed element with `scale_strokes` false (LIVE.md). Its `matrix` holds the pulls, its own transform the turns and the moves, so a gradient turns with its shape and grows with its box. A further pull or turn is joined to what is there: one drawn shape, one wrapper. The file holds both.

- **With M the pull on the page,** P the product of the transforms above the element, W the wrapper's own transform and m its matrix, the new matrix is W⁻¹·P⁻¹·M·P·W·m. Of a turn or a move, the new W is P⁻¹·M·P·W.
- A pull past the opposite side, whose matrix there only mirrors and scales along the axes, leaves the sizes in the matrix and puts the mirror behind W: the gradient turns over with the shape.
- An element that is already turned when it gets its wrapper gives it the directions of its turn and its move as W, and m is W⁻¹; its own transform stays as it is.
- **A new wrapper round the old one** is made when that one has `scale_strokes` true (the Scale tool with Scale Strokes & Effects) or a linked mask, and the box is pulled. A turn joins every wrapper.

- **A line round a shape keeps its width**, however the box is pulled. To make it thicker with the shape there is the Scale tool, whose options have Scale Strokes & Effects.
- **The corners of a rounded rectangle keep their radius**, as with the Scale tool, also when that has scaled it before: its radii are divided by as much as its own two axes got longer. So do the rectangles in a group, by the axes of the group.
- **A group** is one thing: it gets one transformed element round it, and its members keep their own numbers. So do compound shapes, instances and the other live elements. An instance changes and its original does not.
- **A text without a frame, and a text on a path,** grow with their letters.
- **A selected layer** is treated as by the Scale tool: its children are.

**A text in a frame, selected alone and not sheared, gets more or less room, and its letters keep their size.** Pulling writes `width` and `height`, and `x` and `y` where the fixed place asks for it, in the text's own coordinates; no transformed element is made. The words flow into the frame while it is pulled. It is never mirrored: each way stays at 1 pt or more. Shift and Alt do what they do for a shape. Turned, it is turned like a shape and stays a text in a frame. With other things selected beside it, all is scaled together, the letters too.

## Back to the drawn shape

**Object > Restore Drawn Shape** takes away what pulling, turning and the Scale tool did to the selected elements, also inside selected groups and layers: every transformed element is replaced by its child, down to the first that is none. **The middle of the shape stays where it is seen**, so a shape that was moved does not jump back. A rounded rectangle keeps the radii that it shows. The place in the tree, the id, the selection and the opacity stay as LIVE.md says for Release Transform, and a mask stays where it is seen. What is locked is left alone. One undo step; grey when nothing selected has been transformed so.

What is written into the element itself stays: a turn or a shear by the Rotate or the Shear tool before the element was first pulled, turned by the box or scaled, and the frame of a text.

**Object > Reset Bounding Box** makes the box of each selected element upright again, and the drawing does not change. What was done is worked into the shape, by the rules of Release Transform, also a turn that stands in the element's own transform. So the shape as it lies now is the drawn shape from then on: a turned rectangle or ellipse becomes a path, a line, polyline, polygon or path stays one. A gradient is written anew so that it lies as it did. Upright means along the coordinates of what holds the element.

These can not hold a turn in their numbers and stay as they are, with their box: texts, groups, instances and the other live elements; a path with a brush; a stroked shape that an uneven scale has made thicker one way than the other; one that would need a group round it for its mask or its mode. One undo step; grey when no selected element has a turned box that could be made upright.

## In the operation log

`transform_box` `matrix`: a matrix of the page on every selected element, in a transformed element that keeps strokes. One that keeps all lengths is a turn or a move, any other a pull. It does nothing when the matrix is the identity within 10⁻⁹. `set_text_frame` `path`, `x`, `y`, `width`, `height`. `restore_drawn_shape` and `reset_box` take nothing. The form of each is in OP_LOG.md.
