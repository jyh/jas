# Export to PDF, and the stored form of a document

The first part says what is in the PDF that jas makes from a document: which pages, how large, what is drawn on them, which print settings count, and how letters get into it. The second part says what survives in the form in which a browser keeps open documents between two visits. How the export is started and the file named is in APP.md; the settings, their types and plain values are in ARTBOARDS_PRINT.md; how a document becomes a picture is in CANVAS.md, and the PDF follows it except where this page says otherwise.

# The PDF

The file is a PDF of version 1.4. All lengths are points, one to one: a document point is a PDF point, and 1/72 inch on paper. Numbers are written with at most four decimals. Shapes are shapes, not pictures, whatever their fill, mask or blend mode. Colours are red, green and blue without a profile. The file has no title, author, links or outline.

Print in the dialog and Export to PDF give the same file for the same document. Neither changes the document; the dialog's button first writes its fields into it.

## The pages

**One page for each artboard, in the order of the artboards' list.** An artboard with nothing on it gives an empty page.

| settings | pages |
|---|---|
| `ignore_artboards` false | one for each artboard that is chosen (below) |
| `ignore_artboards` true | one, as large as the box around all artboards |
| no artboard in the document | one, 612 by 792 from 0,0 |
| `output.mode` `separations` | each of these pages once for every ink with `print` true, in the order of the inks: page 1 for all inks, then page 2 |
| `scaling_mode` `tile` | each of these on as many sheets as it needs (below), one after the other |
| `reverse_order` true | the same, the last first and the first last |

**Separations are not separated.** Every such page shows the same full colours; only the ink's name on it tells them apart. With no ink switched on the pages are as in `composite`.

### Which artboards

**A range.** With `artboard_range_mode` `range`, `artboard_range` says which artboards are printed, each by its place in the list, from 1. The text is cut at its commas; each piece is a number, `3`, or two with a hyphen or an en dash between them, `2-4`, which also means what lies between. `5-2` is `2-5`, `3-` goes to the last artboard and `-3` begins with the first. Blanks do not matter. A piece that says none of this is passed over, and so is a number that no artboard has. The artboards come in the order of the list, each once, however the text has them. **A range that names no artboard counts as all.**

**Empty ones.** With `skip_blank_artboards` an artboard on which nothing is printed has no page. Something is printed there if the box of an element that is printed (*What is drawn*, below), with its stroke and where scale and placement put it, shares an area with the artboard. The bleed does not count, nor does the artboard's own colour. When all the chosen ones are empty, the first of them is printed.

With `ignore_artboards` neither plays a part.

*Example.* Five artboards, the range `4-9, 2, x, 4`: the second, the fourth and the fifth. If the fourth is empty and `skip_blank_artboards` is on, the second and the fifth; with `reverse_order` too, the fifth and then the second.

### Size

w and h are the artboard's width and height.

- **The bleed** on each side is the document setup's while `use_document_bleed` is true, else that of `marks_and_bleed`.
- **The room for marks** r is 0 when none of the five mark switches is on, else `mark_offset` + 14, on all four sides, whichever marks are on.

The page is w + left bleed + right bleed + 2r wide and h + top bleed + bottom bleed + 2r high. The artboard's corner lies r + left bleed from the left edge and r + top bleed from the top. The page of the PDF is as large, unless a paper is chosen (below).

*Example.* An artboard of 200 by 100, a bleed of 9 all round, trim marks on, `mark_offset` 6: r is 20, the page 258 by 158, and the artboard's upper left corner lies 29 from the left and 29 from the top. Without marks the page is 218 by 118.

### The paper

| `media_size` | the paper, upright |
|---|---|
| `letter` | 612 by 792 |
| `legal` | 612 by 1008 |
| `tabloid` | 792 by 1224 |
| `a3` | 842 by 1191 |
| `a4` | 595 by 842 |
| `a5` | 420 by 595 |
| `custom` | `media_width` by `media_height` |
| `defined_by_driver` | none: the paper is as large as what is printed. `fit_to_page` and `tile` need one, and take `media_width` by `media_height` |

If `media_width` or `media_height` is not above 0 and would be needed, there is no paper.

**On a paper the page lies in the middle,** and the page of the PDF is as large as the paper. What of the page reaches beyond the paper is cut off. So an artboard of 300 by 200 on `letter` has white around it, and of one of 2000 by 2000 the middle is printed.

`landscape` exchanges the paper's width and height. **With `auto_rotate`** the paper is taken upright or turned, whichever shows the page larger by the f of `fit_to_page` (below); where both show it alike, as when it fits both ways, `orientation` decides.

**With `fit_to_page`** a page that is larger than the paper is printed smaller, width and height alike, so that all of it fits: the whole page, with its bleed, its marks, the ink's name and the placement, is taken f times as large, f being the smaller of paper width / page width and paper height / page height. A page that fits stays as it is; none is made larger. With `defined_by_driver` the page of the PDF is then f times as large too, so it fills the paper in one direction and may be smaller in the other.

*Example.* An artboard of 2000 by 2000 on `letter` with `fit_to_page`: f is 0.306, and the artboard, now 612 by 612, lies 90 from the top and the bottom. With `defined_by_driver` and the plain 612 by 792, f is the same and the page is 612 by 612.

### Several sheets

**With `tile`** the whole page, its bleed and marks with it, is taken s times as large, s being `custom_scale` / 100, and laid over as many sheets of the paper as it needs, to be glued together. A scale that is not above 0 counts as 100.

- The first sheet begins at the page's upper left corner. Then come the sheets to its right, then the next row.
- **Neighbours repeat a strip**: `tile_overlap_h` wide between two that lie side by side, `tile_overlap_v` high between two that lie one above the other. Each is held between 0 and half the paper.
- So there are ⌈(W − o) / (p − o)⌉ sheets side by side, at least one, where W is the width of the page s times as large, p the paper's and o the overlap; and likewise downwards. What remains of the last sheets is empty. A hundredth of a point more than fits needs no further sheet.
- There are at most 20 in either direction. s is made smaller where it would need more.
- With `auto_rotate` the paper is taken the way in which s has to be made smaller less, then the one that needs fewer sheets, then as `orientation` says.

Without a paper the page is one sheet, s times as large. `tile_range` changes nothing.

*Example.* An artboard of 1000 by 700 at 100 on `letter` with overlaps of 20: upright it takes 2 by 1 sheets; turned, 2 by 2. So it is printed on two upright sheets. The second begins 592 from the artboard's left edge.

### What of the drawing is on a page

The whole document is drawn on every page and cut off at the edge of the artboard with its bleed. So an element that belongs to no artboard is on no page unless it reaches into one, one that lies across two is on both in part, and what lies in the bleed shows only with a bleed. Marks lie outside the cut.

**Scale and place.** A point X, Y of the document lands, measured from the artboard's upper left corner on the page, to the right and down, at

- s · (X − x) + `placement_x`
- s · (Y − y) + `placement_y`

where x, y is the artboard's corner (with `ignore_artboards` the corner of the box) and s is `custom_scale` / 100 when `scaling_mode` is `custom`, else 1. The page, its cut, the artboard's colour and the marks neither move nor grow with this; strokes and letters grow with s.

*Example.* An artboard at 300,0; `custom` with 50; placement 10 and 20. The point 320,40 lies 20 to the right of the artboard's left edge and 40 below its top.

## What is drawn

The elements are drawn as on the canvas, from the bottom up, with fills, gradients, strokes, arrowheads, brushes, masks, blend modes, opacity and the live elements' results. The page's two switches `page_isolated_blending` and `page_knockout_group` count, the second also with text that is not simple. These things are different:

- **The ground.** An artboard with a colour has it on the whole page as far as the bleed. A `transparent` one, or one whose `fill` is no colour, has nothing: the paper is seen. Where something in the drawing is blended with what is beneath, white is laid under everything first, so that it blends with paper. With `ignore_artboards` each artboard's rectangle has its own colour.
- **Hidden layers.** With `print_layers` `all` hidden layers, also nested ones, are printed. Any other hidden element stays away, and a hidden group in a layer too. With the other two what is hidden is not printed.
- **Layers that are not for print** (Print is off in Layer Options, LAYERS.md) stay away with all they hold when `print_layers` is `visible_printable`, wherever they stand. `visible` and `all` print them.
- **Outline** visibility counts as preview: the elements are printed with their real paint.
- **Never printed:** the marks of the selection, handles, artboards' names, borders and centre marks, cross hairs and safe areas, the fade outside the artboards, the bleed's line, the dimming around an isolated layer, an isolated view of a mask, a dialog's preview, a caret.
- **A stroke of width 0** prints nothing. Nor does the canvas show it (CANVAS.md).
- A `letter_spacing`, `kerning`, `horizontal_scale`, `vertical_scale`, `rotate` or `baseline_shift` of a text that says nothing readable counts as not given.

A document that is exported while a text is being typed has the drawing as it is at that moment.

## The marks

`all_printer_marks` turns on all four kinds, whatever their own switches say. They are placed about the artboard's rectangle, not about the bleed; with a bleed greater than `mark_offset` they lie partly over it. o is `mark_offset`.

| switch | what is drawn |
|---|---|
| `trim_marks` | at each corner two black lines, 12 long, in line with the two edges, beginning o away from the corner. Their width is `trim_mark_weight`, at least 0.05 |
| `registration_marks` | outside the middle of each side a circle of radius 4 with a cross whose arms are 6 long, black, 0.5 wide. The centre is o + 4 from the edge |
| `color_bars` | above the top edge, from the left edge on, eight squares of 10 by 10 without gaps, their lower side o above the edge: cyan, magenta, yellow, black, red, green, blue, half grey |
| `page_information` | the words `Jas ± page` in 6 pt Helvetica, black, from the left edge on, the baseline o + 8 below the bottom edge. It names neither the document nor the artboard |

`printer_mark_type` changes nothing. All eight squares are drawn, also above a narrower artboard. The name of the ink of a separation stands there with or without marks: 6 pt Helvetica, black, from 80 left of the right edge on, the baseline 14 below the bottom edge. Without marks and with a bleed under 14 it therefore lies off the page. Letters of the name beyond plain ASCII are dropped.

## Which settings count

| setting | effect |
|---|---|
| the artboards' order, place, size, `fill` | as above |
| `artboard_range_mode`, `artboard_range`, `skip_blank_artboards`, `reverse_order` | as above |
| `ignore_artboards`, `print_layers` | as above |
| `placement_x`, `placement_y`, `scaling_mode`, `custom_scale` | as above |
| `media_size`, `media_width`, `media_height`, `orientation`, `auto_rotate` | as above |
| `tile_overlap_h`, `tile_overlap_v` | with `tile` only, as above |
| all of `marks_and_bleed` but `printer_mark_type`; the setup's four bleeds | as above |
| `output.mode`, the inks' `name` and `print` | as above |
| `page_isolated_blending`, `page_knockout_group` | as on the canvas |
| `graphics.font_download` | the next section |
| `graphics.flatness` | when it is not 1, handed to the reader of the PDF, held between 0 and 100: how far a curve may be off. Mostly nothing is seen of it |
| `color_management.rendering_intent` | when it is not `relative_colorimetric`, handed to the reader |

**Without any effect on the PDF**, and therefore not in the dialog (ARTBOARDS_PRINT.md), but kept in the document: `copies` and `collate`, which the system asks for when the PDF is printed, `transverse`, `tile_range`, `preset_name`, `printer_name`, `printer_mark_type`, `emulsion`, `image_polarity`, `printer_resolution`, `convert_spot_to_process`, `overprint_black`, the inks' `angle`, `frequency` and `dot_shape`, `postscript_level`, `data_format`, `compatible_gradient_printing`, `raster_effects_resolution`, the profiles, `color_handling`, `preserve_rgb_numbers`, both fields of `advanced`. Of the document setup the grid, the paper colour with its switch, the flattener, `discard_white_overprint`, `show_images_outline` and `highlight_substituted_glyphs` have none either.

## The letters

What counts for a person: **each letter stands where the canvas has it**, whichever font prints it, and the text can be searched and copied. Lines are not broken anew for the PDF. A soft hyphen that breaks no word is not printed.

### Asking for the fonts

A page may read the computer's fonts only where the browser offers that and the person allows it.

1. `font_download` is `none`, the drawing has no text, or the browser has no such offer (all but Chromium's family): no question; the letters are printed without fonts of the computer.
2. Otherwise the browser asks for permission, the first time. Meanwhile a notice stands at the foot of the window: "Reading this computer's fonts for the PDF. The first time can take a minute or more." with the button **Export without them**. A person can go on working.
3. The permission is refused, or the button is pressed: the PDF is made without them. Else it is made when they are read.

The PDF shows the drawing as it was when the export was asked for, not as it is when the fonts have come.

### With the computer's fonts

- **`subset`** puts only the letters used into the file, **`complete`** whole fonts. A font whose maker forbids cutting goes in whole under `subset` too. One that may not be embedded at all, or has only bitmaps, is not used, and its text is printed as if the computer did not have it.
- **The font** is looked for by the families of the text in their order, then among the usual fonts with serifs, then among those without. A general family stands for the fonts that a system usually gives for it: `serif` for Times and its like, `sans-serif` for Helvetica, Arial and their like, `monospace` for Courier, Menlo, Consolas and their like.
- **The face** of a family is the one that CSS would take: first plain width, then the slant, then the nearest weight.
- **It must be the face on the screen.** Each letter's width in the font is compared with the width that the browser draws; more than a thousandth of the size apart, and the next face is tried. So a font that happens to have the same name does not get in.
- **Bold and italic that a family lacks** are made as browsers make them: the letters are thickened by 1/32 of the size, or leaned by a quarter of their height.
- **Variable fonts.** The named style that was asked for is taken if the font has it, else its weight axis is set to the asked weight, within its ends (an axis that ends below 500 has a scale of its own: the place is read between the named weights). Only that one state goes into the file.
- **Ligatures** are the font's standard ones (fi, fl and what else the maker declares so), as the browser draws them, and only where the letter spacing is 0. A ligature is copied as its letters.
- **Letters that the font lacks** come from other fonts of the computer that hold many scripts, Chinese, Japanese and Korean among them, if their widths agree with the screen's; for signs from U+2000 on a hundredth of the size may be missing.

### Without them

Each text is printed in one of the faces that every PDF reader has, in the nearest of twelve:

| the family's name, in any letter case, contains | face |
|---|---|
| `courier`, `mono`, `consolas`, `menlo` | Courier |
| `times`, `serif`, `georgia`, `garamond`, `palatino`, `baskerville`, `cambria`, `didot`, and not `sans` | Times |
| anything else | Helvetica |

Bold from the weight 600 on, and for `bold` and `bolder`; italic for `italic` and `oblique`. **Every run is stretched or pressed so far sideways that it is as wide as on the canvas**, so lines end where they did. Letters that these faces lack but can be said by others are replaced: a ligature sign by its letters, a minus by a dash, special hyphens and blanks by plain ones; characters without width are dropped.

### Letters that no font gives

What is in none of these faces, such as Chinese without the computer's fonts, or a colour emoji with or without them, becomes **a small picture** of what the canvas draws, at 288 pixels to the inch of the page, less when it would be larger than 16384 pixels on a side or 16,777,216 in all. An invisible text lies over it, so that it is found and copied. This holds with `none` as well.

- In scripts whose letters change with their neighbours or run from right to left (Hebrew, Arabic, the scripts of India, Tibetan, Burmese, Khmer, Mongolian) the whole run becomes one picture.
- In others only the missing sign does, one of several characters (a family emoji, a flag) as one picture, and the letters around it stay letters.

### Strokes on text

A text's stroke is printed as the edges of the letters, over the fill as on the canvas, and the text is still found and copied once, not twice. A letter that was thickened for bold has an edge as much wider.

# The stored form of a document

This is how a browser keeps an open document between visits (APP.md, *What is kept between visits*). A person never meets it: it is no file format, and Open does not read it. A program that wants the same behaviour may store in any form, as long as the same things come back.

## What comes back

**Everything the document's JSON can show (DATA.md), exactly**, which is more than an SVG file does, where lengths are rounded:

- all elements with all their fields, numbers with their full precision, colours in the space they were made in, gradients, masks, width points, brushes, names, ids, a layer's colour;
- texts with all pieces and what each piece says for itself;
- live elements with their operands, recipe or parameters, and the paint of their own;
- the masters;
- the selection, with partly selected elements and their control points, and `selected_layer`;
- the artboards, their two options, the document setup and the print settings.

Small differences:

- Artboards, setup, print settings and gradients keep six decimals.
- The masters come back in the order of their ids.
- If two elements have the same id, the first in the order of the tree keeps it and the later ones lose theirs.
- Curves that only say "go on smoothly" and arcs, which no opened document holds, would come back as plain curves.

**Not in it** are the undo steps, the view, whether the document was modified, the name (it stands beside it in the session), and everything of the app.

## Versions

The stored form has a version, now 2. Every other version, older or newer, is refused, and a refused document is left out of the session without a word. A program that starts anew needs no other version, but should have one, so that a later form is not misread.

**What an older jas did not write yet comes back as its plain value.** The same is so where a value of a later kind cannot be read:

| missing or unreadable | comes back as |
|---|---|
| blend mode, fill rule | `normal`, `nonzero` |
| a mask, a gradient, a layer's colour, a live element's own paint | none |
| the switches of a group for blending | false |
| masters | none |
| all of the pages | no artboard, plain settings; the session then gives the document one artboard |

**What spoils a document whole:** a beginning that is not this form's, another version, contents that are cut off or damaged, an element of an unknown kind, a missing or ill-typed number, flag or text among an element's oldest fields (its geometry, opacity, lock, visibility, transform). Then the document does not come back; the others do.
