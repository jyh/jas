# Operations and undo steps

Everything that changes a document is an operation or a list of them: a press in a panel, a drag on the canvas, a menu item. This page says what an operation is, which operations there are, what each is given, when it is refused, and how operations are bound into the steps that Undo takes back. It leans on DOCUMENT.md for elements, tree paths, ids and transforms, and on DATA.md for their form as JSON. What the bigger operations do in depth stands in SELECTION.md, EDITING.md, BOOLEAN.md and CLIPBOARD.md; the fields of artboards, setup and print in ARTBOARDS_PRINT.md.

## What an operation is

An operation is an object with `op`, the verb, and the verb's parameters beside it: `{"op": "move_selection", "dx": 3, "dy": 0}`. It holds finished values and never an expression. New ids and names are chosen by whoever sends the operation, so the same list of operations on the same document always gives the same document. Parameters a verb does not know are ignored.

Each operation ends in one of three ways:

1. **It changes the document.**
2. **It does nothing.** All it was told is well formed, but there is nothing to do: the selection is empty, the new value is the old one, the move is forbidden. No change, no undo step, no message; it counts as done.
3. **It is refused.** It changes nothing, leaves no trace, and answers whoever sent it with the class of the refusal. The app shows no message for it.

**A refused operation does not stop the others.** The next operation of the same step runs on the document as it is, and the step keeps what the others did. A step in which every operation was refused or did nothing is no step.

## The classes of refusal

| class | when |
|---|---|
| `MissingParam` | a required parameter's key is not there |
| `BadParamType` | the key is there, but the value is `null`, of the wrong type, or not one of the values the verb accepts |
| `MissingTarget` | all parameters are well formed, but the element, the artboard or the place they name does not exist |
| `LockedTarget` | the operation would put something into a layer that is locked. Only `paste` gives it |
| `UnknownVerb` | jas has no such verb |
| `MalformedEnvelope` | the entry is no object, or has no `op` that is a string |

The operations `undo`, `redo` and `snapshot` are never refused.

**The order of the checks.** Parameters are looked at in the order in which this page lists them, each one for "is it there" and then "is it good"; the first fault is the answer. Only when all are good is the target looked for. So `set_element_visibility` with a path that names nothing and `visibility: "none"` answers `BadParamType`, not `MissingTarget`. Exceptions are named at the verb.

**Not every absent target is refused.** The operations on references and symbols, `assign_id`, `insert_at`, `set_character_attribute` and everything addressed by ids do nothing instead. The tables below say which.

## How parameters are read

In the lists of this page a parameter in brackets may be left out.

| kind | accepted | missing | null or another type |
|---|---|---|---|
| **path** | a list of whole numbers from 0 on; `1.0` counts as 1 | `MissingParam` | `BadParamType`, also for `-1`, `1.5` or a string inside |
| **paths** | a list of paths; one bad entry spoils the whole list | `MissingParam` | `BadParamType` |
| **text**, required | a string, also `""` unless the verb says otherwise | `MissingParam` | `BadParamType` |
| **text**, optional | a string | as if not said | as if not said |
| **number** | any number, also negative | 0 | 0 |
| **flag** | `true` or `false` | its plain value | its plain value (a 1 is no flag) |
| **ids** | a list of strings | the empty list | the empty list; entries that are no strings are dropped |

So a number, a flag or a list of ids never makes an operation be refused, unless the verb says so. `[]` is a well formed path that names no element: a verb that needs an element answers `MissingTarget`, one that never refuses an absent target does nothing. The `value` of the setting verbs is judged by the field it is for.

## What holds for all operations

**A locked element is not changed by an operation,** even when it is selected or named by its path (not so yet: EDITING.md, *Locked elements*). The verbs that ask for the lock already are `select_all`, `select_rect`, `select_element`, the three that go by ids, `move_elements`, `ungroup_all` and `paste`. Clicks, marquees and `select_all` do not select locked things in the first place (SELECTION.md). **Hiding is not looked at** unless a verb says so.

**The selection holds only outermost elements.** Whenever a selection is made, an element whose ancestor is selected too falls out. That holds for `show_all` too. A document that arrives as JSON can hold such pairs; DOCUMENT.md, *The selection as data*, says which edits then change both.

**What names a place follows the element.** An operation that inserts, deletes, wraps, unwraps or moves elements corrects the selection and `selected_layer`, so that each goes on naming the same element at its new path. An entry whose element is gone falls out. `selected_layer` becomes the top-level layer that now holds the layer it named; if that is gone, the number is brought down to the last layer that is left, and is 0 when none is. Where something is added, a number beyond the last layer means the last, and is then written so. When what stands there is no container, a reference is not added (`create_reference` still gives the element its id). The same holds for what the window remembers besides the document: a mask that is being edited, the container one works inside of, collapsed rows and selected rows of the Layers panel, a row being renamed. Each is dropped when its element goes, and all of them go along with Undo and Redo as well. The Align panel's key object is forgotten when it is no longer selected.

**Keeping the place on the page.** Operations that give an element a new parent (`move_elements`, `wrap_in_group`, `wrap_in_layer`, `unpack_group_at`, `group_selection`, `ungroup_all`, pasting into a layer) leave it where it is seen. Let F be the product of the transforms of all its ancestors, outermost first, before the operation, and G the same afterwards. The element's own transform T becomes

`T' = G⁻¹ · F · T`

where · applies the right one first and a missing transform is the identity. Equal ancestors at the front of both chains are left out first, so an element whose chain does not change keeps its exact numbers. A result that is the identity is stored as `null`. Where G cannot be inverted (the size of its determinant below 1e-12) the transform stays as it was. A mask that is unlinked gets the same factor on its `unlink_transform`. **Every reference in the document whose target is a moved element is corrected** so that it does not jump: EDITING.md has the formula, and the tolerances.

Example: a rectangle without a transform is moved into a group with the transform (2,0,0,2,5,0). Its own transform becomes (0.5,0,0,0.5,−2.5,0).

**Ids.** An operation writes the ids it is given as they are. It does not look whether an id is taken. A copy never has the original's id: it has none.

## Selecting

These seven make no undo step when they stand alone, and do not empty what Redo holds; inside a step they count like any other change (see *What is a step and what is none*). Their depth is in SELECTION.md.

| verb | parameters | refused | effect |
|---|---|---|---|
| `select_all` | | never | the direct children of every layer, without those that are locked or invisible themselves or by their layer; replaces the selection |
| `select_rect` | `x`, `y`, `width`, `height` numbers; `extend` flag, false; `root` path, may be missing | `root`, when it stands there, is not a list of whole numbers: `BadParamType`, also for `null` and for `1.0`. `[]` is the whole document | selects what the marquee takes; with `extend` the selection is toggled against it; with `root` only the children of that container are asked |
| `select_element` | `path` | `path`; `MissingTarget` | as a click takes it: an element that lies directly in a group selects that group. An element that is locked or invisible, itself or through an ancestor, is not taken: does nothing |
| `select_path` | `path` | `path`; `MissingTarget` | exactly this element, wherever it lies, locked or hidden too; replaces the selection |
| `add_to_selection` | `path` | `path`; `MissingTarget` | adds exactly this element, whole. One that is selected already, or lies in a selected one, changes nothing; one that contains selected ones replaces them |
| `select_by_ids` | `ids` | never | replaces the selection by the elements with these ids, in the order of the document. Unknown ids are passed over, and so is an element that is locked, itself or by what it stands in; a hidden one is taken. When none is left the selection is empty. Layers, and what lies in masks, masters or live elements, are not found |
| `set_target_layer` | `path` | `path`; `MissingTarget` | `selected_layer` becomes the first number of the path. Only that layer has to exist; the rest of the path is not looked at. `[]` is a `MissingTarget` |

## The selection's elements

All of these do nothing when the selection is empty, and are never refused except as told.

| verb | parameters | effect |
|---|---|---|
| `move_selection` | `dx`, `dy` numbers | moves the selected elements, or the selected control points of partly selected ones, by this much to the right and down (EDITING.md) |
| `copy_selection` | `dx`, `dy` numbers | puts a copy of each selected element right above it, moved by this much; the copies, whole, become the selection (EDITING.md) |
| `delete_selection` | | deletes the selected elements; the selection is empty afterwards. Emptied groups and layers stay |
| `lock_selection` | | sets `locked` on each selected element itself, not on what is in it; the selection is empty afterwards |
| `hide_selection` | | sets `visibility` to `invisible` on each selected element itself; the selection is empty afterwards |
| `group_selection` | | makes one group of two or more selected elements, at the place of the topmost; the group is selected. The child of a transformed element stands for the whole of it. With one element it does nothing (EDITING.md) |
| `simplify` | `precision` number; missing or no number: 0.5 | redraws the straight stretches of the selected polygons and paths as few curves, the closer the smaller this is, and leaves their curves as they are (EDITING.md) |
| `boolean_union` | | replaces two or more selected shapes of one container by the union of their areas, with their curves and anchors (BOOLEAN.md) |
| `swap_selection_arrowheads` | | exchanges `start_arrow` with `end_arrow` and their two scales on every selected stroke |

### Colour of the selection

**`set_selection_fill`** `color`, (`opacity`). `color` missing is `MissingParam`; nothing else is refused.

- `color: null` takes the fill away, and `opacity` is not looked at.
- A string of six hex digits, with or without one `#` before it, in either case, blanks around it allowed, is the new colour. With a number as `opacity`, held between 0 and 1, the fill becomes this colour with this opacity. Without one each fill gets the colour and keeps the opacity it had; an element without a fill gets one of opacity 1.
- Any other string (`"#0f0"`, `"green"`, `"none"`, `""`, eight digits) and any other type does nothing.

**`set_attr_on_selection`** `attr`, `value`. `attr` is `stroke_brush` or `stroke_brush_overrides`; any other text is `BadParamType`. `value` missing is `MissingParam`. A string is written on every selected path; `""` or anything that is no string takes the attribute away. A brush put on a line, or on a polyline of two points or more, turns it into a path first, and a path without a stroke gets a black one, 1 point wide. Other elements are passed over. See STROKES.md for what a brush is.

**`edit_selection_color`** `edit`, (`fill_on_top`), (`opacity`). `edit` is a required text. `swap` needs nothing more. For every other word `fill_on_top` must stand there as a flag, else `MissingParam` or `BadParamType`; and for `fill_opacity` a number `opacity` too, else the same. A word that is not in this table then does nothing.

| `edit` | effect on each selected element |
|---|---|
| `swap` | colour and gradient of the fill change places with those of the stroke. When both are there, each keeps its own opacity and the stroke its width and form. A fill alone becomes a stroke of that opacity, 1 point wide, with `butt` caps and `miter` joins, and the fill is null; a stroke alone becomes a fill of that opacity, and the stroke is null. What cannot be filled is passed over: see EDITING.md, *Fill and stroke* |
| `invert` | each part of the colour becomes 255 − part |
| `complement` | each part becomes (greatest + smallest part) − part |
| `grayscale` | all three parts become 0.299·r + 0.587·g + 0.114·b, rounded to a whole number |
| `fill_opacity` | sets the opacity of the paint, held between 0 and 1 |

All but `swap` act on the fill when `fill_on_top` is true and on the stroke when it is false; an element without that paint stays without it. The colour, in whatever space, is read as rgb and its parts rounded to whole numbers from 0 to 255; the result is stored as rgb, divided by 255 again; the colour's alpha is kept. **When the result is the same three whole numbers, the colour stays exactly as it was**, its space too: a gray of 0.5 made gray stays 0.5. So a fill (0.2, 0.5, 0.7) inverted is (204, 127, 76), stored as (0.8, 0.498039, 0.298039); made grey it is 111 in each part, 0.435294. Pieces of a text that have a paint of their own are changed as well. After an edit of paint, this one, a swap or a new fill, a piece whose paint now equals the text's says it no longer, and neighbours that say the same are joined.

**`promote_to_gradient`** and **`demote_to_solid`** `fill_on_top`, a flag that must stand there (else `MissingParam`, `BadParamType`). The first gives the fill (true) or the stroke (false) a linear gradient at angle 0 from its colour (black when there is no such paint) to white, both stops of opacity 100, the paint itself staying as it is. The second takes the gradient away and gives the paint the colour of the first stop; the paint's opacity stays. PANELS.md has the rest.

### Turning, scaling, shearing

The angle, the factors and the axis are the page's, and `rx`, `ry` name the point of the page that stays where it is, whatever transforms stand above the element: the artwork turns, grows and leans where it is seen. All of these are numbers read as above, so **a factor that is missing is 0**, not 1.

| verb | parameters | does nothing when |
|---|---|---|
| `scale_transform` | `sx`, `sy`, `rx`, `ry` numbers; `scale_strokes` flag, true; `scale_corners` flag, false; `wrap` flag, false | both factors are within 1e-9 of 1 |
| `transform_box` | `matrix`, six numbers {a, b, c, d, e, f} of the page (missing or malformed: the identity) | the matrix is the identity within 1e-9, or nothing is selected that is not locked |
| `set_text_frame` | `path`; `x`, `y`, `width`, `height`, the frame in the text's own coordinates. Not the selection: the text at `path`, or the one that a transformed element there holds | the width or the height is not above 0, or there is no text with a frame. A `path` that is missing or names nothing is refused |
| `restore_drawn_shape`, `reset_box` | none | nothing selected has been transformed so, or has a turned box that can be made upright (BOX.md) |
| `rotate_transform` | `angle` in degrees, a positive one turns against the clock as seen on the screen; `rx`, `ry` | the angle is smaller than 1e-9 |
| `shear_transform` | `angle` in degrees; `axis`: `horizontal` (also when missing or no string), `vertical`, `custom`; `axis_angle` in degrees, for `custom`; `rx`, `ry`. Another word shears by nothing | the angle is smaller than 1e-9 |

The operation's matrix M is first turned into the coordinates of the element's parent, then put before the element's own transform T. With P the product of all transforms above the element, the outermost first,

`T' = P⁻¹ · M · P · T`

Without a transform above the element, or when P has no inverse, that is M·T. The geometry's numbers stay as they are. With the fixed point 0,0 a rotation by 90 has M = (0,−1,1,0,0,0); a shear by 45 has (1,0,−1,1,0,0) for `horizontal`, so that what lies higher goes to the right, and (1,−1,0,1,0,0) for `vertical`, so that what lies further right goes up. In a layer with the transform (2,0,0,2,60,0), a rectangle without a transform that is turned by 90 about the point 150,90 of the page gets (0,−1,1,0,0,90).

With `scale_strokes` false each stroke is made thinner so that it keeps its painted width: its stored width is divided by √|sx·sy|. With `scale_corners` false the corner radii of a rectangle, also deep in a group, are divided by |sx| and |sy|. Neither is done when a factor is 0.

With `wrap` true the matrix is not written on the element: the element is put into a live element of kind `transformed` with P⁻¹·M·P as its `matrix` and the `scale_strokes` given, or, when it is such a wrapper itself, that joins its matrix (see LIVE.md). In a group with the transform (2,0,0,3,60,30), a scale by 2 and 0.5 about the point 120,75 of the page gives the `matrix` (2,0,0,0.5,−30,7.5). For a selected layer that stands among the layers this is done to each of its children. The matrices themselves are in EDITING.md.

`transform_box` is what the box with handles does; BOX.md, *What it does to an element*, says how the matrix is shared between the wrapper's own. Locked elements are left out.

### Masks of the selection

Never refused. `clip` and `invert` are flags, plain value false. What a mask does is in EDITING.md.

| verb | effect |
|---|---|
| `make_mask` `clip`, `invert` | every selected element without a mask gets one: an empty group as `subtree`, linked, not disabled, with these two flags. One that has a mask keeps it as it is |
| `release_mask` | takes the masks away |
| `toggle_mask` `clip`, `invert` | releases when every selected element has a mask, else makes |
| `toggle_mask_disabled` | `disabled` becomes the opposite of the first selected element's, on all that have a mask; nothing when that first one has none |
| `toggle_mask_linked` | the same for `linked`. Unlinking stores the element's transform of this moment in `unlink_transform` (null when it has none), linking makes it null |
| `set_mask_clip` `clip`, `set_mask_invert` `invert` | writes the flag on every mask; missing means false |

## By path

None of these asks for the selection. What a lock forbids is in EDITING.md, *Locked elements* (not so yet: of these only `move_elements` asks for a lock, that of its target). All paths are those of the document before the operation.

**`delete_at`** `path`. The element goes with all that is in it; the ones above it in its container move down by one place. A layer can be deleted too, and the last one: the document then has none. A selection inside the element falls out.

**`insert_at`** `parent_path`, `element`, `index`. Puts one new element into the container `parent_path` at `index`; `[]` is the document itself, whose children are the layers. `index` missing, negative, no whole number, or written `1.0`: 0. Greater than the number of children: at the end. A parent that does not exist or is no container (a rectangle, a live element): does nothing. The element is taken as it is, its id, name, locks and children too, and any type is taken at any place, a rectangle among the layers as well. What was selected at or above the place moves up by one, and so does `selected_layer` when a layer is put below it. The new element is not selected.

The checks run `parent_path`, then `element`. The form of `element` is **not** the one of the document's JSON (DATA.md); see *The form of an element to insert*.

**`insert_after`** `path`, `element`: the same, right above the element at `path`; a path whose last number is too great puts it at the end of that container. `[]`, and the child of a transformed element, do nothing.

**`move_elements`** `paths`, `parent`, `index`. Takes the elements out and puts them side by side into the container `parent` (`[]`: among the layers).

- Checks: `paths`, `parent`, then `index`, which is required here and must be a whole number from 0 on, written without a point. An empty list of `paths` does nothing.
- Then the targets: a path or a parent that names nothing is a `MissingTarget`, even if the other paths are good.
- Then what is forbidden; all of it does nothing and is no refusal: into one of the moved elements or into something inside one; into a parent that is locked itself or by an ancestor; into something that is no container, or that lies in a live element, such as a group under a `matrix`; a layer into a group; anything but a layer among the layers. Layers may go among the layers or into a layer. One forbidden element forbids the whole move.
- Then `index`: it counts the parent's children **that are not themselves being moved**, and says before which of them the moved ones land. A number greater than their count is a `MissingTarget`.
- The order among the moved ones is that of the document, whatever the order in `paths`. A path named twice counts once; one that lies inside another moved one travels inside it.
- A path into a live element of kind `transformed`, however deep, means the whole live element, the outermost.
- Moved elements keep their place on the page, their selection, and everything else. One that comes into a selected container is selected with it and has no entry of its own any more. A locked element may be moved, and out of a locked parent.

**`wrap_in_group`** `paths`, (`id`). Puts the elements into one new group.

- An empty list does nothing. Paths that name nothing are passed over; when none is left, `MissingTarget`. An element inside another listed one is not taken out of it. The child of a transformed element stands for the whole of it; an element deeper in it counts as itself, and the group is made in there when it is the topmost.
- One element is enough. The group's children stand in the order of the document. The group stands where the topmost of them stood, in that one's container; elements from other containers come to it.
- The group has no name, no transform, and the `id` if it is a string, also `""`. The selection follows into the group; the group is not selected.
- Layers can be wrapped as well; the group then stands among the layers.

**`wrap_in_layer`** `paths`, `name`, (`id`). The same rules, but the container is a new layer, and it is always put on top of all layers. `name` that is missing or no string is the empty name `""`, and stands so in the document, not as null; it is never refused. The layer has no `color` of its own.

**`unpack_group_at`** `path`. The group is replaced by its children, in their order, at its place; its transform goes into them (*Keeping the place*). Its lock, visibility, name and id go with it; what becomes of its opacity, blend mode and mask is told in EDITING.md, *Ungrouping* (not so yet: they just go). An empty group just goes. Selected children stay selected; the selected group itself falls out of the selection. Anything but a group is a `MissingTarget`, a layer too, and so is a `transformed` live element around a group: name the group inside it, `[…, 0]`, and the children take the place of the live element with its matrix folded in.

**`set_element_name`** `path`, `name`. Writes the name as it is, blanks too. A name that is missing, no string or `""` takes the name away. Layers and elements alike.

**`set_element_visibility`** `path`, `visibility`. The text must be `preview`, `outline` or `invisible`, exactly so written; else `BadParamType`. Only the element's own field changes, not what is in it. Becoming `invisible` takes the element and all inside it out of the selection.

**`cycle_element_visibility`** `path`. `preview` → `outline` → `invisible` → `preview`, with the same effect on the selection. The selection does not come back with the third step.

**`toggle_element_lock`** `path`. Turns the element's own `locked` over. Locking takes it and all inside it out of the selection; unlocking selects nothing.

**`assign_id`** `path`, `id`. Writes the id, also over another one, also `""`, without looking whether it is taken; references to the old id then point at nothing. A path that names nothing does nothing.

### The form of an element to insert

`insert_at` and `insert_after` take the element in a second form, in which the type is a key around the fields:

```json
{"Rect": {"x": 5, "y": 5, "width": 10, "height": 10, "rx": 0, "ry": 0,
          "fill": {"color": {"Rgb": {"r": 1, "g": 0, "b": 0, "a": 1}}, "opacity": 1},
          "stroke": null,
          "common": {"opacity": 1, "locked": false, "visibility": "Preview",
                     "transform": null, "name": "Box", "id": "box1"}}}
```

An object with `"type": "rect"` as in the document's JSON, a missing field without a mark below, a value of the wrong type, a word that is not known, or a second key beside the type is `BadParamType`. Extra fields inside are ignored. Marked `?`: may be missing.

| type key | fields |
|---|---|
| in each: `common` | `opacity`, `locked`, `visibility` (`Preview`, `Outline`, `Invisible`), `transform?` (null or `{a,b,c,d,e,f}`), `mode?` (as in the document), `mask?`, `tool_origin?`, `name?`, `id?` |
| `Rect` | `x y width height rx ry`, paint |
| `Ellipse` | `cx cy rx ry`, paint |
| `Line` | `x1 y1 x2 y2`, `stroke?`, `width_points` (a list), `stroke_gradient?` |
| `Polyline`, `Polygon` | `points` (pairs), paint |
| `Path` | `d`, `width_points`, paint, `fill_rule?` (`nonzero`, `evenodd`), `stroke_brush?`, `stroke_brush_overrides?` |
| `Text` | `x y width height`, `tspans`, `font_family font_size font_weight font_style`, `text_decoration` (one string), `fill?`, `stroke?`; may be missing, as strings: `text_transform font_variant baseline_shift line_height letter_spacing xml_lang aa_mode rotate horizontal_scale vertical_scale kerning text_anchor` |
| `TextPath` | `d`, `start_offset`, and those of `Text` without the box |
| `Group`, `Layer` | `children` (elements in this same form), `isolated_blending?`, `knockout_group?`; a layer also `color?` and `print?` |
| `Live` | `kind` beside its fields, all in one object: `reference` with `target`, `transform?` (its `instance_transform`); `compound_shape` with `operation`, `operands`; `generated` with `concept_id`, `params`; `transformed` with `child`, `matrix`, `scale_strokes`; `recorded` with `ops`, `inputs`. `fill?`, `stroke?` where the kind has them |

- **Paint** is `fill?`, `stroke?`, `fill_gradient?`, `stroke_gradient?`. Null is the same as missing.
- **A colour** is `{"Rgb": {r,g,b,a}}`, `{"Hsb": {h,s,b,a}}` (h in degrees) or `{"Cmyk": {c,m,y,k,a}}`, the rest from 0 to 1.
- **A stroke** needs all of `color width linecap` (`Butt Round Square`) `linejoin` (`Miter Round Bevel`) `miter_limit align` (`Center Inside Outside`) `dash_pattern` (always six numbers, filled up with 0) `dash_len` (how many of them count) `dash_align_anchors start_arrow end_arrow` (`None`, `SimpleArrow`, `OpenCircle` and so on: the document's words joined, each with a capital) `start_arrow_scale end_arrow_scale arrow_align` (`TipAtEnd CenterAtEnd`) `opacity`; only `dash_offset?` may be missing.
- **`d`** is a list of `{"MoveTo": {x,y}}`, `LineTo`, `CurveTo` (`x1 y1 x2 y2 x y`), `SmoothCurveTo` (`x2 y2 x y`), `QuadTo` (`x1 y1 x y`), `SmoothQuadTo` (`x y`), `ArcTo` (`rx ry x_rotation large_arc sweep x y`) and the bare string `"ClosePath"`.
- **Text pieces**, gradients and masks have the names of the document's JSON, but every colour, fill and stroke in them, and a mask's `subtree`, is in this second form. A piece needs only the keys that say something.

## By id

**`move_by_ids`** `ids`, `dx`, `dy`. Selects the elements with these ids as `select_by_ids` does, then moves them as `move_selection` does. So what is locked is neither selected nor moved. Never refused. If nothing is found that is not locked, the selection is empty afterwards and nothing moves.

**`copy_by_ids`** `from` (ids), `dx`, `dy`. The same with `copy_selection`: no copy is made of what is locked, the copies are selected and have no ids.

## The whole document

**`show_all`.** Every element whose own `visibility` is `invisible`, at any depth, becomes `preview`; `outline` stays. The selection becomes exactly those elements, layers too, but without one that lies inside another of them. When none was hidden the selection becomes empty.

**`unlock_all`.** Takes the lock off every layer and every element at any depth of layers and groups; what is inside a live element keeps its own. The selection stays.

**`ungroup_all`.** Dissolves every group at any depth, as `unpack_group_at` does, except those that are locked themselves or by an ancestor, and a group that stands directly among the layers: this one stays, and the groups inside it are dissolved. Groups inside live elements stay. If at least one was dissolved the selection is empty afterwards; else nothing changes.

**`paste`** `svg` or `text`, `offset`, (`preserve_layers`). When the key `text` is there it is used and `svg` is not looked at; a text that is null, no string or `""` does nothing. Without `text`, a missing `svg` is `MissingParam`, one that is no string `BadParamType`. A missing `offset` is 0. A drawing that cannot be read or holds nothing does nothing.

When the active layer is locked and what is pasted would go into it, even in part, nothing is pasted and the operation is refused with `LockedTarget`. What would paste nothing anyway, an empty text for example, does nothing there too, and is no refusal. A hidden layer takes a paste.

A text that begins as a drawing (`<?xml` or an `svg` element, after blanks) is read as one. Any other text becomes a point text; CLIPBOARD.md, *What Paste takes the clipboard for*, says how it looks and where it stands. `offset` (a number) moves what is pasted right and down. Pasting the same thing again and again moves it further each time: the Nth time in a row by N times `offset`. Another content, or an `offset` of 0, does not go on with the row, and Undo sets the count back. The pasted elements go on top of the layer `selected_layer`, or with `preserve_layers` true into layers of the same names, and become the selection. All else is in CLIPBOARD.md.

## References and symbols

An absent target is never refused here: it does nothing. The refusals are only those of the parameters, all of them required, in the order given. New references go on top of the layer `selected_layer`, whether or not it is locked, and are selected; without a layer nothing happens. (What the button Place Instance should do with a locked layer is in LIVE.md, *Symbols and masters*.) LIVE.md says what a reference shows, EDITING.md the depth of these edits.

| verb | parameters | effect |
|---|---|---|
| `create_reference` | `target_path`, `target_id`, `ref_id` | the element gets the id `target_id` unless it has one; a `reference` with the id `ref_id` to the id it then has is added |
| `make_symbol` | `path`, `master_id`, `ref_id` | the element moves among the document's `symbols` with its own id, or `master_id` when it has none; at its place stands a `reference` to it with the id `ref_id`. The selection stays as it is, with its entries inside the element too, which then name nothing |
| `place_instance` | `master_id`, `ref_id` | a new `reference` to `master_id` is added; the master need not exist |
| `redefine` | `master_id`, `path`, `ref_id` | the element becomes the master `master_id` in place of the old one, its own id lost, and at its place stands a `reference`. The selection as for `make_symbol`. Without such a master, nothing |
| `detach` | `path` | the `reference` is replaced by a copy of what it shows, which has no id and no longer follows the master; nothing for other elements |
| `delete_symbol` | `master_id` | the master goes; references to it stay and show nothing |
| `set_instance_transform` | `path`, `transform` | writes the `instance_transform` of a `reference`. An object with `a` to `f`; one that is missing is **0**. Anything but an object is `BadParamType`; on other elements nothing |

## Attributes of letters

**`set_character_attribute`** `path`, `attribute`, `value`, `char_start`, `char_end`. The first three are required, `attribute` and `value` as strings; they are checked in this order. The numbers count code points from the start of the text, `char_end` not included; missing, negative or no whole number is 0.

It does nothing when the path names no `text` or `text_path`, and when the range runs backwards or ends after the text. It writes these:

| `attribute` | `value` |
|---|---|
| `font_family`, `font_weight`, `font_style` | any string, also `""` |
| `font_size` | a number written as text, `"20"`, `"1e1"`, also a negative one; not `"20px"` or `" 20"` |
| `fill` | six hex digits with or without `#`, which gives a fill of opacity 1, or `none` in any case; not a colour's name, nor three or eight digits |

The pieces are cut at both ends of the range. Each piece within the range gets the value. Then each of these pieces whose value of this attribute equals the element's own loses it (for `fill`, colour and opacity must both be equal; `none` equals an element without a fill). Then neighbours that say the same are joined and empty pieces go (see TEXT.md). A value that is not in the table is not written, an attribute that is not there does nothing to the pieces, and an empty range holds none; but the rest is still done, and is an undo step if it changes something. When a piece is cut its left part keeps the `id` and the right part gets one more than the greatest id in the text; when two are joined the left one's id stays.

Example: "Hello world" stands as two pieces, `Hello ` (id 0) and `world` (id 1, bold). `font_weight` `bold` on 4 to 6 gives `Hell` (0) and `o world` (2, bold). `font_weight` `normal` on 6 to 11, where the element itself is `normal`, gives one piece `Hello world` (0).

## Artboards, setup and print

ARTBOARDS_PRINT.md has the refusals, the effects and the fields. These operations make undo steps like all others and leave the selection alone; only `duplicate_artboard` with `artwork` adds elements.

| verb | parameters |
|---|---|
| `create_artboard` | `id`, (`fields` object) |
| `delete_artboard_by_id` | `id` |
| `duplicate_artboard` | `id`, `new_id`, `name`, `offset_x`, `offset_y`, (`artwork` paths) |
| `move_artboards_up`, `move_artboards_down` | `ids` |
| `set_artboard_field` | `id`, `field`, `value` |
| `set_artboard_options_field` | `field`, `value` |
| `set_document_setup_field`, `set_print_preferences_field`, `set_marks_and_bleed_field`, `set_output_field`, `set_graphics_field`, `set_color_management_field`, `set_advanced_field` | `field`, `value` |
| `set_output_ink_field` | `index`, `field`, `value` |

## Ungrouping, concepts, history

| verb | parameters | effect |
|---|---|---|
| `ungroup_selection` | | dissolves the selected groups; the children are selected |
| `place_concept_instance` | `concept_id`, `elem_id`, (`params` object, plain `{}`) | adds a `generated` live element and selects it |
| `set_concept_param` | `path`, `name`, `value` | changes one entry of its `params`; a value that is missing or no number is written as 0 |
| `apply_concept_operation` | `path`, `changes` (object) | writes several entries at once, of any type |
| `promote_to_concept` | `path`, `concept_id`, (`params`), (`transform`: six numbers) | puts a `generated` element in the place of the one at `path`, with its id, name, paint and other common fields and the given transform, else {1,0,0,1,0,0} |
| `snapshot`, `undo`, `redo` | | see below |

An absent target does nothing in all of them. The parameters without brackets are required, but for `value`; their faults are those of *How parameters are read*. See LIVE.md for concepts.

## What one undo step is

An **undo step** (elsewhere it is called a transaction, or a snapshot) is what one press of Undo takes back. A step has a beginning and an end. All operations between them belong to it, and between the end of one step and the beginning of the next the document is at rest.

- **An action of a menu or a panel** is one step, whatever number of effects it has, named after the action.
- **An operation that comes outside a step** makes a step of its own; the selecting ones make none.
- **A step begun inside a step** joins it. Only the end of the outermost one ends it.
- **The operation `snapshot`** ends the step in which it stands and begins the next.

A step may have a `name`, and a `label` that marks it as a named version of the document. No menu shows either. The name has one effect, in *Nudges join*.

### What is a step and what is none

A step that has ended is kept only if the document has changed from its beginning to its end. Compared are the elements, the masters, the selection, `selected_layer`, the artboards with their options, the setup and the print settings. A number that differs at all differs: 0.0000001 is not 0. When all are equal the step is dropped without a trace: nothing to undo, and **what Redo holds stays**.

- A move by 0, a move there and back within one step, a name set to the name it had: no step. But a move by 0 gives a live element without a transform the identity, unless it is a compound shape (DOCUMENT.md, *Moving an element*), and that is a change.
- **Selecting:** alone, or through the tools and panels, a selection is never a step. Within a step it is a change like others. So a step that holds only a `select_all` is kept when the selection becomes another one, and Undo brings the old selection back; the same `select_all` outside a step makes none.
- A move of 0.0000001 points is a change of an element and so a step.

### Undo and Redo

**Undo** puts the document back as it was at the beginning of the last step, all of it: elements, masters, selection, `selected_layer`, artboards, options, setup, print settings. The document it leaves is kept for Redo. **Redo** puts that one back.

- A selection made after the last step without a step of its own is lost to Undo; Redo brings it back, for what Redo restores is the document as it stood when Undo was pressed.
- With nothing to undo or redo they do nothing.
- **A new step empties Redo,** at its end and only if it is kept. Selecting does not.
- **jas keeps 100 steps.** The 101st pushes out the oldest: after 105 steps Undo can be pressed 100 times and arrives at the document after the 5th. The oldest goes when the next step begins, so with 100 steps there it is lost even when the new one turns out to change nothing.
- Zoom, scrolling, the tool, panels and dialogs are not part of the document and stay.
- `undo` and `redo` can also be sent as operations. They first end the step that is open, then go back or forth. **The next operation that is no selecting one begins a new step,** and all that follow belong to it, selecting ones too. Selecting operations before it stand alone and make no step. This new step has no name, nor has the one that `snapshot` begins; `snapshot` begins it at once, so that a selecting operation right after it counts.

`active_document.can_undo` is true when there is a step to take back, an open one that has changed something included. `can_redo` is true when Undo has been pressed since the last kept step, and while an open step has changed something it is false. While a text is being typed both are those of the typing session (TYPING.md).

### Nudges join

Pressing an arrow key ten times should not cost ten Undos. So a step that consists of exactly one move, `move_selection` or `move_by_ids`, is joined to the step before it when all of this holds:

1. Nothing has been undone since that step.
2. The last operation of that step is the same verb, for `move_by_ids` with the same `ids`; or it is a copy (`copy_selection`, `copy_by_ids`). After a copy a move by either verb joins, whatever it moves, and the copy goes on being the last operation, so that any number of moves can follow.
3. Both steps have the same name, or both none.
4. No other selection was made in between, not even if the old one was then restored. Selecting again just what is selected does no harm.
5. The document was not saved in between: the saved step stays as it was saved, and one Undo leads back to it.

**Which operations count here.** All that the steps hold, selecting ones too and those that did nothing, such as a name set to the name it had: beside one of them a move is no longer alone, and after one of them it is not the last. Only these are as if they were not there: a refused one; a scale, rotation or shear that does nothing by the table above; `move_elements` with no paths or into a forbidden place; `wrap_in_group` and `wrap_in_layer` with no paths; `set_attr_on_selection` that changes nothing; a `paste` that pastes nothing; `move_artboards_up` and `move_artboards_down` that move nothing.

The two moves then count as one of the sum of both. Undo takes back the whole row. If the sum is 0 in both directions and the row began with a move alone, the document is as before it and the step vanishes.

| steps | Undo once gives |
|---|---|
| move by 1; move by 2; move by 3 | the document before the first |
| copy by 5; move the copies by 2 | the document without the copies |
| set a name and move by 1; move by 2 | the document before the name was set: the last operation of the first step is a move |
| move by 1 and set a name; move by 2 | only the 2 is taken back |
| move by 1, named `a`; move by 2, named `b` | only the 2 |
| move by 1; select another element; move by 2 | only the 2 |
| move by 1; move by −1 | no step was left; `can_undo` is false |
| copy by 1; move the copies by −1 | the document without the copies |
| move by 1; scale by 1 and 1, move by 2 | the document before the first |
| move by 1; set a name that is there already, move by 2 | only the 2 |
| copy by 1; `move_by_ids` of some other element by 2 | the document without the copies, the other element at its old place |

Drags on the canvas do not join: two drags of the same element are two steps.

## Gestures and live edits

**A drag on the canvas is one step,** from the press to the release, however many times the mouse moved and the document was redrawn. At the release the step is kept or dropped by the rule above, so a click that only selects, a marquee, and a drag back to exactly where it began leave no step. The record of a drag holds one move, from the beginning to the end.

- **Escape during a drag** puts the document back as it was at the press. No step. With the Selection, Interior Selection and Partial Selection tools the selection too becomes what it was before the press.
- **Another command during a drag** (a key's action, saving) first ends the step with what the drag has done so far, then runs. What the mouse still does until the release is a step of its own. When the drag has changed nothing yet, nothing is kept.
- **Undo during a drag** takes back the drag so far and ends it: what the mouse still does until the release changes nothing and makes no step, and Redo brings back what the drag had done. When the drag has changed nothing yet, Undo takes back the step before, and the steps that can be redone stay.
- **An Artboard drag** is only a preview until the release, and no step before it (TOOLS.md).
- **A release that never came,** because the mouse left the window: the next press ends the old gesture first. Its step is kept.
- **Changing the tool** in the middle of a drag takes the drag back as Escape does, and leaves no step. The selection becomes, with the same three tools, what it was before the press. Which tools make several steps out of one stay (the pen) is in TOOLS_DRAWING.md.

**A slider or a colour field that is dragged** changes the document on every move of the mouse, and is one step. The document of the first change is kept aside; the release makes the step from it. Undo while such a drag is open gives up that kept document.

**A dialog with a preview** (Scale, Rotate, Shear options) keeps the document it was opened on. Each new value is applied to that one, not to the last preview. Cancel, Escape and closing put it back, and leave no step; OK makes one step. A preview does not make the document modified.

**Typing** is one step from the first letter to the end of the session, held open between the keys; another command in between cuts it. While a text is being edited, Undo and Redo belong to the session (see TYPING.md).

## Saved and modified

A document is **modified** whenever it is not as it was last saved, opened or made: when it stands at another step than then, when that step was undone and a new one cut it off, or when an open drag or typing session has changed something.

- Selecting, zooming and previews do not modify it.
- Undo back to the step at which it was saved: not modified. Redo from there: modified.
- Saving first ends an open drag or typing session, whose work goes into the file and becomes a step.
- Undo and then another edit: modified, although as many steps are applied as when it was saved.

A new document is called `Untitled-1`, the next `Untitled-2`, going on after the greatest number in use. As long as its name begins with `Untitled-`, it has never been saved to a file. On the page Save asks for no name: it downloads the file under this one (APP.md). What asks before closing is in APP.md.

## Operations that are kept: recipes

The list of steps lives as long as the tab. No file holds it: a drawing that is opened has no history, whatever program wrote it.

In one place operations do stand in a document: a live element of kind `recorded` has in `ops` a recipe and in `inputs` the ids it starts from. The recipe is written with two operations of its own, each as `{op, params, targets}`:

| `op` | `params` | effect |
|---|---|---|
| `copy` | `from` (ids), `dx`, `dy` | makes a moved copy of each; the copies are called `$0`, `$1`, … in the order they are made through the whole recipe |
| `translate` | `ids`, `dx`, `dy` | moves these, inputs or copies |

It never changes the inputs: it is worked through anew whenever they change, and the element shows the result. See LIVE.md, *Recorded elements*.

## Worked examples

The document has a layer A with three rectangles, `[0,0]` at 0,0, `[0,1]` at 20,0 and `[0,2]` at 40,0, each 10 by 10, and `[0,0]` is selected.

1. In one step: `move_selection` by 1; `delete_at` without a path; a verb `frob`; `move_selection` by 2. The second is refused with `MissingParam`, the third with `UnknownVerb`; the rectangle stands at 3,0; there is one step.
2. Three steps: one moves by 1; one is `{"op": "undo"}`; one names `[0,0]` "q". The rectangle stands at 0,0 with the name; `can_undo` is true, `can_redo` false. Had the third step been a `delete_at` of `[0,9]`, it would have been refused with `MissingTarget`, and `can_redo` would be true.
3. `wrap_in_group` with `[[0,2],[0,0]]` and the id `g1`: layer A holds the one at 20,0 at `[0,0]`, and at `[0,1]` the group `g1` with the rectangles at 0,0 and 40,0 in it. The selection is `[0,1,0]`.
4. `move_elements` with `paths` `[[0,2],[0,0]]`, `parent` `[0]`, `index` 1: the only child that stays is the one at 20,0, and the two land above it, first the one at 0,0. The order of x is 20, 0, 40; the selection is `[0,1]`. `index` 2 would be a `MissingTarget`.
