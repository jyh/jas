# Release notes

Changes that alter **what a saved document renders**, newest first.

This file exists because rendering changes are the ones a user cannot
discover from a diff: the file opens, nothing errors, and the picture is
different. Refactors, new tests, and internal moves do not belong here —
only entries a person looking at their own artwork would want.

Each entry names what changed, what it replaced, and where the behaviour is
pinned by an executing test, so a reader can check the claim rather than
take it.

CI asks for an entry where a rendering golden moves
(`scripts/check_release_note.py`).

---

*The entries from 2026-09-02 to 2026-12-21 were written together on 2026-12-21,
from the descriptions of the merged pull requests, and are shorter than the ones
before them. Each names its pull request, where the numbers are. A change that
only moves what a tool does next, and leaves saved drawings as they were, is not
here.*

## 2027-01-02 — A calligraphic brush ends with its tip (every app)

**Old drawings look different where a path has a calligraphic brush** (the "Round", "Flat" and "Oval" ones are all of that kind): at both ends of each piece the stroke now has the shape of the tip, so a round brush ends round and reaches half its size further than before. Outline Stroke, the PDF and the tiles of the Brushes panel show the same.

**Before:** every such stroke was cut off square at its ends, also with a brush called "10 pt. Round", and a click with one left a path that could not be seen. Now the click is a dot.

Two smaller things come with it. A closed path no longer has a wedge missing at the corner where it began. And the edge of a flat or oval brush now is where its tip really reaches, which moves it a little on tight curves and, by up to half the size of the tip, at the corners of a path with straight sides; along a straight side it stays.

**Not changed:** the width of a straight stroke, the corners of a round brush other than the one where a closed path began, the art, pattern and bristle brushes, and plain strokes, whose ends are the Stroke panel's caps.

**Pinned by** the cases `a_brush…` and `a_dot_of_a_brush` of `test_fixtures/paint/strokes.json`, which compare it with a plain bar that has round ends and with a dot, and `test_fixtures/algorithms/calligraphic_outline.json`.

## 2027-01-02 — The PDF heeds the print settings a drawing was saved with

**The canvas is as it was; the PDF of an old drawing is different where the drawing holds one of these settings**, which the Print dialog had and the PDF ignored: a range of artboards, Skip Blank Artboards, Reverse Order, and a media size other than the plain one. With a media size the page of the PDF is now that paper, with the artboard in its middle; it used to be as large as the artboard. A drawing with plain settings gives the same PDF as before.

**New in files:** `scaling-mode="tile"`, one page on several sheets. An older jas reads it as the plain value.

**Also different, in the Mac app alone:** the printer's marks stand where the browser's do. The colour squares used to lie beyond the page.

**Pinned by:** `test_fixtures/print/sheets.json` in both apps.

## 2026-12-31 — Script, kerning, tracking and the scales of a part of a text are drawn

**Old drawings look different where a piece of a text has a tracking (`letter-spacing`) or a kerning in numbers (`jas:kerning-mode="0.05em"`) of its own**: its letters now stand that much apart, in the place of what the text says of it, and what follows on the line moves with them. Until now both were kept in the file and did nothing, and the letters had the spacing of the whole text. Drawings of other programs that space a `tspan` are drawn as those programs draw them.

**New in files:** a piece can say `jas:script="super"`, `"sub"` or `"none"`, and `horizontal-scale` and `vertical-scale`. The Character panel writes them on a selected part. A superscript made on a part of a text in the Mac app until now is a raise in points and stays one.

**Pinned by:** `test_fixtures/text_pieces/looks.json` and thirteen cases at the end of `test_fixtures/paint/text.json` in both apps, and `test_fixtures/character_apply/panel_presses.json`.

## 2026-12-31 — No Break holds letters together, and a kerning word no longer costs a text its lines

**Old drawings look different where a piece of an area text has `jas:no-break="true"`**: a line no longer ends between two such letters, so the words of the piece go to the next line together. Until now the attribute was kept and did nothing. A piece longer than the line starts a line of its own and stands out of the box.

**Also different, in the browser alone:** a text of several looks whose kerning is one of the words `Auto`, `Optical` or `Metrics` is drawn in its lines, as it is on the Mac. The words add no space.

**Pinned by:** `test_fixtures/text_session/no_break_lines.json` in both apps, and `tracking_and_kerning_are_in_the_layout_and_the_draw` in `jas_dioxus/src/algorithms/text_runs.rs`.

## 2026-12-31 — Instances of hidden shapes and the underline of a text come back from a saved file

**Drawings saved from now on.** Files saved before open and look as they did.

**Before:** an instance of a hidden shape in a compound shape, or of something inside a hidden scaled shape, was hidden too when the file was opened again. A text whose pieces all have a line of their own, or say that they have none, was no longer underlined itself, which is seen when a piece gives up its own.

**Now:** the instance is still seen, and the text stays underlined. A shape inside a scaled shape keeps its own id in the file (`data-jas-child-keeps-id`), and such a text says its line as `jas:text-decoration`, which only jas reads.

**Pinned by** `test_fixtures/svg_save/what_comes_back.json`, which the browser and Windows app's core and the Mac app both open and save again.

## 2026-12-30 — Boolean operations and live shapes keep their curves on the Mac too (Mac app)

**Old drawings look different where they hold a live compound shape** made of circles, rounded rectangles or curves, as they already do in the browser: as soon as such a drawing is opened, the shape is drawn with true curves, and a rounded rectangle in it has its round corners. Nothing is asked and nothing in the file changes. Drawings without live shapes look as they did.

**Affects:** those drawings; all nine operations of the Boolean panel; Expand; Boolean Options; Simplify.

**Before:** a curve became many small corners, a line among the selected shapes was deleted, a gradient was stretched over the new outline, a locked shape took part, and Simplify was not in the menu.

**Now:** the Mac app answers as the browser app does (the entry of the same date about the browser and Windows apps tells how). It says when it left something as it was (*Left As It Was*), and Simplify is an item of the Object menu.

**Not changed:** the Blob Brush, the eraser, and drawings without live shapes.

**Pinned by** `JasSwift/Tests/Algorithms/OutlineBooleanTests.swift` and `JasSwift/Tests/Document/BooleanOpsTests.swift`, twins of the Rust tests, `LivePaintTests.swift` for the canvas, and `test_fixtures/actions/boolean.json`.

## 2026-12-30 — Boolean operations and live shapes keep their curves (browser and Windows apps)

**Old drawings look different where they hold a live compound shape** made of circles, rounded rectangles or curves: as soon as such a drawing is opened, the shape is drawn with true curves instead of small corners, and a rounded rectangle in it has its round corners, which were left out before. That is so on the canvas and in the PDF. Nothing is asked and nothing in the file changes: it holds the parts of the shape and not their outline. Drawings without live shapes look as they did.

**Affects:** those drawings; all nine operations of the Boolean panel; Expand; Boolean Options; Simplify.

**Before:** a curve became many small corners, no further from it than the Precision in Boolean Options. A live compound shape showed them on the canvas, in the PDF and in its stroke, and an operation wrote them into the drawing. A line among the selected shapes was deleted. An option simplified each result by itself.

**Now:** the curves are cut where they cross and stay curves. A live compound shape of round parts is smooth at every size. A shape that an operation does not touch stays the element it was, with its type, its numbers and its id, and what comes out of a shape stands where that shape stood: a text or a shape between two others no longer comes to lie above both. A gradient on a shape that is cut or united keeps its colours at their places on the page, where it used to be stretched over the new outline. Shapes nearer than 0.01 pt touch, and slivers thinner than that are left out. Lines take part: they are cut where the shapes say so and stay lines. A text that an operation cannot use stays as it was, and the app says so (*Left As It Was*). Precision and the two Simplify settings are gone from Boolean Options; a saved layout that still names them opens as before. Simplify is an item of the Object menu. It redraws straight stretches as curves and leaves curves alone.

**Shapes with straight sides** come out with the same outline, but for what is nearer or thinner than 0.01 pt and for the last digit that is written of some numbers. How they are written can differ: a rectangle that comes out whole stays a rectangle and is no longer written as a polygon, the pieces of Divide stand in the order of the shapes they came from, and an operation that changes nothing leaves nothing to undo.

**The other versions:** the Windows version runs the same program and changes with it. The Mac app still makes corners and does not show Simplify in its menu; its Boolean Options have lost the same three settings, and it works with the plain value the precision had.

**Not changed:** the Blob Brush, the eraser, and drawings without live shapes.

**Pinned by** `algorithms/outline_boolean_tests.rs` and `document/boolean_ops_tests.rs` in `jas_dioxus/src/`, `the_live_arm_paints_curves` for the canvas, and the cases of Divide, Trim and Merge in `test_fixtures/actions/boolean.json`.

## 2026-12-30 — A copy keeps showing an original that was joined into a compound shape (every app)

**Affects:** drawings in which an element that has live copies (Make Instance) was joined into a compound shape, by Make Compound Shape or Alt+click on a shape mode.

**Before:** the copies stayed in the drawing and showed nothing, until the compound shape was released.

**Now:** they go on showing the original as it was drawn, with its own paint. They follow it when the compound shape is moved. A copy that is itself part of a compound shape with its original takes part in the result. Deleting such a compound shape asks first, as deleting the original does.

**Not changed:** the compound shape itself, unless a copy of one of its parts is in it. Expand Compound Shape still takes the parts away, and copies of them then show nothing.

**Pinned by** `test_fixtures/algorithms/copy_selection_transform_and_together.json` (`make_compound_cases`), `test_fixtures/expected/dependency_index.json` and `test_fixtures/expected/orphaned_references.json`.

## 2026-12-30 — Hanging Punctuation hangs at both sides of justified text (every app)

**Affects:** area text that is justified and has Hanging Punctuation on; and, with Justify All, a paragraph that ends in blanks.

**Before:** in a stretched line only a quote or bracket at the left hung. A comma or full stop at the right stayed inside the box, and a line that hung at the left stopped short of the right edge by as much. With Justify All, blanks at the very end of a paragraph were stretched as if a word came after them, so its last line stopped short too.

**Now:** what stands between the hanging characters fills the box, and the characters hang outside it at both sides. Blanks at the end of a stretched last line take no room.

**Not changed:** where the lines break, last lines that are not stretched, and text without Hanging Punctuation but for those blanks.

**Pinned by** the `justify_…hang…` and `justify_all_…` cases in `test_fixtures/algorithms/text_layout_paragraph.json`.

## 2026-12-29 — A justified paragraph with an indented first line keeps to its box (every app)

**Affects:** area text that is justified (Justify Left, Center, Right or All) and whose paragraph has a First-Line Indent.

**Before:** in the browser app the first line was stretched to the whole width of the box and then moved in by the indent, so it ran over the right edge by as much. With a hanging first line (an indent below 0) that line stopped short of the right edge in both apps. A paragraph of one indented line with Justify All ran over, or stopped short, in both.

**Now:** the first line begins at its indent and ends at the right edge, as the others do, also where it is the only line, under Justify All.

In the browser app an indented first line has less room now, so a paragraph may break its lines sooner, as it already did in the Mac app.

**Not changed:** the last line under Justify Left, Center and Right, and paragraphs that are not justified.

**Pinned by** the five `justify` cases with a first-line indent in `test_fixtures/algorithms/text_layout_paragraph.json`.

## 2026-12-29 — A panel shows a blank where the selected objects differ (every app)

**Affects:** the Stroke, Character, Properties, Opacity and Gradient panels with several objects selected, or a group; the hex field of Swatch Options in the mode Web Safe RGB; the Leading field over letters of an imported SVG file.

**Before:** a field showed the value of the first object, as if all had it, and the Opacity panel showed its own last value and not the selection's. Web Safe RGB in Swatch Options kept any colour. Letters with a leading of their own in CSS (`font: 14px/20px`) showed the leading as a multiple, 1.43, where the field is in points.

**Now:** a field shows a value only if all the objects share it, and is blank otherwise; each dash and gap goes by itself. Leaving a blank field changes nothing, and a value typed in one goes to every object (a Rotation or a Shear in Properties still adds its difference from the first one's to each). The Opacity panel shows the selection's opacity and blend mode. Web Safe RGB takes a code that is typed, and the colour that OK stores, to the nearest web-safe one. The leading is shown in points: 15.

**Not changed:** how anything is drawn. The Color panel keeps its own rule for several objects. With nothing selected each panel shows what the next object will get.

**Pinned by** `test_fixtures/stroke_apply/panel_display.json`, `test_fixtures/properties/several_elements.json`, `test_fixtures/gradient_stop/menu_rows.json`, `test_fixtures/dialog_actions/panel_menu_actions.json` and the `a_leading_…` cases of `test_fixtures/svg_css/spellings.json`.

## 2026-12-29 — The brushes' "Keep Selected" and the Blob Brush's Fidelity do what they say (every app)

**Affects:** the Paintbrush with "Keep Selected" off, the Blob Brush with it on, and the shape of every new Blob Brush stroke.

**Before:** the Paintbrush selected each new stroke even with the box off, and the Blob Brush never did, on or off. The Blob Brush's Fidelity slider changed nothing: a stroke went from place to place as the hand had, at both ends.

**Now:** with the box on the new stroke is selected (for the Blob Brush also the blob that it grew or joined), and with it off the selection stays what it was. Fidelity smooths the drag before the tip is swept along it, by the same measure as the Paintbrush's slider: at most 0.7 points from the hand at Accurate, 2.2 at the default and 3.2 at Smooth.

**Not changed:** the width of a stroke, a dot, a straight stroke, and blobs drawn before. The eraser still goes exactly where the pointer goes.

**Pinned by** `test_fixtures/gestures/brush_options.json`.

## 2026-12-29 — Tools act where the artwork is seen, and Escape undoes all of a drag (every app)

**Affects:** Rotate, Shear and Scale on artwork inside a group or a layer that is itself scaled or turned; the Blob Brush's eraser on a blob that was moved, scaled or turned by a transform; the Selection, Interior Selection, Partial Selection, Rounded Rectangle, Anchor Point, Pen, Paintbrush, Gradient and type tools.

**Before:** in a scaled or turned group, Rotate, Shear and Scale worked in the group's own frame, so the artwork went elsewhere. The eraser compared a moved blob with the numbers under its transform: it left the blob alone where it was seen, and cut it from a place where nothing was drawn. A click on one of several selected shapes left them all selected. Escape in a drag left the selection that the press had made. Shift did nothing for the Rounded Rectangle. A drag from a smooth point only took its handles away. How near is near (a click on a line, the first anchor of a Pen path, a handle) was counted in points, so it was four times as far on the screen at 400 %.

**Now:** the artwork turns, shears, grows and is erased where it is seen. A click on one of several selected shapes selects that one alone. Escape, or another tool, brings back the selection from before the press. Shift draws a square with the Rounded Rectangle too. A drag of more than 3 pixels from a smooth point pulls new handles. Those distances are pixels of the screen at every zoom, also the Paintbrush's "Within" setting.

**Not changed:** what these tools do at 100 % to artwork in no transformed group, but for the clicks, Escape, Shift and the smooth point above. The sizes of the brush tips, of the eraser and of the Smooth tool are still points of the page.

**Pinned by** `test_fixtures/gestures/transforms_where_the_artwork_is_seen.json`, `selection_click_and_escape.json`, `distances_on_the_screen.json`, `draw_rounded_rect.json` and `anchor_point_press_smooth_collapses.json`, the `in_scaled_group` cases of `test_fixtures/operations/transform_*.json`, and `test_fixtures/algorithms/painted_hit.json`.

## 2026-12-29 — Locked and hidden layers take no new drawing, and hidden rows are left alone (every app)

**Affects:** the drawing tools on a locked or hidden active layer; the Layers panel's commands while a search or a type filter hides selected rows; moves and copies of elements by their ids (a recorded or scripted step).

**Before:** a locked layer took new shapes all the same, and so did a hidden one, where they could not be seen. A new Blob Brush blob always went into the lowest layer, locked or not. Delete Selection, Duplicate, New Group, Collect in New Layer and Flatten Artwork also acted on selected rows that the search had hidden. A move by ids moved locked elements.

**Now:** a press with a drawing tool on a locked or hidden active layer draws nothing. A new blob goes into the active layer, as every other shape. The panel's commands act on the selected rows that are showing. What is locked is not selected, moved or copied by its id.

**Not changed:** a paste is still refused by a locked layer only, and a hidden one takes it. The refusal now has a name in the operations' answer, `LockedTarget`.

**Pinned by** `test_fixtures/gestures/draw_on_a_locked_or_hidden_layer.json`, the cases from `delete_layer_selection_leaves_a_row_that_the_search_hides` to `new_group_takes_the_row_that_is_showing` in `test_fixtures/actions/layer_actions.json`, `test_fixtures/operations/id_primary_move.json` and `paste_locked_layers.json`.

## 2026-12-29 — The notice on opening names copies that lead back to themselves (every app)

**Affects:** an opened SVG with a `<use>` that points at itself, two that point at each other, or a `<use>` of the group that it stands in.

**Before:** the copy was left out, for it has no end, and nothing was said.

**Now:** the notice says that the file has "copies that lead back to themselves", and that they are gone if you save over it.

**Not changed:** the drawing. Such a copy that stands unused in `<defs>` is not named, like all that is unused there.

**Pinned by** the cases from `two_uses_of_each_other_named` to `two_uses_of_one_group_silent` in `test_fixtures/svg_open_notice/unread_parts.json`.

## 2026-12-29 — Duplicate Artboards copies the artwork too (every app)

**Affects:** Duplicate Artboards in the Artboards panel, its menu and its button.

**Before:** the new artboard was empty: the drawing stayed behind.

**Now:** everything that lies wholly on the artboard is copied with it, 20 pt to the right and down like the artboard. A group that is partly on it is copied with those of its members that are.

**Not changed:** the original artboard and its artwork. An Alt-drag with the Artboard tool copied the artwork before, and does as it did.

**Pinned by** the cases `duplicate_artboards_copies_*` and `duplicate_artboards_of_two_that_overlap_*` in `test_fixtures/actions/artboard_actions.json`.

## 2026-12-29 — Trim and Merge leave the shape in front as it is (every app)

**Affects:** Trim and Merge in the Boolean panel.

**Before:** nothing was cut from the shape in front, but it came back as a polygon all the same: a circle or a curve as many short straight sides. A text in front was deleted.

**Now:** it stays the element it was. In Merge this is so unless it is joined with one behind it that has the same fill.

**Not changed:** the shapes behind it are cut as before, and a text or a line behind is still deleted, for it has no area. The cut is still made of short straight sides, so along a curve a hair's breadth may show between the two. With "Apply Simplify After Each Boolean Operation" on (it is off at first), the whole result is simplified, the shape in front too.

**Pinned by** `boolean_trim_leaves_a_circle_in_front_as_it_is` and `boolean_merge_leaves_a_circle_in_front_as_it_is` in `test_fixtures/actions/boolean.json`.

## 2026-12-29 — Expand keeps the hole of a compound shape (every app)

**Affects:** Expand, and Expand Compound Shape in the Boolean panel's menu, on a compound shape with a hole or with parts that lie apart.

**Before:** each outline became a polygon of its own, filled in the same colour, so a frame became a full square.

**Now:** the compound shape becomes one path that looks as it did, as with a plain click on the same button. It keeps the name and the id, so what refers to it still does.

**Not changed:** a compound shape of one outline becomes one polygon, as before.

**Pinned by** `expand_a_square_with_a_hole_is_one_path_with_the_hole` in `test_fixtures/actions/compound_layer_actions.json`.

## 2026-12-26 — A `dx`, `dy`, `rotate` or `textLength` on a `<use>` no longer reaches the text that it copies (every app)

**Affects:** an opened or pasted SVG where a `<use>` of a `<text>` carries one of these, or `lengthAdjust`. SVG gives a `<use>` none of them.

**Before:** the copy took it, and a `dx`, a `dy` or a `rotate` shifted or turned its letters.

**Now:** the letters have the place and the angles that the text itself gives them. A `textLength` stretches no text in the apps, as before.

**Not changed:** `x` and `y` of the `<use>` move the copy as before.

**Pinned by** the six `r914_` pairs of `test_fixtures/svg_css/spellings.json`.

## 2026-12-26 — A copy that a file keeps has a box for its clip and its mask (every app)

The `<g>` that the apps write for a copy, a concept or a recorded drawing, with a clip or a mask in `objectBoundingBox` units.

**Before:** it had no box, so the clip was empty and the copy was not drawn. A plain group round it took its box from its other shapes alone.

**Now:** its box is that of what the `<g>` holds in the file, as for any group.

**Not changed:** a `<g>` that holds nothing has no box.

**Pinned by** the cases with `kept_live` in their name in `test_fixtures/svg_clips/clip_paths.json` and `test_fixtures/svg_masks/masks_open.json`.

## 2026-12-26 — The notice on opening names motion paths, extra text features and CSS box styles (every app)

**Affects:** an opened SVG whose style uses what this app does not draw: `offset-path`; text features such as `font-feature-settings` or `text-shadow`; an `outline`, a `background` of the drawing, or `shape-rendering="crispEdges"`. Also one with `overflow-x`, `overflow-inline`, `overflow: revert`, `font-variant-caps: small-caps` or `white-space-collapse` in a style, or with a `clip-path` or `mask` whose bracket is not closed (`url(#c`).

**Before:** nothing was said of the first ones, and the others were passed over.

**Now:** the notice names the first ones, as "motion paths", "extra text features" and "CSS box styles". It also names a `clip-path` with a basic shape, a `-webkit-mask`, a CSS animation and `-webkit-writing-mode`, by the names that it had for their like. The others are read and drawn.

**Not changed:** the drawing itself, where the notice alone is new. A value that changes nothing, like `border: 0`, a transparent `outline` or the initial words that Inkscape writes, is not named.

**Pinned by** the cases from `overflow_revert_on_group_inherited_by_nested_svg_is_visible` to `white_space_collapse_preserve_css` of `test_fixtures/svg_css/text_decoration_hoist.json`, and the cases from `clip_path_basic_shape_named` to `outline_on_ellipse_with_one_radius_named` of `test_fixtures/svg_open_notice/unread_parts.json`.

## 2026-12-26 — Blanks, turned letters and hidden pieces of an opened text, and dash lists that repeat (every app)

**Affects:** an opened or pasted SVG where a `<text>` takes `white-space` from a style rule, or has `white-space: break-spaces`; where a list in `rotate` runs over several pieces of a text; where a piece of a text has `opacity="0"`, or a piece with a `dx` comes after an empty `<tspan>`; where a dash list has more than six numbers and repeats itself after six or fewer; and where a rule with `:has(+ …)` stands in a nested or an `@scope` rule.

**Before:** the blanks of such a text fell together. The letters after the first piece did not take their own angle. The piece with `opacity="0"` was drawn, and the `dx` was lost. A dash list was cut after its sixth number. Such a rule was not applied.

**Now:** each is read as a browser reads it.

**Not changed:** a dash list of more than six numbers that does not repeat after six or fewer is still cut after the sixth. The notice on opening names "long dash patterns" now where that happens.

**Pinned by** the cases from `has_leading_comb_in_nested_amp_rule` to `tspan_dash_list_8_repeating_period_4_kept` of `test_fixtures/svg_css/text_decoration_hoist.json`, and the `long_dash_` cases of `test_fixtures/svg_open_notice/unread_parts.json`.

## 2026-12-26 — A plain text pasted into a moved or scaled layer stands where it should (every app)

**Affects:** Paste and Paste in Place of plain text while the layer that takes it has a transform of its own (a layer that was moved, scaled or turned, or that came so from an opened file).

**Before:** the text was placed in the layer's own measure: it stood off its place on the page, and as large or as turned as the layer.

**Now:** it stands on the page where it stands in a layer without a transform, upright and at its own size.

**Not changed:** a layer whose transform flattens everything to a line or a point has no answer; there the text is placed as before.

**Pinned by** `test_fixtures/algorithms/row901_paste_and_insert.json`, in the three languages.

## 2026-12-26 — A line whose paint the file does not hold is no longer drawn in black (every app)

**Affects:** an opened or pasted SVG where a shape's `stroke` is a link that names nothing in the file (`url(#gone)`, alone or with `none` or `transparent` after it), or names something that is no paint; and a `fill` or a `stroke` that is a link into another file with a colour after it (`url(other.svg#g) #08f`).

**Before:** the line was black, where a browser draws none. The colour after a link into another file was lost, and the shape had no paint.

**Now:** such a line is not there, and the colour after the link is painted.

**Not changed:** a colour after a link to nothing (`url(#gone) #08f`) paints as before. A line with a pattern, which this app does not read, stays in black, and the notice on opening names the pattern. A file that this app saved with the black line keeps it.

**Pinned by** the five `r900_` pairs of `test_fixtures/svg_css/spellings.json`, each judged in Chrome.

## 2026-12-26 — `mask` on a child of `<clipPath>` is ignored (every app)

**Affects:** an opened or pasted SVG whose `<clipPath>` contains a shape or `<use>` that carries a `mask` attribute or CSS `mask` property.

**Before:** a `mask` on a child of `<clipPath>` was resolved and applied to the clipping geometry.

**Now:** per CSS Masking 1, `mask` on descendants of `<clipPath>` is ignored (raw geometry alone defines the clip), while `clip-path` on a `<clipPath>` child and outer masks containing clipped children remain applied.

**Pinned by** `o343_clip_child_mask_attr_ignored` through `o343_mask_with_clipped_child_keeps_outer_mask`, and `o350_clip_inside_shape_child_mask_ignored`, in `test_fixtures/svg_css/spellings.json`.

## 2026-12-26 — A negative `width` or `height` of a nested `<svg>`, or of a `<use>` of a `<symbol>` or an `<svg>`, counts as not given (every app)

**Affects:** an opened or pasted SVG whose nested `<svg>` carries a negative `width` or `height` attribute, or whose `<use>` of a `<symbol>` or of an `<svg>` carries one that is negative or can not be read.

**Before:** negative `width` or `height` produced a negative viewport scale (flipping the inner drawing upside-down or mirrored), and in the Python reference `calc()` evaluating negative did not clamp to `0`. A `<use>` wrote its negative or unreadable size over the size of the `<svg>` that it copies.

**Now:** per SVG 2, a literal negative `width` or `height`, and on a `<use>` one that can not be read, is treated as not given: a nested `<svg>` takes `100%` of the parent viewport, and a `<use>` leaves the `<symbol>` or the `<svg>` that it copies the size that it names itself, or `100%` where it names none. `0` (and `calc()` clamped to `0`) continues to disable rendering.

**Pinned by** `svg_negative_width_counts_as_not_given_visible` through `svg_calc_negative_width_clamps_to_zero`, for a symbol with a size of its own `symbol_use_negative_width_keeps_symbol_width` and `symbol_use_negative_height_keeps_symbol_height`, and for an `<svg>` `svg_use_negative_width_keeps_svg_width` and `svg_use_unreadable_height_keeps_svg_height`, in `test_fixtures/svg_css/nested_drawing.json`.

## 2026-12-26 — Masks, clips, and gradients inside `<defs><g>` survive `<use>` expansion (every app)

**Affects:** an opened or pasted SVG that holds a `<mask>`, `<clipPath>`, or gradient inside a `<g>` (or nested `<g>`) in `<defs>` whenever the file also contains any `<use>` or `<textPath>`.

**Before:** expanding `<use>` or `<textPath>` pruned non-master containers in `<defs>` whole, dropping any mask, clip path, or gradient nested inside them (so masked/clipped shapes lost their clip/mask and gradient-filled shapes lost their fill).

**Now:** servers inside dropped `<defs>` containers are preserved (along with enclosing `<g>`/`<a>` shells without `id` so inherited presentation attributes stay intact), while shapes inside those containers remain undrawn and out of the symbol store.

**Pinned by** `o343_defs_g_mask_with_use` through `o343_defs_g_named_master_opened_keeps_server` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-26 — A pasted shape whose mask holds a live copy stays visible (every app)

**Affects:** a shape, or a group with such a shape in it, whose mask holds a live copy of a symbol, copied from one document and pasted into another.

**Before:** the symbol did not come along, so the mask was empty and the pasted shape was invisible, and nothing was said. Where the other document had a symbol of the same name, the mask took that one.

**Now:** the symbol comes with the shape, as it does for a live copy that stands on the canvas, and it gets a new name where the name is taken.

**Not changed:** a paste into the same document, and a shape with no live copy in it, which still brings no symbol.

**Pinned by** the paste cases of `mask_normalize_and_ids.json`.

## 2026-12-26 — Stroke-first text keeps its lines, `bolder` and `lighter` are settled, and two more losses are named (every app)

**Affects:** an opened or pasted SVG whose `<text>` or `<tspan>` says `paint-order="stroke"` and has a text decoration, or says it in every `<tspan>` that is seen; one with a relative `font-weight`; one with a `text-decoration-style` or `text-decoration-thickness`.

**Before:** the underline or overline of such a text lost its stroke, and a `paint-order` that only the spans say was not read where their fills differ. `bolder` and `lighter` were kept as words, though a span's parent is gone after opening. A wavy, double, dotted, dashed or thick text line, and a paint order that covers a part of a text, came in changed without a word.

**Now:** the stroke of the line is drawn, and a paint order that all the seen letters share is the text's own. `bolder` and `lighter` become the number that they mean beside their parent's weight, as in Chrome. The notice after opening names "text paint order" and "text line styles" where these are not kept.

**Not kept, and named:** a paint order on a part of a text, a `line-through` on a stroke-first text with fill and stroke, and every line style or thickness but the plain one.

**Pinned by** the `paint_order_` and `font_weight_` cases of `test_fixtures/svg_css/text_decoration_hoist.json`, and the `paint_order_` and `text_line_style_` cases of `test_fixtures/svg_open_notice/unread_parts.json`.

## 2026-12-26 — A text's `dominant-baseline` holds on every line that names its own `y` (every app)

**Affects:** an opened or pasted SVG whose `<text>` has a `dominant-baseline` that shifts the letters (`middle`, `hanging`, `central` and the like), and in it a later `<tspan>` with a `y` of its own, on a new line or on the same one.

**Before:** the shift reached the first letters alone. Each later piece with its own `y` stood as if the text had no `dominant-baseline`, too high or too low by up to one letter's height.

**Now:** every `y` in the text is a `y` of that baseline, matching Chrome; the same lines written with `dy` were right before and are as they were.

**Not changed:** a text with no `dominant-baseline`, or with `auto` or `alphabetic`, opens and saves identically.

**Pinned by** six `y`, `dy` and `y` with `dy` cases of `text_baselines_add.json`.

## 2026-12-26 — A paste lands where its copy stood, in a layer that is moved or scaled too (every app)

**Affects:** Copy, Cut and Paste of a shape in a turned, moved or scaled group, and a paste into a layer that has a transform of its own (many programs write one on every layer).

**Before:** the shape left its group's transform behind and landed elsewhere.

**Now:** what is copied is what stands on the page, and a paste takes out what the layer it lands in wears, so Paste in Place lands on the original. The offset of a plain Paste is measured on the page, not in the layer.

**Not changed:** a paste into a layer without a transform of a shape that no group moves.

**Pinned by** the `paste_into_` cases of `test_fixtures/algorithms/reparent_compose_transform.json`.

## 2026-12-25 — A `<symbol>` is cut by the values its `<use>` gives it (every app)

**Affects:** an opened or pasted SVG with a `<use>` of a `<symbol>` whose `overflow` holds a variable or is settled by a CSS rule that sees the `<use>`, and one whose child says `x: inherit` or `y: inherit`.

**Before:** the symbol was cut, or left uncut, by the value it had before it was used. A child that inherits its place took `0` where the symbol says `x` or `y`.

**Now:** the symbol gets its box after the values of its use are settled, and it hands its `x` and `y` down to such a child, matching Chrome.

**Not changed:** a symbol whose `overflow` is a plain value that no CSS rule seeing the `<use>` changes, and whose children do not inherit their place, opens and saves identically.

**Pinned by** the fifteen `symbol_var_overflow_`, `symbol_defs_important_` and `symbol_place_` cases of `nested_drawing.json`.

## 2026-12-25 — `alignment-baseline` on text spans shifts each span to its chosen baseline (every app)

**Affects:** an opened or pasted SVG whose `<text>`, `<tspan>`, `<textPath>`, or inline `<a>` sets `alignment-baseline` (as an attribute or in CSS), including beside `dominant-baseline`, `baseline-shift`, or `dy`.

**Before:** `alignment-baseline` was silently dropped on import, leaving shifted spans on the parent's baseline instead of the requested one.

**Now:** `alignment-baseline` is settled to the matching per-span vertical baseline shift (non-inherited unless `inherit` is specified, and overriding `dominant-baseline` when an explicit baseline keyword is given), matching Chrome. By how much each word moves the letters is in `TSPAN.md`, *What another program's letters become*.

What a `<use>` says and does not hand down (`alignment-baseline`, `baseline-shift`, `overflow` and the like) no longer reaches the one shape inside it, unless that shape says `inherit`: a text used with a `baseline-shift` on its `<use>` stays on its line.

**Not changed:** all other text without `alignment-baseline` opens and saves identically.

**Pinned by** `alignment_baseline_tspan_keywords`, `alignment_baseline_non_inherited_and_explicit_inherit`, `alignment_baseline_with_dominant_baseline_and_baseline_shift`, `alignment_baseline_css_and_invalid_fallback`, `alignment_baseline_textpath_and_inner_tspan`, `alignment_baseline_use_and_symbol_fold_non_inherited`, `alignment_baseline_link_around_textpath_and_sibling_text` and `alignment_baseline_on_ours_text_and_textpath` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — Default `<mask>` regions, negative mask sizes, and `<use>` objectBoundingBox bounds (every app)

Imported SVG `<mask>` elements that omit `x`, `y`, `width`, and `height` now crop to the standard `-10%`, `-10%`, `120%`, `120%` region, and masks with zero or negative width or height now hide the masked artwork instead of leaving it uncropped. Live `<use>` references now resolve their target's bounding box when clipped or masked in `objectBoundingBox` units, rather than collapsing to an empty box.

**Pinned by** `mask_default_region_crops_at_minus10_120_obb`, `mask_default_region_on_live_copy_reference`, `mask_negative_width_crops_to_empty` and `mask_negative_height_usu_crops_to_empty` in `test_fixtures/svg_masks/masks_open.json` (a size of zero has no case of its own), and `clip_obb_live_copy_reference` and `clip_obb_live_copy_with_target_and_instance_transform` in `test_fixtures/svg_clips/clip_paths.json`.

## 2026-12-25 — Chained `<clipPath>` and `<mask>` crop regions wrap transformed or masked subtrees outside (every app)

**Affects:** an opened or pasted SVG whose `<clipPath>` chains another `clip-path` over a transformed or already-clipped subtree, or whose `<mask>` applies an explicit `x`/`y`/`width`/`height` crop region over `maskContentUnits="objectBoundingBox"` or a transformed child.

**Before:** the outer clip or crop region was attached directly onto the mask subtree, evaluating it inside the subtree's transform (doubly transforming the crop/clip) or overwriting a child's own `clip-path`.

**Now:** an outer clip or mask crop wraps any transformed or already-masked subtree in a plain outer group so it applies in the surrounding coordinate space while preserving inner clips and transforms.

**Not changed:** unchained `<clipPath>` elements and `<mask>` regions without transforms or inner clips open identically.

**Pinned by** `clip_chain_child_own_clip_preserved` through `clip_chain_child_transform_and_clip_outside` in `test_fixtures/svg_clips/clip_paths.json` and `mask_obb_content_with_crop_wraps_outside` through `mask_usu_crop_over_transformed_elem` in `test_fixtures/svg_masks/masks_open.json`.

## 2026-12-25 — `objectBoundingBox` clips, masks, and gradients ignore stroke width on groups, paths, lines, and `<use>` (every app)

**Affects:** an opened or pasted SVG using `clipPathUnits="objectBoundingBox"`, `maskContentUnits="objectBoundingBox"`, `maskUnits="objectBoundingBox"`, or `gradientUnits="objectBoundingBox"` on a stroked `<g>`, `<path>`, `<line>`, or `<use>`.

**Before:** the bounding box used to map `objectBoundingBox` coordinates fell through to stroke-inflated bounds on groups, paths, lines, and `<use>` instances, shifting and expanding clips, masks, and gradients by half the stroke width (and letting empty or `display="none"` child elements expand a group's box).

**Now:** `objectBoundingBox` clips, masks, mask crop regions, and linear/radial gradients use the unstroked geometric bounding box (ignoring empty child groups and `display="none"` children), matching Chrome across every port while preserving painter gradient layout.

**Not changed:** `userSpaceOnUse` clips, masks, and gradients, and unstroked shapes open identically.

**Pinned by** `clip_obb_stroked_group` through `clip_obb_group_with_transformed_elem` in `test_fixtures/svg_clips/clip_paths.json`, `mask_obb_content_units_stroked_path` through `mask_obb_content_units_transformed_elem` in `test_fixtures/svg_masks/masks_open.json`, and `i191_linear_grad_obb_stroked_path_fill` through `i191_linear_grad_obb_use_inheriting_stroked_path` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — `fill-rule="evenodd"` on polygons and polylines is kept when opening and saving SVG (every app)

**Affects:** an opened or pasted SVG in which a `<polygon>` or `<polyline>` uses `fill-rule="evenodd"` directly, through CSS, inherited from an ancestor, or via `<use>`.

**Before:** `fill-rule="evenodd"` on `<polygon>` and `<polyline>` was ignored, so self-intersecting stars and similar shapes filled solid under the nonzero rule instead of leaving even-odd holes.

**Now:** even-odd polygons and polylines are imported as even-odd paths (closed for polygons, open for polylines so strokes stay open) and saved with `fill-rule="evenodd"`, matching Chrome.

**Not changed:** polygons and polylines with `fill-rule="nonzero"` or no `fill-rule`, and `clip-rule` precedence inside `<clipPath>`.

**Pinned by** the six `item190_` cases of `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — A `<use>` of a shape inside an empty-id wrapper in `<defs>` now draws when opened (every app)

Opening an SVG whose `<defs>` holds a wrapper with an empty `id=""` around a referenced child previously dropped the wrapper and left the `<use>` blank. Every app now treats empty-id `<defs>` children as unnamed, expanding the referenced child so it renders as in Chrome, and ignores unnamed `<defs>` children consistently.

**Pinned by** the three `r759_` cases of `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — A text from another program with an unusual `text-transform` keeps its place when opened (every app)

**Affects:** an opened or pasted SVG whose `<text>` or `<tspan>` says `text-transform` in its `style` with a value that this app never writes (`initial`, `inherit`, `unset`, capitals, `!important`, an unknown word), and text copied between the apps as an SVG fragment.

**Before:** such a text was taken for one that this app had saved, so two spaces in a row stayed two and the letters after them stood too far right. A copied fragment carried `text-transform` as a bare attribute, which browsers ignore.

**Now:** it is read like any other program's text, and its spaces fold as in Chrome. A copied fragment says `style="text-transform: …;"`; the old form is still read.

**Not changed:** a drawing saved by this app keeps every space.

**Pinned by** `text_transform_css_wide_keyword_on_text_stays_foreign_folding_spaces`, `text_transform_inherit_and_unset_on_text_stay_foreign_folding_spaces`, `text_transform_important_on_text_stays_foreign_folding_spaces` and `text_transform_css_wide_keyword_and_important_on_tspan_stay_foreign_folding_spaces` in `test_fixtures/svg_save/default_attrs_idempotence.json`, and `test_svg_fragment_text_transform_style_round_trip` in `jas/geometry/tspan_test.py`.

## 2026-12-25 — SVG import, text styling, blending isolation, and shear consistency (every app)

Imported SVGs now preserve nested `<svg>` viewports and clipping, `isolation: isolate` and missing-target clip/mask groups, CSS `calc()` numbers and valid rules before invalid declarations, multi-line `dy` and mixed-size baseline layouts, `transparent` spans, CSS transforms on multi-line text, an underline's own colour (it no longer takes the colour of the letters inside it), masks that work by alpha (`mask-type: alpha`, `mask-mode: alpha`), and dash patterns at doubled endpoints or longer than a closed curve. Saved drawings now emit standard CSS `text-transform: uppercase` for All Caps so other SVG viewers match the canvas, and preserve imported overlines, lowercase text, and baseline shifts (with upward superscripts on Mac) when editing text styles. A typed positive shear angle now slides what is above the reference to the right, or what is right of it up, in the Shear dialog and in the Properties panel, and a rotation typed in the Properties panel turns counter-clockwise, as in Rotate Options. The opening notice reports unsupported masks, word spacing, and per-glyph positions.

## 2026-12-25 — Saved masks on scaled shapes and live copies match the canvas picture (every app)

**Affects:** a saved SVG containing a masked shape scaled with Scale Strokes on, or an inverted or Clip-off mask on a live copy, a group or layer holding a live copy, or a scaled shape.

**Before:** saving a Scale Strokes on wrapper placed its mask inside the scale matrix without compensating (`M^-1` for linked, `(W·M)^-1·U` for unlinked) and projected Clip-off reveal holes through `W·M` instead of `W`, shifting the mask relative to the canvas picture; inverted and Clip-off masks on live copies measured `0x0` bounds and clipped off the copy in other viewers.

**Now:** saved masks compensate for the wrapper's scale matrix, project Clip-off reveal holes from `W`, and measure the resolved drawn bounds of live copies and scaled wrappers so other SVG viewers match the canvas picture.

**Not changed:** masks on unscaled plain shapes save byte for byte as before.

**Pinned by** `svg_mask_cases` in `test_fixtures/algorithms/scaled_shape_mask.json`.

## 2026-12-25 — Live copies follow their original after a scale, including saved drawings (every app)

**Affects:** any live copy (`<use>`) targeting a shape or symbol master that was scaled with the Scale tool or dialog (with Scale Strokes on or off), including previously saved files where the target's `id` sat on the child inside `<g data-jas-live="transformed">`.

**Before:** scaling an original wrapped it while leaving its `id` on the inner child, so live copies stopped drawing and delete-orphan warnings went silent.

**Now:** the scaled wrapper carries the original's `id` (returning it on Release Transform), opening an older saved file hoists the child's `id` onto the wrapper, and live copies draw and save the scaled shape in every app and external SVG viewer.

**Pinned by** `test_fixtures/algorithms/scaled_original_live_copy.json`.

## 2026-12-25 — The opacity of a whole drawing, an escaped word in a style, and a transparent word of a text are read (every app)

**Affects:** an opened or pasted SVG with `opacity` on its root `<svg>`; one whose style has an escape inside a word, as `fill: \72 ed`; one that writes `opacity: 50/**/%`; and a text with `fill="transparent"` or `stroke="transparent"` on a part of it.

**Before:** the root's `opacity` was not read. A value with an escape was dropped. `50/**/%` was read as 50%. A transparent part of a text took the colour of the text round it.

**Now:** each is as in Chrome. The root's opacity is on the drawing's one layer, or on a layer round them all when it has several. `\72 ed` is `red` and `#\66 00` is `#f00`; `50/**/%` is no value. A transparent part of a text paints nothing.

**Not changed:** `opacity` on a `<tspan>` is still not read, but for 0, which hides the letters; the notice on opening names it as "blending" (`TSPAN.md`, *What another program's letters become*).

**Pinned by** the ten cases `r874_...` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — Words on a path begin where their own `x` says, past a blank before them (every app)

**Affects:** an opened or pasted SVG with a `<textPath>` whose first span is a blank with an `x` and whose words have another `x`; and a saved text that holds a line end it was told to keep.

**Before:** the words began at the blank's `x`. A saved text with a kept line end did not say `xml:space="preserve"`, so another program folded the line end away.

**Now:** the words begin at their own `x`, as in Chrome, and such a text says `xml:space="preserve"`.

**Not changed:** a text on a path whose first span holds a letter.

**Pinned by** `r884_textpath_leading_blank_before_placed_x` in `test_fixtures/svg_css/spellings.json` and `kept_line_end_keeps_xml_space_preserve` in `test_fixtures/svg_save/default_attrs_idempotence.json`.

## 2026-12-25 — A quote inside a text's own setting no longer spoils the saved drawing (every app)

**Affects:** a saved drawing in which a text's weight, style, decoration, letter case, baseline, line height, letter spacing, rotation or scale, or a layer's colour, holds a `"`, a `&` or a `<`.

**Before:** the web, Windows and Mac apps wrote it as it stood, and the saved drawing did not open again.

**Now:** it is written escaped, as the reference did.

**Not changed:** a drawing without such a character is saved byte for byte as before.

**Pinned by** `attribute_cases` in `test_fixtures/svg_save/characters.json`.

## 2026-12-25 — CSS `font` shorthand cascades in rule order and the `font` attribute is ignored (every app)

**Affects:** an opened or pasted SVG that sets the CSS `font` shorthand beside `font-size` or other font longhands, uses `calc(...)` or `var(...)` inside `font`, or carries an XML `font="..."` attribute.

**Before:** `font` was expanded after the CSS cascade and never overrode an earlier `font-size` declaration or attribute, `font: calc(...)` split on spaces inside parentheses, and an XML `font="..."` attribute was applied as if it were CSS.

**Now:** CSS `font` shorthands expand into their longhands during the cascade so source order, specificity, `!important`, `@layer`/`revert-layer`, `var(...)`, and `calc(...)` match Chrome, and XML `font="..."` attributes are ignored.

**Not changed:** valid CSS `font` shorthands without conflicting earlier declarations keep the same size, face, weight, style, and line height.

**Pinned by** `r875_font_sheet_over_attr_rect` through `r875_font_resets_omitted_longhands` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — Non-ASCII XML element prefixes open cleanly on the Mac (Mac app)

**Affects:** an opened or pasted SVG on the Mac that uses a non-ASCII XML namespace prefix on an element (such as `<é:rect/>`, `<日本:g/>`, or `<b🎨:c/>`).

**Before:** Foundation's `XMLDocument` sliced element local names by the prefix's UTF-8 byte length instead of UTF-16 code units, which read `<é:rect/>` as `ect`, refused `<日本:g/>`, and stopped the app, with every open drawing, on `<b🎨:c/>`.

**Now:** non-ASCII element prefixes are aliased to collision-free ASCII prefixes before Foundation parses the file so element names and namespace URIs match the web app and reference, and namespace mending runs in linear time on deep nesting.

**Not changed:** ASCII-prefixed SVGs and drawings without non-ASCII element prefixes open identically.

**Pinned by** `non_ascii_prefix_accent_rect_svg_ns`, `non_ascii_prefix_cjk_group_svg_ns`, and `non_ascii_prefix_foreign_cjk_and_accent` in `test_fixtures/svg_open_notice/broken_xml.json` and `svgNonAsciiElementPrefixesAndLinearMend` in `JasSwift/Tests/Geometry/SvgTests.swift`.

## 2026-12-25 — Attributes with undeclared XML prefixes no longer match unprefixed CSS selectors (web/Windows)

In Rust's SVG CSS matcher, attributes carrying an undeclared prefix (such as `x-bind:class` or `v-bind:id` left in drawings copied from web templates) now stay in a distinct synthetic namespace rather than collapsing into the null namespace. They no longer trigger `.class`, `#id`, or `[class=...]` rules or overwrite a real `class` or `id` attribute.

## 2026-12-25 — XLink `href` follows its XML namespace URI rather than a literal `xlink:` prefix

SVG `<use>`, gradient, and `<textPath>` links declared under any prefix bound to `http://www.w3.org/1999/xlink` (such as `ns1:href` written by XML serializers) now resolve their targets in Rust and on the Mac, matching Chrome and the reference. Conversely, `xlink:href` bound to a different namespace URI no longer resolves a target in any port.

## 2026-12-25 — A `<clipPath>` cuts only with shapes, text, and `<use>` pointing straight at them (every app)

**Affects:** an opened or pasted SVG whose `<clipPath>` holds a `<g>`, `<a>`, `<switch>`, `<svg>`, or a `<use>` pointing to another `<use>`, a `<g>`, or a `<symbol>`.

**Before:** the shapes inside those containers or indirect `<use>` targets were kept as part of the clip, so the clipped artwork stayed visible where the SVG standard and Chrome cut it away.

**Now:** only direct shapes, `<text>`, and `<use>` elements pointing directly to a shape or `<text>` contribute to the clip; invalid containers and indirect `<use>` targets are ignored, leaving an empty clip when no valid shape remains.

**Not changed:** valid shapes, `<text>`, and direct `<use>` targets beside an ignored element still clip normally, and drawings already saved keep their masks as read then.

**Pinned by** `clip_use_of_use_ignored` through `clip_text_rot_opacity_stripped` in `test_fixtures/svg_clips/clip_paths.json` and `r881_clip_use_target_and_containers` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — What is typed in Document Setup, Print and the toolbar's colour picker is kept (Mac)

**Affects:** the Mac app with a drawing open: File > Document Setup, File > Print, and the colour picker that a double click on the toolbar's fill or stroke square opens.

**Before:** a typed value went back when the box was left (a 7 in Bleed Top became 0 again, a 3 in Copies became 1, and the Range menu beside it went empty), and OK changed nothing.

**Now:** the value stays, and OK, Done in Print, writes it into the drawing.

**Not changed:** saved drawings. With no drawing open, OK now closes the dialog; there is nothing for it to write to.

**Pinned by** `documentSetupOpenedFromHostKeepsTypedBleedTopAndCommitsOnOk`, `printDialogOpenedFromHostKeepsTypedCopiesAndRangeMenu` and `toolbarColorPickerOpensInStoreKeepsTypedHexAndAppliesOnOk` (Swift).

## 2026-12-25 — A `clip-rule` that stands above a `<clipPath>` is read (every app)

**Affects:** an opened or pasted SVG that says `clip-rule` on its root, or on a `<g>` or `<defs>` around the `<clipPath>`, as an attribute, in a `style` or by a stylesheet.

**Before:** the rule was read from the `<clipPath>` and its shape alone, so an even-odd clip was cut without its holes.

**Now:** the shape takes the rule that stands nearest above it; `initial` is nonzero, and a word that is no rule counts as not said. `fill-rule` still says nothing about a clip.

**Not changed:** a drawing that this app has already saved holds its clip as a mask, as it was read then; open the original file again to have the holes.

**Pinned by** the fifteen new cases of `test_fixtures/svg_clips/clip_paths.json` (`clip_evenodd_from_root` and after) and three pairs of `test_fixtures/svg_css/spellings.json` (`r880_...`).

## 2026-12-25 — A soft return pasted or typed into a text begins a new line (every app)

**Affects:** a text pasted from a word processor or another program that holds a soft return, a page break, or a line end other than a plain line feed.

**Before:** the character stayed in the text and broke no line, so two lines stood as one, and the saved file lost it.

**Now:** each is a line feed: pasted as a new text, pasted into a text being typed, on a path too, with or without its formatting.

**Not changed:** a text that is already in a drawing keeps the characters it has.

**Pinned by** `paste_clipboard_soft_returns_become_line_feeds` in `test_fixtures/operations/paste_clipboard_text.json`.

## 2026-12-25 — `<use>` inside `<clipPath>` clips by shape geometry alone (every app)

- **What changed:** A `<use>` inside a `<clipPath>` that names an element of the file is always opened as the shape it names, never left as a live copy, so the target's `stroke`, `opacity`, `fill-opacity`, and `fill="none"` no longer leak through the saved clip mask, and `clip-rule` applies to the clipped shape. In Rust, `normalize_clip_element` also gives unresolved `<use>` elements inside `<clipPath>` the same white opaque fill and `stroke: None` as Python and Swift.
- **What it replaced:** Previously, a `<use>` inside `<clipPath>` targeting a shape with explicit fill and stroke stayed a live reference, letting the target's stroke width and opacity show through the clip mask (and in Rust, leaving unresolved `<use>` elements in `<clipPath>` with no fill).
- **Pinned by:** `r868_clip_use_shapes` in `test_fixtures/svg_css/spellings.json` (`test_svg_spellings_corpus` / `svg_spellings_corpus` / `svgSpellingsCorpus`) `clip_empty_use_is_white_fill_only` / `clip_missing_use_is_white_fill_only` in `test_fixtures/svg_clips/clip_paths.json` (`test_svg_clip_paths_corpus` / `svg_clip_paths_corpus` / `svgClipPathsCorpus`), and two pairs of `test_fixtures/svg_symbols/live_uses.json` whose names end in `_and_the_use_is_opened`.

## 2026-12-25 — `direction="rtl"` edge spaces and placed blank `<tspan>` followed by unplaced letters in imported `<text>` (every app)

**Affects:** imported foreign SVG `<text>` elements with `direction="rtl"` that carry a trailing space before a new placed `<tspan>` or a leading space after one, and foreign `<text>` elements where a whitespace-only `<tspan x="..." y="..."> </tspan>` is followed by unplaced text (`AB<tspan x="70" y="40"> </tspan>CD`).

**Before:** settling dropped `direction="rtl"` and stripped trailing spaces on RTL lines while leaving leading spaces on the left (wrong side under RTL base direction), and wiped the space inside a placed blank `<tspan>` so following unplaced letters shifted one space too far left (or jumped to the blank span's coordinates even after the space collapsed away).

**Now:** Python (`jas/geometry/svg.py`), Rust (`jas_dioxus/src/geometry/svg/foreign.rs`), and Swift (`JasSwift/Sources/Geometry/SvgForeign.swift`) swap edge spaces on settled RTL lines (ignoring empty edge spans) so logical trailing spaces stand on the left and logical leading spaces stand on the right under the mapped visual anchor, let a placed blank run consume its own `x`/`y` chunk (including behind or inside `<textPath>`, dropping all-blank lines, nested vanished spans, and trailing `y`-placed blank runs while preserving the leading space when unplaced letters follow), and preserve `text-anchor` on a placed line following `<textPath>` past intervening whitespace, matching Chrome 159 across these surfaces.

The side goes by the direction of the `<text>` itself: `direction` on a `<tspan>` moves that line's anchor alone. Words right behind a `<textPath>` go on with its line, so the space before them stays where it is written; and a last blank with an `x` of its own is no part of the line on the path.

A space behind a space that is kept (`xml:space="preserve"`) stays, where it was dropped; a line of blanks alone leaves no empty text behind; and a `dx` on a span that holds a blank alone is kept.

**Pinned by:** `r867_rtl_spaces_between_places`, `r867_blank_span_with_place_then_letters`, `r867_textpath_and_edge_blanks`, `r867_the_texts_direction_and_a_path_line`, `r867_kept_spaces_and_lines_of_blanks` and `r867_words_beside_a_path_and_their_blanks` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-25 — A marquee and a lasso pass over a hidden or locked shape inside a transformed wrapper (web, Mac and Windows)

**Affects:** drawings with a shape or a group whose scale is kept beside it, as a file of ours may hold, and groups inside groups.

**Before:** a marquee over a hidden or locked shape inside such a wrapper selected the wrapper. A marquee over the empty gap between the members of a group inside a group selected the outer group.

**Now:** one rule at every depth: a group or a wrapper is selected when a free, visible shape inside it is touched, and it is selected alone.

**Not changed:** a click on such a wrapper still selects it.

**Pinned by** `test_fixtures/operations/marquee_transformed_hidden_locked.json`.

## 2026-12-25 — Pasting a damaged SVG drawing says so (web and Mac)

**Affects:** Paste, Paste in Place and Paste, Preserving Layers when the clipboard holds a text that begins as an SVG drawing and is not well-formed (cut short, for example).

**Before:** nothing was pasted and nothing was said.

**Now:** a notice says that the clipboard is not a complete SVG drawing and that nothing was pasted. The title of this notice and of the one that File > Open shows is now "The Drawing Could Not Be Read"; it was "The File Was Not Opened". A text that only looks like a drawing, one cut at `<svg` for example, is pasted as a text in every app.

**Pinned by** `paste_refused_notice` in `test_fixtures/svg_open_notice/broken_xml.json`.

## 2026-12-25 — Font-relative root `<svg>` `width`/`height` (`em`, `rem`, `ex`, `ch`, `calc()`) scale the `viewBox` and page sheet (every app)

**Affects:** imported SVG drawings whose root `<svg>` declares `width` and/or `height` in font-relative units (`em`, `rem`, `ex`, `ch`, `rex`, `rch`, `ic`, `ric`) or `calc()` expressions combining them, with or without an explicit root `font-size` (by presentation attribute, inline `style`, `<style>` rule, or `font` shorthand) and with or without a `viewBox`.

**Before:** `_root_user_unit_pt` / `root_user_unit_pt` / `rootUserUnitPt` and `root_sheet` / `rootSheet` only resolved absolute length units on the root `<svg>`, so `<svg width="20em" height="10em" viewBox="0 0 200 100">` fell back to the `viewBox` size (`200×100`) instead of `320×160` (and opened without a `viewBox` onto the default Letter sheet instead of `320×160`).

**Now:** Python (`jas/geometry/svg.py`), Rust (`jas_dioxus/src/geometry/svg.rs`), and Swift (`JasSwift/Sources/Geometry/Svg.swift`) resolve concrete root `<svg>` `width`/`height` lengths against the root's computed `font-size` (default `16px`, honouring `font-size` and `font` shorthand from attributes, inline `style`, and `<style>` rules, while rejecting negative values, `%`, and viewport-relative units) for both the `viewBox` scale and the opened document's root sheet.

**Pinned by:** `r813_root_size_*` (13 cases) in `test_fixtures/svg_css/css_geometry.json` and updated `a_page_size_of_10em` / `a_page_size_of_2ex` in `test_fixtures/svg_css/spellings.json` across Python, Rust, and Swift, plus `font_relative_root_sizes_become_the_sheet` (`jas_dioxus/src/geometry/svg.rs`) and `svgFontRelativeRootSizesBecomeTheSheet` (`JasSwift/Tests/Geometry/SvgRootSheetTests.swift`).

## 2026-12-25 — CSS `@import` for `data:text/css` stylesheets, `@import ... layer(...)` ordering, and external-stylesheet notice (every app)

**Affects:** imported SVG drawings whose `<style>` block begins with `@import` rules pointing to inline `data:text/css` stylesheets (quoted, unquoted `url(...)`, bare string, or `;base64`), `@import ... layer(...)` / `layer` cascade-layer declarations, `supports(...)` or media conditions on `@import`, or external stylesheet references.

**Before:** all `@import` rules were silently skipped: `data:text/css` stylesheets never applied, `@import url(...) layer(a)` failed to register layer `a` ahead of later `@layer` blocks, and external `@import` URLs were omitted from the File > Open unread-parts notice.

**Now:** Python (`jas/geometry/svg.py`), Rust (`jas_dioxus/src/geometry/svg.rs`), and Swift (`JasSwift/Sources/Geometry/Svg.swift`) parse top-level `@import` rules before `@namespace` and style/block rules, register named or anonymous `layer` entries when `supports(...)` and media conditions match, decode and apply inline `data:text/css` sheets (bounded in depth, count, and total decoded bytes) with isolated `@namespace` scope, and report non-`data:` `@import` rules as `external stylesheets` (`external_stylesheet` in `workspace/dialogs/open_unread_notice.yaml`) without ever fetching external URLs.

**Pinned by:** `r779_import_*` in `test_fixtures/svg_css/css_cascade.json` and `external_css_import_*` / `data_css_import_*` in `test_fixtures/svg_open_notice/unread_parts.json`.

## 2026-12-25 — SVG files with undeclared namespace prefixes or non-URI `xmlns` declarations open across every app

**Affects:** imported SVG drawings that use a namespace prefix without declaring it (such as `xlink:href` with no `xmlns:xlink`, common in SVGs copied out of a web page, or custom prefixes on tags/attributes) or that declare a namespace whose value is not a strict URI (such as `xmlns:a="h tp://x"`).

**Before:** the web and Windows opened these files, while the Mac and the reference refused undeclared prefixes and the Mac also refused non-URI namespace declarations. The Mac app stopped, with every open drawing, when such a fault stood before an element whose default namespace has no scheme (`<metadata xmlns="notes">`).

**Now:** when Expat (reference) or Foundation `XMLDocument` (Mac) refuses an SVG, `_mend_svg_namespaces` (`jas/geometry/svg.py`) and `mendSvgNamespaces` (`JasSwift/Sources/Geometry/SvgForeign.swift`) declare missing namespace prefixes on the root element (binding `xlink`, `svg`, `jas`, `inkscape`, and `sodipodi` to their standard URIs and arbitrary prefixes to unique `urn:undeclared:*` URIs, without letting synthetic declarations trigger old-file miter-limit 10 detection) and on the Mac replace non-URI `xmlns` / `xmlns:<prefix>` values with deterministic valid URIs; a sound SVG is not mended, and ill-formed XML stays refused. A namespace that a DOCTYPE's `ATTLIST` gives is read by the reference alone: the Mac's parser is never shown a DOCTYPE. On the Mac a default namespace with no scheme is written as an absolute one before the parser reads it, and the tree then gets the file's own word back, so a style sheet's `@namespace` still goes by it. A name with a misplaced colon is no undeclared prefix: such a file is refused (`ARCH.md`, *The laws of opening a file*).

**Pinned by:** `undeclared_xlink_prefix`, `undeclared_tag_and_attr_prefix`, `undeclared_prefix_outside_child_scope`, `non_uri_prefixed_namespace`, `non_uri_default_namespace` and the three `*_relative_default_namespace` cases in `test_fixtures/svg_open_notice/broken_xml.json` (73 cases), `r878_a_sheet_goes_by_a_relative_namespace` in `test_fixtures/svg_css/css_cascade.json`, `undeclared_inkscape_layer_defaults_to_4` in `test_fixtures/svg_miter/miter_limit.json`, plus `test_undeclared_xlink_resolves_target_and_unread` / `test_undeclared_layer_and_attlist_not_mended` / `svg_undeclared_xlink_resolves_target_and_unread` / `svgUndeclaredXlinkResolvesTargetAndUnread`.

## 2026-12-24 — CSS Values 4 math functions and `clamp(none, ...)` inside CSS color values (every app)

**Affects:** imported SVG drawings whose color channels, hue angles, alpha values, relative-color channel expressions, or `color-mix()` percentage weights (in presentation attributes, inline `style`, or `<style>` rules) use CSS Values 4 math functions (`abs()`, `sign()`, `round()`, `mod()`, `rem()`, `sin()`, `cos()`, `tan()`, `asin()`, `acos()`, `atan()`, `atan2()`, `pow()`, `sqrt()`, `hypot()`, `log()`, `exp()`) or `clamp()` with `none` bounds.

**Before:** CSS Color 4/5 color parsing only accepted `calc()`, `-webkit-calc()`, `min()`, `max()`, and 3-expression `clamp()`, rejecting the other CSS Values 4 math functions and `clamp(none, ...)` so colors fell back to inherited or default paint.

**Now:** Python (`svg_color4.py`), Rust (`color4.rs`), and Swift (`SvgColor4.swift`) delegate color math evaluation directly to the shared CSS Values 4 math evaluator (`_eval_css_calc_color` / `eval_css_calc_color` / `evalCssCalcColor`) with percentage-dimension tracking and relative-color channel environments, matching Chrome 159 across attributes and `style`.

**Pinned by:** `r762_color_css_values4_math_functions` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-24 — A translucent colour on a part of a text is kept as that part's opacity (web, Mac and Windows)

**Affects:** texts, and texts on a path, in which a part has a translucent fill or stroke of its own (for example `<tspan fill="rgba(9,9,9,.5)">`).

**Before:** the text's own translucent colour was kept as a solid colour with an opacity, and a part's as a translucent colour, so the panels showed the same paint in two ways and a part that repeated the text's stroke was kept as a difference.

**Now:** both are a solid colour with an opacity, and a part that repeats the text's paint is no difference. What is drawn does not change.

**Pinned by** `r763_text_range_translucent_color_folds_alpha_into_opacity` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-24 — CSS Values 4 math functions, `clamp(none, ...)`, typed dimensional `calc()`, container/font-relative length units, comments/escapes, and depth 100 (every app)

**Affects:** imported SVG drawings whose lengths, transforms, opacity, or stroke widths use CSS Values 4 math functions (`abs()`, `sign()`, `round()`, `mod()`, `rem()`, `sin()`, `cos()`, `tan()`, `asin()`, `acos()`, `atan()`, `atan2()`, `pow()`, `sqrt()`, `hypot()`, `log()`, `exp()`), `clamp()` with `none` bounds, container-query or font-relative length units (`cqw`, `cqh`, `cqi`, `cqb`, `cqmin`, `cqmax`, `ic`, `ric`, `rch`, `rex`, `cap`, `rcap`, `lh`, `rlh`), intermediate dimensional products/quotients (`1px * 1px / 1px`, `1 / 1px * 1px`), CSS comments or backslash escapes inside math expressions, or nesting depths 33 through 100.

**Before:** those math functions, `clamp(none, ...)`, units, dimensional products/quotients, comments/escapes, and depths 33..100 were rejected so fallback values stood instead.

**Now:** Python, Rust, and Swift evaluate all 23 CSS Values 4 math functions, `clamp()` with `none` bounds, arbitrary intermediate `(length, angle)` integer powers, CSS comments and backslash escapes, container-query and font-relative length units (using metric-free fallbacks `0.5em`/`0.5rem` for `ex`/`rex`/`ch`/`rch`, `0.7em`/`0.7rem` for `cap`/`rcap`, `1.2em`/`1.2rem` for `lh`/`rlh`, and `1em`/`1rem` for `ic`/`ric`), and nesting depths up to 100 (matching Chrome 159's cutoff at 101).

**Pinned by:** `r748_css_math_functions_lengths`, `r748_clamp_none_typed_dims_comments_escapes_and_depth`, and `r748_css_units_cq_and_font_relative` in `test_fixtures/svg_css/css_geometry.json`; `r748_transform_math_functions_and_typed_dims` in `test_fixtures/svg_css/css_transform.json`; and `r748_opacity_and_stroke_math_functions` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-24 — `transform-box: fill-box` and `stroke-box` follow live `<use>` copies (web, Mac and Windows)

**Affects:** imported SVG drawings with `transform-box: fill-box` or `stroke-box` (or `content-box` / `border-box`) on a `<use>` that stays live, or on a `<g>` that holds one.

**Before:** reference bounding-box computation did not traverse into live `<use>` targets, returning an empty `(0, 0, 0, 0)` box so scales, rotations, and percentage translations resolved against the page origin; `<use x="…" y="…">` also applied its placement before resolving the CSS transform.

**Now:** reference bounding-box computation follows live `<use>` targets (including nested `<use>` chains and forward references) and settles `<use>` placement after CSS transform resolution, matching Chrome.

**Pinned by** `live_use_fill_box_scale`, `live_use_stroke_box_and_xy`, `group_holding_live_use_fill_box_and_stroke_box`, `group_holding_live_use_with_own_fill_box_and_xy`, and `live_use_forward_ref_and_nested_use_fill_box` in `test_fixtures/svg_css/css_transform.json`.

## 2026-12-24 — Backslash-newline CSS escapes and ASCII-only keyword lowering (web, Mac and Windows)

**Affects:** imported SVG drawings whose stylesheets or inline styles contain a backslash immediately before a newline followed by `var()` or `url(...)` (for example `a\<newline>var(--c)` or `a\<newline>url(a b)`), or CSS/SVG keywords written with non-ASCII lookalike characters such as the Kelvin sign `U+212A` (for example `mix-blend-mode: darKen` or `display: blocK`).

**Before:** the CSS custom-property scanner treated a backslash before a newline as part of the preceding identifier and swallowed a following `var()` or `url(...)`, and the Python reference and Mac app used Unicode lowercasing instead of ASCII-only lowercasing for CSS/SVG keywords, accepting `U+212A` as `k`.

**Now:** a backslash before a newline terminates any preceding identifier instead of swallowing the following function token, and all three ports use ASCII-only lowercasing for CSS/SVG keywords and color functions, matching Chrome.

**Pinned by** the `r816_*` cases in `test_fixtures/svg_css/css_cascade.json` (`test_svg_css_cascade_corpus`, `svg_css_cascade_corpus`, `svgCssCascadeCorpus`).

## 2026-12-24 — `paint-order` renders strokes under fills on import (web, Mac and Windows)

**Affects:** imported SVG drawings using the `paint-order` presentation attribute or CSS property (including inheritance from `<g>`/`<svg>`, `<use href="#..." paint-order="stroke"/>`, CSS custom properties `var()`, and `<text>`) where `stroke` precedes `fill` on an element that has both fill and stroke.

**Before:** `paint-order` was ignored on import, so strokes always painted on top of fills and a `<use>` setting `paint-order="stroke"` stayed a live reference with fill-first painting.

**Now:** `paint-order` is validated per SVG 2, inherited through containers and `<use>` (opening a live `<use>` only when the effective stroke-before-fill order changes on a filled-and-stroked target), and any element whose stroke precedes its fill is lowered on import into a stroke-only element beneath a fill-only element inside a group carrying its opacity, blend mode, transform, clip-path, and mask, matching Chrome 159.

**Pinned by** `paint_order_on_use_opens`, `paint_order_fill_stays_live`, `paint_order_stroke_only_stays_live`, `paint_order_on_source_stays_live` in `test_fixtures/svg_symbols/live_uses.json`, and the `r812_paint_order_*` cases in `test_fixtures/svg_css/css_cascade.json`.

## 2026-12-24 — CSS EOF backslash, unclosed `<style media>` queries, and comment/unread-parts parity (web, Mac and Windows)

**Affects:** imported SVG drawings with a trailing backslash at EOF outside a CSS string (e.g. `var(--c, #0a0\`), an unclosed `(` in `<style media="...">`, a CSS comment before a combining mark on Mac, a `var()` expansion crossing the 65,536-byte limit with multibyte UTF-8 text, or unread-parts detection on unclosed `<style>` comments and deeply nested elements with cut-off inline `style` attributes.

**Before:** a trailing backslash at EOF outside a string escaped the auto-closed delimiter instead of becoming U+FFFD; `<style media="(min-width: 1px">` dropped the whole stylesheet; Swift's comment pre-check skipped comments before combining marks; the reference counted code points instead of UTF-8 bytes for the 65,536-byte `var()` budget and re-scanned unclosed `<style>` comments for unread parts; and Rust/Swift kept unclosed inline `style` text during deep-group flattening.

**Now:** all three readers replace a trailing backslash outside a string with U+FFFD before closing open delimiters, close open delimiters in `<style media="...">`, scan comments by UTF-8 bytes, count the 65,536-byte `var()` budget in UTF-8 bytes, and report identical unread parts.

**Pinned by** `r799_eof_trailing_backslash_var_fallback_iacvt`, `r799_eof_trailing_backslash_defined_var_and_sheet`, `r799_style_media_unclosed_paren`, and `r799_comment_before_combining_mark` in `test_fixtures/svg_css/css_cascade.json`, `deep_groups_unclosed_inline_clip_path`, `unclosed_comment_in_style_no_filter`, and `unclosed_comment_after_comma_in_style_no_filter` in `test_fixtures/svg_open_notice/unread_parts.json`, and `css_var_budget_counts_utf8_bytes` in Python, Rust, and Swift.

## 2026-12-24 — CSS-wide keywords on `transform-origin`, `transform-box`, `rotate`, `scale`, and `translate` match Chrome (every app)

**Affects:** opening SVG files that use `initial`, `unset`, `inherit`, or `revert` (directly or through `var()`, including invalid `var()` fallback to `unset`) on `transform-origin`, `transform-box`, `rotate`, `scale`, or `translate`.

**Before:** `transform-origin: initial` and `transform-origin: unset` resolved to `(0, 0)` of the reference box instead of its center (`50% 50%`); `transform-origin: inherit`, `transform-box: inherit`, `rotate: inherit`, `scale: inherit`, and `translate: inherit` ignored the parent's computed value; and `<use>` targets with `inherit` on those properties stayed live instead of inheriting from `<use>`.

**Now:** `transform-origin: initial` and `unset` (and invalid `var()` fallback) resolve to `50% 50%` of the element's reference box while `revert` restores the SVG UA default (`0 0` on non-root elements, `50% 50%` on root `<svg>`). `inherit` on `transform-origin`, `transform-box`, `rotate`, `scale`, and `translate` hands down the parent's computed value (using the parent's font for `em` lengths, resolving `%` against the child's own box, and opening `<use>` targets that inherit any transform property).

**Pinned by** five shared twin pairs in `test_fixtures/svg_css/css_transform.json` (`transform_origin_initial_and_unset_are_box_center`, `transform_origin_inherit_from_root_group_and_use`, `transform_origin_via_var_wide_and_iacvt`, `transform_box_inherit_from_group_and_nested_group`, `individual_rotate_scale_translate_inherit`; all 25 cells 0 pixels apart from Chrome 159) and all 22 transform questions of `ask791.py` at 0 pixels apart from Chrome 159.

## 2026-12-24 — Trailing space before a new `<tspan x=...>` stays under `middle` and `end` anchors (every app)

**Affects:** opening SVG `<text>` elements whose line ends with a space before a `<tspan x=...>` under `text-anchor="middle"` or `text-anchor="end"` (and saving them back with `xml:space="preserve"`).

**Before:** all three SVG readers stripped the trailing space at the end of every line before a `<tspan x=...>`, shifting `middle`- and `end`-anchored lines slightly to the right compared with Chrome.

**Now:** a line followed by another line keeps its folded trailing space when its LTR chunk anchor is `middle` or `end`, while `start`-anchored lines, `direction="rtl"` lines, and the last line of `<text>` still trim trailing spaces. A blank or an empty `<tspan>` with a place of its own no longer moves the lines beside it: the blank is not counted with the line before, and the empty one gives its place to nothing, so an empty line written as `<tspan x="0" dy="1.2em"></tspan>` steps down once, not twice.

**Pinned by** `trailing_space_before_new_place_end_anchor` and `trailing_space_before_new_place_middle_anchor` in `test_fixtures/svg_css/spellings.json` (both 0 pixels apart from Chrome 159 across all 15 cells), and `a_blank_or_an_empty_span_with_a_place_leaves_the_lines_beside_it` (its ten cells too).

## 2026-12-24 — A file that is not whole is refused, and says so; no drawing saves what no file can hold (web, Mac and Windows)

**Affects:** opening an SVG file that is not well-formed XML (cut short, a stray `&`, an attribute given twice), and any drawing whose text holds a control character, such as the soft return that a word processor puts on the clipboard.

**Before:** the web and Windows opened a damaged file in part, up to the damage, with no word about the rest. The Mac opened an empty canvas under the file's own name, and File > Save would then write that empty drawing over the file. A stray `&` in `xmlns` or `xml:space` stopped the Mac app. And a text with a control character was saved as a file that is not well-formed: on the Mac the whole drawing opened empty the next time.

**After:** a file that is not well-formed opens no canvas. On the web and the Mac a notice says which file, and that it was not changed; on Windows the open drawing stays, without a notice yet. Revert to such a file changes nothing. A character that no XML file can hold is left out when a drawing is saved, and when one is opened, so a drawing that was saved with one opens whole again, without it.

**Where it is pinned:** `test_fixtures/svg_open_notice/broken_xml.json` (65 files, and the words of the notice) and `test_fixtures/svg_save/characters.json`, both read by the three ports; Revert by `no_saved_version_or_no_edit_reverts_to_nothing` (Rust) and `aSavedVersionThatDoesNotOpenRevertsToNothing` (Swift).

## 2026-12-24 — `currentColor` works inside CSS color functions (web, Mac and Windows)

**Affects:** imported SVG drawings where `currentColor` appears inside `color-mix()`, relative colors (`rgb(from currentColor ...)`, `hsl(from ...)`, `color(from ...)`), or `light-dark()`, on fills, strokes, gradient stops, `url(...)` fallbacks, `<use>` targets, or `color` itself.

**Before:** the SVG color parser only recognized `currentColor` as a standalone keyword, so any paint, `color`, or `stop-color` function containing `currentColor` was rejected and fell back to the inherited or default color.

**Now:** `currentColor` resolves against the element's own `color` (or the inherited `color` when used inside `color` itself, keeping wide-gamut colors unclamped through mixing and relative-color math), `<use>` expands when a paint function depends on `currentColor`, and inherited `stop-color` functions resolve against each `<stop>`'s own `color`.

**Pinned by** `currentcolor_in_color_mix_and_nested`, `currentcolor_in_relative_color_and_light_dark`, `currentcolor_in_color_property_inheritance_use_and_text`, `currentcolor_in_gradient_stops_and_inherited_stop_color`, and `currentcolor_handed_down_is_plain_srgb` in `test_fixtures/svg_css/spellings.json`.

**Not as Chrome does it:** a grey said as `hsl()` or `hwb()` and handed down as `color` has no hue when a function reads it again, as CSS Color 4 says (15.1). Chrome still knows the hue that was typed.

## 2026-12-24 — The marquee and the lasso select a shape inside a transformed wrapper (web, Mac and Windows)

**Affects:** drawings with a shape or a group whose scale is kept beside it, as a file of ours may hold.

**Before:** a marquee or a lasso over such a shape did not select it.

**Now:** it is selected where it is drawn, by the same rule as any other shape: a line by its line, an empty shape by its edge.

**Pinned by** `test_fixtures/operations/marquee_transformed.json` and the `live_transformed_` cases of `test_fixtures/algorithms/hit_test.json`.

## 2026-12-24 — `direction="rtl"` swaps `start` and `end` text anchoring in opened SVG files (every app)

**Affects:** opening SVG files that set `direction="rtl"` (by presentation attribute, inline `style`, stylesheet rule, or inherited from an ancestor `<svg>`, `<g>`, `<a>`, `<use>`, `<textPath>`, or `<tspan>`).

**Before:** `direction="rtl"` was dropped by all three SVG readers, so right-to-left text (plain, multiline, and along a `<textPath>`) stayed left-anchored at `x` / `startOffset` instead of anchoring its right edge there.

**Now:** `direction` inherits and cascades like other CSS text properties (`ltr` initial, `rtl` valid; `initial`, `inherit`, `unset`, `revert` honoured; invalid spellings ignored). For each settled text chunk (each line of `<text>` and each `<textPath>`), the first non-empty run's `direction` and `text-anchor` determine its visual anchor, with `direction="rtl"` swapping `start` and `end` while keeping `middle` centered and unanchored trailing text after `</textPath>` left-anchored. Lines with differing visual anchors stay separate rather than merging into one multiline element.

**Also:** a `text-anchor` said on a `<tspan>` or a link inside a text was dropped too, in a file that says no direction as well. It counts now when it stands on the first letters of a line.

**Not read:** the order that a browser gives to letters of both directions in one line, and to a full stop or an exclamation mark beside them. The whole of such a line stands in the right place; its parts keep the order they had.

**Pinned by** five shared twin pairs in `test_fixtures/svg_css/spellings.json` (`direction_rtl_plain_text_anchors`, `direction_rtl_css_style_sheet_group_use_and_keywords`, `direction_rtl_multiline_and_tspan_overrides`, `direction_rtl_textpath_and_trailing_text`, `direction_rtl_root_link_empty_and_ours_children`).

## 2026-12-24 — A drawing with a layer in a layer keeps its shapes (web, Mac and Windows)

**Affects:** a drawing that holds a layer inside another layer, as a file from another program may.

**Before:** on the Mac, Unite or another boolean of two shapes in the inner layer took the two away and put nothing back; the anchor tools and the partial selection found nothing there. Letters typed into a text in it, or on a path in it, were lost, and a group in it could not be isolated. In every app the Path Eraser passed the inner layer by, a marquee took it when it met the empty space between its shapes, and Ungroup All left the groups in it as they were.

**Now:** an inner layer is reached as a group is. A boolean puts its result where the shapes were, the tools find what is in it, what is typed there is kept, and Ungroup All ungroups what it holds and leaves the layer.

**Also on the Mac:** an eyedropper click changes a selected shape that stands inside a transformed wrapper (what Scale leaves where strokes keep their width). It changed nothing.

**Pinned by** `test_fixtures/operations/layer_in_a_layer.json`, the nine cases of `test_fixtures/gestures/in_an_inner_layer.json`, three of `test_fixtures/text_session/opening.json` and `test_fixtures/gestures/eyedropper_click_copies_to_a_wrapped_shape.json`. The rule is in `transcripts/LAYER_STRUCTURE.md`, section 16.4.

## 2026-12-24 — A duplicate of a group no longer changes the group (web, Mac and Windows)

**Affects:** Duplicate, and Alt with a drag, when a group and one of its own members were selected together.

**Before:** one member selected alone, and then its group met by a marquee or a lasso with Shift, left both selected; so did a press on a group's square in the Layers panel of the web app. Duplicate then put a copy of the member into the group it came from, beside the copy of the whole group.

**Now:** the group stands for its members in every selection, and its duplicate is one group beside it. The group that was there stays as it was.

**Pinned by** the seven cases of `test_fixtures/operations/outermost_selection.json`. The rule is in `transcripts/LAYER_STRUCTURE.md`, section 16.4.

## 2026-12-24 — An arrowhead leaves the other ends of a line their caps (web, Mac and Windows)

**Affects:** the picture of a stroke with an arrowhead and round or projecting caps. The drawing itself, and what is saved, do not change.

**Before:** an arrowhead at one end made every end of the line square: the end with no head, the ends of the path's other pieces, and every dash. The dots of the dash-dot preset, which are round caps alone, were not drawn at all.

**Now:** only the end that the head covers is square.

**Pinned by** eleven cases of `test_fixtures/paint/strokes.json` (`an_arrow_on_a_round_cap` and the ten after it). `an_arrow_on_a_round_cap` had its other end square, as the apps drew it. The rule is in `transcripts/STROKE.md`, "How a stroke is drawn".

## 2026-12-24 — The tool comes back when Space is let go elsewhere (web and Mac)

**Affects:** the Hand tool while Space is held.

**Before:** if Space was let go in another application or window, or on the Mac after a press in a text field, the Hand stayed. The next Space then lent no Hand, and letting it go brought back the tool of the first time and not the one chosen since. Another tool's key, pressed while Space was held, took the Hand away.

**Now:** the tool before the Hand comes back as soon as the canvas can no longer hear Space. A tool's key does nothing while Space is held.

**Pinned by** `SpaceHandTests.swift`, `row840_another_tools_key_does_nothing_while_space_lends_the_hand` and, in a browser, `row838_the_tool_comes_back_when_the_window_loses_the_keys`. The rule is in `transcripts/HAND_TOOL.md`, "Spacebar pass-through".

## 2026-12-24 — Smooth and the Paintbrush's edit keep to one piece of a path (web, Mac and Windows)

**Affects:** the Smooth tool and the Paintbrush's edit of a selected path, where the path is of several pieces (two lines in one path, a square with a hole), and the Paintbrush's edit of any path from its first point.

**Before:** an edit that began at a path's first point took away the move that begins the path, and a path without it is not drawn by a browser. An edit that ended nearer to another piece of the same path replaced everything between the two. Smooth refitted the first piece to its end when the cursor reached from it to the next, and left the next as it was.

**Now:** the edit stays on the piece the press was on, and every piece keeps its beginning. Smooth goes over each piece under the cursor by itself.

**Pinned by** the fifteen cases of `test_fixtures/gestures/smooth_pieces.json` and `test_fixtures/gestures/paintbrush_edit_pieces.json`. The rules are in `transcripts/SMOOTH_TOOL.md`, "Algorithm", and `transcripts/PAINTBRUSH_TOOL.md`, "Edit gesture".

## 2026-12-24 — The Path Eraser takes what is under it, and nothing else (every app)

**Affects:** the Path Eraser on a closed path, on a path of several pieces (a square with a hole, two lines in one path), and wherever one move goes over a line twice.

**Before:** a press on the side that closes a path ended the web app's session, and lost part of that side on the Mac. A path of several pieces was joined into one line, and a press between two pieces cut a line that is not there. A press on the corner where a closed path begins left a stub of it. One move over two sides cut the first alone, and a corner far from the eraser could go with the two sides that meet in it.

**Now:** every part of the line that is under the eraser goes, on each side it crosses, and the rest stays. A path of several pieces stays one element, and the pieces that were not touched stay closed. Of what it touches, the eraser leaves nothing smaller than itself: a short end beside a cut goes with it.

**Pinned by** the fourteen cases of `test_fixtures/gestures/path_eraser_pieces.json`. The rule is in `transcripts/PATH_ERASER_TOOL.md`, "Algorithm".

## 2026-12-24 — A compound shape has every piece of its paths (web, Mac and Windows)

**Affects:** a live compound shape, a boolean operation and the Blob Brush, where a
path has something drawn right after a close with no move between them
(`M10 10H40V40ZL50 20V50Z`, as another program may write it).

**Before:** the piece after the close was measured without its first point: three
corners became two, and the piece was left out of the shape, or it bent from the
wrong place.

**Now:** the piece begins where the closed one began, as the canvas already drew it.

**Pinned by** the six `rings_…` cases of `test_fixtures/algorithms/flatten.json`.

## 2026-12-24 — A percentage in a gradient's, a mask's or a clip's lengths, and along a path (every app)

**Affects:** how an SVG file from another program is opened, where

- a gradient or a mask is placed by a sum with a percentage in it (`x2="calc(60% + 10px)"`), or by a percentage inside a nested `<svg>`;
- a shape inside a `<clipPath>` or a `<mask>` in parts of the shape (`objectBoundingBox`) has a length in percent;
- a text begins along its path at a sum with a percentage in it (`startOffset="calc(50% + 10px)"`);
- `path=""` stands beside `d`, `href=""` beside `xlink:href`, or a `path` that can not be read beside an `href`;
- `maskUnits`, `maskContentUnits`, `clipPathUnits` or `gradientUnits` has a space round its word.

**What changed.** A sum with a percentage in it was not read: the gradient, the mask or the text stood at its default place, or at the sum without its percentage. It is read. A percentage of a gradient or a mask in `userSpaceOnUse` was of the outer page; it is of the page the gradient or the mask is written in. A percentage inside a clip or a mask in parts of the shape was a part of the shape; it is of the page, as SVG 2 says (8.10). A `path` that can not be read gives way to the `href`; an empty one draws nothing. A units word with a space round it is as if it were not said, as in a browser. A drawing that is open, or saved by this app, does not change.

**Pinned by:** 14 shared pairs in `test_fixtures/svg_css/spellings.json`, from `textpath_startoffset_calc_pct_and_length` on, and two live copies in `test_fixtures/svg_symbols/live_uses.json`, read by the reference, Rust and Swift. The nine from `mask_place_by_a_sum_with_a_percentage` on were each drawn beside its twin in Chrome 159, 0 px apart.

## 2026-12-24 — A line under a text stays there when a word in it has another, or none (every app)

**Affects:** how an SVG file from another program is opened, where a group, a `<use>`, a `<text>`, its `<textPath>`, a link or a `<tspan>` has a `text-decoration` and something inside it has one too, `none` included.

**What changed.** We drew the innermost line alone: an underlined text with a struck-through word had no line under that word, and `none` on a word or on the text took away the line of what stood round it. SVG draws the line of each of them under all its letters, so such a word now has both lines and `none` takes nothing away, as in a browser. Files saved by our own apps mean what they meant.

**Pinned by:** 9 shared pairs (`a_line_under_a_text_stays_under_a_range_that_says_another_or_none` through `a_line_round_a_use_and_every_word_a_line_is_said_in`) in `test_fixtures/svg_css/spellings.json`, read by Python, Rust, and Swift.

## 2026-12-24 — A word left out of an underline is left out in other programs too (every app)

**Affects:** drawings we save, with a text that is underlined or struck through as a whole but for some of its words, or with another line on some of them.

**What changed.** SVG draws the line of a whole text under all its letters, so in a browser or another program such a drawing showed the line under the words that have none in our apps, and two lines on a word with a line of its own. The file now says the line round the words that have it, in the colour it had. It opens in our apps as it was saved. An older file still opens as before; **save it once more to mend it** for other programs.

**Pinned by:** 25 cases (`a_line_under_a_text_but_for_a_word` through `letters_after_a_range_inside_a_line_are_kept`) in `test_fixtures/svg_save/default_attrs_idempotence.json`, read by Python, Rust, and Swift.

## 2026-12-24 — Place, baseline, side, and visibility of text on a path (every app)

**Affects:** How an SVG file is opened when a `<text>` wrapping a `<textPath>` carries `x`, `dx`, `dy`, `dominant-baseline`, `side="right"`, negative `startOffset`, or `visibility="hidden"` on a `<textPath>` or `<tspan>`.

**What changed.** Previously, `x`/`dx` on a `<text>` (or first `<tspan>`) along a path, `dominant-baseline` and cumulative `dy` inside `<textPath>`, `side="right"`, negative `startOffset`, and per-span `visibility="hidden"` were dropped or ignored. Now all three SVG readers add the first letter's `x` and `dx` (unscaled by `pathLength`) to `startOffset` and preserve negative `startOffset` on save; translate `dominant-baseline` and cumulative `dy` on a `<textPath>` into `baseline-shift` (note: native `TextPath` painters do not currently draw `baseline-shift`, while saved SVGs carry it for Chrome and other viewers); reverse the path geometry for `side="right"`; and represent hidden `<tspan>`/`<textPath>` runs with `fill="none" stroke="none"` (moving parent `text-decoration` onto visible runs) or `display="none"` when all runs are hidden. `direction="rtl"` is not held by the document model and remains tracked separately. What a hidden range keeps is in `TSPAN.md`, *What another program's letters become*. `test_fixtures/svg/foreign_text_plain.svg` and `test_fixtures/expected/foreign_text*.json` reflect the raised `<tspan dy="-4">` and offset `<tspan x="5">` in `foreign_text.svg`.

**Pinned by:** 27 shared pairs (`textpath_text_x_and_y_offset` through `textpath_x_is_spent_on_a_first_path_that_is_not_drawn`) in `test_fixtures/svg_css/spellings.json`, read by Python, Rust, and Swift, plus `foreign_text` cross-language fixtures.

## 2026-12-24 — A gradient fill keeps its own opacity (every app)

**Affects:** an SVG from another program where a shape is filled by a gradient, has a `fill-opacity`, and names no colour after the gradient (`fill="url(#g)" fill-opacity="0.5"`).

**What changed.** Such a shape was painted at full strength, and its opacity was lost when the file was saved. Now it is as faint as the file says, and stays so. A drawing already saved by this application is not changed: open the first file again to get the fade back.

**Pinned by** `faded_fill_without_a_fallback_colour` and its neighbours in `test_fixtures/svg_gradients/stop_offsets_and_cut_color.json`, and by `gradient_without_a_fallback_colour` in `test_fixtures/paint/opacity.json`. The rule is in `transcripts/GRADIENT.md`, SVG attribute mapping.

## 2026-12-24 — A brush runs over each piece of a path (every app)

**Affects:** a path of several pieces (a ring with a hole, two lines in one path) whose stroke has a brush.

**What changed.** A brush was drawn on the first piece and on no other, so a brushed ring had no stroke round its hole. Now every piece has the whole brush, as if it were a path of its own, and nothing is painted between them. Where two pieces of a faded round brush cross, the paint is no darker.

**Pinned by** `a_brush_on_two_pieces` and the seven after it in `test_fixtures/paint/strokes.json`, which the browser, Windows and the Mac read. The rule is in `transcripts/BRUSHES.md`.

## 2026-12-24 — A width profile runs over each piece of a path (every app)

**Affects:** a path of several pieces (a ring with a hole, two lines in one path) whose stroke has a width profile; and a dashed stroke with *Align dashes to corners* on a path that goes on after a close with no move.

**What changed.** The profile ran once over the whole path, and the way from the end of one piece to the beginning of the next was painted as if it were drawn: a band across the empty space. Now each piece has the whole profile and two ends of its own, as dashes do, and nothing is painted between the pieces. Where two pieces of a faded stroke cross, it is no darker. A path whose pieces should share one profile, so that the second begins as wide as the first ends, has to be drawn as one line. What is drawn right after a close, with no move, is a piece of its own, for the profile and for the dashes.

**Pinned by:** five cases of `test_fixtures/paint/strokes.json` (`a_width_profile_on_two_pieces` and its neighbours), four of `test_fixtures/algorithms/offset_path.json` and one of `test_fixtures/algorithms/dash_renderer.json`. The rule is in `transcripts/STROKE.md`, "Stroke profile".

## 2026-12-24 — A letter on a path is turned as the path is at its middle (every app)

**Affects:** drawings with a text on a curved path, on a path with corners, or on a path of several pieces.

**What changed.** A letter was turned towards the place where it ends, so on a tight curve it leaned too far, and at a corner it leaned round it. It is turned now as the path goes at the letter's own middle, as in Chrome. The jump from one piece of a path to the next was counted as if it were drawn: letters stood in the empty space between the pieces, and a text that begins some way along such a path began at another place. The jump has no length now, and a text goes from the end of one piece to the beginning of the next. A curve that follows a closed piece with no move between them was measured from the last corner of that piece; it is measured now from where the piece began, as it is drawn.

**Pinned by:** twelve cases of `test_fixtures/algorithms/path_text_layout.json`, two pairs of `test_fixtures/svg_css/spellings.json`, and each app's own tests of the walk along a path. The rule is in `TYPE_TOOL.md`, "Type on Path tool".

## 2026-12-24 — CSS selectors inside `<use>` shadow trees do not cross the shadow boundary (every app)

**Affects:** How an SVG file is opened when `<style>` rules with combinators, structural pseudo-classes, `:root`, or `@scope` target shapes referenced through `<use>`.

**What changed.** Stylesheet selectors previously matched `<use>` targets only once in the light DOM where the target was defined (for example under `<defs>` or a `<g>`), so rules such as `defs *`, `g > rect`, `svg rect`, `:root rect`, or `:nth-child(2)` either leaked from the definition's ancestors/siblings into every `<use>` copy or failed to match `:first-child` on the cloned root. Each opened `<use>` shadow tree now re-matches context-dependent stylesheet rules as a standalone shadow tree rooted at the cloned target (matching Chrome 159 / SVG 2): combinators and sibling/structural pseudo-classes stop at the shadow boundary, `:first-child`/`:only-child` match the cloned root, `:root` and unscoped `:scope` never match inside a shadow tree, and nested `<use>` elements start their own inner shadow trees while keeping inherited custom properties, font size, geometry, and `xml:lang`.

**Pinned by:** `test_fixtures/svg_css/css_cascade.json` (`use_shadow_*`, 27 pairs, 276 total) and `test_fixtures/svg_symbols/live_uses.json` (5 pairs, 109 total), read by the reference, Rust, and Swift.

## 2026-12-24 — Words beside a `<textPath>` in one `<text>` are kept (every app)

**Affects:** How an SVG file is opened when a `<text>` holds words before, after, or between `<textPath>` elements, or more than one `<textPath>`.

**What changed.** Opening such a `<text>` returned only the first `<textPath>` and dropped every word beside it as well as any second `<textPath>`. Each `<text>` with words beside a `<textPath>` or multiple `<textPath>` elements now opens as a group holding its plain `<text>` runs and each `<textPath>`, inheriting the `<text>`'s paint and font: words immediately following `</textPath>` without `x`/`y` start at the path's end point (left-aligned, ignoring `dx`/`dy` on that first run per SVG 2 §11.5 while keeping relative `dy` on later runs); a `<tspan x="...">` alone after a `<textPath>` stays on the `<text>`'s own line `y` (carrying the last `y`/`dy` before the path); a trailing space immediately before a `<textPath>` is preserved for middle/end anchoring; empty/whitespace-only sibling `<tspan>` segments are dropped; and a `<textPath>` with an unresolved or empty path beside other words is dropped so surrounding runs join (a lone unresolved `<textPath>` stays unchanged). Limit: a `<tspan y="...">` alone (without `x`) after a `<textPath>` still starts at the path's end `x` rather than measuring the width of preceding text. Flat `<textPath>` elements whose text begins or ends with spaces or contains repeated spaces now also save with `xml:space="preserve"`. A `<text>` holding a single `<textPath>` with only whitespace around it still opens as a single text-on-path element.

**Pinned by:** 21 shared pairs (`textpath_words_before` through `textpath_after_leading_empty_tspan_and_own_y_tracking`) in `test_fixtures/svg_css/spellings.json`, read by Python, Rust, and Swift; 16 are verified against Chrome 159 and 5 hold cells that Chrome 159 does not judge, as their notes state.

## 2026-12-24 — A path without a stroke draws no brush (every app)

**Affects:** drawings with a path that has a brush and whose stroke is None.

**What changed.** Such a path drew its brush in black, 1 pt wide, while the Stroke panel showed no stroke. It draws no brush now. It keeps the brush, so a stroke given to it is drawn with it again. A brush put on a path without a stroke, from the Brushes panel or with the Eyedropper, gives it a black stroke of 1 pt, so a new brush looks as it did.

**Pinned by:** the four cases named `…_without_a_stroke` of `test_fixtures/paint/strokes.json`, and `test_fixtures/operations/set_attr_on_selection.json`. The rule is in `BRUSHES.md`, "Stroke styling interaction".

## 2026-12-24 — A copy of a shape in an SVG file wears what is said on it (every app)

**Affects:** How an SVG file is opened that draws a shape again with `<use>`.

**What changed.** A `<use>` of a shape that has its own fill and stroke is opened as a live copy, which draws the shape as it stands in its own place. Whatever else the file said on the `<use>`, or on a group round it, was lost: the width, the ends and the dashes of a stroke, an opacity, the weight and the spacing of a text, the width and the height it gives to an inner `<svg>`. What was said round the shape itself was given to every copy. Such a `<use>` is now opened as the shapes it draws, and looks as it does in Chrome. Where the two places give the shape the same look, the copy stays live.

**Pinned by:** `test_fixtures/svg_symbols/live_uses.json`, 96 pairs, read by the reference, Rust and Swift. The rule is in `SYMBOLS.md`, section 5.

## 2026-12-23 — A CSS custom property that does not inherit (every app)

**Affects:** How an SVG file is opened that registers a custom property with `@property` and `inherits: false`.

**What changed.** Such a property ends at the next element. A group that said nothing itself passed it on all the same, so that a shape in it with `--x: inherit` took the colour of a group further out. The shape now takes the property's initial value, as in Chrome. The same goes for a `use` that says nothing, and for a group in what it draws.

**Pinned by:** `a_name_that_does_not_inherit_ends_at_a_silent_group`, `…_at_a_silent_use` and `…_deep_down` of `test_fixtures/svg_css/css_cascade.json`, read by Python, Rust (the web app and the engine of the Windows app) and Swift.

## 2026-12-23 — The Stroke panel never takes the stroke of another drawing (web app)

**Affects:** What the next shape is drawn with in the web app, with two drawings open. A saved drawing opens as it did.

**What changed.** With no stroke chosen in one drawing (None) and a 7 pt stroke in another, one edit in the Stroke panel of the first gave its next rectangle the other drawing's 7 pt stroke. The edit now changes the panel alone, and the next rectangle has no stroke, as in the Mac app.

**Pinned by:** the `without_a_default_…` cases of `test_fixtures/stroke_apply/panel_display.json`, read by Python, Rust (the web app and the engine of the Windows app) and Swift.

## 2026-12-23 — Three rare forms of CSS in an SVG file (every app)

**Affects:** How an SVG file is opened that uses `transform-box`, `text-decoration-line` or a word like `inherit` in one of the forms below.

**What changed.** `transform-box: inherit` (or `initial`, `unset`, `revert`) now takes back a `transform-box` said before it, so the shape turns about the point that Chrome turns it about; it was ignored. `text-decoration-line` written as an attribute with a `var()` no longer underlines a text that a `use` draws: it is a CSS property and not an attribute, and Chrome draws no line. A word like `inherit` or `initial` with more than about 120 spaces beside it is read as the word.

**Pinned by:** `a_wide_word_on_transform_box`, `text_decoration_line_is_no_attribute_in_a_use` and `a_wide_word_behind_many_spaces` of `test_fixtures/svg_css/css_cascade.json`, read by Python, Rust (the web app and the engine of the Windows app) and Swift.

## 2026-12-23 — Swap Arrowheads exchanges the arrowheads that the Stroke panel shows (every app)

**Affects:** What the Swap Arrowheads button of the Stroke panel does to a selected line, and what the panel shows with nothing selected. A saved drawing opens as it did.

**What changed.** The button exchanged two arrowheads that the panel kept for itself, and not the two it showed. Beside a line with one arrowhead in a drawing just opened, one press removed the arrowhead in the Mac app and in the Windows app, and in the web app it did nothing. The button now exchanges the two ends that the panel shows, the shape and the scale, in one undo step. With several lines selected, each still takes the ends of the first one.

With nothing selected, and beside an element without a stroke, every field of the Stroke panel now shows the stroke that the next line will have. The miter limit, the alignment and the dashes showed the panel's own last values there, so the panel could show dashes and the next line had none. An edit of a dash made then starts from the dashes shown.

**Pinned by:** the `defaults` cases of `test_fixtures/stroke_apply/panel_display.json`, read by Python, Rust (the web app and the engine of the Windows app) and Swift.

## 2026-12-23 — A colour made of several custom properties, and custom properties in their rarer forms (every app)

**Affects:** How an SVG file is opened that uses CSS custom properties: `--name`, `var()`, `@property`.

**What changed.** **The Mac app could open a colour made of several custom properties, such as `rgb(var(--r), var(--g), var(--b))`, as black, in one opening and not in the next;** it now reads every one of them, every time. In every app: a custom property whose value comes out as a word like `inherit`, `initial` or `revert-layer` takes the meaning of that word, and one that goes back to a lower layer gives its lower value to the others that name it. A stylesheet, a `style` or a `var()` that ends inside a bracket, a quote or a `url(` is read as if it were closed there. An `@property` rule keeps its last well-formed `initial-value` and `syntax`, and is no rule if that `initial-value` has a `var()` in it. A shape shown by `<use>` whose own attribute is not valid (a `stroke-width` of `nope`, a `fill` whose `var()` finds nothing) takes the value of its `<use>`.

**Pinned by:** fifteen drawings of `test_fixtures/svg_css/css_cascade.json`, from `r789a_custom_prop_var_css_wide_keywords` to `open_text_is_closed_in_its_rarer_forms`, each drawn by Chrome 159 as its twin without a stylesheet and read by Python, Rust and Swift.

## 2026-12-23 — The swap of the fill and the stroke gives each element its own two colours (every app)

**Affects:** What Shift+X, the arrow beside the two squares and the Color panel's arrow do to a selection, and what the D key and the Default button do. A saved drawing opens as it did.

**What changed.** The swap took the two colours that a new element would get and gave them to everything selected, so each element's own colours were lost. It now exchanges the fill and the stroke of each selected element, gradients too, and in a text those of each range; a second press gives every colour back. A line, and an open path that has one colour, are left as they are. **A closed shape that has a stroke and no fill loses the stroke's width, caps and dashes at the first press, and a second press does not give them back.** With nothing selected the two colours for new elements change places, as before. The Default button and the D key now reset every setting of the Stroke panel with the two colours, in one undo step; the web app's Weight field shows the width that the next line will have.

**Pinned by:** `test_fixtures/operations/swap_paint.json` (every kind of element with both colours, one and none), the swap and reset cases of `test_fixtures/actions/color_actions.json` and `stroke_actions.json`, read by Python, Rust and Swift.

## 2026-12-23 — SVG `<textPath>` `startOffset` length scaled by referenced `<path pathLength>` (every app)

**Affects:** Saved SVG drawings where a `<textPath href="#id">` specifies a non-percentage `startOffset` length and references a `<path>` carrying a `pathLength` attribute.

**What changed.** Previously, `<textPath>` ignored the referenced `<path>`'s `pathLength` attribute when converting a length `startOffset` into a fraction of the path, dividing by the geometric arc length even when `pathLength` was set (and drawing text at the raw length even when `pathLength="0"`). All three ports now transfer the referenced `<path>`'s `pathLength` during path resolution and scale length `startOffset` values by `actual_length / pathLength` (equivalently `startOffset_user_units / pathLength`), while keeping percentage `startOffset` unscaled, treating negative `pathLength` as unset, and omitting text when `pathLength` is zero or invalid with a nonzero length `startOffset` (matching Chrome 159).

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`textpath_startoffset_length_scales_by_pathlength`, `textpath_pathlength_zero_and_invalid_and_negative`), verified 0 px diff in Chrome 159 and read by Python, Rust, and Swift, plus `test_textpath_pathlength_boundary_cases` / `textpath_pathlength_boundary_cases` / `textPathPathLengthBoundaryCases`.

## 2026-12-23 — SVG `<textPath>` `text-anchor` (`middle` and `end`, every app)

**Affects:** Saved SVG drawings using `text-anchor="middle"` or `text-anchor="end"` on `<text>` (or `<textPath>`, `<g>`, or `<style>`) with a `<textPath>` child.

**What changed.** Previously, `TextPath` ignored `text-anchor` on import, omitted it on save, and always started drawing at `startOffset` rather than shifting left by half (`middle`) or all (`end`) of the text's measured advance along the path. All three ports now store `text_anchor` on `TextPath` (`""` = `start`, `"middle"`, `"end"`), preserve it across SVG, canonical JSON, and session binary wire round-trips (omitting it when unset), and the Rust and Swift apps shift the drawn `<textPath>` runs along the path by `-advance / 2` (`middle`) or `-advance` (`end`), matching Chrome 159. The Python Qt app, which is frozen, keeps the anchor and does not draw it.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`textpath_text_anchor_middle_and_end_percent_and_length`), `test_fixtures/expected/binary_wire.json` (`text_path_text_anchor`), and codec/layout/canvas tests (`test_textpath_text_anchor_codec_and_roundtrip`, `textpath_text_anchor_codec_and_roundtrip`, `along_path_shifts_by_text_anchor_middle_and_end`, `letters_off_the_path_are_hidden_and_take_no_click`, `textPathTextAnchorCodecAndRoundtrip`, `textPathTextAnchorCanvasShiftsInkLeft`) across Python, Rust, and Swift.

## 2026-12-23 — CSS custom properties (`--*` / `var()`) inheriting through SVG `<use>` (every app)

**Affects:** Saved SVG drawings where `<use>` references a `<defs>` target, `<symbol>`, visible element, or nested `<use>` whose stylesheet rules, inline `style`, or presentation/geometry attributes contain `var(...)` referencing custom properties declared on `<use>` or its ancestors.

**What changed.** Because the CSS cascade previously resolved `var(...)` once before `<use>` targets were opened, cloned `<use>` instances froze the fallback or `<defs>`-scoped values instead of inheriting custom properties from `<use>` (and `<defs>` targets containing `var(...)` could stay unopened). All three SVG readers (Python, Rust, and Swift) now open `<use>` targets that contain `var(...)`, record each `<use>` element's own computed custom property environment alongside target `var(...)` and custom property declarations, and re-resolve opened `<use>` shadow subtrees against each `<use>` instance's inherited environment while preserving `@property` `inherits: false` semantics and target-local overrides matching Chrome 159.

**Pinned by:** `test_fixtures/svg_css/css_cascade.json` (`r777_use_inherits_from_use_and_two_themes`, `r777_use_themed_group_and_defs_isolation`, `r777_use_symbol_and_visible_target`, `r777_use_attribute_var_and_nested_use`, `r777_use_id_selector_own_override_and_non_inheriting_property`) across Python, Rust, and Swift.

## 2026-12-23 — CSS custom properties (`--*`), `var()`, and `@property` in SVG `<style>` and attributes (every app)

**Affects:** Saved SVG drawings using CSS custom properties (`--name: value`), `var(--name, fallback)` in `<style>` rules (including inside `@media`, `@supports`, `@layer`, `@scope`, and CSS nesting), inline `style`, or presentation/geometry attributes (including `<stop stop-color="var(...)">`), and `@property` registrations (including inside `@media`, `@supports`, `@layer`, and `@scope`).

**What changed.** Custom property declarations and `@property` rules were previously dropped during SVG import, and `var(...)` declarations failed validation and were ignored. All three SVG readers (Python, Rust, and Swift) now preserve case-sensitive custom properties (including empty values and CSS escapes), inherit them at computed-value time, resolve `var(...)` and nested fallbacks with cycle detection (marking all cycle participants guaranteed-invalid) and invalid-at-computed-value-time (`unset` / geometry initial) rollback, support `revert-layer` on custom properties and `var()` fallbacks across cascade layers, support partial value substitution across colors, lengths, geometry, transforms, and gradient stops, and honor `@property` `syntax`, `inherits`, and `initial-value` rules (ordered by cascade layer) matching Chrome 159.

**Pinned by:** `test_fixtures/svg_css/css_cascade.json` (`r743_css_var_basic_fallback_inheritance_and_inline`, `r743_css_var_cycles_iacvt_empty_and_keywords`, `r743_css_var_partial_values_geometry_transforms_and_stops`, `r743_css_at_property_registration_and_inheritance`, `r743_css_var_must_not_act_and_token_boundaries`, `r743v2_chain_and_ring_600_iterative`, `r743v2_cycle_three_with_chord`, `r743v2_custom_prop_valid_braces_cdo_and_bad_url_var`, `r743v2_wide_keywords_escapes_env_attr_and_attr_d`, `r743v2_property_missing_var_and_cycle_take_inherited`, `r743v2_property_length_at_declarer_and_strict_types`, `r743v2_property_bad_syntax_wide_initial_and_comment`, `r743v3_var_in_media_supports_layer_scope_and_nesting`, `r743v3_custom_prop_layers_revert_layer_and_at_property`) across Python, Rust, and Swift.

## 2026-12-23 — A reopened session keeps a text's tracking, kerning, caps and scales (every app)

**Affects:** Any text, or text on a path, that was open when the web page was loaded again or the Mac app was quit and started again. SVG files were never affected.

**What changed.** Both apps keep the open documents in their own compact format between two runs, and twelve settings of a text had no place in it: capitals (`text-transform`), small capitals, baseline shift, leading, tracking, language, anti-aliasing, character rotation, the horizontal and the vertical scale, kerning, and the alignment of a point text (`text-anchor`). They came back at their defaults, so a line of tracked capitals was drawn as plain letters. They have a place now. A session that an older version saved still opens, without the settings it never held.

**Pinned by:** `test_fixtures/expected/binary_wire.json` (`text_settings`, the same bytes in the reference, Rust and Swift), and in each of the three a test that asks every field of every kind of element for its place: `BinaryKeepsEveryFieldTest`, `every_field_of_every_element_comes_back`, `everyFieldOfEveryElementComesBack`.

## 2026-12-23 — URL percent-decoding and tab/newline stripping in SVG link fragment IDs (every app)

**Affects:** Saved SVG drawings whose same-document fragment references (`fill`/`stroke`/`clip-path`/`mask` `url(#...)`, gradient `href`/`xlink:href`, `<use href>`, or `<textPath href>`) use URL percent-escapes (`#a%20b`, `#%67`, `#%C3%A9`), leading double `#` (`##h`), or embedded tabs/line ends (`#g&#10;h`, `#g&#9;h`), or that have an element whose literal `id` contains `%20`.

**What changed.** Previously, each link site stripped `#` and matched the raw fragment text directly, so `#a%20b` failed to find `id="a b"`, `#%C3%A9` failed to find `id="é"`, `#g&#10;h` failed in `href`, `##h` stripped both `#` characters on gradient `href`, and `#a%20b` erroneously matched a literal `id="a%20b"`. All three ports now resolve same-document links through one shared URL fragment decoder (`_link_fragment_id` / `link_fragment_id` / `linkFragmentId`) that strips ASCII tabs and line ends, trims surrounding SVG whitespace, removes one leading `#`, percent-decodes valid `%XX` hex escapes on UTF-8 bytes (preserving broken `%` sequences verbatim, with ISO-8859-1 fallback on non-UTF-8 byte sequences, matching Chrome 159), while unquoted `url()` continues to reject raw whitespace and line ends.

A saved copy (`<use href>`) escapes what would be read otherwise: a `%` before two hex digits is written `%25`, and a space at the end of an id `%20`. A drawing saved before this change, whose id holds such a `%` itself, loses its live copy when it is opened again, as it already did in a browser.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`link_fragment_url_decode_paint`, `link_fragment_url_decode_paint_literal_percent_miss`, `link_fragment_url_decode_gradient_href`, `link_fragment_url_decode_use`, `link_fragment_url_decode_textpath`), each verified 0 px diff in Chrome 159 and read by Python, Rust, and Swift, plus `link_fragment_id_edge_cases` / `linkFragmentIdEdgeCases` across all three ports, and `test_fixtures/svg_save/default_attrs_idempotence.json` (`a_link_*`) for the saved copy.

## 2026-12-23 — SVG case-insensitive `URL(...)`, quoted `)` in `url('#id')`, and `stop-opacity`/`stop-color="inherit"` (every app)

**Affects:** Saved SVG drawings using uppercase or mixed-case `URL(#id)` references in `fill`, `stroke`, `clip-path`, or `mask`; quoted `url('#a)b')` / `url("#a)b")` fragment identifiers containing a closing parenthesis; or gradient `<stop>` elements with `stop-opacity="inherit"` / `stop-color="inherit"`.

**What changed.** Previously, `url(...)` parsers matched lowercase `url(` only and split at the first `)` without respecting quotes (and style settling stripped quotes from `url(...)` values), causing uppercase `URL(#id)` and quoted `)` identifiers to fall back or drop; and `<stop stop-opacity="inherit">` / `stop-color="inherit"` ignored the parent gradient's `stop-opacity` / `stop-color` and fell back to `1.0` / black. All three ports now parse `url(...)` case-insensitively with quote-aware closing parenthesis handling across paint, clip-path, and mask references (while rejecting unquoted `)` tokens), preserve quotes through style settling, and inherit computed `stop-opacity` and `stop-color` from the immediate parent element on gradient stops.

The address in a `url(...)` is read as CSS writes it: an escape (`url(#a\)b)`, `\29`) is the letter it stands for, spaces inside the quotes are not part of the id, and the end of the value closes a bracket or a quote left open. A stop that inherits a `stop-color` of `currentColor` takes the word, so its own `color` answers it.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`url_uppercase_and_mixed_case_paint_and_clip`, `url_quoted_id_with_close_paren_fill_stroke_clip_and_fallback`, `url_unquoted_close_paren_rejected_keeps_inherited_paint`, `stop_opacity_inherit_from_gradient_attr_style_and_chain`, `stop_color_inherit_from_gradient`, `url_with_escapes_spaces_and_no_closing_bracket`, `url_with_escapes_in_a_clip_and_a_mask`, `a_stop_that_inherits_currentcolor_takes_the_word_and_not_the_colour`), each verified 0 px diff in Chrome 159 and read by Python, Rust, and Swift.

## 2026-12-23 — SVG `<textPath>` applies referenced `<path>` transforms (every app)

**Affects:** Saved SVG drawings containing `<text><textPath href="#id">` where the referenced `<path>` carries its own `transform` attribute or CSS transform properties (`transform`, `translate`, `rotate`, `scale`, `transform-origin`, `transform-box`, including paths inside `<defs>` or styled via `<style>`).

**What changed.** Previously, `<textPath href="#p">` copied only the referenced path's raw `d` attribute and ignored the path's own transform, leaving the letters positioned along the untransformed path. All three ports now settle the referenced `<path>`'s own transform in its tree context (honoring ancestor `font-size`, inner `<svg>` viewBox percentages, `transform: inherit`, `transform-box: fill-box|stroke-box`, and ignoring ancestor `<g>` transforms and transforms on a `display="none"` path, matching Chrome 159), map the path commands through that transform, and compute `startOffset` (both length and percentage) along the transformed path.

The transform counts only where a browser lays the path out. A path that a `<switch>` did not choose, that stands under a condition that is not met, or in a `<title>`, a `<foreignObject>` or an unknown element, still lends its line, without its transform.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`textpath_path_transform_attr_translate`, `textpath_path_transform_attr_rotate_and_scale`, `textpath_path_css_transform_and_translate`, `textpath_path_css_rotate_fill_box_and_scale`, `textpath_path_in_defs_and_stylesheet_rule`, `textpath_path_group_transform_ignored_and_text_transform_on_top`, `textpath_path_start_offset_px_and_percent_on_scaled_path`, `textpath_path_transform_inherit_em_and_arc_reflection`, `textpath_path_display_none_transform_none_stroke_box_and_inner_svg`, `textpath_path_attribute_transform_counts_only_where_the_path_is_laid_out`, `textpath_path_style_transform_counts_only_where_the_path_is_laid_out`), each verified 0 px diff in Chrome 159 and read by Python, Rust, and Swift.

## 2026-12-23 — Per-tspan stroke on Text and TextPath (every app) (#1513)

**Affects:** Saved SVG drawings with `stroke` or `stroke-*` attributes on `<tspan>` elements inside `<text>` or `<textPath>` (including `stroke="none"` inside stroked text, a stroked `<tspan>` inside unstroked text, inherited stroke properties, and explicit resets such as `stroke-dasharray="none"`, `stroke-linecap="butt"`, `stroke-linejoin="miter"`, `stroke-opacity="1"`, `stroke-dashoffset="0"`, or `stroke-miterlimit`), as well as stroked underlines and strike-throughs on text.

**What changed.** `<tspan>` previously had no `stroke` field of its own, so per-range stroke attributes were ignored on open, dropped on save, and never painted. All three ports now store a three-state `Tspan.stroke` (`inherit` / explicit `"none"` / full `Stroke` without arrowheads), resolve SVG per-property inheritance and uniform stroke lifting across differing fills on import, emit every property differing from the parent `<text>` (including explicit SVG initial resets and `stroke-miterlimit`) on save, encode slot 52 in the binary format and additive `"stroke"` in canonical test JSON and clipboard JSON, paint each range's fill then stroke in turn (and fill + stroke underlines before letters and strike-throughs after letters using whoever declared `text-decoration`), and support object-selection Stroke summaries (property by property) and Stroke/Color panel edits per `TSPAN.md`.

A `<text>` that says its paint and font in the form this app saves (`fill="none"`, `stroke="rgb(…)"`) was also taken for one of its own files, and a range in it that said `currentColor`, a unit, a `style` or a range inside a range lost what it said. The ranges are asked too now.

A range of a type on a path is painted in its own fill; it was painted in the text's, though the file kept its colour. An underline stands under its letters, which shows where it is stroked or translucent.

**Pinned by:** `test_fixtures/paint/stroked_text.json` (`tspan_own_stroke_in_unstroked_text`, `tspan_stroke_none_in_stroked_text`, `tspan_two_runs_distinct_strokes`, `tspan_stroke_only_hollow`, `tspan_two_runs_overlap_second_over_first`, `underline_under_its_letters`, `strike_through_over_its_letters`, `text_path_range_fill`, `text_path_range_fill_in_a_hollow_text`), `test_fixtures/svg_css/spellings.json` (`tspan_stroke_property_inheritance_and_resets`, `tspan_stroke_uniform_lifts_across_differing_fills`, `tspan_stroke_width_without_paint_is_unset_and_nested_inherits`), and `test_fixtures/svg_save/default_attrs_idempotence.json` (`tspan_stroke_*`) across Python, Rust, and Swift. And `a_range_in_a_text_said_in_our_own_form_is_read_as_any_other` in `test_fixtures/svg_css/spellings.json`.

## 2026-12-23 — SVG stylesheets: `@media`, `@supports`, `@layer`, `@scope`, CSS Nesting, and `<style media/type>` (every app)

**Affects:** Saved SVG drawings using `<style media="...">`, `<style type="...">`, `@media`, `@supports`, `@layer` (with sublayers, reversed `!important` layer ordering, and `revert-layer`), `@scope` (explicit, donut `to (...)`, implicit, and scope proximity), or CSS Nesting (including `&`, implicit descendant/leading combinators, mixed declaration/rule ordering, and nested at-rules).

**What changed.** Previously, `@media`, `@supports`, `@layer`, `@scope`, and nested CSS rules were skipped whole, and `<style media="print">` or non-CSS `<style type="text/x">` sheets were applied unconditionally. All three SVG readers (Python, Rust, and Swift) now filter `<style>` by exact ASCII `type` (`""`/`text/css`) and `media` query list, evaluate `@media` (types, Kleene 3-valued logic, range and plain features against the SVG viewport with 16 px initial `em`/`rem`, and fixed screen-device features), `@supports` (declarations, custom properties, `var()`, `and`/`or`/`not`, `font-tech()`, `font-format()`, `at-rule()`, and strict `selector()`), `@layer` (document-wide layer order, sublayers, reversed `!important` precedence, and `revert-layer` across normal and `!important` tiers), `@scope` (start/limit matching, nested `@scope` chains, `:scope`/`&`, implicit parent scope, and cascade proximity), and CSS Nesting matching Chrome 159. `@import` remains unsupported (skipped, since SVG imports do not fetch external stylesheets).

**Pinned by:** `test_fixtures/svg_css/css_cascade.json` (`r742_style_media_and_type_attrs`, `r742_at_media_types_features_ranges_logic`, `r742_at_media_viewport_vs_viewbox`, `r742_at_supports_decls_logic_and_selector`, `r742_at_layer_ordering_sublayers_important_and_revert`, `r742_css_nesting_selectors_specificity_and_order`, `r742_css_nesting_with_at_rules`, `r742_at_scope_donut_implicit_and_proximity`, `r742v2_nested_scope_start_selector`, `r742v2_logic_keywords_no_space_function_token`, `r742v2_important_revert_layer_rollback`, `r742v2_bare_decl_in_at_rule_inside_scope`, `r742v2_css_comment_word_separator`, `r742v2_unknown_fn_strict_selector_screen_media_and_supports_props`) and timed deep-nesting/layer tests (`test_css_nesting_and_layers_cost_bounded` / `css_nesting_and_layers_cost_bounded` / `cssNestingAndLayersCostBounded`) across Python, Rust, and Swift.


## 2026-12-23 — CSS/SVG ASCII whitespace trimming across all SVG readers (every app)

**Affects:** Saved SVG drawings containing non-ASCII Unicode whitespace characters (such as U+00A0 NBSP, U+2003 em space, U+2028 line separator, U+0085 NEL, or U+3000 ideographic space) in `<style>` rules, inline `style` declarations, paint/color values, `url()` / `href` references, or SVG presentation and container attributes.

**What changed.** Generic Unicode whitespace trim/split calls (`.strip()`, `.lstrip()`, `.trim()`, `.trimmingCharacters(in: .whitespacesAndNewlines)`) previously stripped non-ASCII Unicode whitespace in CSS rules, declaration values, `!important`, inline styles, paint/color/URL parsing, `display`, `visibility`, `overflow`, `class`, `href`, and clip/mask unit attributes. Chrome and CSS Syntax Level 3 treat only the five ASCII whitespace code points (`U+0020`, `U+0009`, `U+000A`, `U+000C`, `U+000D`) as whitespace and treat non-ASCII whitespace as identifier characters. All three SVG readers (Python, Rust, and Swift) now use ASCII SVG/CSS whitespace trimming throughout.

**Pinned by:** `test_fixtures/svg_css/css_cascade.json` (`r756_css_unicode_ws_not_space_in_stylesheet`, `r756_css_unicode_ws_in_inline_style_and_paint_attrs`, `r756_svg_unicode_ws_in_display_overflow_href_and_units`) across Python, Rust, and Swift.

## 2026-12-23 — CSS Color 4 and Color 5 syntax in SVG import (every app)

**Affects:** Saved SVG drawings using CSS Color 4/5 colors in `fill`, `stroke`, `color`, `stop-color`, or `<style>` declarations: `hsl()`/`hsla()` with `rad`/`grad`/`turn` angles or `none`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color(...)` (`srgb`, `srgb-linear`, `display-p3`, `a98-rgb`, `prophoto-rgb`, `rec2020`, `xyz`, `xyz-d65`, `xyz-d50`), `color-mix()` (all rectangular and polar spaces with `shorter`/`longer`/`increasing`/`decreasing hue`), `light-dark()`, relative color syntax (`rgb(from ...)`, `hsl(from ...)`, `hwb(from ...)`, `lab(from ...)`, `lch(from ...)`, `oklab(from ...)`, `oklch(from ...)`, `color(from ...)`), `calc()`/`none` channel components, and CSS Color 4 system colors (`CanvasText`, `Canvas`, `ButtonFace`, etc.).

**What changed.** Those color expressions were previously unrecognized and fell back to black or ignored declarations. All three ports now parse and convert CSS Color 4 and Color 5 values matching Chrome 159: intermediate wide-gamut colors stay uncut in their own space (carrying CSS `none`/powerless components) through nested `color-mix()` and relative color expressions, clipping to sRGB `[0, 1]` only at the final paint output, with premultiplied-alpha and powerless-hue `color-mix()`, light-scheme `light-dark()` and system colors, and legacy comma-syntax validation. A percentage in a sum (`calc()`, `min()`, `max()`, `clamp()`) is a kind of its own, as in a browser: it is never added to a number, the comma forms of `rgb()` and `hsl()` ask a sum what it is, and a `color-mix()` weight that is a sum is cut to 0 to 100 %. A mix whose two weights are zero is transparent.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`color4_hsl_angle_units_and_none`, `color4_hwb_and_invalid_comma`, `color4_lab_and_lch`, `color4_oklab_and_oklch`, `color4_color_function_spaces`, `color5_color_mix_spaces_and_hue_modes`, `color5_light_dark_and_system_colors`, `color5_relative_colors_and_calc_channels`, `css_color4_wide_gamut_mix_and_relative_uncut`, `css_color4_nested_mix_and_none_carry`, `css_colour_percentages_in_a_sum`) across Python, Rust, and Swift.

## 2026-12-23 — SVG import: CSS `translate`/`rotate`/`scale`, `<tspan display="none">`, `systemLanguage`, foreign XML namespaces, `text-decoration-line`, and `pathLength` (every app)

**Affects:** Saved SVG drawings using CSS individual transform properties (`translate`, `rotate`, `scale`), `<tspan>` elements with `display: none`, `systemLanguage` conditional processing attributes (standalone or inside `<switch>`), foreign-namespace XML elements, CSS `text-decoration-line`, or `pathLength` on dashed shapes.

**What changed.** CSS `translate`, `rotate`, and `scale` properties now compose with `transform` around `transform-origin` in CSS Transforms 2 order (`translate * rotate * scale * transform`), honoring `transform-box: fill-box` percentages and rejecting an angle with no unit in `rotate`, a bare 0 too. `<tspan>` elements with `display: none` are omitted while preserving surrounding text runs (still preserving the app's own `<tspan display="none">&#10;</tspan>` line-end markers). `systemLanguage` matches English tags (`en`, `en-*`), and a drawn element in another language, or one that asks for an extension other than XHTML and MathML (`requiredExtensions`; ARCH.md, *The laws of opening a file*), is left out both standalone and inside `<switch>`; clips, masks, gradients, markers and patterns are not asked. Foreign-namespace XML elements (outside SVG and app/Inkscape/Sodipodi metadata) are ignored, but for a web page's own `<style>`. A shape inside something that is left out is still drawn by a `<use>` that names it, and a text still follows a path in there; a `<use>` of the thing left out draws nothing. CSS `text-decoration-line` is validated and cascaded with `text-decoration`. Shapes with a positive `pathLength` scale their `stroke-dasharray` and `stroke-dashoffset` by `actual_length / pathLength` (a negative one is ignored; one that is zero or no number makes the line solid, as in a browser). Previously, these properties and attributes were ignored or left foreign-namespace/non-matching elements drawn.

**Pinned by:** `test_fixtures/svg_css/css_transform.json` (`css_individual_translate_rotate_scale`, `css_individual_transforms_compose_with_transform_and_origin`; and one pair for every form of each property; 131 cases) and `test_fixtures/svg_css/spellings.json` (`tspan_display_none_omitted`, `system_language_and_foreign_namespace_ignored`, `text_decoration_line_property`, `path_length_scales_dasharray_and_dashoffset`, and pairs for every shape's length, a length of nothing, the conditions by kind of element, a page's own style, a hidden run, and what is left out but found by its name; 309 cases), each verified against Chrome 159 and read by Python, Rust, and Swift.

## 2026-12-23 — Opaque `<tspan>` ranges in translucent text save `fill-opacity="1"` (every app)

**Affects:** Saved SVG drawings containing a `<text>` or `<textPath>` with a non-opaque `fill-opacity` (less than 1) and an inner `<tspan>` range whose own fill is opaque (`fill-opacity="1"`).

**What changed.** The SVG writer previously omitted `fill-opacity="1"` on every `<tspan>`, so when saved and opened in browsers or other SVG editors, an opaque range inside a translucent `<text>` or `<textPath>` inherited the parent's `fill-opacity` and painted half-transparent. All three ports now emit `fill-opacity="1"` on opaque `<tspan>` fills whenever the enclosing `<text>` or `<textPath>` emits a non-1 `fill-opacity`, while continuing to omit `fill-opacity` on opaque texts and keeping the reader backwards-compatible with older saved files.

**Pinned by:** `test_fixtures/svg_save/default_attrs_idempotence.json` (`tspan_opaque_fill_in_translucent_text`, `tspan_opacity_one_only_in_translucent_text`, `tspan_opaque_fill_in_rgba_translucent_text`, `tspan_near_one_fill_opacity_in_translucent_text`, `tspan_opaque_fill_in_zero_opacity_text`, `tspan_opaque_fill_in_near_one_text_omits_fill_opacity`, `tspan_translucent_fill_in_translucent_text`, `tspan_opaque_fill_in_translucent_text_path`, `tspan_opaque_fill_in_opaque_text_omits_fill_opacity`, `tspan_none_fill_in_translucent_text_omits_fill_opacity`) across Python, Rust, and Swift.

## 2026-12-23 — Infinite `calc()` angles, finite `calc()` length clamping, and bracket-aware inline style splitting (every app)

**Affects:** Saved SVG drawings using infinite `calc()` angles (such as `rotate(calc(infinity * 1deg))`, `rotate(calc(-infinity * 1deg))`, or `rotate(calc(1deg / 0))`), large finite `calc()` lengths above Blink's layout maximum (`33554428px`), or inline `style` attributes containing an unclosed function before a semicolon (such as `style="width:calc(10px; height:5px"`).

**What changed.** Infinite `calc()` angles previously saturated to `±33554428` degrees (rotating shapes by 268°/92°), finite `calc()` lengths above `33554428` were left unclamped, and several inline-style helpers split on bare `;` without respecting open parentheses. All three ports now evaluate infinite `calc()` angles as `0` degrees, clamp finite `calc()` lengths to `[-33554428, 33554428]` matching Chrome 159, and split inline style declarations with the bracket-aware CSS splitter.

**Pinned by:** `test_fixtures/svg_css/css_geometry.json` (`calc_infinite_angle_is_identity`, `style_open_func_before_semicolon_drops_decl`, `calc_huge_finite_length_clamps_to_layout_max`) across Python, Rust, and Swift.

## 2026-12-23 — CSS attribute, functional, structural, sibling, namespace, and escaped selectors (every app)

**Affects:** Saved SVG drawings styled with `<style>` or inline `style` using attribute selectors (`[attr]`, `=`, `~=`, `|=`, `^=`, `$=`, `*=`, `i`), functional pseudo-classes (`:not()`, `:is()`, `:where()`, `:has()`, `:lang()`, `:dir()`, `:-webkit-any()`), structural pseudo-classes (`:first-child`, `:last-child`, `:only-child`, `:first-of-type`, `:last-of-type`, `:only-of-type`, `:nth-child()` including `of S`, `:nth-last-child()`, `:nth-of-type()`, `:nth-last-of-type()`, `:empty`, `:root`, `:scope`, `:defined`), sibling combinators (`+`, `~`), `@namespace` and namespace-qualified type selectors (`svg|rect`, `*|rect`, `|rect`), or CSS backslash escapes in selector identifiers and property names.

**What changed.** Those selectors and escaped property names were previously dropped, leaving elements unstyled. All three ports now decode CSS identifier/string escapes, parse `@namespace` declarations (respecting CDO/CDC `<!--`/`-->`, late-`@namespace` ordering after valid rules and block at-rules, and escapes in `url()`), snapshot the element tree iteratively with `(namespace, local_name)` attributes (unprefixed `id`/`class` only, `xmlns` excluded, ASCII-only class whitespace and `i` case folding), and evaluate CSS Selectors Level 4 matching iteratively per combinator step in O(N) with zero recursion (including `:where()` zero specificity, `:is()`/`:-webkit-any()` forgiving lists, unforgiving `:not()`/`:has()` and top-level lists, chained `:has(+ ...)` sibling combinators, default-namespace omission inside `:is()`/`:where()`/`:has()`, Chrome 159's extended pseudo-class/pseudo-element set, `An+B` escapes and 32-bit clamping, and `:nth-child(... of ...)` without a trailing space).

**Pinned by:** `test_fixtures/svg_css/css_cascade.json` across Python (`test_svg_css_cascade_corpus`), Rust (`svg_css_cascade_corpus`), and Swift (`svgCssCascadeCorpus`).

## 2026-12-23 — A colour swatch is worked by the keyboard (every app)

**Affects:** The Color panel, the recent colours of the Swatches panel, the fill and stroke squares of the toolbar, and the swatch in Artboard Options and in Layer Options, for a person who works by the keyboard or with a screen reader. No saved drawing changes.

**What changed.** A colour swatch that does something when it is clicked is a button now: Tab stops on it, Space does what the click does (Enter too, on the web and on Windows), and a screen reader calls it a button by its name. Before, the Color Picker of Artboard Options could be opened by the mouse alone. An empty slot of the recent colours is no stop and does nothing. The swatches of a library, which are a list, are still chosen by the mouse alone.

**Pinned by:** `test_fixtures/algorithms/swatch_press.json`, ten cases that the reference, Rust and Swift read, and the "row 752" cases of `prototypes/sb_winui_tests`. The keys were pressed in the web app; no test in CI presses them.

## 2026-12-23 — SVG gradient edge cases: `<tspan>` empty/singular gradient fill, percentage `stop-opacity`, `url(#id) currentColor` fallback, text stroke ramps, and `hsl()` stop precision (every app)

**Affects:** Saved SVG drawings using a `<tspan>` filled with a 0-stop, singular, or missing `url(#id)` gradient without fallback; `<stop stop-opacity="50%">` presentation attributes; `url(#id) currentColor` fallbacks on shapes, strokes, or text; `<text>` / `<textPath>` stroked by a multi-stop gradient; or `hsl()` gradient stop colours.

**What changed.** Previously, a `<tspan>` whose `url(#id)` resolved to nothing inherited the parent `<text>` fill instead of painting nothing; attribute `stop-opacity="50%"` was read as `1`; `url(#id) currentColor` dropped its fallback colour; `<text>` / `<textPath>` stroked by a multi-stop ramp painted black instead of taking the first stop's colour like text fill; and `hsl()` stops quantized to 8 bits on 1-stop/degenerate gradients in Python/Swift while multi-stop ramps kept unquantized floats in Rust. All three ports now match Chrome 159 and each other across all five cases: every stop colour is rounded to 8 bits a channel when a file is opened, but for a gradient of one stop, which becomes a plain paint with the exact colour (`transcripts/GRADIENT.md`, Stop fields).

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`tspan_empty_or_singular_gradient_paints_none_not_parent_fill`, `stop_opacity_percent_attribute_and_hsl_stop_precision`, `url_fallback_currentcolor_on_fill_stroke_and_text`, `text_stroke_multi_stop_ramp_takes_first_stop_color`, `url_fallback_currentcolor_takes_the_colour_said_nearest`, `stop_opacity_reads_a_percent_and_a_calc_and_drops_a_bad_word`, `an_hsl_stop_keeps_its_colour_where_one_colour_is_painted`) across Python, Rust, and Swift.

## 2026-12-23 — Degenerate SVG gradients: 1-stop, zero-vector/zero-radius (`pad`/`repeat`/`reflect`), and empty `objectBoundingBox` (every app)

**Affects:** Saved SVG drawings filled or stroked with a standard `<linearGradient>` or `<radialGradient>` that has 0 stops, 1 stop, a zero-length vector (`x1 == x2 && y1 == y2`), a non-positive radius (`r <= 0`), a singular `gradientTransform`, or `objectBoundingBox` units on a flat shape (zero width or zero height).

**What changed.** Previously, 1-stop and zero-length/zero-radius gradients were dropped or left unpainted, and `objectBoundingBox` gradients on flat shapes (such as horizontal/vertical `<line>` or `<path>` strokes) still tried to paint a gradient or placeholder black stroke. All three ports now share one standard-gradient reader across shapes and text matching Chrome 159:
- Empty `objectBoundingBox` (`w <= 0 || h <= 0`) or singular `gradientTransform` (`|det| <= 1e-12`) cannot apply and falls back to any trailing `url(#id) <fallback>` colour (or `none` without fallback), while `userSpaceOnUse` still paints flat shapes.
- 0-stop gradients paint as `none` (overriding any fallback colour).
- 1-stop gradients paint as solid paint of that stop (combining `stop-opacity` and `fill-opacity`/`stroke-opacity`).
- Zero-length linear vectors and `r <= 0` radial gradients paint as the last stop for `spreadMethod="pad"`, or the unpremultiplied per-channel average of the stop ramp over `[0, 1]` for `spreadMethod="repeat"` / `"reflect"`.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (`gradient_one_stop_paints_solid_color`, `gradient_zero_length_vector_and_zero_radius_paint_last_stop`, `gradient_zero_vector_and_zero_radius_repeat_reflect_average_ramp`, `gradient_object_bbox_empty_shape_falls_back_while_user_space_paints`) across Python, Rust, and Swift; five horizontal-line stroke-gradient cases in `test_fixtures/paint/strokes.json` were updated from default `objectBoundingBox` to `gradientUnits="userSpaceOnUse"` to match SVG 2 and rows 58–60 beside them.

## 2026-12-23 — CSS `calc()` extensions, small/large/dynamic/logical viewport units, and XML `transform-origin` 3rd `calc()` refusal (every app)

**Affects:** Saved SVG drawings using CSS `min()`, `max()`, `clamp()`, `-webkit-calc()`, `pi`/`e`/`infinity`/`-infinity`/`NaN` calc constants, `svw`/`svh`/`lvw`/`lvh`/`dvw`/`dvh`/`vi`/`vb` (and `svmin`/`svmax`/`svi`/`svb`/`lvmin`/`lvmax`/`lvi`/`lvb`/`dvmin`/`dvmax`/`dvi`/`dvb`) viewport units, unclosed `calc(`/`min(` at EOF of an attribute or `style`, division by zero in `calc()` expressions, or a 3rd `calc()` value in the XML `transform-origin` attribute.

**What changed.** Those CSS Values & Units 4 math functions, constants, viewport units, EOF-closed math functions, and divisions by zero were previously rejected so fallback values stood instead; they now evaluate like Chrome 159 (with `min`/`max`/`clamp` propagating `NaN` to `0` at top level and top-level `±inf` saturating to `±33554428px` / `[0, 1]` for opacity). Conversely, a 3rd `calc()` value in the XML presentation attribute `transform-origin` is now refused to match Chrome 159 while CSS `style="transform-origin: ..."` continues to accept it.

**Pinned by:** `test_fixtures/svg_css/css_geometry.json` (`calc_min_max_clamp`, `calc_webkit_calc`, `calc_constants_pi_e_and_refused_neg_pi`, `viewport_units_sv_lv_dv_and_logical_vi_vb`, `calc_left_open_at_end_of_style_and_attr`, `calc_division_by_zero_saturates_like_chrome`), `test_fixtures/svg_css/css_transform.json` (`transform_calc_min_max_clamp_pi_e_and_webkit`, `transform_origin_attribute_refuses_third_calc_value`), and `test_fixtures/svg_css/spellings.json` (`css_opacity_and_stroke_calc_extensions`) across Python, Rust, and Swift.

## 2026-12-23 — A round of Tab no longer stops at empty places (Windows)

**Affects:** The Windows app worked by the keyboard or with a screen reader. No saved drawing changes.

**What changed.** A round of Tab met four stops that showed nothing and had no name, one in each pane, and one at an icon of the Layers panel. Tab stops now at the canvas, which is called Canvas, and once in a panel that has keys of its own (Layers and Artboards), under the panel's name: the arrows and F2 work from there. The list that chooses a panel is called Panel. One stop with no name is left, in a row of the Layers panel.

**Pinned by:** `panel_list_says_which_panels_bind_keys_of_their_own`, `panel_list_says_which_panel_files_have_a_keyboard` (Rust) and the "row 746" cases of `prototypes/sb_winui_tests`. The round itself was pressed on a Windows box; no test in CI presses it.

## 2026-12-22 — Enter, Tab and a typed digit in a dialog (Windows)

**Affects:** Every dialog of the Windows app that is worked by the keyboard. No saved drawing changes.

**What changed.** Enter in a dialog that had just opened cancelled it, because the focus stood on its close box; the focus is on the dialog itself now, so Enter is its default button and Tab goes to its first control. Tab stopped once a round at a part of the dialog that has no name; it does not now. Tab into a box selects its text, so a 7 typed over a 0 is 7 and not 70, as on the Mac and the web.

## 2026-12-22 — `letter-spacing` completes joined-script and invisible-character tables (every app)

**Affects:** Saved SVG drawings and text elements with non-zero `letter-spacing` or tracking containing Syriac `U+1DFA`, reversed Arabic/Syriac punctuation (`U+204F`, `U+2E41`), Coptic epact digits (`U+102E1..102FB`), Rumi numerals (`U+10E60..10E7E`), Combining Grapheme Joiner (`U+034F`), Khmer inherent vowels (`U+17B4..17B5`), variation selectors (`U+FE00..FE0F`), or a joiner (`U+200C`/`U+200D`) carrying combining marks.

**What changed.** Those 80 code points and joiner-with-mark clusters still received `letter-spacing` where Chrome 159 (both SVG and Canvas) gives none. They now take no `letter-spacing` across the reference, Rust (including Direct2D), and Swift, reducing full-Unicode standalone mismatches against Chrome 159 from 81 to 1 (standalone `U+202F` NNBSP).

**Pinned by:** `test_fixtures/text_bounds/letter_spacing_graphemes.json` (10 new Chrome-159-verified cases, 50 total, read across Python `test_letter_spacing_follows_grapheme_clusters`, Rust `letter_spacing_follows_grapheme_clusters`, and Swift `letterSpacingFollowsGraphemeClusters`).

## 2026-12-22 — Spaced text breaks optional ligatures on Windows (Windows)

**Affects:** Saved SVG drawings rendered on Windows with non-zero `letter-spacing` or tracking in fonts with standard ligatures (such as `fi` and `ffi` in Calibri, Candara, Constantia, Corbel, Gabriola, and Palatino Linotype).

**What changed.** DirectWrite shaping in `painter/direct2d/text.rs` previously passed no typographic feature list to `GetGlyphs` / `GetGlyphPlacements`, so spaced `ffi` / `fi` remained a single ligature glyph instead of separating into individual letters as in Chrome 159, macOS CoreText, and the PDF exporter. Script runs with non-zero letter-spacing now disable optional ligatures (`liga`, `clig`, `dlig`, `hlig`), while unspaced runs and joined cursive scripts keep their default ligatures and shaping intact.

**Pinned by:** `jas_dioxus::painter::direct2d::text::tests::spaced_ligatures_break_apart_while_unspaced_stay_joined` (Windows Direct2D) and `JasSwift/Tests/Geometry/TextAnchorTests.swift::spacedLigaturesBreakInCoreTextAndMatchChrome` (Mac).

## 2026-12-22 — Indic and Sinhala virama-joined conjuncts shape, space, turn, and follow paths as one piece (every app)

**Affects:** Saved SVG drawings with Indic or Sinhala conjuncts that a font joins across a virama (`Canonical_Combining_Class == 9`, optionally followed by U+200D ZWJ) while UAX #29 counts them as multiple grapheme clusters — such as Kannada `ಕ್ಷ` / `ಸ್ತ್ರೀ` / `ಕನ್ನಡ`, Tamil `க்ஷ` / `ஸ்ரீ`, Gurmukhi `ਸ੍ਰੀ`, and Sinhala `ශ්‍රී` / `ක්‍ෂ` — when drawn on a `<textPath>`, rotated, underlined while rotated, or given `letter-spacing`.

**What changed.** Previously, those conjuncts were split at UAX #29 grapheme boundaries: on a path or under per-glyph rotation each piece was placed and turned separately, `letter_widths` could assign a negative advance to the leading virama cluster or drift on 3-cluster conjuncts (`ಸ್ತ್ರೀ`), and `letter-spacing` was added two or three times where Chrome adds it once. Two clusters are now one letter when the first ends in a virama (a joiner after it aside), the script lets the two join (Tamil `க்ஷ`, `ஸ்ரீ` and `ஶ்ரீ` alone; Sinhala with a joiner; Gurmukhi letters that have a form below; Thai, Lao, Tibetan U+0F84 and Myanmar U+103A never), and the font makes one sign of them: together they are not as wide as the two apart, by more than a thousandth. A pair that a font only sets closer (Tamil `ச்ச`), unjoined pairs (Tamil `க்க`, `த்த`, `ம்ப`; Sinhala `ස්ක`, `ම්ප`) and ZWNJ-separated pairs (`क्‌ष`) remain separate, and font-independent caret boundaries (UAX #29 `cluster_ends`) do not change.

**Pinned by:** `test_fixtures/text_bounds/virama_joined_clusters.json` (24 cases measured in Chrome 159, three with made-up widths, and five texts cut into ranges, read by `workspace_interpreter/tests/test_text_anchor_codec.py::test_virama_joined_clusters_corpus`, `jas_dioxus::cross_language_test::tests::virama_joined_clusters_corpus`, and `JasSwift/Tests/Geometry/TextAnchorTests.swift::viramaJoinedClustersCorpus`).

## 2026-12-22 — A letter that a change of style cuts in two is one letter on the Mac (Mac)

**Affects:** Texts and type on a path in which a new style begins inside a letter: an accent of another weight than its letter (`xe` and a bold `\u0301a`), a flag or a joined picture cut in the middle.

**What changed.** The Mac counted the letters of each range by itself and laid the text out by the letters of the whole. The last letter of such a line was not drawn, the ones after the cut stood off their places, a click could not reach the end, and underlines and later paragraphs began one letter late. Places are counted in the whole text now, as the web, Windows and the reference have them. The letter spacing goes by the whole text too, where it is measured and where type on a path is drawn: a flag cut after its first half lost one spacing.

**Pinned by:** Swift `row719EveryCutOfATextKeepsItsLetters` (104 cuts of six texts), `row719ParagraphAndDecorationsAfterCrossTspanCluster`, `row719MovedHitTestEightPressesNeverLandInsideCluster` and `aCutThroughAFlagOnAPathKeepsEverySpacing`.

## 2026-12-22 — `letter-spacing` leaves joined cursive scripts connected (every app)

**Affects:** Saved SVG drawings and text elements (point text, area text, and type on a path) that apply non-zero `letter-spacing` or tracking to Arabic, Syriac, N'Ko, Mandaic, Mongolian, Phags-pa, or Hanifi Rohingya text (including those scripts' digits and script-specific punctuation, and mixed lines such as `"سلام abc"`).

**What changed.** `letter-spacing` was added after every visible letter whatever its script, which pulled joined letters apart on the Mac, on Windows, in the PDF export and in type on a path, and made boxes too wide on the web. The letters, digits and signs of the seven joined scripts take none now, as in Chrome 159, and keep their joins on the Mac; Latin, Hebrew, Adlam, spaces and marks that stand alone take it as before. One thing still differs from Chrome's SVG: a sign or a digit that belongs to no script (`!`, `(`, `1`) is spaced here where it stands beside joined letters, and Chrome gives it none.

**Pinned by:** `test_fixtures/text_bounds/letter_spacing_graphemes.json` (40 cases across Python `test_letter_spacing_follows_grapheme_clusters`, Rust `letter_spacing_follows_grapheme_clusters` covering bounds, `text_runs::plan`, `path_letter_widths`, `along_path`, and area `painted_box`, and Swift `letterSpacingFollowsGraphemeClusters` plus `coreTextSelectiveKernSkipsJoinedScripts`), and unit tests `test_add_grapheme_spacing_skips_joined_scripts` (Python) and `add_grapheme_spacing_skips_joined_scripts` (Rust).

## 2026-12-22 — `letter-spacing` in percent is resolved against each run's own font size (every app)

**Affects:** Imported SVG files with `letter-spacing` written as a percentage (positive, negative, or `0%`) on a `<g>`, `<text>`, `<tspan>`, `<textPath>`, or CSS style rule.

**What changed.** Percentage `letter-spacing` values were previously dropped (resolved against a zero percentage basis). They now resolve against the letters' own `font-size` and carry as percentages across inheritance so a `<text>`, `<tspan>`, or `<textPath>` at a different font size computes its spacing from its own font size, while `normal`, `initial`, and `0%` on a `<tspan>` reset inherited spacing to zero.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (12 new pairs, `letter_spacing_percent_*`, 234 total, pixel-identical in Chrome 159 at 1:1 scale, read in Python, Rust, and Swift).

## 2026-12-22 — Percentage strokes through inner `<svg>`, deep `<use>` target paint isolation, and deep `<defs>` inner `<svg>` in `em` (every app)

**Affects:** Imported SVG files where a `<g>` hands a percentage `stroke-width`, `stroke-dasharray`, or `stroke-dashoffset` into a nested `<svg>` (shallow or more than 64 groups deep); files more than 64 groups deep where a `<use>` references a live shape or text inside opened groups; and files more than 64 groups deep with an `em`-sized nested `<svg>` inside `<defs>` or `<symbol>`.

**What changed.** Percentage `stroke-width`, `stroke-dasharray`, and `stroke-dashoffset` were previously resolved against the declaring group's viewport diagonal instead of staying as percentages until each painted shape or text settles against its own inner `<svg>` viewport (while sibling non-percentage units such as `1em 20%` still resolve against the declaring group's font size). Deep-group flattening previously stashed only opened `<use>` containers in `<defs>`, so a kept `<use>` target inside opened groups had its ancestors' paint baked onto it before `<use>` expanded; kept `<use>` targets whose parent is opened are now stashed clean in `<defs>` at index 0 first. Finally, an inner `<svg>` inside `<defs>` or `<symbol>` with an unknown (`NaN`) font size is now protected from Tier-2 opening so its `em`/`ex` viewport dimensions resolve against the `<use>` site's font size instead of the root's.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (10 new Chrome-159-verified pairs, 222 total), run by `workspace_interpreter/tests/test_svg_css_cascade.py::test_svg_spellings_corpus`, `jas_dioxus::geometry::svg::tests::svg_spellings_corpus`, and `JasSwift/Tests/Geometry/SvgTests.swift::svgSpellingsCorpus`.

## 2026-12-22 — `:root` in a style sheet, any unit on a gradient, a mask or a text on a path, and a reused shape that inherits a transform (every app)

**Affects:** Imported SVG files whose style sheet speaks of `:root` (also `svg:root`, `:root.big`, `:root > rect`); files with a unit (`em`, `rem`, `px`, `pt`, `cm`) in the places of a gradient, in the region of a `<mask>` or in the `startOffset` of a `<textPath>`; files with a `letter-spacing` on a `<textPath>`; files where what a `<use>` shows says `transform: inherit`.

**What changed.** A rule for `:root` was dropped, and with it the size of letters that every `rem` goes by. A gradient or a mask placed in `em` or `rem`, or that goes by the shape's box and is placed in `px`, `pt` or `cm`, stood where one with no places stands; now each unit is read as Chrome reads it, and an `em` that a gradient takes from another by `href` goes by the letters of the gradient that paints. The letter spacing of a text on a path was kept as written and drawn as if it were in `em`. A reused shape that inherits its transform takes the transform of its `<use>` once more, as the rule says; it was left out, or handed on to shapes inside that had not asked for it.

**Pinned by:** `test_fixtures/svg_css/css_cascade.json` (9 new pairs), `spellings.json` (25) and `css_transform.json` (8), the same picture in Chrome 159 for both sides of each (read in all three languages).

## 2026-12-22 — a turned or scaled group goes by the box of what it draws (every app)

**Affects:** Imported SVG files where a `<g>` has a `transform` in CSS that goes by its box (`transform-box: fill-box` or `stroke-box`, or an origin in percent there), and holds `<defs>`, a `<clipPath>`, a `<marker>` or a `<symbol>`, a turned group, or children with no area.

**What changed.** The shapes inside `<defs>`, `<clipPath>`, `<marker>` and `<symbol>` were counted as if the group drew them, and so was a rectangle or a circle of no size; they no longer are. A turned group inside the group is boxed first and its box is turned, as a browser does it. For `stroke-box`, a child with no area gives way to the others, and when none has any the last one counts.

**Pinned by:** `test_fixtures/svg_css/stroke_box.json`, 26 of its pairs, each placed as Chrome 159 places it (read in all three languages).

## 2026-12-22 — sizes in very deep groups, a symbol's part that inherits, and an underline's thickness in any unit (every app)

**Affects:** Imported SVG files with more than 64 groups inside one another; files where a part of a `<symbol>` says `transform: inherit`; files with a thickness in `text-decoration`.

**What changed.** In a drawing nested more than 64 deep, a `font-size`, `stroke-width`, `stroke-dasharray`, `stroke-dashoffset` or `letter-spacing` in `em` or `rem` on an outer group was worked out from the size of the letters it was handed down to; it now goes by the group that says it. An inner drawing's `width` and `height` in `em` or `rem` went by 16 there, and now go by the letters round it and by the drawing's own size. A part of a symbol that inherits its transform takes it from the `<use>`, so a symbol is cut at its edge where a browser cuts it. `text-decoration` with a thickness in any CSS length unit, or below zero, or in an attribute with no unit, keeps its line; before, the line was dropped.

**Pinned by:** `test_fixtures/svg_css/spellings.json` and `css_transform.json`, 35 new pairs, the same picture in Chrome 159 for both sides of each (read in all three languages).

## 2026-12-22 — a value typed on the Mac while it changed elsewhere is the one that stays (Mac)

**Affects:** The Mac app: a word typed in a panel's or a dialog's text box while the value it shows is changed by something else.

**What changed.** Enter took the typed word and then put the value of before into the box; leaving the box wrote that old value over the typed one. The typed word is entered, shown, and stays. A word that is refused leaves the box showing the value as it is now, no longer the one before it.

**Pinned by:** `aColourTypedWhileTheColourChangedIsTheOneThatStays` and `aHalfTypedWordStaysWhenTheColourChangesFromElsewhere` (Swift).

## 2026-12-22 — `transform-box: stroke-box` uses the stroke's own outline across all three SVG readers

**Affects:** Imported SVG files using `transform-box: stroke-box` (or `border-box`) on stroked `<line>`, `<polyline>`, `<polygon>`, `<path>`, zero-dimension `<rect>`/`<circle>`/`<ellipse>`, or `<g>` elements.

**What changed.** Previously, `transform-box: stroke-box` expanded every shape's fill bounding box uniformly by half the stroke width (`± stroke-width / 2` on all four sides), ignoring stroke direction, `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`, zero-length subpaths, and zero-dimension shapes. All three SVG readers (Python `jas/geometry/svg.py`, Rust `jas_dioxus/src/geometry/svg/foreign.rs`, Swift `JasSwift/Sources/Geometry/SvgForeign.swift`) now compute the bounding box of the stroke's own outline — including `butt`/`round`/`square` caps, `miter`/`round`/`bevel` joins, `stroke-miterlimit` fallback, 180° fold-backs, duplicate vertices, one-point closed `<polygon>` caps, cubic/quadratic/arc offset bounds, coalesced consecutive `MoveTo`s and union with path fill points (`M x y z` / trailing `M` after curves or zero-segment paths), zero-dimension shapes, and skipping zero-width/zero-height group children when non-empty siblings exist — matching Chrome 159 (0 of 6,000 random drawings fail from `stroke-box`/`border-box` alone across seeds `0..3000` and `100000..103000`, down from 41 and 43; and 0 non-curve failures out of 4,000 random strokes in the stroke-edge suite). **Declared limits:** (1) CSS `ex` lengths remain `0.5 em` (the CSS fallback permitted when font metrics are not consulted, accounting for 51 drawings in the 3,000-drawing `100000..103000` seed set), because the reference interpreter has no font file and keeping `0.5 em` guarantees identical placement across machines; (2) stroked curved paths (`C`/`Q`/`A`) can differ by up to ~0.3 px (or more on collinear 180° quadratic fold-backs) because Chrome/Skia reports bounds of its approximate quadratic stroke outline while our readers compute the exact offset curve bounds.

**Pinned by:** `test_fixtures/svg_css/stroke_box.json` (83 twin cases read by Python `test_svg_css_stroke_box_corpus`, Rust `svg_css_stroke_box_corpus`, and Swift `svgCssStrokeBoxCorpus`).

## 2026-12-22 — letter-spacing skips invisible format characters (every app)

**Affects:** Saved drawings with non-zero `letter-spacing` or numeric kerning on text containing invisible Unicode format characters — soft hyphen (`U+00AD`), zero-width space (`U+200B`), word joiner (`U+2060`), BOM (`U+FEFF`), directional marks/embeddings/isolates (`U+061C`, `U+200E`, `U+200F`, `U+202A`–`U+202E`, `U+2066`–`U+2069`), invisible math operators (`U+2061`–`U+2064`), the old format controls (`U+180E`, `U+206A`–`U+206F`), the Hangul fillers (`U+115F`, `U+1160`, `U+3164`, `U+FFA0`), the object replacement character (`U+FFFC`), or standalone `U+200C`/`U+200D`.

**What changed.** `add_grapheme_spacing` (Python, Rust), Direct2D's `spacing_after`, PDF's `PdfPainter::letters`, and Mac's `spacingAfter` previously added a full `letter-spacing` advance to every cluster including invisible format characters (e.g., `"co\u00ADop"` with `letter-spacing: 6px` laid out 6 px wider than Chrome). All three ports now skip letter-spacing on clusters composed solely of invisible format characters, matching Chrome 159 (HTML, canvas, SVG) and CoreText; lines without them are unchanged.

**Pinned by:** `test_add_grapheme_spacing_skips_invisible_format_characters` (Python), `add_grapheme_spacing_skips_invisible_format_characters` and `pdf_letter_spacing_skips_invisible_format_characters` (Rust), and `addGraphemeSpacingSkipsInvisibleFormatCharacters` (Swift).

## 2026-12-22 — CSS `rem` unit resolves against the document root `<svg>` font-size, not the local `em` (every app)

**Affects:** Imported SVG files using `rem` lengths (in `stroke-width`, `stroke-dasharray`, `stroke-dashoffset`, `font-size`, `letter-spacing`, `line-height`, `baseline-shift`, shape coordinates, or CSS `transform` / `transform-origin`) on elements whose `font-size` differs from the root `<svg>` element's `font-size`.

**What changed.** All three SVG readers (Python, Rust, Swift) previously resolved `rem` identically to `em` (using the local element's `font-size`, so `stroke-width: 1rem` beside `font-size: 10px` read as `10px` instead of `16px`). `rem` now resolves against the document root `<svg>` element's settled `font-size` (defaulting to `16px`, and honoring `font-size` attributes, `font` shorthands, inline `style`, and `<style>` rules on the root `<svg>`, while remaining unchanged inside nested `<svg>` elements), matching Chrome 159.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (7 new twin cases, floor 160, read by Python `test_svg_spellings_corpus`, Rust `svg_spellings_corpus`, and Swift `svgSpellingsCorpus`).

## 2026-12-22 — flat 3D CSS transforms, `Q` unit, EOF-closed CSS transform functions, and `transform: inherit` (every app)

**Affects:** Imported SVG files using 3D CSS `transform` functions (`translate3d`, `translateZ`, `rotateX`, `rotateY`, `rotateZ`, `scale3d`, `scaleZ`, `rotate3d`, `matrix3d`), quarter-millimetre `q`/`Q` lengths, an unclosed `)` at the end of a CSS `transform` value, or `transform: inherit`.

**What changed.** Previously, any 3D function name (e.g. `translate3d(5px,6px,0)`, `rotateZ(20deg)`, `translateZ(0)`, `rotateX`/`rotateY`) caused the entire CSS `transform` list to be rejected, `q`/`Q` lengths were refused, an unclosed trailing `)` in CSS `transform` was rejected, and `transform: inherit` kept the element's SVG `transform` attribute instead of inheriting its parent's transform value. All three SVG readers (Python, Rust, Swift) now compose 3D CSS transform lists as a single 4×4 matrix product flattened once to 2D at the end (matching Chrome for 3D lists without `perspective()`), convert `q`/`Q` (`1q = 1/4 mm`), auto-close EOF-truncated CSS transform functions per CSS Syntax 3 §4.3.5/§5.4.8 (respecting escapes, newline-broken strings, and top-level `!important`), and resolve `transform: inherit` from the parent's un-origined transform value using the child's own `transform-origin` and `transform-box` (with `em` against the parent's `font-size`).

**Pinned by:** `test_fixtures/svg_css/css_transform.json` (22 new twin cases, floor 89, read by Python `test_svg_css_transform_corpus`, Rust `svg_css_transform_corpus`, and Swift `svgCssTransformCorpus`).

## 2026-12-22 — a font whose name CSS cannot take bare is saved in quotes (all apps)

**Affects:** Saved drawings with a text whose font has a digit, a point, a bracket or a sign at the wrong place in its name (`Source Sans 3`, `Exo 2`, `.SF NS`, `AT&T Sans`), opened in a browser or another program.

**What changed.** Such a name was written bare, a browser refused the whole attribute, and the text was drawn in the browser's default face. It is written in quotes now, in a text, a range of a text and a type on a path, and read back without them. Every other name is written as it was, and drawings saved before open as they did. A drawing opened from another program loses the quotes around such a name in the font menu, and keeps them around any other.

**Pinned by:** `test_fixtures/svg_css/family_names.json`, read by `test_family_names_corpus` (Python), `family_names_corpus` (Rust) and `svgFamilyNamesCorpus` (Swift).

## 2026-12-22 — a mark set apart from its letter is spaced with it (Windows and Mac)

**Affects:** Letter-spaced text in which a mark is of another font or script than the letter it stands on (Windows), or begins a range of its own (Mac): `x⃗`, a keycap, a picture of two people joined, an accent in bold after a plain letter.

**What changed.** The letter and its mark were given a spacing each, so what follows stood too far on, and the caret on the Mac with it. The two are one letter and are spaced once, as in the web app and in the reference.

**Pinned by:** `a_loose_accent_is_spaced_with_its_letter` and `a_character_that_draws_nothing_can_be_spaced` (Rust, on Windows), `aMarkThatBeginsARangeIsSpacedWithItsLetter` (Swift).

## 2026-12-22 — a cut, a copy or an undo typed in a text box acts on the text (Mac)

**Affects:** The Mac app, with the caret in a panel's or a dialog's text box.

**What changed.** Cmd+X in a text box deleted the selected shapes, Cmd+A selected the whole drawing, and with nothing selected Cmd+C did nothing at all. Cmd+A, C, X, V, Z and Shift+Cmd+Z act on the text of the box now, as they do on the web since the entry below, and so does an Edit command chosen from the menu bar. An undo with no typing to take back is still the drawing's: after Enter, or in a box that was only clicked into, Cmd+Z takes back the drawing's last step. A word taken back with Cmd+Z is not entered by Enter. One limit: with nothing selected in the drawing, Cut and Copy are still grey in the menu bar while the caret is in a box; their keys work.

**Pinned by:** `anEditCommandIsTheTextBoxesAndEveryOtherOneTheApps`, `aChordTypedInATextBoxGoesNoFurtherWhenItEditsText`, `anUndoIsTheTextBoxesOnlyWhileThereIsTypingToTakeBack` and `theHexBoxTakesItsChordsAndGivesTheUndoBackAfterEnter` (Swift).

## 2026-12-22 — non-plain text layout measures by extended grapheme cluster, not Unicode scalar (Rust and Python reference)

**Affects:** Saved drawings containing multi-codepoint grapheme clusters — Indic conjuncts (`क्षि`, `हिन्दी`), ZWJ emoji (`👨‍👩‍👧`), Thai combining stacks (`น้ำ`), or decomposed accents (`é`) — in non-plain text (letter-spaced lines, multi-tspan lines, area text wrapping, centred/right-aligned lines, type on a path, or PDF glyph placement).

**What changed.** `letter_widths` previously measured adjacent pairs of Unicode scalars, causing a multi-scalar grapheme cluster to measure much wider than its shaped glyph (e.g., `👨‍👩‍👧a` 106.7 px vs 46.7 px, `क्षि` 48.4 px vs 30.7 px in Chrome Arial 30), shifting bounds, alignment, wrapping, and carets (Mac Swift already iterated grapheme-cluster `Character`s). Rust (`algorithms/text_layout.rs`) and Python (`jas/algorithms/text_layout.py`) now measure adjacent pairs of extended grapheme clusters (UAX #29), placing each cluster's width on its first scalar and `0.0` on the rest. Where letters are drawn one by one (a turned text, type on a path) the web and Windows draw each with its marks, as the Mac did, and a printed page sets a mark (a Thai vowel) on its letter.

**Pinned by:** `letter_widths_measures_by_grapheme_cluster_not_codepoint` (Rust and Python), `letterWidthsMeasuresByGraphemeCluster` (Swift), and `a_letter_of_several_characters_is_drawn_whole_on_a_path`, `a_letter_of_several_characters_is_turned_whole`, `a_flat_turned_letter_of_several_characters_is_drawn_whole` and `the_marks_of_a_letter_stand_on_it` (Rust).

## 2026-12-22 — a cut, a copy or an undo typed in a text box acts on the text (web)

**Affects:** The web app, with the caret in a panel's or a dialog's text box.

**What changed.** Cmd+X (Ctrl+X) in a text box deleted the selected shapes, and Cmd+A, C, V and Z acted on the drawing too. They act on the text of the box now, as do the keys that move or delete by a word or a line. Save, Open and the other shortcuts stay the app's, and so do all of them when the focus is on a checkbox, a slider or a menu.

**Pinned by:** `a_chord_that_edits_text_is_the_text_boxes_and_the_rest_stay_the_apps` and `a_checkbox_a_slider_and_a_menu_hold_no_text` (Rust).

## 2026-12-22 — SVG transform lists, `points` lists, `data-jas-instance-transform`, and `inline-size` follow browser grammar (every app)

**Affects:** SVG files with stray commas or non-breaking spaces in `transform="..."`, unreadable tokens or stray commas in `<polygon>`/`<polyline>` `points`, malformed `data-jas-instance-transform`, or unitless `inline-size` in `style="..."`.

**What changed.** Transform lists now reject doubled, leading, or trailing commas (inside arguments or between functions) and non-ASCII whitespace such as U+00A0, matching Chrome; `data-jas-instance-transform` requires a closed `matrix(...)` with no trailing text or stray commas across all three readers; unitless `inline-size: 40` is ignored in Rust as in Python and Swift; and `<polygon>`/`<polyline>` `points` drops the entire list on any invalid token, leading comma, or doubled comma (while keeping valid pairs when a list ends with an odd valid number or a single trailing comma).

**Pinned by:** `test_fixtures/svg_css/spellings.json` (read by Rust, Swift, and Python).

## 2026-12-22 — invalid CSS and presentation attribute values no longer clobber good attributes or inherited values, and CSS strings keep `/*...*/`, `}`, and `;` (every app)

**Affects:** Imported SVG files where a CSS declaration (`style="..."` or `<style>`) or child presentation attribute carries an invalid value (trailing decimal point, negative non-negative length, out-of-range `font-weight`, unknown keyword, invalid `font-family`), or where a `<style>` / `style` quoted string contains `/*...*/`, `}`, `;`, or an unescaped line end.

**What changed.** Previously, invalid CSS values overwrote valid presentation attributes, invalid child attributes overwrote inherited parent values across 20 presentation properties (stroke widths/dashes/miter-limits/caps/joins, opacities, fill-rule, font-size/weight/style/variant/family, letter-spacing, text-anchor, text-decoration, baseline-shift, dominant-baseline), `<style>` comment stripping deleted `/*...*/` inside quoted strings, `}` and `;` inside quoted strings prematurely closed rules and split declarations, `d:path('...')` accepted unescaped bare line ends, uppercase CSS keywords were not lowercased for downstream readers, CSS values trimmed U+00A0, opacities outside `[0, 1]` were left unclamped, and lengths with spaces before units were accepted on attributes. All three SVG readers (Python, Rust, Swift) now validate and normalize presentation property values (including CSS `text-decoration` shorthand extraction, lowercasing accepted keywords while preserving family names/URLs/IDs, clamping opacity to `[0, 1]`, ASCII-only whitespace trimming, and rejecting `dominant-baseline: text-top`/`text-bottom` and space-before-unit lengths), scan CSS comments/rules/declarations with CSS Syntax 3 string awareness, and reject bare line ends inside `d:path('...')`, matching Chrome. By choice, the SVG `font-family` **attribute** keeps any non-blank name (such as `Source Sans 3` or `.SF NS`) so drawings previously saved by our apps without quotes reopen with their font intact, while CSS `font-family` (`style` / `<style>`) enforces Chrome's strict grammar.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (42 new twin cases, floor 153, read by Python `test_svg_spellings_corpus`, Rust `svg_spellings_corpus`, and Swift `svgSpellingsCorpus`).

## 2026-12-22 — letter-spacing follows each grapheme cluster, not each codepoint (every app and PDF)

**Affects:** Saved drawings with non-zero `letter-spacing` (or numeric `kerning`) on text containing multi-codepoint grapheme clusters — decomposed accents (`e` + combining acute), Hebrew vowel points, ZWJ emoji sequences, or Indic conjuncts (`क्षि`).

**What changed.** Rust layout, canvas wrapping, type-on-a-path, PDF glyph placement, and the Python reference added `letter-spacing` once per Unicode scalar instead of once per extended grapheme cluster (UAX #29), shifting bounds, caret positions, centred lines, line wraps, and printed PDF glyphs by one extra spacing per combining mark or cluster member (Mac Swift/CoreText already counted grapheme clusters). All active ports and PDF export now apply letter-spacing once per extended grapheme cluster, matching Chrome; text with zero letter-spacing is unchanged.

**Pinned by:** `test_fixtures/text_bounds/letter_spacing_graphemes.json` (read by Rust, Swift, and Python), `pdf_letter_spacing_follows_grapheme_clusters_like_canvas`, and `caret_after_decomposed_accent_matches_chrome_with_letter_spacing` (Rust).

## 2026-12-22 — a number that ends in a point is no number, and a path in CSS is taken whole or not at all (every app)

**Affects:** SVG files edited by hand, or from other programs, with a number such as `30.`
(a point and no digit after it), or with a path in CSS (`d: path("...")`) that has a fault in it
or a letter written as an escape.

**What changed.** `r="30."` was read as 30. A browser does not read it as a number, and now
no app does: the shape is drawn as if the attribute were not written, and the same holds for a
place, a size, an opacity, a dash, a font size and a number in a transform. A path in CSS with a
fault in it was drawn up to the fault; it is now refused whole, as a browser refuses it, and the
shape keeps the path of its `d` attribute. The attribute itself still draws what stands before a
fault. An escape in a CSS path that names a letter by its number (`\4d` for `M`) is read.

**Pinned by:** `test_fixtures/svg_css/spellings.json` and `test_fixtures/svg_css/css_geometry.json`,
read by Rust, Swift, and Python.

## 2026-12-22 — SVG CSS `transform`, `transform-origin`, and `transform-box` are read in every app

**Affects:** SVG files that set `transform`, `transform-origin`, or `transform-box` in inline `style="..."` or `<style>` rules, or set a `transform-origin` presentation attribute on a shape, group, or text element.

**What changed.** CSS `transform`, `transform-origin`, and `transform-box` declarations were previously ignored by all three SVG readers, and `transform-origin` attributes had no effect. All three readers (`jas_dioxus/src/geometry/svg{,/foreign}.rs`, `JasSwift/Sources/Geometry/Svg{,Foreign}.swift`, and `jas/geometry/svg.py`) now evaluate CSS `transform` (`matrix`, `translate`/`translateX`/`translateY`, `scale`/`scaleX`/`scaleY`, `rotate`, `skew`/`skewX`/`skewY`, `none`, and CSS-wide reset keywords with strict CSS unit/comma rules and cascade precedence over the SVG `transform` attribute), `transform-origin` (both presentation attribute and CSS property, keywords/lengths/percentages), and CSS `transform-box` (`view-box`, `fill-box`/`content-box`, `stroke-box`/`border-box`). Invalid CSS declarations are ignored so lower-priority CSS rules or presentation attributes stand.

**Pinned by:** `test_fixtures/svg_css/css_transform.json` (63 Chrome-verified twin cases), executed by `svg_css_transform_corpus` (Rust), `svgCssTransformCorpus` (Swift), and `test_svg_css_transform_corpus` (Python), plus the updated `test_fixtures/svg/css_class_paint{,_inlined}.svg` and `test_fixtures/expected/css_class_paint{,_inlined}.json` goldens.

## 2026-12-22 — text filled with a gradient opens with the gradient's first stop colour (every app)

**Affects:** SVG files that fill `<text>`, `<tspan>`, or `<textPath>` with a standard gradient `url(#id)`.

**What changed.** Text elements do not carry a `fill_gradient` slot in the document model, so `<text fill="url(#g)">`, `<tspan fill="url(#g)">`, and `<textPath fill="url(#g)">` previously opened with `fill = None` and disappeared on canvas and PDF export. All three SVG readers now resolve a standard gradient `url(#id)` on text elements to a solid fill of the gradient's first stop colour (combining `stop-opacity` and `fill-opacity`). Shapes (`<rect>`, etc.) keep their `fill_gradient`, plain coloured text keeps its colour, and unresolved `url(#missing)` references still use their fallback colour or `None`.

**Pinned by:** `test_fixtures/svg_gradients/text_gradient_fill.json`, read by Rust (`svg_text_gradient_fill_corpus`), Swift (`svgTextGradientFillCorpus`), and Python (`test_svg_text_gradient_fill_corpus`).

## 2026-12-22 — lines beginning with Hebrew or Arabic stand left to right on canvas and PDF (Mac)

**Affects:** Text elements whose line starts with a Hebrew or Arabic letter followed by emoji or Latin text (e.g., `שלום 😀 emoji`, `مرحبا world`) on the Mac app's canvas, caret, and exported PDF.

**What changed.** Core Text previously inferred a right-to-left base writing direction from the first strong character, reversing mixed lines (`שלום 😀 emoji` rendered as `emoji 😀 שלום`) and dropping trailing space width after RTL letters during measurement. Text attributes and measurement now set `NSParagraphStyle.baseWritingDirection = .leftToRight` to match SVG's default `direction: ltr` and Chrome; plain Latin and middle-Hebrew lines are unchanged.

**Pinned by:** `JasSwift/Tests/Canvas/BidiWritingDirectionTests.swift` (`hebrewLeadingLineStandsLeftToRightOnCanvasCaretAndPdf`, `arabicLeadingLineStandsLeftToRightOnCanvasCaretAndPdf`, `controlsPlainLatinAndMiddleHebrewDoNotMove`).

## 2026-12-22 — a shape's place, size, radii, and path data given in CSS are read as a browser reads them (every app)

**Affects:** SVG files that set `x`, `y`, `width`, `height`, `cx`, `cy`, `r`, `rx`, `ry`, or `d` (`path("...")` / `none`) via inline `style="..."` or `<style>` rules.

**What changed.** CSS geometry properties were ignored on import, so shapes whose size, position, radii, or path data came from CSS opened at 0 or missed their overrides. All three SVG readers now resolve these ten SVG 2 geometry properties through the CSS cascade (attribute < sheet rule < inline style < sheet `!important` < inline `!important`, on the elements where Chrome reads them: of a drawing only the outermost takes its size from CSS, and a `<use>` takes its place and not its size; an invalid or negative size is ignored). The words `initial`, `unset` and `revert` are the property's first value (0, or no size, or `auto` for a radius), and not the attribute.

**Pinned by:** `test_fixtures/svg_css/css_geometry.json` and `test_fixtures/svg_css/css_cascade.json`, read by Rust, Swift, and Python.

## 2026-12-22 — a printed page holds every script, emoji, and the edge of a letter (web)

**Affects:** PDF files that the web app exports, of a drawing with text in a script the
page's font does not have (Hebrew, Arabic, Chinese and others) or with an emoji, of a text
with a stroke, or of a word with a soft hyphen.

**What changed.** A letter that the page's font does not have was printed as a question mark.
The line, or only the emoji in it, is put on the page as the canvas draws it, as a picture of
288 pixels to an inch, and its words can still be found and copied. **A text with a stroke was
missing from the page since 2026-12-20, with its fill:** it is there again, the letters first
and their edges over them, and as letters, not as a picture. A soft hyphen printed as a
hyphen; it is not printed now. A text filled with a gradient is still not drawn, on the
canvas or on the page.

**Pinned by:** `a_page_is_printed_in_its_own_letters`, `a_text_with_a_stroke_is_on_the_page`,
`unprintable_scripts_and_emoji_emit_288dpi_picture_and_searchable_hidden_text` and
`a_soft_hyphen_is_not_printed` (Rust).

## 2026-12-22 — SVG dash lists, tspan rotations, font-size keywords, and CSS colours match browser grammar (every app)

**Affects:** SVG files with stray commas in `stroke-dasharray`, comma- or sign-packed tspan `rotate` lists, mixed-case `font-size` keywords, malformed `rgb()`/`hsl()` separators, or non-hex characters inside `#` colours.

**What changed.** `stroke-dasharray` now drops lists with leading, trailing, or consecutive commas to a solid line; tspan `rotate` reads comma-separated and packed-sign lists (`20,40`, `20-40`) takes one comma after the last number, and drops the whole list on any other invalid token; `font-size` keywords (`LARGE`, `Smaller`, `XX-Small`) are read case-insensitively; `rgb()`/`rgba()`/`hsl()`/`hsla()` reject whitespace before `(`, mixed commas/spaces, stray commas, more than four arguments, and misplaced `/`; and `#` hex colours accept ASCII hex digits only.

**Pinned by:** `test_fixtures/svg_css/spellings.json` (read by Rust, Swift, and Python).

## 2026-12-22 — an SVG file's untidy numbers are read as a browser reads them (every app)

**Affects:** SVG files from other programs, or edited by hand, in which a number has a space
or a line break beside it, a gradient's stop says no readable `offset`, or a corner radius is
negative or no number.

**What changed.** A shape with `x=" 7 "` stood at 0, and any place, size or opacity written so
took its default; it is read now. A space before a percent sign, a no-break space, and `inf`
or `nan` are not numbers. A gradient's stop with no readable offset was dropped and now stands
at 0, or at the stop before it, and a stop that goes back stands at the one before it. A
negative or unreadable corner radius takes the other one. The same rule reads the page's
`viewBox`, a dash pattern, a colour in `rgb()` or `hsl()`, and the numbers on a text's words:
a page whose `viewBox` numbers touch (`0-5 100 100`) opens at its size, and one with a stray
comma is read as a page without a `viewBox`, as a browser does. A gradient that was cut to a shape
holds its end colours in 8 bits, so on the web they can differ by less than one step of 255.

**Pinned by:** `test_fixtures/svg_css/spellings.json`, `svg_radii/one_radius.json` and
`svg_gradients/stop_offsets_and_cut_color.json`, which every app and the reference read.

## 2026-12-22 — words left out of an underline stay out of it when the file is opened again (every app) (#1483)

**Affects:** drawings we saved, with a text that is underlined or struck through but for
some of its words.

**What changed.** The words without the line were saved as if they said nothing of it, so
they took the text's own line when the file was opened again. They are saved with
`text-decoration="none"` now. **Take the line off those words once more and save the file
again to mend it:** the old file does not say which they were.

**Pinned by:** `tspan_text_decoration_none_preserved_on_save` (Rust) and its twins in Swift
and in the reference.

## 2026-12-21 — a live copy with its own fill draws every letter of a coloured text in that fill (every app) (#1455)

**Affects:** SVG files with a `<use>` (live copy) that carries its own `fill` over a
text symbol whose words have per-tspan fill overrides.

**What changed.** Applying a fill to a text left per-tspan fill overrides standing, so a
live copy with its own fill still drew the master's coloured words in their original
colours instead of the copy's fill. Choosing a fill for a whole text (including a live
copy's override fill, per `SYMBOLS.md`) now clears per-tspan fill overrides so every
letter draws in that one fill.

**Pinned by:** `test_fixtures/operations/tspan_fill_ops.json`.

## 2026-12-21 — a gradient under a mask is in its place in a PDF (web and Windows) (#1459)

**Affects:** PDF files that the web and Windows apps print or export, where a gradient
is on something with an opacity mask, on something that is put down as a whole (a group
that fades or blends), or on a page that is a knockout group.

**What changed.** Such a gradient was in the wrong place. In a Mac's Preview and on its
printers it was often one flat colour. On a page that is a knockout group it was wrong
in every reader. It is where the drawing has it now, in every reader that was asked:
Quartz (Preview), poppler and Ghostscript. **Export such a file again to mend it.** The
macOS app's own PDF was right.

**Pinned by:** `a_gradient_is_placed_on_the_page_in_any_group` and
`the_printed_page_is_the_drawing`.

## 2026-12-21 — a gradient that repeats or reflects goes on doing so (every app) (#1459)

**Affects:** SVG files of other programs with a `spreadMethod` of `repeat` or
`reflect` on a gradient that ends inside its shape.

**What changed.** Such a gradient was drawn once, and its last colour went on to the
edge of the shape. It is said again now, as often as the shape needs, on the screen,
in the PDF and in the file we save.

**Pinned by:** `test_fixtures/paint/spreads.json`, compared with Chrome's drawing.

## 2026-12-21 — a round gradient stands where its file says, and can be an oval (every app) (#1459)

**Affects:** SVG files of other programs with a radial gradient that is off the middle
of its shape, has a focus, has a transform, or is on a shape that is not square. In a
drawing of ours, a radial whose *Aspect Ratio* was changed in the Gradient panel on or
after 2026-12-21.

**What changed.** Every radial was a circle on the middle of its shape. It has its
centre, its focus and its oval now, on the screen, in the PDF and in the file we save.
*Aspect Ratio* on a radial makes an oval, as the panel always said, and *Angle* turns it;
it made the circle larger or smaller. **A drawing saved before this looks as it did:**
the number that was a radius is read as one.

**Pinned by:** `test_fixtures/paint/radials.json`, compared with Chrome's drawing, and
`test_fixtures/svg_gradients/radial_fields.json`.

## 2026-12-22 — what a `<use>` wears stays where the use is (every app) (#1478)

**Affects:** SVG files of other programs with a `clip-path` or a `mask` on a `<use>`
whose symbol holds one shape that is turned or moved, or one `<use>` with a place.

**What changed.** The clip and the mask turned and moved with that shape, so the cut was
in the wrong place. They stay in the use's own place, as in a browser. A width or a
height of a page that is spelled with an exponent or in capitals (`1e2`, `2IN`) is read.

**Pinned by:** `test_fixtures/svg_symbols/unsized_symbols.json` and
`test_fixtures/svg_css/spellings.json`, compared with Chrome's drawing.

## 2026-12-21 — a symbol with no size is cut at its edges, as in a browser (every app) (#1462)

**Affects:** SVG files of other programs with a `<use>` of a `<symbol>` that has no
`viewBox`, no width or height, and no `overflow` of `visible` or `auto`, where a shape
reaches left of or above the symbol's own origin, or past the width or height of the page.

**What changed.** Such a shape was drawn whole. It is cut at the symbol's edges, as a
browser cuts it. A symbol whose shapes stay inside opens as it did, layer for layer.

**Pinned by:** `row627_unsized_symbol_clips_only_when_crossing_viewport` and its Swift
twin, and `test_fixtures/svg_symbols/unsized_symbols.json`.

## 2026-12-21 — a dot is a square under square caps, and fades once (every app) (#1464)

**Affects:** drawings with a line of no length (`M x y L x y`, `M x y Z`) in a path or
a `<line>`, stroked with square caps, or with round caps and faded over another line of
the same path.

**What changed.** Under square caps such a dot was missing in a PDF and on Windows, and
a square on its corner on a Mac. It is an upright square, as wide as the stroke, in
every app. On the web a faded dot that lay on a line of its own path was painted twice,
so it was darker there; it is painted once, with the line.

**Pinned by:** `test_fixtures/paint/strokes.json` (the cases named `zero_length`).

## 2026-12-21 — a coloured word's own underline takes the word's colour (every app) (#1456)

**Affects:** SVG files with a coloured `<tspan>` that declares `text-decoration` (`underline` or `line-through`), or both `<text>` and `<tspan>` declaring it.

**What changed.** Every underline and strike-through was drawn in the enclosing `<text>` element's fill (and omitted when `<text fill="none">`). A decoration now takes the fill colour and opacity of whoever declares `text-decoration`: the word's where the `<tspan>` declares it, the text's where only the `<text>` declares it, and one of each where both declare it, matching Chrome.

**Pinned by:** `test_fixtures/paint/text.json` (`a_coloured_word_with_its_own_underline`, `a_coloured_word_under_an_underlined_text`, `a_coloured_word_and_text_both_underlined`, `a_coloured_word_with_its_own_strike_moved_along`, `a_coloured_word_moved_along_under_an_underlined_text`, `a_coloured_word_with_its_own_underline_in_unfilled_text`) and `row624_decoration_colour_follows_whoever_declares_text_decoration`.

## 2026-12-21 — a word of a text keeps its own colour (every app) (#1442)

**Affects:** SVG files with a text in which some words have a fill of their own.

**What changed.** Every letter was drawn in the text's colour, and saving wrote it
so. A range now keeps its own fill, or its *none*, through opening, drawing and
saving.

**Pinned by:** `test_fixtures/paint/text.json` and
`test_fixtures/svg/text_tspan_character_attrs.svg`.

## 2026-12-21 — a drawing inside a drawing is cut at its edge (every app) (#1438)

**Affects:** SVG files with an `<svg>` inside another, or a `<symbol>` with a
`viewBox` or a size, where something crosses the edge.

**What changed.** What crossed the edge was drawn. It is cut there now, as a browser
cuts it, unless the file says `overflow="visible"` or `auto`. In the browser app, a
line of no length with round ends is now a dot; it drew nothing.

**Pinned by:** `test_fixtures/svg_clips/clip_paths.json` and
`test_fixtures/paint/strokes.json`.

## 2026-12-21 — five smaller ones (#1441, #1443, #1444, #1445, #1449, #1450)

- **An `<ellipse>` that states one radius** has both, in every app. The other was
  read as 0. `test_fixtures/svg_radii/one_radius.json`.
- **A paragraph whose first line hangs** out to the left hangs in the browser and on
  Windows too, and `ß` in all capitals is `SS` in every text, where a text of several
  styles or lines, or on a path, kept it or lost letters after it.
  `test_fixtures/algorithms/text_layout_paragraph.json`,
  `test_fixtures/paint/text.json`.
- **The exported PDF** draws the bold that a variable font holds, and the joined
  letters (ligatures) that a font asks for.
  `a_variable_face_skia_bold_prints_as_bold`,
  `gsub_liga_substitutes_in_pdf_and_writes_multichar_tounicode`.
- **A saved opacity mask** that is inverted, unlinked or has *Clip* off looks the same
  in a browser as in this app; a browser drew each as a plain clipping mask.
  `test_fixtures/svg_masks/masks_save_chrome.json`.
- **A file that nests thousands deep through `<use>`** opens; it ended every app.
  `svg_row574_use_chains_and_deep_non_containers_open_paint_click_save`.

## 2026-12-20 — a text's stroke is drawn (every app) (#1437)

**Affects:** every text or text on a path that has a stroke.

**What changed.** No app drew it, and a text with a stroke and no fill was not there
at all. The letters are now filled and then stroked, on the screen and in the PDF.

**Pinned by:** `test_fixtures/paint/stroked_text.json`, ten cases compared with
Chrome's drawing.

## 2026-12-20 — a stroke keeps its gradient under a brush, a width profile or an arrowhead (every app) (#1420)

**Affects:** strokes with a gradient that also have one of those three.

**What changed.** They were drawn in one flat colour. The gradient now runs over the
whole of the shape, brush marks and arrowheads included.

**Pinned by:** `test_fixtures/paint/strokes.json`.

## 2026-12-20 — opacity masks, and pairs of letters, on Windows (#1421)

**Affects:** in the Windows app, documents with an opacity mask, and most text.

**What changed.** A mask with *Clip* off was drawn the wrong way round inside its
box, the box did not turn with its element, and a mask's light was weighed by other
numbers than in the other two apps. All three now agree with them. Letters that a
font sets closer together (*AV*, *To*) are set so, as in the other apps; a line of
text can be a little shorter than it was.

**Pinned by:** `test_fixtures/paint/masks.json` and
`a_kerned_line_is_laid_out_as_it_is_drawn`.

## 2026-12-19 — a mask's light counts (macOS app), and another program's masks are read (every app)

**Affects:** in the macOS app, every document with an opacity mask whose artwork
is painted in **anything but white**. In every app, SVG files of other programs
that hold a `<mask>`.

**What changed.** The macOS app weighed a mask by its artwork's raw alpha, so a
black mask hid nothing. It now weighs it by its light, as the browser app does:
black hides, white shows, gray does a part of each (BT.601 on the premultiplied
colour), on the screen and in the PDF. And opening an SVG reads `mask="url(#…)"`
as an opacity mask, where it was left out with a notice.

**Pinned by:** `test_fixtures/paint/masks.json` (the black and dark-grey cases),
`MaskCompositeIsolationTests`, and `test_fixtures/svg_masks/masks_open.json`, which
Rust, Swift and the reference all read.

## 2026-12-19 — another program's clip paths are read, and a mask is saved (every app) (#1417)

**Affects:** SVG files with a `<clipPath>`, and every document of ours with an
opacity mask that was saved and opened again.

**What changed.** A clip path was left out, so what it hid was shown. It opens as an
opacity mask now. A mask of our own was **lost when the file was saved**; the file
holds it now. A file saved before this has no mask to bring back.

**Pinned by:** `test_fixtures/svg_clips/clip_paths.json`, and
`every_field_of_every_kind_is_in_the_file`, which finds the fields to ask about in the
model itself.

## 2026-12-19 — files with groups nested very deep open (every app) (#1416, #1424)

**Affects:** SVG files with more than 64 groups, links or drawings inside one another.

**What changed.** 200 of them ended the browser app. Such a file opens, and as many
levels as are past 64 are taken apart, first those that only move what is in them. The picture is the same but for a faded group whose
members overlap, or an effect on such a level; the app says so when it opens one.

**Pinned by:** `test_fixtures/svg_deep_groups/deep_groups.json`.

## 2026-12-19 — a weight is drawn in its face, and Windows finds a letter its font has not (#1413, #1414)

**Affects:** text whose weight is a number, in every app; text in a family with no
bold or no slanted face, in the macOS app; on Windows, text with letters its own font
has not (Japanese in Georgia, say).

**What changed.** The macOS app knew no weight but bold, and drew a family without a
bold or a slant plain; it now takes the nearest face, and makes the slant or the bold
that is missing, as a browser does. In the browser and on Windows a text with one
styled word lost the weight of its other words. A letter that was an empty box on
Windows is drawn in a font that has it.

**Pinned by:** `FontWeightTests`, `test_fixtures/paint/text.json` and
`a_letter_its_face_has_not_is_drawn_in_the_face_that_has_it`.

## 2026-12-19 — the exported PDF is the drawing (every app) (#1408, #1410, #1413)

**Affects:** every PDF exported, and every page printed. The document on the screen is
unchanged but for the letters, below.

**What changed.** The page had a painter of its own, and what that one did not know
was left out or drawn wrong with no word said: round corners were square, gradients
flat or missing, faded things solid; masks, arrowheads, brushes, width profiles and
compound shapes were not there. The code that draws the canvas now draws the page.
Text on the page has its styles, lines, spacing, underline and path. In the browser
and on Windows the file now holds the fonts of its drawing, where it was all
Helvetica, Times or Courier with a question mark for a letter outside Western Europe.
(In the browser this needs leave to read the computer's fonts; without it, those three
are still used.)

**On the screen too:** in the browser and the macOS app the letters of a line are laid
out where they are drawn, so a line with pairs such as *AV* may break one word later,
and the space after such a word is no longer too wide.

**Pinned by:** `the_printed_page_is_the_drawing` and `thePrintedPageIsTheDrawing`,
which print every painting case and compare it with the canvas,
`test_fixtures/paint/printed.json`, and `TextKerningTests`.

## 2026-12-19 — colour names, and colours nobody knows (every app) (#1408)

**Affects:** SVG files that name a colour by a word.

**What changed.** All 148 names of CSS are read; 100 of them were not, and the shape lost
its paint. A shape whose colour is a word nobody knows takes the paint of its group.

**Pinned by:** `test_fixtures/paint/named_colors.json`.

## 2026-12-19 — a stroke looks as the Stroke panel says (every app) (#1406)

**Affects:** strokes set to *Inside* or *Outside*, dashes aligned to corners,
arrowheads that extend past the end of a path, and brushes on filled shapes.

**What changed.**
- In the macOS app a stroke set to Inside or Outside **was not drawn at all**. It is.
- An open path or a line set to Inside or Outside keeps its stroke, on the middle. In
  the browser a line vanished and an open path was cut.
- *Align dashes to corners* works on every shape. On all but a plain rectangle or path
  it drew a solid line.
- An arrowhead centred on the end of its path stands there; it was moved the other way.
- In the macOS app a brush is on top of its shape's fill, not under it.
- On Windows, a page with an arrowhead, a brush, a width profile or aligned dashes is
  drawn, where it was refused whole.

**Pinned by:** `test_fixtures/paint/strokes.json`: 27 of its 41 shapes were wrong in the
macOS app and 16 in the browser.

## 2026-12-19 — a scale in a drawing scales its strokes (browser, macOS app) (#1404)

**Affects:** drawings of other programs that scale a shape, and drawings of ours that
hold a plain scale. (Our Scale tool has not written one since October.)

**What changed.** The stroke kept the width the file said, where the file format,
every browser and our Windows app scale it. Its width, dashes, arrowheads and round
corners now scale with the shape. A scale made with our Scale tool still does what its
*Scale Strokes* box said. The exported PDF left out everything resized with that tool;
it holds it now.

**Pinned by:** `test_fixtures/paint/scaled_shapes.json`.

## 2026-12-19 — curves and arcs of other programs are curves (browser, Windows) (#1402)

**Affects:** paths with the SVG commands `S`, `T` or `A`.

**What changed.** In the browser app all three were drawn as a straight line to their
end, so a half circle was a flat line and a rounded corner was cut off. Windows refused
a page for one arc. They are read as the curves they draw.

**Pinned by:** `test_fixtures/svg/foreign_curves.svg` beside its twin,
`foreign_curves_plain.svg`.

## 2026-12-18 — a faded group fades as one picture (every app) (#1401)

**Affects:** groups and layers with an opacity whose members overlap, and faded shapes
with both a fill and a stroke.

**What changed.** The members showed through each other, and a shape's fill showed
through its own stroke. The thing is now drawn whole and faded once, as the saved file
always looked in a browser. Where nothing overlaps, nothing changes, and one fade
inside another is still their product.

**Pinned by:** `test_fixtures/paint/faded.json`.

## 2026-12-18 — blending modes on groups, and the macOS app's colours (#1399)

**Affects:** every document in the macOS app; documents with a blending mode, in every
app.

**What changed.**
- **The macOS app drew every fill, stroke, arrowhead and brush lighter than its
  colour**: (240, 200, 80) came out as (244, 208, 98). It draws the colour as written.
- A blending mode on a group, a layer or a live copy did nothing in any app. It blends
  the whole, once. A blended shape no longer darkens its stroke with its own fill.
- In the browser, an arrow, a stroke of varying width, a brushed line or an underlined
  text vanished when it was scaled with the Scale tool. It is drawn.
- A masked thing in a layer shown as outlines was drawn as nothing. It is drawn.

**Pinned by:** `PaintColourTests`, `test_fixtures/paint/blend.json` and
`test_fixtures/paint/scaled_shapes.json`.

## 2026-12-18 — a live copy is drawn as its original is drawn (every app) (#1395)

**Affects:** symbols, and every `<use>` in an SVG file.

**What changed.** A live copy was its original's outline in one flat paint. A copy of a
group, a text, a line, a gradient or another copy drew nothing; an open path came
closed; the original's opacity and turn were lost. It is now drawn as the original is.

**Pinned by:** `test_fixtures/paint/live_copies.json`, each case beside the same drawing
with no copy in it.

## 2026-12-18 — a saved file keeps the artist's work (every app) (#1396, #1398)

**Affects:** documents saved and opened again, or found again when the app starts.

**What changed.** These were lost by saving, with no word said, and are kept now: a
placed concept and a recorded element (they came back as empty groups), the blending
mode of anything, that it was hidden or shown as an outline, a stroke's Inside or
Outside, a live copy's own fill and stroke, and an artboard's fill and marks. A start
of the app, or a reload of the page, gave a drawing one default artboard for all it
had; it keeps every one. **A file saved before this has already lost them.**

**Pinned by:** `every_field_of_every_kind_is_in_the_file`,
`test_fixtures/svg/kept_looks.svg` and `kept_live.svg`, and
`test_fixtures/expected/binary_wire.json`.

## 2026-12-18 — the lines of a text are where the Character panel says (every app) (#1393)

**Affects:** every text of two or more lines whose leading is automatic, and every text
whose leading is set.

**What changed.** Automatic leading is 120 % of the size, as the panel always showed.
It was drawn at 100 %, so **such lines are a fifth further apart than they were, in
every file**. A set leading no longer moves the first line: its baseline is 0.8 of the
size below the top of the text, whatever the leading.

**Pinned by:** `test_fixtures/text_session/lines.json`.

## 2026-12-18 — a text of several lines is several lines in other programs (#1392)

**Affects:** files of ours with a text of several lines, or a text in a frame, opened in
a browser or another editor. In our own apps nothing changes.

**What changed.** SVG has no line end, so such a text was one long line everywhere else.
Each line is now saved at its place.

**Pinned by:** `test_fixtures/svg/text_lines.svg` beside `text_lines_placed.svg`.

## 2026-12-18 — a drawing from another program opens as it was drawn (every app) (#1387, #1389, #1398)

**Affects:** SVG files that this app did not write.

**What changed.** A shape that names no fill is black, and a shape takes the paint of
its group; such shapes opened with none, so many icons lost their lines. Letters beside
or inside a `<tspan>`, letters kept as symbols (Cairo, matplotlib), paths written
without spaces, links, switches, units and percentages, and style sheets that select by
type or id are read. Of 253 real files, 168 matched Chrome's picture closely before and
195 after.

**Pinned by:** `test_fixtures/svg/foreign_shapes.svg`, `foreign_text.svg`,
`foreign_corners.svg` and `foreign_hidden.svg`, each beside its plain twin, and
`inherited_paint.svg`.

## 2026-12-18 — see-through paint, and text with no fill (macOS app) (#1387, #1390)

**Affects:** in the macOS app, shapes whose fill or stroke has an opacity of its own,
text with no fill, and text that names a list of fonts.

**What changed.** A half-opaque fill or stroke was drawn solid; it is see-through. A
text with no fill was drawn black; it is not drawn. A text that names several fonts was
drawn in the system's; it takes the first that the Mac has.

**Pinned by:** `test_fixtures/paint/opacity.json` and `FontFamilyTests`.

## 2026-12-18 — text on a path stands on it (every app) (#1385, #1387)

**Affects:** every text on a path.

**What changed.** The curve ran through the middle of the letters. They stand on it, so
**the text is higher than it was**. The browser and Windows also drew a faint grey line
along the path; it is gone.

**Pinned by:** `letters_on_a_path_stand_on_it`.

## 2026-12-16 — a live compound shape sees how its parts are turned (every app) (#1373)

**Affects:** live compound shapes of parts that were turned, scaled or sheared.

**What changed.** The parts were combined as if none had been turned. The shape is now
what the parts look like. A file saved before this is known by a mark it has not, and is
put right where the app can tell; one whose parts were turned differently was drawn wrong
before and is drawn right now.

**Pinned by:** `test_fixtures/svg/compound_old_files.svg` and
`a_compound_reads_each_operand_through_its_own_transform`.

## 2026-12-04 — a brush's changes for one path are drawn (browser, macOS app) (#1274)

**Affects:** brushed paths with settings of their own (*Brush Options for Selection*).

**What changed.** The path was drawn with the library's brush, and its own settings
changed nothing. They are laid over the library's.

**Pinned by:** `test_fixtures/brush_overrides/effective_brush.json`.

## 2026-11-22 — Page Isolated Blending and Page Knockout Group (every app) (#1052, #1055)

**Affects:** only documents that turn one of them on (Opacity panel). No document saved
before could.

**What changed.** With the first, a layer's blending mode blends with the layers under it
and not with the artboard. With the second, a layer hides the layers under it wherever it
paints, however see-through it is, and shows the artboard there instead.

**Pinned by:** `PageFlagsTests` and `PageKnockoutTests`.

## 2026-11-21 — blending modes on Windows, and the precision of live shapes (#1025, #1044)

**Affects:** in the Windows app, shapes with a blending mode; on Windows and macOS, live
shapes where the precision in Boolean Options was changed.

**What changed.** Windows drew Multiply and every other mode as Normal on a shape with no
mask. It blends. Live shapes are drawn at the precision that is set, as in the browser.

**Pinned by:** `an_unmasked_leafs_blend_mode_reaches_the_painter` and
`a_frame_paints_live_geometry_at_the_stores_boolean_precision` (gone since 2026-12-30, with
the precision).

## 2026-11-12 — gradients are there when the app starts again (browser, macOS app) (#903)

**Affects:** documents with gradients that were open when the app was closed.

**What changed.** The stored session dropped every gradient. It holds them.

**Pinned by:** `a_document_keeps_its_gradients_through_the_session_codec`.

## 2026-10-20 — text of several styles is laid out (every app) (#573, #578, #579, #580, #584, #586, #589, #590, #593)

**Affects:** texts with a styled word that are in a frame, or have several lines, a set
leading, an alignment, tracking, a shift or a turn.

**What changed.** In the browser and on Windows such a text was one line on one baseline,
running past its frame. It wraps, aligns, justifies and hyphenates as a plain text does,
and its lists, underlines, shifts and turned letters are drawn. In every app the tracking
is part of the layout, so a tracked line ends where its frame does. Fourteen settings of a
styled range (baseline shift, case, small caps, tracking, leading, language and others)
were lost by saving and are kept; so is the space before a styled word, in the browser and
on Windows. In the macOS app a raised range was drawn lowered.

**Pinned by:** `styled_area_text_wraps_on_the_legacy_canvas`,
`StyledJustifiedRotationRenderTests`, `every_tspan_field_survives_a_save_and_reopen` and
`tracking_and_kerning_are_in_the_layout_and_the_draw`.

## 2026-10-18 — the numbers of a list, and a compound shape's paint (every app) (#547, #563, #565)

**Affects:** numbered lists, and compound shapes saved and opened again.

**What changed.** The second paragraph of a list had no number unless a line end stood
before it. Each paragraph has one. A compound shape's own fill and stroke were lost by
saving; the file holds them.

**Pinned by:** `two_wrappers_are_two_numbered_paragraphs` and
`compound_wrapper_paint_round_trips_through_svg`.

## 2026-10-15 — a document with paragraph settings opens (macOS app) (#448)

**Affects:** documents with indents, spacing, lists, hyphenation or justification.

**What changed.** Saved by any app, such a file **opened blank in the macOS app**, because
its settings were spelled in a way XML does not allow. They are spelled rightly now, and
the old spelling is still read.

**Pinned by:** `svgReaderAcceptsTheOldUrnSpelling` and
`jas_attributes_are_valid_qnames_and_the_old_spelling_still_reads`.

## 2026-10-10 — gradients are saved and read (every app) (#294, #296, #306)

**Affects:** every document with a gradient, and SVG files of other programs with one.

**What changed.** Saving dropped every gradient. The file holds it, and holds it as a
standard one as well, so other programs draw it. A gradient of another program opened as
no fill at all; it opens as a gradient, also where one gradient refers to another, as
Inkscape writes them.

**Pinned by:** `test_fixtures/svg/gradient_fill_and_stroke.svg`,
`gradient_standard_import.svg` and `an_href_gradient_imports_as_its_inline_equivalent`.

## 2026-10-01 — paint from a style sheet is read (browser, macOS app) (#283)

**Affects:** SVG files that paint by class or by an inline `style`.

**What changed.** Both were passed over, so such shapes opened unpainted. They are read.

**Pinned by:** `test_fixtures/svg/css_class_paint.svg`.

## 2026-09-26 — drawings in real units, turned shapes and centred labels (browser, macOS app) (#261, #262, #263, #264, #270)

**Affects:** SVG files whose root states inches or millimetres, whose shapes have more
than one transform or are turned about a point, or whose labels are centred or end-aligned.

**What changed.** Such a file opened at the wrong size, on a US Letter sheet it does not
state. It opens at its own size and on its own sheet. Only the first of several
transforms was read, and a turn about a point was dropped, so vertical labels lay flat.
All of them are read. A centred label began at its centre; it is centred.

**Pinned by:** `SvgRootUnitsTests`, `SvgRootSheetTests`, `SvgTransformListTests`,
`TextAnchorTests`, and their twins in `jas_dioxus/src/geometry/svg.rs`.

## 2026-09-26 — labels, dashes and bold in the exported PDF (browser, macOS app) (#260, #265, #266, #274, #276)

**Affects:** exported PDFs with text or dashed strokes. The change of 2026-12-19 above
replaced this painter; these stay true of it.

**What changed.** From the browser every label was printed at the corner of the page, and
from the macOS app a line too high; each is at its place. Bold and italic were printed
plain. A dash, a round cap or a join was printed as a plain line.

**Pinned by:** `PDFTextOriginTests`, `PDFFontFaceTests` and `PDFStrokeStyleTests`.

## 2026-09-22 — a line keeps its width profile (every app) (#218)

**Affects:** straight lines with a stroke of varying width, saved and opened again.

**What changed.** Saving dropped the profile. The file holds it.

**Pinned by:** `test_fixtures/svg/line_width_profile.svg`.

## 2026-09-02 — a live subtraction keeps its hole (every app) (#88)

**Affects:** live compound shapes made with *Subtract Front* whose front shape lies wholly
inside the one behind.

**What changed.** The hole was painted over. It is a hole.

**Pinned by:** `a_live_subtractions_hole_is_not_refilled_by_the_paint` and
`liveSubtractFrontLeavesItsHole`.

## 2026-08-31 — nested opacity compounds, and a masked element is no longer dimmed twice (macOS app)

**Affects:** in the macOS app, every document with **opacity anywhere but on a
top-level shape** — a group or layer carrying an opacity, or any element with
both an opacity and a mask. Opaque containers and unmasked top-level shapes are
unchanged, and so is the browser, which already did both of these correctly.

**What changed.** Two things, both about how opacity accumulates:

1. **A container's opacity now multiplies into its children's.** It used to be
   set and then *overwritten* by the first descendant that set its own, so a
   half-opaque shape inside a half-opaque group rendered at 0.5 instead of 0.25.
   Nesting now compounds as a product at any depth.
2. **A masked element spends its own opacity once, not twice.** The mask
   composite applied the element's opacity to the finished layer *and* again to
   the body inside it, so a 0.5 masked shape rendered at 0.25. It also dropped
   whatever opacity its containers contributed; that now arrives.

**In numbers**, alpha at the centre of a black shape (255 = fully opaque):

| | before | after (and the spec) |
|---|---|---|
| 0.5 shape inside a 0.5 group | 128 | 64 |
| 0.5 shape inside a 0.5 group inside a 0.5 layer | 128 | 32 |
| masked 0.5 shape, no container | 64 | 128 |
| opaque masked shape inside a 0.5 group | 255 | 128 |
| masked 0.5 shape inside a 0.5 group | 64 | 64 (unchanged) |

**Which way will artwork move?** Both ways, and the last row is why this went
unnoticed: the two errors *cancelled* whenever an element's opacity equalled its
container's — the commonest case, and the one every example used. Elsewhere,
nested containers used to render too **opaque** and masked elements too
**faint**; both now match the browser.

**Pinned by:** `NestedOpacityTests` (seven arms, five of which were red before
this change; the two green ones are the unmasked control and the cancelling row,
kept deliberately).

## 2026-08-31 — two of the three opacity-mask laws did nothing at all (macOS app)

**Affects:** every document using a **clipping** opacity mask
(`clip: true, invert: false`) or an **inverted** one (`invert: true`), opened in
the macOS app. The reveal-outside-bbox law was repaired earlier the same day and
is unchanged here; the browser had the same defect and was repaired on 08/30.

**What changed.** Both of those laws apply the mask by compositing the mask
artwork onto the element with a `destination-in` / `destination-out` operation.
The renderer set that operation and then drew the artwork through the normal
element path — which sets the blend mode from the element's own blend mode as
one of its first acts. **The operation was overwritten before anything was
drawn**, so the artwork painted itself normally instead of masking, and the mask
had no effect whatsoever. Both laws now render the artwork on its own
transparency layer and apply it in one step the artwork cannot disturb — the
same carrier the reveal law already uses.

**In numbers**, measured on a black shape under white artwork covering only its
left half — `#` is ink, `.` is transparent:

| | before | after (and the spec) |
|---|---|---|
| clipping mask (`clip: true`) | `########........` | `####............` |
| inverted mask (`invert: true`) | `########........` | `....####........` |

**Why it went unnoticed:** for mask artwork that *covers* what it masks — which
is what every existing example used — an inert mask and a working one leave the
same picture. It takes artwork covering only part of the element to see any
difference at all.

**One thing this did NOT fix.** A clipping mask's law is a *luminance* soft mask:
a black-opaque mask should read as fully transparent, a white one as fully
opaque, a gray one as partial. The macOS app composites the artwork's **raw
alpha** instead, so a mask painted in anything but white still differs from the
browser, which promotes to luminance. This entry moves the arm from doing
nothing to doing the browser's own fallback; the luminance difference was
closed on 2026-12-19 (the entry above).

**Pinned by:** `MaskCompositeIsolationTests.aClipInMaskErasesWhereTheArtworkIsAbsent`
and `…anInvertedMaskErasesWhereTheArtworkIs`.

## 2026-08-31 — a transformed reveal mask clips the box of what it draws (browser)

**Affects:** documents using a **reveal-outside-bbox** opacity mask
(`clip: false, invert: false`) whose mask carries a transform — a linked mask
on a transformed element, or an unlinked mask's captured transform. Untransformed
reveal masks and the other two mask laws are unchanged.

**What changed.** The reveal law limits the mask to the subtree's bounding box
and leaves the element untouched outside it. The renderer used to set that box
*while the mask's transform was on the context*, so the clip region was the
transformed rectangle — under a rotation, a rotated rectangle. For mask artwork
that fills its own bounds (a plain rect), clip region and artwork coincided and
**the mask did nothing at all**. The ruled contract (2026-08-31) is that the box
is the axis-aligned bounds **of the transformed subtree**, computed before the
clip is set; the corners of that box the rotated artwork does not reach are now
inside the box with zero mask alpha, and are masked out.

**In numbers**, measured in Chrome — a 45°-rotated rect reveal mask over a
full-width shape, one row: before `################`, after `##...######...##`
(kept outside the box, masked to the diamond inside it). A translated reveal
mask renders as before. Pinned by
`ph4_conversion_tests::a_rotated_reveal_mask_clips_the_box_of_what_it_draws`
and `…::a_translated_reveal_mask_converts_and_agrees_with_legacy`; the same
change lets these masks take the A6 element bracket, where the box crosses the
seam precomputed.

## 2026-08-30 — two of the three opacity-mask laws did nothing at all (browser)

**Affects:** every document using an **inverted** opacity mask (`invert: true`)
or a **reveal-outside-bbox** mask (`clip: false, invert: false`), rendered in the
browser. The ordinary clipping mask (`clip: true, invert: false`) was correct
and is unchanged.

**What changed.** Both of those laws apply the mask by compositing the mask
artwork onto the element with a `destination-out` / `destination-in` operation.
The renderer set that operation and then drew the artwork through the normal
element path — which sets the compositing operation from the element's own blend
mode as one of its first acts. **The operation was overwritten before anything
was drawn**, so the artwork painted itself normally instead of masking, and the
mask had no effect whatsoever. Both laws now render the artwork on its own
surface first, then apply it in one step the artwork cannot disturb.

**In numbers**, measured in Chrome — `#` is ink, `.` is transparent:

| | before | after (and the spec) |
|---|---|---|
| inverted mask over the left half of a shape | `########..` | `....####..` |
| reveal-outside-bbox, artwork with a gap | `########..` | `##....##..` |

**Why it went unnoticed:** for mask artwork that *covers* what it masks — which
is what every existing example used — an inert mask and a working one leave the
same picture. It takes artwork covering only part of the element to see any
difference at all.

**Pinned by:** `canvas::render::ph4_conversion_tests::an_inverted_mask_erases_where_the_artwork_is`
and `…::reveal_outside_bbox_punches_the_gap_in_its_artwork`.

## 2026-08-30 — masked elements composite as an isolated layer (browser)

**Affects:** documents containing an element with an active opacity mask,
rendered in the browser (`jas_dioxus`). Only where the masked element's body
**overlaps itself** — a masked *group* of overlapping shapes, or a masked
path that crosses itself. A masked element whose body is a single
non-overlapping shape renders exactly as before.

**What changed.** The element's own opacity is now applied **once**, to the
finished composite, and the ancestor group product multiplies into **each**
body primitive:

```
effective alpha = own_opacity · compositeOf( body primitives, each at ∏ ancestor alphas )
```

Previously the browser renderer had these two factors the other way round:
the element's own opacity multiplied into every body primitive — so
overlapping parts of the element compounded — and the ancestor product was
applied once at the end.

**In numbers.** A half-opacity masked group of two overlapping opaque
shapes, measured in Chrome:

| | overlap | elsewhere |
|---|---|---|
| before | `0.75` | `0.50` |
| after | `0.50` | `0.50` |

…and the same total alpha carried by an *ancestor* group instead moves the
other way, `0.50` → `0.75`. The change is which factor is isolated, not a
uniform darkening.

**Why.** This is the law the Painter contract specifies (amendment A6 §6.2,
ratified 2026-08-27): group alpha is non-isolated and compounds
per-primitive, while a masked element is an isolated layer carrying its own
opacity. The Swift port's masked composite already spends the element's own
opacity once, at a transparency layer, so this brings the browser renderer into
agreement with it **on that half**. Only that half: how each port applies the
*ancestor* product is a separate question, and this note does not claim it.

⛔ **This is not the `own²` bug.** That was a separate defect — the
element's own opacity applied twice while the ancestor groups were discarded
entirely — fixed on 2026-08-24. It was already gone before this change.

**Pinned by:** `canvas::render::ph4_conversion_tests` (both paths, both
directions, in a real browser) and `transcripts/OPACITY.md` §Rendering.

## 2026-08-30 — masked elements no longer render in the wrong place when panned or zoomed

**Affects:** every document containing an element with an active opacity
mask, rendered in the browser, at any view transform other than the
identity — that is, essentially every real view.

**What changed.** The mask composite copied the canvas's world transform
onto its offscreen buffer by reading `currentTransform`. **Chrome does not
implement that property**, so the read silently returned nothing, the buffer
stayed at the identity, and the masked element was drawn at the wrong
position and scale — measured: an element at document `x = 0..4` under a
`+8` pan landed at device `x = 2` instead of `x = 10`. The renderer now asks
`getTransform()` first and keeps `currentTransform` as the fallback.

**Pinned by:**
`canvas::render::ctx_transform_tests::a_masked_element_composites_under_the_view_transform`.
