# Artboards, document setup and print settings

A document carries, beside its elements, a list of artboards with two switches, a page setup and the settings of the Print dialog. This page has their fields, their plain values, the operations that change them and the rules of the Artboards panel and the three dialogs. How operations are refused and bound into undo steps is in OP_LOG.md; how artboards are painted in CANVAS.md; how the settings shape a PDF in EXPORT.md; the attributes of the file in SVG_WRITING.md.

## What an artboard is

An artboard is a named rectangle on the canvas: a page. It holds nothing. Elements lie where they lie, on one artboard, on several or on none. Deleting an artboard touches no element. Copying one in the panel copies the artwork that lies on it (*The Artboards panel*), and a drag with the Artboard tool takes the artwork along (TOOLS.md).

| field | type | plain value | |
|---|---|---|---|
| `id` | text | | never changes; new ones have eight characters out of `0`–`9` and `a`–`z`, by chance, drawn again when taken |
| `name` | text | `Artboard 1` | need not be unique |
| `x`, `y` | number, points | 0, 0 | the upper left corner on the canvas; y grows downward |
| `width`, `height` | number, points | 612, 792 | |
| `fill` | text | `transparent` | `transparent` or a colour as `#rrggbb` |
| `show_center_mark` | flag | false | |
| `show_cross_hairs` | flag | false | |
| `show_video_safe_areas` | flag | false | |
| `video_ruler_pixel_aspect_ratio` | number | 1 | kept and written, has no effect |

For the whole document `artboard_options` has two flags, both plain true: `fade_region_outside_artboard` and `update_while_dragging`.

**The number** of an artboard is its place in the list, from 1. It is not stored: moving an artboard in the list renumbers it. The list's order has nothing to do with the layers.

**The name a new one gets** is `Artboard N` with the smallest N from 1 that no artboard uses. A name uses N only if it is exactly `Artboard`, one blank and digits; `artboard 2`, `Artboard  2` and `Artboard 2a` use none. With `Artboard 1` and `Artboard 3` in the document the next two are `Artboard 2` and `Artboard 4`.

**At least one.** The app never shows a document without an artboard: a new document has one with the plain values, and a file that is opened without a page gets one, as large as the drawing's own sheet when it says a size (SVG_READING.md), else 612 by 792. The operations below do not see to it: they work with an empty list and may leave one.

## The operations on artboards

They read their parameters as OP_LOG.md says. The `id` of `create_artboard` and the `id` and `new_id` of `duplicate_artboard` are strings that are not empty: `""` is `BadParamType`. For `delete_artboard_by_id` and `set_artboard_field` `""` is a text like others, and a `MissingTarget` when no artboard has it. Ids are not checked for being unique.

**`create_artboard`** `id`, (`fields`). Adds an artboard at the end of the list, with the plain values and over them the entries of the object `fields`. Entries that are unknown or of the wrong type are passed over without a word, and so is `id` among them. `fields` that is missing or no object counts as empty. The name is `Artboard 1` unless `fields` has one; the counting above is done by whoever sends the operation.

**`delete_artboard_by_id`** `id`. Takes out every artboard with this id. None: `MissingTarget`. It deletes the last one too.

**`duplicate_artboard`** `id`, `new_id`, `name`, `offset_x`, `offset_y`, (`artwork`). Copies the first artboard with the id, puts the copy at the end of the list, not beside the original, and moves it by the offsets. Checked are `id`, then `new_id`, then whether there is such an artboard (`MissingTarget`). A `name` that is missing or no string is `""`; an offset that is missing or no number is 0.

`artwork` is a list of tree paths: the elements that are copied with the artboard and moved by the same offsets on the page. Which these are is chosen by whoever sends the operation; the panel's rule is below. Without the list, or when anything in it is no path, no element is copied. The copies go to the end of the top layer they come from, in their order, and have no ids. A group that is not named itself but holds a named element is copied with the named ones alone.

**`move_artboards_up`** and **`move_artboards_down`** `ids`. Up means one place nearer to the beginning of the list. Up goes through the list from the second to the last, and each named artboard changes places with the one before it, unless that one is named too. Down goes from the last but one to the first and looks at the one after. So a block of neighbours moves as one, and at the end of the list stays. Of 1 2 3 4 5 with 1, 3 and 5 named, up gives 1 3 2 5 4. Never refused: unknown ids, no ids, nothing that can move all do nothing.

**`move_artboards_to`** `ids`, `index`. The named artboards go together, in the order of the list and not in that of `ids`, to one place. `index` counts the list as it is: so many artboards stand above the place, 0 at the top, all of them at the end. Of 1 2 3 4 5 with 5 and 1 named, 3 gives 2 3 1 5 4. An id that is not there is passed over, and a place beside its own block moves nothing. An `index` greater than the number of artboards is refused (`MissingTarget`), and so is one that is missing or no whole number from 0 up. The panel's drag uses it (PANELS.md).

**`set_artboard_field`** `id`, `field`, `value`. Checked in this order: the three are there and `id` and `field` are texts; there is such an artboard (`MissingTarget`); `field` is one of the table, without `id`, and `value` has its type (`BadParamType`). The first artboard with the id is changed.

**`set_artboard_options_field`** `field`, `value`. One of the two options and a flag; anything else is `BadParamType`.

**No value is checked beyond its type.** A width of 0 or −3, a `fill` of `"purple"` or `""`, a name of blanks are all stored as given. The limits are in the dialog.

## The Artboards panel

**Current artboard.** The first in the list among those selected in the panel; with none selected the first of the list. New artboards take their size from it.

**Selecting** in the panel (`artboards_panel_selection`, a list of ids) is not selecting elements and makes no undo step.

- A click selects this one alone and makes it the anchor (`panel_selection_anchor`).
- With Shift: all from the anchor to the clicked one, in place of what was selected. The anchor stays. Without an anchor the first selected one serves, and without that the clicked one.
- With Ctrl or Cmd (`modifier` `meta`): the clicked one is added or taken away, and becomes the anchor.
- A press of the Artboard tool selects here too (TOOLS.md).
- The id of an artboard that is gone otherwise than by `delete_artboards`, for instance by an undo, stays in the list.

| action | can be used | what it does, as one undo step |
|---|---|---|
| `new_artboard` | always | an artboard of the size of the current one, with the next name; 20 to the right of and 20 below the current one when something is selected in the panel, else at 0,0. All other fields are plain. Without any artboard: 612 by 792 at 0,0 |
| `duplicate_artboards` | something is selected | each selected one copied with the artwork on it, 20 right and 20 down of its original, with the next free name; the copies go to the end of the list in the order in which the originals were selected. The originals stay selected |
| `delete_artboards` | at least one is selected, and not all | the selected ones go; the panel's selection is empty afterwards |
| `delete_empty_artboards` | there is one that can go | see below |
| `move_artboard_up`, `move_artboard_down` | a selected one can move that way | as the operations |
| `convert_to_artboards` | an element is selected on the canvas | see below |
| `rearrange_artboards` | there are two or more | opens the dialog Rearrange All Artboards, see below |
| `confirm_artboard_rename` | while renaming | writes the typed name, see below |

That the last one cannot be deleted is held by the menu item and the button, which are greyed out. The keys of the panel are in PANELS.md, *The Artboards panel*, and APP.md, *Keys on the page*.

**The artwork that is copied** with an artboard is what lies wholly on it: elements whose painted box on the page, strokes and transforms included, is inside, edges allowed. Groups and inner layers, masks, locked and hidden elements are taken as TOOLS.md tells for the drag of an artboard (*Dragging*), with one difference: an element that lies on another artboard too is copied all the same. What is on an artboard is judged on the document before the command, so of two artboards copied together neither takes the other's new copies. An element that lies on both is copied once, with the first of them in the order in which they were selected.

*Example.* An artboard from 0 to 150 both ways, and on it a rect at 15 without a stroke, a rect at 0 with a stroke of 3, and a group of two rects, one at 75 and one from 142.5 to 172.5. Copied are the first rect, to 35, and a group with the first of its two rects, to 95. The rect with the stroke stays behind, for its painted box begins at −1.5.

**Renaming** takes away the blanks at both ends of the typed name and cuts what is left after 256 characters. When nothing is left the old name stays. Two artboards may have the same name. Confirming the old name makes no undo step; Escape leaves it.

**Deleting empty artboards.** An artboard is empty when no direct child of any layer overlaps it. The child's box is its geometric box, without the stroke, on the page, that is under its own transform and its layer's. Boxes that only touch do not overlap: with an artboard from 0 to 200, a rectangle that begins at 200 leaves it empty. If all are empty the first of the list stays. Afterwards the panel's selection is empty. When nothing can be deleted there is no undo step.

**Converting elements to artboards.** Each element of the selection becomes an artboard that covers exactly its painted box on the page, strokes and transforms included, not rounded; the element itself is deleted. An element inside another selected one goes with that one. Passed over, and left selected, are layers, what is locked, itself or by what it stands in, and what has no width or no height. The new artboards go to the end of the list from the undermost element up; each has the next free name `Artboard N`, all else plain. They are then the ones selected in the panel, the first being the anchor. It is one undo step, and none when nothing could be converted.

*Example.* A rect at 10, 20 of 100 by 50 with a stroke of 4, and over it an ellipse from 200, 200 to 260, 240 without one, in a document with one artboard. They become Artboard 2 at 8, 18 of 104 by 54 and Artboard 3 at 200, 200 of 60 by 40.

**Rearranging all artboards.** The dialog lays them out anew in the order of the list. The first stays where it is.

| field | |
|---|---|
| Layout (`layout`) | Grid by Row (`grid_by_row`, at the start), Grid by Column (`grid_by_column`), Arrange by Row (`row`): all in one row, Arrange by Column (`column`): all in one column |
| Columns (`columns`) | a whole number from 1; at the start the least whole number whose square is not less than the number of artboards. Greyed out in the last two layouts |
| Direction (`direction`) | Left to Right (`ltr`, at the start) or Right to Left (`rtl`) |
| Spacing (`spacing`) | the gap between columns and between rows, in points, not less than 0; 20 at the start |
| Move Artwork with Artboard (`artwork`) | on at the start |

- By rows, place i of the list (from 0) is in column i mod c and row ⌊i/c⌋, with c columns. By columns there are r = ⌈n/c⌉ rows, and it is in column ⌊i/r⌋ and row i mod r; the last columns may then stay empty.
- A column is as wide as its widest artboard, a row as high as its highest. Each artboard stands at the top left of its cell. From right to left each column stands to the left of the one before it.
- With the artwork, an element that lies wholly on exactly one artboard goes as far as that one. Which elements these are is asked before anything moves, as for a drag of the Artboard tool (TOOLS.md, *Dragging*), groups, masks and locked elements likewise.
- OK is one operation, `rearrange_artboards {layout, columns, direction, spacing, artwork}`, and one undo step; none when every artboard already stands there. Cancel leaves all as it was. The values are not kept for the next time.

*Example.* Four artboards of 100 by 50, 200 by 50, 100 by 80 and 50 by 50, the first at 0, 0; Grid by Row, 2 columns, spacing 20. They come to 0, 0; 120, 0; 0, 70; 120, 70. From right to left the second stands at −220, 0 and the fourth at −220, 70.

## The Artboard Options dialog

It opens for one artboard and works on copies; only OK writes. OK is one undo step for all fields together, none when nothing has changed.

- **Preset** is told by width and height, whatever changed them: 612 by 792 is Letter, and a typed 1000 by 1000 becomes Square. A difference under 0.01 does not count, for a file keeps four decimals of a pixel. Every other size is Custom, a preset turned on its side too. Picking a preset sets width and height; picking Custom changes nothing.

| preset | size | preset | size |
|---|---|---|---|
| `letter` | 612 × 792 | `hd720` | 1280 × 720 |
| `legal` | 612 × 1008 | `iphone` | 1179 × 2556 |
| `tabloid` | 792 × 1224 | `ipad_pro_11` | 1668 × 2388 |
| `a4` | 595.28 × 841.89 | `square` | 1000 × 1000 |
| `a3` | 841.89 × 1190.55 | `custom` | |
| `hd1080` | 1920 × 1080 | | |

- **Width and height** are at least 1: a smaller number becomes 1. **The reference point stays in its place,** whether a size is typed, comes from the chain or from a preset: the stored x grows by the point's part of (old width − new width), y likewise. *Example.* 612 by 792 at 0,0 with the plain `center`: a typed width of 500 moves the artboard to 56,0, and the centre stays at 306,396. With `bottom_right` it goes to 112,0, with `top_left` it stays at 0,0.
- **The chain** is off whenever the dialog opens. Switching it on keeps the ratio width / height of that moment. While it is on, a typed width sets the height to width / ratio, a typed height the width to height · ratio. A preset does not ask the chain, nor does it change the ratio. With 225 by 150 the ratio is 1.5, and a typed width of 100 gives a height of 66.666667.
- **X and Y** are shown for the reference point, one of nine (`top_left` to `bottom_right`; plain `center`), which the panel remembers: shown X is x plus 0, half the width or the width, shown Y is y plus 0, half the height or the height. What is typed is converted back. An artboard at 300,0 of 225 by 150 shows 412.5 and 75 for `center`.
- **Orientation** shows portrait when height ≥ width. Pressing the other one exchanges width and height and turns the rectangle about the reference point: x grows by the point's part of (width − height) before the exchange, y by its part of (height − width). Pressing the one that is shown does nothing.
- **Fill** offers Transparent (`transparent`), White (`#ffffff`), Black (`#000000`) and Custom, which opens the colour picker.
- **Update while dragging** can only be used while the fade is on.
- **Delete** deletes this artboard, closes the dialog and is one undo step; it is greyed out when there is only one.
- The name is stored as typed.

The artboard tool draws, moves, copies and resizes artboards on the canvas; see TOOLS.md.

## Fields of the setup and the print settings: how they are set

Eight operations take `field`, a required text, and `value`, which must stand there. `set_output_ink_field` has `index` before them. `value: null` is `BadParamType`, and so are a field the operation does not have, a value of the wrong type and a word that is not among the choices; all this is `BadParamType`, never `MissingTarget`. Words must be written exactly as in the tables.

**Ranges are not checked.** A grid of −1, a bleed of −5, a colour `"xx"` are stored. Two values are changed on the way in: `copies` loses its fraction and is at least 0 (2.7 → 2, −1 → 0), and a `printer_name` of `""` becomes null.

In the document's JSON `document_setup`, `print_preferences` and `artboard_options` stand there only when at least one of their fields is not plain, and then whole. Setting a field to the value it has makes no undo step.

## Document setup: `set_document_setup_field`

| `field` | type | plain value |
|---|---|---|
| `bleed_top`, `bleed_right`, `bleed_bottom`, `bleed_left` | number, points | 0 |
| `bleed_uniform` | flag | true |
| `show_images_outline` | flag | false |
| `highlight_substituted_glyphs` | flag | false |
| `grid_size` | number, points | 72 |
| `grid_color` | text | `#cccccc` |
| `paper_color` | text | `#ffffff` |
| `simulate_colored_paper` | flag | false |
| `transparency_flattener_preset` | `low_resolution`, `medium_resolution`, `high_resolution`, `custom` | `medium_resolution` |
| `discard_white_overprint` | flag | false |
| `page_isolated_blending` | flag | false |
| `page_knockout_group` | flag | false |

The last two belong to the page as the outermost group (see CANVAS.md); the Opacity panel's menu sets them, not the dialog. The JSON shows each only when it is true; `active_document.document_setup` in expressions always has both.

**The dialog** writes the first thirteen on OK as one undo step. Its bleeds are at least 0, the grid at least 1. While the chain is on (`bleed_uniform`), a bleed typed on one side goes to all four; the operation does not do this: it sets the one field it names. Switching the chain off changes no number, and the chain is stored with the document. A colour is typed as six hex digits, with or without `#`, or as `#` and three, and stored as `#rrggbb` in small letters; one that cannot be read leaves the old one.

When any bleed is not 0 the canvas shows it around each artboard (CANVAS.md).

## Print settings

### General: `set_print_preferences_field`

| `field` | type or choices | plain value |
|---|---|---|
| `preset_name` | text | `[Default]` |
| `printer_name` | text; `""` is null | null |
| `copies` | whole number from 0 | 1 |
| `collate`, `reverse_order` | flag | false |
| `artboard_range_mode` | `all`, `range` | `all` |
| `artboard_range` | text, such as `1-3, 5` | `""` |
| `ignore_artboards`, `skip_blank_artboards` | flag | false |
| `media_size` | `defined_by_driver`, `letter`, `legal`, `tabloid`, `a3`, `a4`, `a5`, `custom` | `defined_by_driver` |
| `media_width`, `media_height` | number, points | 612, 792 |
| `orientation` | `portrait`, `landscape` | `portrait` |
| `auto_rotate` | flag | true |
| `transverse` | flag | false |
| `print_layers` | `visible_printable`, `visible`, `all` | `visible_printable` |
| `placement_x`, `placement_y` | number, points | 0 |
| `scaling_mode` | `do_not_scale`, `fit_to_page`, `custom`, `tile` | `do_not_scale` |
| `custom_scale` | number, percent | 100 |
| `tile_overlap_h`, `tile_overlap_v` | number, points | 0 |
| `tile_range` | text | `""` |

A `media_size` does not change `media_width` and `media_height`. The range is stored as it was typed; what it means is in EXPORT.md.

### Marks and bleed: `set_marks_and_bleed_field`

| `field` | type or choices | plain value |
|---|---|---|
| `all_printer_marks`, `trim_marks`, `registration_marks`, `color_bars`, `page_information` | flag | false |
| `printer_mark_type` | `roman`, `japanese` | `roman` |
| `trim_mark_weight` | number, points | 0.25 |
| `mark_offset` | number, points | 6 |
| `use_document_bleed` | flag | true |
| `bleed_top`, `bleed_right`, `bleed_bottom`, `bleed_left` | number, points | 0 |

`all_printer_marks` is a flag of its own: setting it does not set the other four. While `use_document_bleed` is true the setup's bleeds count and these four rest.

### Output: `set_output_field`, `set_output_ink_field`

| `field` | type or choices | plain value |
|---|---|---|
| `mode` | `composite`, `separations` | `composite` |
| `emulsion` | `up_right`, `down_right` | `up_right` |
| `image_polarity` | `positive`, `negative` | `positive` |
| `printer_resolution` | text | `75 lpi / 600 dpi` |
| `convert_spot_to_process`, `overprint_black` | flag | false |

`inks` is a list of four, which cannot be made longer or shorter:

| `index` | `name` | `angle` | `print` | `frequency` | `dot_shape` |
|---|---|---|---|---|---|
| 0 | `Process Cyan` | 105 | true | 75 | `round` |
| 1 | `Process Magenta` | 75 | true | 75 | `round` |
| 2 | `Process Yellow` | 90 | true | 75 | `round` |
| 3 | `Process Black` | 45 | true | 75 | `round` |

`set_output_ink_field` `index`, `field`, `value` sets one field of one ink: `name` (text), `print` (flag), `frequency` and `angle` (numbers), `dot_shape` (`round`, `square`, `ellipse`, `diamond`, `line`, `cross`, `euclidean`). An `index` that is missing, negative, no whole number or written with a point is **0**, so it means cyan; from 4 on it is `BadParamType`.

### Graphics: `set_graphics_field`

| `field` | type or choices | plain value |
|---|---|---|
| `flatness` | number | 1 |
| `font_download` | `none`, `subset`, `complete` | `subset` |
| `postscript_level` | `level_2`, `level_3` | `level_3` |
| `data_format` | `ascii`, `binary` | `binary` |
| `compatible_gradient_printing` | flag | false |
| `raster_effects_resolution` | number, dots per inch | 300 |

### Colour: `set_color_management_field`

| `field` | type or choices | plain value |
|---|---|---|
| `document_profile` | text | `sRGB IEC61966-2.1` |
| `color_handling` | `let_app_determine`, `let_printer_determine`, `postscript_color_management` | `let_app_determine` |
| `printer_profile` | text | `""` |
| `rendering_intent` | `perceptual`, `saturation`, `relative_colorimetric`, `absolute_colorimetric` | `relative_colorimetric` |
| `preserve_rgb_numbers` | flag | false |

### Advanced: `set_advanced_field`

| `field` | type or choices | plain value |
|---|---|---|
| `print_as_bitmap` | flag | false |
| `overprint_flattener_preset` | as the setup's `transparency_flattener_preset` | `medium_resolution` |

### The Print dialog

It opens on copies of the fields that change the PDF, and shows no others. They stand on five pages:

| page | fields |
|---|---|
| General | `artboard_range_mode`, `artboard_range`, `ignore_artboards`, `skip_blank_artboards`, `reverse_order`; `media_size`, `media_width`, `media_height`, `orientation`, `auto_rotate`; `print_layers`, `placement_x`, `placement_y`, `scaling_mode`, `custom_scale`, `tile_overlap_h`, `tile_overlap_v` |
| Marks and Bleed | all of `marks_and_bleed` but `printer_mark_type` |
| Output | `mode`, and of each ink `print` |
| Graphics | `flatness`, `font_download` |
| Color Management | `rendering_intent` |

**Done** writes them and closes; **Print** writes them, closes and makes the PDF. Both are one undo step, none when nothing was changed. Cancel writes nothing. **The fields that the dialog does not show keep what the document has**, whether another program wrote it or an older jas. The Page Setup and Setup buttons are never usable.

The dialog's own limits: media width and height and the scale at least 1; bleeds, trim mark weight, mark offset and the overlaps at least 0; flatness at least 0.2. Off limits while they have no effect: the range field unless the mode is `range`; the range's mode, its field and Skip Blank Artboards while artboards are ignored; media width and height unless the size is `custom`, or `defined_by_driver` with `fit_to_page` or `tile`; the scale unless the mode is `custom` or `tile`; the overlaps unless it is `tile`; the inks unless the mode is `separations`; the four bleeds while the document's are used.

**The picture of the page** stands to the left of the pages and stays while one goes from one to the other. It shows one sheet of the PDF that Print would make now, from the dialog's fields as they stand, written or not: as large as fits into its place, on white, with a thin line around it, with the marks, and cut where the paper cuts. Below it stand `‹`, `1 of 3` and `›`, which go through the sheets; the one that leads nowhere is off limits. When a change leaves fewer sheets than the one shown, the last is shown. The dialog begins with the first. The letters are the screen's, not the fonts that the PDF takes.

What of all this changes the PDF, and how, is in EXPORT.md; the rest is kept for other programs.

## Worked examples

1. A document without artboards. `create_artboard` with the id `q` and `fields` `{"name": "Cover", "x": 5, "height": "9", "colour": 1}`: an artboard at 5,0 of 612 by 792 named `Cover`; the entries `height` and `colour` are passed over, and nothing is refused.
2. The artboards `a`, `b`, `c`. `move_artboards_up` with `["c", "b"]`: b, c, a. The same again: does nothing.
3. `set_artboard_field` with the id `nope`, the field `colour` and the value 1: refused with `MissingTarget`. With the id `a`: with `BadParamType`.
4. `set_output_ink_field` with `field` `print`, `value` false and no `index`: cyan is not printed, and the whole of `print_preferences` stands in the document.
