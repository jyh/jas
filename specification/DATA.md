# The document and the window's arrangement as data

jas can write a document, and the arrangement of its window, as JSON. Its tests compare documents in this form, the page gives it to a script (APP.md, *The page under a test*), and the other pages use its names: where one says `stroke.width` or `kind: partial`, the key stands here. A person never meets it; a drawing is kept as SVG (SVG_WRITING.md).

What the fields mean is in DOCUMENT.md, LIVE.md, TEXT.md, ARTBOARDS_PRINT.md and WORKSPACE.md. This page only says how they are written. How a value is read that is missing or has the wrong type is in DOCUMENT.md, *Values that a document handed over as data leaves out*.

## How it is written

- One line, no spaces, the keys of every object in the order of the alphabet.
- **Lengths are points**, angles degrees. A number is rounded to six decimals and always has a decimal point (`5.0`, `0.333333`); zero has no sign. Whole numbers that count or name something (`selected_layer`, `copies`, the number of a dock, the `id` of a piece) have none.
- **A key marked `?` is left out when it has its plain value**, which stands after the `=`. Every other key is always there, if need be with null.
- An empty name is null, never `""`.
- **The order of a list says something**: elements stand from the undermost up, the selection in the order in which it was made. Only the words of `text_decoration` and the masters in `symbols` are sorted, by the alphabet and by id.

**A colour** is `{"space": "rgb", "r", "g", "b", "a"}` with parts from 0 to 1, in paint, gradients and pieces of text. The spaces `hsb` (`h` 0 to 360, `s`, `b`) and `cmyk` (`c`, `m`, `y`, `k`) can stand there too. A layer's `color`, an artboard's `fill` and the two colours of the document setup are strings, `#rrggbb`; an artboard's `fill` can be `transparent`.
**A transform** is null or `{"a", "b", "c", "d", "e", "f"}`, as in SVG.
**A tree path** is a list of numbers, `[0, 2, 1]`.

## The document

| key | |
|---|---|
| `layers` | a list of elements of type `layer` |
| `selected_layer` | the index of the top layer into which new things go |
| `selection` | a list of `{"path": …, "kind": "all"}` or `{"path": …, "kind": {"partial": [numbers of control points]}}` |
| `symbols?` | the masters, as elements |
| `artboards?`, `artboard_options?`, `document_setup?`, `print_preferences?` | see below; left out while they are plain |

## Elements

**Every element** has `type`, `name`, `opacity` (0 to 1), `locked`, `visibility` (`preview`, `outline`, `invisible`), `transform`, `id?`, `mode?`=`normal`, `mask?`, `tool_origin?`. Layers and groups have `isolated_blending?`=false and `knockout_group?`=false.

| `type` | its own keys |
|---|---|
| `layer` | `children`, `color?`, `print?`=true |
| `group` | `children` |
| `rect` | `x`, `y`, `width`, `height`, `rx`, `ry`, paint |
| `ellipse` | `cx`, `cy`, `rx`, `ry`, paint |
| `line` | `x1`, `y1`, `x2`, `y2`, `stroke`, `stroke_gradient?`, `width_points?` |
| `polyline`, `polygon` | `points`, a list of `[x, y]`; paint |
| `path` | `d`, paint, `fill_rule?`=`nonzero`, `width_points?`, `stroke_brush?`, `stroke_brush_overrides?` (JSON in a string) |
| `text` | `x`, `y`, `width`, `height` and the keys of *Text* |
| `text_path` | `d`, `start_offset` (a part of the length, 0 to 1) and the keys of *Text* |
| `live` | `kind` and the keys of that kind; `fill?` and `stroke?` when it has its own |

| `kind` of a `live` element | its keys |
|---|---|
| `reference` | `target` (an id), `instance_transform?` |
| `compound_shape` | `operation` (`union`, `subtract_front`, `intersection`, `exclude`), `children` (the operands) |
| `generated` | `concept`, `params` |
| `transformed` | `matrix` (a transform), `scale_strokes`, `child` (one element) |
| `recorded` | `inputs` (ids), `ops` (a list of `{"op", "params", "targets"}`) |

**`d`** is a list of commands, all absolute:

| `cmd` | its other keys |
|---|---|
| `M`, `L`, `T` | `x`, `y` |
| `C` | `x1`, `y1`, `x2`, `y2`, `x`, `y` |
| `S` | `x2`, `y2`, `x`, `y` |
| `Q` | `x1`, `y1`, `x`, `y` |
| `A` | `rx`, `ry`, `x_rotation`, `large_arc`, `sweep` (true or false), `x`, `y` |
| `Z` | none |

**A width point** is `{"t", "width_left", "width_right"}`.

**A mask** is `{"subtree", "clip", "invert", "disabled", "linked", "unlink_transform"}`; `subtree` is one element with all its keys.

## Paint

**Paint** means the keys `fill`, `stroke`, `fill_gradient?` and `stroke_gradient?`.

- **`fill`**: null or `{"color", "opacity"}`.
- **`stroke`**: null or `{"color", "width", "linecap", "linejoin", "opacity"}` and, when not plain, `miter_limit?`=10, `align?`=`center` (`inside`, `outside`), `dash_pattern?`=none (a list of up to six lengths), `dash_offset?`=0, `dash_align_anchors?`=false, `start_arrow?`=`none`, `end_arrow?`=`none`, `start_arrow_scale?`=100, `end_arrow_scale?`=100, `arrow_align?`=`tip_at_end` (`center_at_end`).
- **A gradient**: `type` (`linear`, `radial`, `freeform`), `angle`, `aspect_ratio` (100 is round), `method` (`classic`, `smooth`, `points`, `lines`), `dither`, `stroke_sub_mode` (`within`, `along`, `across`), `stops`, `nodes`, `radius?`=100, `center_x?`=0.5, `center_y?`=0.5, `focus_x?`, `focus_y?`, `spread_method?`=`pad` (`reflect`, `repeat`). A **stop** is `{"color", "opacity", "location", "midpoint_to_next"}`, the three numbers 0 to 100. A **node**, of a freeform gradient, is `{"color", "opacity", "spread", "x", "y"}`.

## Text

On the element:

- `font_family`, `font_style`, `font_weight` (strings), `font_size` (a number), `fill`, `stroke`, `text_decoration` (a list of words, empty for none), `text_anchor?`=`start` (`middle`, `end`), `tspans`;
- as the strings of a file, or null: `baseline_shift`, `font_variant`, `horizontal_scale`, `vertical_scale`, `jas_aa_mode`, `jas_kerning_mode`, `letter_spacing`, `line_height`, `rotate`, `text_transform`, `xml_lang`. So a leading is `"27pt"` and a tracking `"0.3333em"`;
- always null: `dx`, `jas_fractional_widths`, `jas_no_break`, `style_name`, `text_rendering`.

**A piece** in `tspans` has `id` (its number of birth: after an edit it need not be its place), `content`, `fill?` and `stroke?` (an object, or `"none"`), and these, each null when the piece says nothing:

- strings: `font_family`, `font_weight`, `font_style`, `font_variant`, `style_name`, `text_transform`, `text_rendering`, `xml_lang`, `jas_aa_mode`, `jas_kerning_mode`; a list: `text_decoration`;
- numbers: `font_size`, `line_height`, `baseline_shift` in points, `dx` and `letter_spacing` in em of the piece's size, `rotate` in degrees; `transform`; true or false: `jas_fractional_widths`, `jas_no_break`;
- there only when the piece says it, never null: `jas_script` (a word), `horizontal_scale` and `vertical_scale` (numbers, in percent);
- for the paragraph that it opens: `jas_role`, `text_align`, `text_align_last`, `text_indent`, `jas_left_indent`, `jas_right_indent`, `jas_space_before`, `jas_space_after`, `jas_auto_leading`, `jas_list_style`, `jas_hanging_punctuation`, `jas_single_word_justify`, `jas_hyphenate`, `jas_hyphenate_min_word`, `jas_hyphenate_min_before`, `jas_hyphenate_min_after`, `jas_hyphenate_limit`, `jas_hyphenate_zone`, `jas_hyphenate_bias`, `jas_hyphenate_capitalized`, and `jas_word_spacing_…`, `jas_letter_spacing_…`, `jas_glyph_scaling_…`, each with `min`, `desired` and `max`.

In a saved file the same things have the names of SVG attributes: `jas_left_indent` is `jas:left-indent` (SVG_TEXT.md).

## Artboards, setup, print

- **An artboard**: `id`, `name`, `x`, `y`, `width`, `height`, `fill`, `show_center_mark`, `show_cross_hairs`, `show_video_safe_areas`, `video_ruler_pixel_aspect_ratio`.
- **`artboard_options`**: `fade_region_outside_artboard`, `update_while_dragging`.
- **`document_setup`**: `bleed_top`, `bleed_right`, `bleed_bottom`, `bleed_left`, `bleed_uniform`, `show_images_outline`, `highlight_substituted_glyphs`, `grid_size`, `grid_color`, `paper_color`, `simulate_colored_paper`, `transparency_flattener_preset`, `discard_white_overprint`, `page_isolated_blending?`=false, `page_knockout_group?`=false.
- **`print_preferences`**: `preset_name`, `printer_name` (or null), `copies`, `collate`, `reverse_order`, `artboard_range_mode`, `artboard_range`, `ignore_artboards`, `skip_blank_artboards`, `media_size`, `media_width`, `media_height`, `orientation`, `auto_rotate`, `transverse`, `print_layers`, `placement_x`, `placement_y`, `scaling_mode`, `custom_scale`, `tile_overlap_h`, `tile_overlap_v`, `tile_range`, and five objects:
  - `marks_and_bleed`: `all_printer_marks`, `trim_marks`, `registration_marks`, `color_bars`, `page_information`, `printer_mark_type`, `trim_mark_weight`, `mark_offset`, `use_document_bleed`, `bleed_top`, `bleed_right`, `bleed_bottom`, `bleed_left`;
  - `output`: `mode`, `emulsion`, `image_polarity`, `printer_resolution`, `convert_spot_to_process`, `overprint_black`, `inks` (a list of `{"name", "print", "frequency", "angle", "dot_shape"}`);
  - `graphics`: `flatness`, `font_download`, `postscript_level`, `data_format`, `compatible_gradient_printing`, `raster_effects_resolution`;
  - `color_management`: `color_handling`, `printer_profile`, `rendering_intent`, `preserve_rgb_numbers`, `document_profile`;
  - `advanced`: `print_as_bitmap`, `overprint_flattener_preset`.

## The arrangement of the window

`version`, `name`, `appearance`, `next_id`, `anchored` (a list of `{"edge", "dock"}`, `edge` being `left`, `right` or `bottom`), `floating` (a list of `{"x", "y", "dock"}`), `z_order` (numbers of the floating docks), `hidden_panels`, `focused_panel` (null, or `{"group": {"dock_id", "group_idx"}, "panel_idx"}`), `pane_layout`.

- **A dock**: `id`, `width`, `min_width`, `collapsed`, `auto_hide`, `groups`. **A group**: `panels`, `active` (an index), `collapsed`, `height` (or null).
- **The panels** are named `layers`, `color`, `swatches`, `brushes`, `stroke`, `properties`, `character`, `paragraph`, `artboards`, `align`, `boolean`, `opacity`, `magic_wand`, `symbols`, `gradient`, `concepts`; the YAML's id of a panel is this name with `_panel_content`.
- **`pane_layout`** is null or `panes`, `snaps`, `z_order`, `hidden_panes`, `canvas_maximized`, `viewport_width`, `viewport_height`, `next_pane_id`. **A pane**: `id`, `kind` (`toolbar`, `canvas`, `dock`), `x`, `y`, `width`, `height`, `config` with `label`, `min_width`, `min_height`, `fixed_width`, `collapsed_width` (a number or null), `double_click_action` (`maximize`, `redock`, `none`). **A snap**: `{"pane", "edge", "target"}`, the target `{"window": edge}` or `{"pane": {"id", "edge"}}`, an edge being `left`, `right`, `top` or `bottom`.

## An example

A red square of 60 points, drawn alone and selected; its document, with the artboard left out and spaces put in:

```json
{"layers": [{"children": [{"fill": {"color": {"a": 1.0, "b": 0.0, "g": 0.0, "r": 1.0, "space": "rgb"}, "opacity": 1.0},
   "height": 60.0, "locked": false, "name": null, "opacity": 1.0, "rx": 0.0, "ry": 0.0, "stroke": null, "transform": null,
   "type": "rect", "visibility": "preview", "width": 60.0, "x": 75.0, "y": 75.0}],
  "locked": false, "name": null, "opacity": 1.0, "transform": null, "type": "layer", "visibility": "preview"}],
 "selected_layer": 0, "selection": [{"kind": "all", "path": [0, 0]}]}
```
