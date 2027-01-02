# State, actions and effects

This page says where the app keeps what is not the document, how an action of `actions.yaml` is carried out, and what each effect in an `effects` list does. Expressions, and the names they see, are in SCHEMA.md. What a widget does to start effects is in WIDGET_EVENTS.md, the verbs behind `doc.op` are in OP_LOG.md, and the effects that only a tool's YAML may use are in TOOLS.md and TOOLS_DRAWING.md.

Effects run in two places: in the **app** (actions, menus, panels, dialogs, keys) or in a **tool** (the handlers of a tool's YAML). The two know mostly the same effects. Where they differ this page says "in the app" or "in a tool".

## The four stores

| Store | Read as | Written by | Starts with |
|---|---|---|---|
| state | `state.key` | `set`, `toggle`, `swap` | the `default` of each key in `state.yaml`, null if it has none |
| panel state, one for each panel | `panel.key` | `set_panel_state`, `list_push`, `list_toggle`, `select`, `pop` | the `default` of each key in the panel's `state` |
| dialog state, while a dialog is open | `dialog.key` | `set` on `dialog.key`; a bound widget | the `default` of each field, then `init`: see *Dialogs* |
| tool state, one for each tool | `tool.id.key` | `set` on `tool.id.key`, in a tool only | the `default` of each key in the tool's `state` |

- **None of the four is part of the document.** Undo does not bring an old value back. After the fill of a selection is changed and undone, the element has its old fill again, and the next new element still gets the new colour.
- The active tool, `fill_on_top`, the stroke fields, the Align and Boolean options, the libraries and most panel state belong to the app and are the same for every open document. The other keys of `state.yaml` (the options of the tools, for one) are kept for each open document by itself, and so are the row selection, the collapsed rows and the isolation of the Layers panel, the selection of the Artboards panel, and the recent colours.
- Only two things here survive a restart: the Boolean options, which are saved with the layout of the panels, and the changed preferences. The libraries start again from the workspace's files.
- `state.brushes_open_libraries` starts with one entry `{id, collapsed: false}` for each id in the preference `brushes.persistent_libraries`, or for `default_brushes` when that list is empty, whatever `state.yaml` says.

## How an action is carried out

An action is found by its name in `actions.yaml`. A name that is not there does nothing.

1. The parameters are those the caller gave. For a declared parameter that was not given and has a `default`, that value is added; one without a default is missing, and reads as null. The types of parameters are not checked.
2. `enabled_when` is **not** asked. The menus, the keys and the widgets ask it and then do not call the action (see WIDGET_EVENTS.md). An action that is called from another action runs in any case, so every effect must bear an empty selection.
3. **The scope is taken once, when the action starts.** `state`, `panel` and `active_document` keep the values of that moment for all effects of the list, however much the effects before have changed. Only three things follow: the names bound by `let` and `as`, and `dialog`, which always holds the fields as they are now.
4. The effects run in order.
5. If the list has opened an undo step, the step is closed at the end.

The third rule matters. `flip_stroke_profile` first writes `not panel.profile_flipped` to the panel and then `not state.stroke_profile_flipped` to the state. The two names stand for the same value, and yet the second does not turn it back, because it still reads the old one. An action called by `dispatch` takes a new scope and sees everything done so far. The one other exception is the name `panel` in `set_panel_state`, see there.

An effect is an object whose key is the effect's name, or, when it needs nothing, the bare name: `snapshot`, `close_dialog`. **An effect that is not known does nothing**; the app writes a line to the console and goes on with the next. The same holds for an effect that is refused, whose path leads nowhere or whose value has the wrong type: nothing that comes after it is held back, and nothing is taken back.

**Values.** A string in an effect is an expression. Anything else (a number, `true`, `null`, a list) is the value itself. So `value: "'round'"` is the text round, and `value: round` is what the name `round` holds, which is null. Where an effect takes a string plainly, this page says so.

**The order of keys.** Where an effect or an `init` holds several named entries (`set`, `let`, `init`, `params`), they are worked out in the order of their names by code points, not in the order in which the file has them.

**Dialogs come last.** Opening or closing a dialog from an action that no dialog has called happens after the whole list has run. In an action that a dialog called it happens at once, and the effects after it see the dialog that is then open.

### Undo steps

| What runs | Undo steps |
|---|---|
| `snapshot` or `doc.snapshot` in the list | one, from there to the end of the list that has it. A second one in the same list changes nothing. What changed the document before the first one is a step of its own |
| a `then`, `else` or `do` list, or an action called by `dispatch` | joins the open step; if none is open, it may open and close its own |
| an effect that changes the document, no step open | one for this effect, all its keys together |
| nothing in the document has changed when the step closes | none: what Undo and Redo could do stays as it was |
| views, stores, libraries, dialogs, a selection by itself | none |

A step is known by the name of the action that opened it. Example: `set_stroke_cap` has no `snapshot` and writes the panel and the state, each of which changes the strokes of the selection; the second finds nothing left to change, so there is one step.

## Writing the state: `set`, `toggle`, `swap`

**`set: {key: value, …}`** writes several keys. All values are worked out first, then written. In the app a key is

- `dialog.field` (also `$dialog.field`) while a dialog is open. The field is written as a widget would do it, through the field's own `set` when it has one. With no dialog open it does nothing;
- or a bare key of `state.yaml`. A key that is not declared there, one with `state.`, `panel.` or `tool.` before it, and one that begins with `_drag_` or `_resize_` is refused, with a line on the console.

The value must fit the declared `type`:

| Type | Accepted |
|---|---|
| bool | a bool, or exactly the strings `true` and `false` |
| number | a number, or a string of an optional `-`, digits, and perhaps a point with digits after it. Not `+4`, `.5`, `5.`, `1e3`, a string with spaces, or a bool |
| string | a string |
| `color` | six hex digits with or without `#`, in large or small letters; kept as `#rrggbb`. (`#` and three digits have become a colour of six before that, see SCHEMA.md) |
| enum | one of the listed values |
| list, object, path | a list; an object or a path |

Null is accepted only where the key is `nullable`. A value that does not fit is refused: **that key keeps its old value, and the other keys of the same `set` are written.** Setting `paintbrush_fidelity` to the string `4`, `paintbrush_keep_selected` to 0 and `paintbrush_edit_selected_paths` to the string `True` writes the first alone.

Some keys do more than keep a value:

| Key | What happens |
|---|---|
| `fill_color`, `stroke_color` | the paint for the next new element, and the same paint for every selected element; null takes the paint away. An element that had paint keeps its opacity, a stroke its width and all else. While a range of text is being edited, the fill goes to that range (see TEXT_PANELS.md) |
| `stroke_width` and the other `stroke_…` keys | the field of the Stroke panel, the stroke of the next element, and the strokes of the selection (see STROKES.md) |
| `active_tool` | the tool is changed, as a click on it does (see TOOLS.md) |
| `gradient_type`, `gradient_angle`, `gradient_aspect_ratio`, `gradient_method`, `gradient_dither`, `gradient_stroke_sub_mode`, `gradient_stops`, `gradient_value`, `gradient_stop_opacity`, `gradient_stop_location`, `gradient_stop_color`, `gradient_stop_delete`, `gradient_stop_picking`, `gradient_midpoint_location` | not in `state.yaml`, but allowed: they work on the gradient of the selection and on its selected stop (see PANELS.md) |
| `align_…`, `boolean_…`, `last_boolean_op` | the options of those panels |
| `toolbar_visible`, `canvas_visible`, `dock_visible`, `dock_collapsed`, `canvas_maximized`, `active_tab`, `tab_count` | the value is accepted and nothing else happens: the panes and the tabs have their own actions (see WORKSPACE.md) |

In a tool a key may have `tool.id.`, `panel.` (the panel in front), `dialog.` or `state.` before it, with or without a `$`; without any it is a key of the state. There no type is checked.

**`toggle: key`** writes the contrary of a bool; what is no bool counts as false. The key is written plainly. In the app only keys of the table above can be toggled, and `fill_on_top` is the one in use; `dock_collapsed` does nothing.

**`swap: [a, b]`** exchanges two keys. They are read as `state.a` and `state.b` are, so for the two paints from the selection. It is one undo step.

`increment` and `decrement` (`{key, by}`) do nothing in the app; the number of tabs follows the tabs. In a tool they add or subtract `by` (1 if none is given), and a missing value counts as 0.

## Binding, choosing, repeating

**`let: {name: value, …}`** binds names for the effects that follow **in the same list** and in the lists inside them. Each name sees those bound before it. When the list ends they are gone. They hide the names of the scope. A tool may also write `let` with `in: [effects]`, which binds them for that inner list alone; the app does not carry out `in`.

**`as: name`** beside an effect binds what the effect gives back in the same way: the new layer of `doc.create_layer`, the copy of `doc.clone_at`, the element taken out by `doc.delete_at`, the new master's id of `doc.new_symbol` and `doc.duplicate_symbol` (null if nothing was made).

**`if: {condition, then, else}`** runs one of two lists. The condition is a string with an expression; anything else in its place counts as false. A missing list is empty. A tool may write `if: condition` with `then` and `else` beside it; the app does not know that form and does nothing.

**`foreach: {source, as}`** with `do` runs the list `do` once for each member. `source` is worked out once, before the first round; if it is no list, nothing happens. The member stands under the name `as` (`item` if there is none), and beside it the bare name `_index` counts from 0. A name bound in one round is not there in the next.

**Paths in the source are not corrected** when the rounds before have moved elements. So a list of paths has to be walked from the greatest path to the smallest. *Example.* A layer has two elements, and `doc.delete_at` runs over `[0,1]`, `[0,0]`: both go. Over `[0,0]`, `[0,1]` the element at `[0,0]` goes first; now nothing lies at `[0,1]`, that round does nothing, and one element is left. The actions of the Layers panel walk `active_document.layers_panel_selection_in_order` backwards, never the rows in the order of the clicks.

**`dispatch: name`** or **`dispatch: {action, params}`** carries out another action, by the rules above, and then goes on. It sees the app's names and the open dialog, but neither the `param` nor the bound names of the caller; what it needs is given in `params`. There a string is an expression, with one addition: a single name that is null stands for itself, so `mode: create` gives the text create. In a tool the action also sees what the handler sees, and defaults of parameters are not filled in.

**`log`** does nothing that can be seen.

## Writing a panel: `set_panel_state`

`{key, value, panel}`. `panel` is the short name (`stroke`) or the full id (`stroke_panel_content`). In `value` the name `panel` means **the state of the panel that is written, as it is now**, not as it was when the action started; all other names are those of the action.

A write names its panel. Without `panel` only two kinds of key may be written: the Stroke panel's, and the keys marked "by name" below, which find their own panel in any case.

Most writes are simply kept: no type is checked, a key that is not declared is kept too, and null is a value. These keys do something else or are more careful:

| Panel | Key | What happens |
|---|---|---|
| `stroke` | any | a field of the Stroke panel, and the strokes of the selection. No word is checked: a `cap` that is no cap is kept and drawn as butt |
| `layers`, by name | `layers_panel_selection` | must be a list; members that are no paths are dropped |
| `layers`, by name | `search_query` | kept, the same for all documents |
| `layers` | `type_filter` | a list; kept, the same for all documents |
| `layers` | `collapsed_paths`, `renaming_element`, `solo_path`, `solo_saved` | kept, for the active document |
| `artboards`, by name | `artboards_panel_selection`, `panel_selection_anchor`, `renaming_artboard`, `reference_point`, `rearrange_dirty` | kept |
| `align`, by name | `align_to`, `key_object_path`, `distribute_spacing_value`, `use_preview_bounds` | the same values as the keys `align_…` of the state. `value` sees only `panel` and `state` of the Align panel, so `param.target` is null here and writes nothing; the actions write the state as well |
| `properties`, by name | `prop_x`, `prop_y`, `prop_w`, `prop_h`, `prop_rotation`, `prop_shear`, `prop_opacity`, `prop_blend` | the selection is changed (see PANELS.md); here the value is taken as it is, never as an expression. `prop_constrain` is kept |
| `character` | `all_caps`, `small_caps`, `superscript`, `subscript`, `snap_to_glyph_visible` | the text in question is changed (see TEXT_PANELS.md) |
| `opacity` | `thumbnails_hidden`, `options_shown`, `new_masks_clipping`, `new_masks_inverted` | kept if it is a bool |
| `color` | `mode` | one of the five modes; anything else does nothing |
| `swatches` | `thumbnail_size`, `open_libraries` | kept |
| `symbols`, `concepts` | `selected_symbol`, `selected_concept` | kept; an id or null |

## Lists

**`list_push: {target, value, unique, max_length}`** puts a value at the **front** of `active_document.recent_colors`: a colour or a string, nothing else. Six hex digits, with or without `#`, are kept as `#rrggbb`. With `unique: true` an equal one further back is dropped first, and what goes beyond `max_length` falls off the end. With the target `panel.isolation_stack` it puts a path at the **end**, but only the path of a group or a layer. In the app any other target does nothing; a tool may push to the front of any `panel.key`.

**`pop: panel.isolation_stack`** takes the last path off; with nothing there it does nothing. In a tool `pop` takes the last member off any list.

**`list_toggle: {target: panel.key, value, panel, key, insert, flip}`** puts a member in or takes it out.

- Plain: if the list has a member equal to `value`, the first such is removed; else `value` goes to the end. The list `[a, b, c]` toggled twice with `a` is `[b, c, a]`.
- With `key: id` the members are objects, and the one whose `id` equals `value` is meant. It is removed, or a new one is added at the end, `{id: value}` with the members of `insert`.
- With `flip: field` as well, the bool `field` of the member found is turned over and the member stays; if none is found nothing happens.
- Without `panel` the panel is the one the action was pressed in, or whose menu it was picked from; if there is none, nothing happens. `panel.type_filter` is always that of the Layers panel.

**`select: {target, list, scope, scope_value, mode, order}`** is a click on a tile. `list` and `scope` are keys of the panel in which the click happened, written plainly; `target`, `scope_value` and `order` are expressions.

- If `scope` does not hold `scope_value` yet, it is written, and the list becomes `[target]` whatever the mode: a selection never spans two libraries.
- `mode: single` makes the list `[target]`. `toggle` takes `target` out if it is there, else adds it at the end. `extend` makes it all whole numbers between the first member of the list and `target`, both included. With `order`, the list of all members as they are shown (brushes are selected by slug), it makes it the part of `order` between the two, both included, in that order. With an empty list, or where one of the two is no number and not in `order`, it makes `[target]`. `auto` is `extend` with Shift held, `toggle` with Ctrl or Command, else `single`.

## Dialogs

**`open_dialog: {id, params, result_to, nested}`** makes the dialog and shows it. `id` is written plainly; one that is not known does nothing. Strings in `params` are expressions in the scope of the opener.

1. Each field of the dialog's `state` gets its `default`, or null. A field with a `get` holds nothing of its own.
2. The entries of `init` are worked out and written, in the order of their names. Each sees `param`, and `dialog` as far as it has come. **A null is written too**: `artboard_options` opened for an artboard that does not exist has null for its name and sizes, not the plain values.
3. The dialog is shown. It replaces the open one, unless one of these is given:
   - `result_to`, an expression whose text is `dialog.` and a field of the open dialog: the new dialog lies over the open one, and what it is closed with goes into that field. (An expression that gives anything else, such as the text fill, counts as not given.)
   - `nested: true`: it lies over the open one and gives nothing back.

**`close_dialog`** closes the topmost dialog and brings back the one it lay over, with all its fields as they were. Bare, with null, or with a text such as `None`, it hands nothing back. `close_dialog: {result: value}` writes the value into the field that `result_to` named, directly, not through that field's `set`. With no dialog open it does nothing. `clear_dialog_snapshot` does nothing in the app.

How a dialog shows its effect on the document while it is open, and takes it back, is in DIALOGS.md.

**`open_menu: {id}`** opens the submenu with that id in the menu of the panel that was pressed.

## Timers

A widget may have `start_timer: {id, delay_ms, effects}` on `mouse_down` and `cancel_timer: id` on `mouse_up`. The timer waits `delay_ms` (250 if none is given) and then runs its effects. Starting one with an `id` that is running begins again from the start. A timer carries out only `open_dialog`, `close_dialog` and `set` of `fill_on_top`. A dialog that it opens stands where the pointer was pressed down. In an action these two effects are unknown.

## Preferences

`preferences.yaml` gives the plain values. What a person changes is kept apart and laid over them, key by key, and survives a restart. A value that is changed back to the plain one is dropped, so that a new version's plain value counts again.

**`preferences.toggle_member: {key, value}`** is the one effect that changes a preference. `key` is a dotted name such as `brushes.persistent_libraries`, written plainly; if a list lies there, `value` is taken out of it if it is a member, and else added at the end. If there is no list, or `value` is null, nothing happens.

The app itself uses only `viewport` and `brushes` of the preferences. The others are declared.

## Libraries of swatches, brushes and gradients

The app holds three collections, `data.swatch_libraries`, `data.brush_libraries` and `data.gradient_libraries`. Each is filled at the start from the workspace's files, a file's name without its ending being the library's id. A library is an object with `name`, `description` and a list `swatches`, `brushes` or `gradients`. A brush has a `slug`, by which it is named; swatches and gradients are named by their place in the list, from 0.

**Editing a library is never an undo step,** and elements that were painted from a swatch do not change; a brushed stroke is drawn with the brush as it is now. In the effects below `library` is an id. If there is no such library, nothing happens.

| Effect | What it does |
|---|---|
| `swatch.store: {library, mode, index, name, color, color_mode}` | `mode` `edit` changes the swatch at `index` (nothing if there is none); any other mode adds one at the end, with `color_type` `process` and `global` false. The colour is stored in small letters with one `#` before it, and is not looked at further: `abc` gives `#abc`. A colour that is null or no string is `#000000`, a missing or empty `color_mode` `rgb`, a name that is no string the empty text |
| `swatch.duplicate_selected: {library, indices}` | each swatch gets a copy right after it, named with ` copy` at the end; the copies are selected, and with no `indices` nothing is. With the places 0 and 1 selected, the copies are at 1 and 3 |
| `swatch.delete_selected: {library, indices}` | they are removed, and nothing is selected |
| `swatch.sort_by_name: {library}` | in the order of code points, equal names as they stood; nothing is selected. `R=0 G=0 B=102` comes before `R=0 G=0 B=51` |
| `swatch.select_unused: {library}` | selects all whose colour is no fill and no stroke in the document |
| `swatch.add_used_colors: {library}` | each fill and stroke colour of the document, at any depth, that the library lacks is added at the end, in the order of the hex values, named like `R=255 G=128 B=0`, with `color_mode` `rgb` |
| `brush.duplicate_selected: {library, slugs}` | as for swatches; the slug of a copy is the old one with `_copy`, or `_copy_2`, `_copy_3` … if that is taken |
| `brush.delete_selected: {library, slugs}` | they are removed, and nothing is selected; if `state.stroke_brush` names one of them, it becomes null, and `state.stroke_brush_overrides` with it. For a stroke that used one see STROKES.md. With no `slugs` this effect and `brush.duplicate_selected` do nothing |
| `brush.sort_by_name: {library}` | as for swatches, but the selection stays, since it goes by slug |
| `brush.select_unused: {library}` | selects all that no stroke of the document names |
| `brush.options_confirm: {}` | see below |
| `swatch.save_library`, `brush.save_library`, `gradient.save_library`: `{library, name}` | see below |

**`brush.options_confirm`** reads the fields of the open dialog and goes by its parameter `mode`.

- `create`, and also any other word, no word, or no open dialog: a new brush at the end of the library in the parameter `library`, or of the first library if there is none of that id. Its name is the field `brush_name`, empty if the person typed nothing, and `Brush` if the field is null. The slug is that name in small letters with each character that is no ASCII letter or digit turned into `_`, and `_2`, `_3` … after it if it is taken. A brush of the type `calligraphic` gets `angle`, `roundness`, `size` and for each of them a variation, `{mode}` with `min` and `max` where the dialog has them; the other types get name, slug and type only. The new brush becomes the only selected one in the panel, and its library the selected library. A null type counts as `calligraphic`; an angle, roundness or size that is no number is stored as 0, 100 and 5, and a null variation as `fixed`.
- `library_edit`: the brush with the slug `brush_slug` gets the same fields; its slug stays.
- `instance_edit`: the library is not touched. The selected elements get the three numbers as the overrides of their brush, `{"angle":…,"roundness":…,"size":…}`.

**Saving a library** makes the id of the new library from its name: the name in small letters, of which ASCII letters and digits stay, every run of anything else becomes one `_`, and `_` at either end is dropped; if nothing is left, the id is `library`. ` Été 2 Set! ` gives `t_2_set`.

- If that is the id of the library being saved, it is saved in place with its new name.
- If another library has the id, `_2`, `_3` … is put after it.
- Then a copy with the new name, exactly as typed, is added beside the old library, opened in its panel, and made the chosen one (`selected_library`; for gradients `active_library_id`).
- The libraries that were open stay open.

In every case a file `<id>.json`, the library as indented JSON, is handed to the person as a download. An empty name does nothing; a name of spaces alone does not count as empty.

## Changing the document

| Effect | What it does |
|---|---|
| `doc.snapshot`, `snapshot` | opens the undo step |
| `doc.op: {op, …}` | the verb `op` of OP_LOG.md, with the other keys as its parameters. `op` is written plainly. A verb that is refused changes nothing |
| `doc.delete_selection` | removes the selected elements |
| `doc.translate_selection: {dx, dy}` | moves the selection. A string from outside, such as the parameter `"5"`, is no number and moves nothing; 0 and 0 do nothing |
| `doc.copy_selection: {dx, dy}` | puts a copy of the selection, moved so far, and selects the copy |
| `doc.set_attr_on_selection: {attr, value}` | `attr` is `stroke_brush` or `stroke_brush_overrides`; null or an empty text takes it away |
| `doc.promote_to_gradient`, `doc.demote_to_solid: {fill_on_top}` | see PANELS.md. `fill_on_top` must be a bool, else nothing happens |
| `doc.scale.apply`, `doc.rotate.apply`, `doc.shear.apply` | see TOOLS.md |
| `doc.paste: {text, offset, preserve_layers}`, `doc.copy_selection_to_clipboard` | see CLIPBOARD.md |
| `doc.new_symbol`, `doc.make_instance: {offset}`, `doc.place_instance: {master, offset}`, `doc.delete_symbol: {master}`, `doc.redefine_symbol: {master}`, `doc.duplicate_symbol: {master}`, `doc.detach_instances`, `doc.place_concept_instance: {concept}`, `doc.set_concept_param: {name, value}`, `doc.apply_concept_operation: {op_id}`, `doc.promote_to_concept` | see LIVE.md |
| `doc.set_editing_target: {mask}`, `doc.toggle_mask_isolation` | see PANELS.md; no undo step |
| `doc.create_artboard`, `doc.duplicate_artboard: {id, offset_x, offset_y, among}`, `doc.delete_artboard_by_id`, `doc.set_artboard_field: {id, field, value, max_length}`, `doc.set_artboard_options_field: {field, value}`, `doc.move_artboards_up`, `doc.move_artboards_down` | see ARTBOARDS_PRINT.md. `among` is the list of the artboards that are duplicated together: the artwork of all of them comes with the first, once. A text longer than `max_length` characters is cut there |
| `doc.set_document_setup_field`, `doc.set_print_preferences_field`, `doc.set_marks_and_bleed_field`, `doc.set_output_field`, `doc.set_graphics_field`, `doc.set_color_management_field`: `{field, value}`, and `doc.set_output_ink_field: {index, field, value}` | one field of the document's print settings; `field` is written plainly. An unknown field or a value of the wrong type does nothing (see ARTBOARDS_PRINT.md). The fields of `advanced` have an operation but no effect, as no dialog sets them |
| `doc.preview.capture`, `doc.preview.restore`, `doc.preview.clear` | keep the document as it is now, put it back, forget it. Without a kept document, putting back does nothing |
| `doc.paragraph_dialog.preview` | show what OK in the dialog it names, `paragraph_justification` or `paragraph_hyphenation`, would write, without an undo step |
| `align_…`, `distribute_…`, `reset_align_panel` | see ALIGN.md |
| `doc.outline_stroke: {}` | Outline Stroke on the selection (STROKES.md): the operation `outline_stroke`, with the brush libraries in it when something selected is painted by a brush. Nothing when there is no stroke to outline |
| `boolean_…`, `repeat_boolean_operation`, `reset_boolean_panel`, `make_compound_shape`, `release_compound_shape`, `expand_compound_shape`, `release_transform` | see BOOLEAN.md and LIVE.md; the value beside them (`true`) means nothing |
| `reset_character_panel`, `reset_paragraph_panel`, `toggle_paragraph_field: field` | see TEXT_PANELS.md |

**Rows of the Layers panel** (LAYERS.md says when these are used). A path that leads nowhere makes the effect do nothing.

| Effect | What it does |
|---|---|
| `doc.create_layer: {name}`, `as` | makes an empty layer that is not in the document yet |
| `doc.clone_at: path`, `as` | makes a copy of the element there; the copy has no ids |
| `doc.delete_at: path` | removes the element |
| `doc.insert_after: {path, element}` | puts the element right above the one at `path`, in the same container |
| `doc.insert_at: {parent_path, index, element}` | puts it into that container at `index`; `path()` is the document's top level. An index beyond the end is the end |
| `doc.unpack_group_at: path` | puts the group's children in its place |
| `doc.wrap_in_layer: {paths, name}` | a new layer above all others takes the elements, in their order in the document |
| `doc.wrap_in_group: {paths}` | a group takes them, at the place of the topmost |
| `doc.set: {path, fields}` | writes `name`, `color`, `print`, `common.visibility`, `common.locked` or `common.opacity` of a layer. For any other element it does nothing: use the verbs `set_element_name` and `set_element_visibility` |

**Going back to the saved file.** `doc.revert` puts the document as it was last saved in place of the present one. It works only when the document has changes and there is a saved version that can be read. It is one undo step, nothing is selected afterwards, and the document counts as unchanged.

Effects that name the pointer, buffers, anchors or hits (`anchor.…`, `buffer.…`, `doc.path.…`, `doc.artboard.…`, `doc.add_…`, `doc.magic_wand.apply`, `doc.eyedropper.…`, `doc.blob_brush.…`, `doc.paintbrush.…`, `doc.gradient.…`, `doc.set_selection`, `doc.select_in_rect` and their like) belong to tools: TOOLS.md, TOOLS_DRAWING.md. Two of them serve Escape in the middle of a drag. `doc.selection.capture` keeps the selection as it is; the selection tools run it at each press, before the press changes anything. `doc.selection.restore` selects again what was kept, less what is no longer in the document, and forgets it, so that a second one does nothing. Neither is an undo step.

## Changing the view

None of these is an undo step or a change of the document. z is the zoom, (ox, oy) the offset of the view in pixels, W and H the width and height of the canvas on the screen, p the `padding` in pixels. The zoom is held between the preferences `viewport.min_zoom` and `viewport.max_zoom`, 0.1 and 64.

| Effect | What it does |
|---|---|
| `doc.zoom.apply: {factor, anchor_x, anchor_y}` | the new zoom z′ is z·`factor`, held. The point of the document under the anchor stays under it: ox′ = ax − (ax − ox)·z′/z, and so for y. A negative anchor means the middle, (W/2, H/2) |
| `doc.zoom.set: {level}` | the same about the middle, with z′ = `level` |
| `doc.zoom.fit_rect: {rect_x, rect_y, rect_w, rect_h, padding}` | z′ is the smaller of (W − 2p)/w and (H − 2p)/h, held, and the middle of the box comes to the middle of the canvas. Nothing if w, h or the room left is not above 0 |
| `doc.zoom.fit_elements: {padding}` | the same for the box of all elements; with none, z′ = 1 and the origin in the middle |
| `doc.zoom.fit_selection: {padding}` | the same for the box of what is selected, as it is painted (DOCUMENT.md, *The evaluated box*): Zoom to Selection. A box without a width is fitted by its height, and the other way round; a point comes to the middle, and the zoom stays. Nothing when nothing is selected or what is selected shows nothing |
| `doc.zoom.fit_all_artboards: {padding}` | the same for the box of all artboards. In a document without an artboard this and the action `fit_active_artboard` do nothing |
| `doc.zoom.set_full`, `doc.zoom.fit_marquee`, `doc.zoom.scrubby`, `doc.pan.apply` | see TOOLS.md |

**A step glides.** With `glide: true` in one of these effects, as in the actions of the View menu, a click of the Zoom tool and Alt with the wheel, the canvas goes to the new view in 160 ms instead of at once. Let t be the share of the time that has passed and e = 1 − (1 − t)³. Then the zoom shown is z·(z′/z)^e, and each offset goes from the old value to the new one by the share (shown zoom − z)/(z′ − z), or by e when the zoom does not change; so the point under the anchor stays there all the way. The time starts with the first picture. A step that comes while one is gliding is reckoned from the view the earlier one leads to, and glides from what is shown. A press, the wheel without Alt and a gesture of the trackpad first put the view where the step leads. Nothing glides when the system asks for less motion, nor without a window: then the new view is there at once, as an effect without `glide` puts it.

Example: at zoom 1 and offset (0, 0), `zoom_in` with the anchor (100, 50) gives the zoom 1.2 and the offset (−20, −10).

## The window and the panes

| Effect | What it does |
|---|---|
| `layout: {op, …}` | one operation on the docks and panes, with the names and parameters that WORKSPACE.md lists; `op` is written plainly |
| `save_layout: {name}` or `{name_input}` | saves the arrangement under a name; `name_input` is the id of a text field in the open dialog. An empty name or `Workspace` does nothing (see WORKSPACE.md) |
| `geometry.export_pdf: {filename_hint}` | makes the PDF and hands it over; the hint is written plainly, and if it is empty the name comes from the document's (see EXPORT.md) |
| `app.close_window` | asks the window to close |
| `app.save_all_then_close` | asks for all to be saved first. A page in a browser does nothing here |

**Declared but not carried out.** These stand in the YAML and are unknown to the app as effects: `create_child`, `remove_child`, `load_layout`, `delete_layout`, `reset_layout`, `revert_layout`, `save_appearance`, `switch_appearance`, `maximize`, `restore`, `tile`, `show_panel`, `close_panel`, `set_style`, `cursor`. Where a person can do these things (a new document, another workspace, another appearance), the menu or the pane does it by itself (see APP.md and WORKSPACE.md). An action that has nothing else does nothing when it is called by name.

## Actions that do not follow their effects

For these the app has its own way, and the YAML's list says less or something else.

| Action | What it does |
|---|---|
| `remove_tab: {index}` | closes that document at once, without asking |
| `toggle_panel: {panel}` | shows or hides the panel, as its `layout` effect says. An unknown name counts as `layers` |
| `artboards_panel_select` | with the `modifier` `none`, as its list says. With `shift` the selection is the range in the list of artboards from the anchor to the one clicked; the anchor stays; without an anchor it begins at the first selected one, else at the clicked one. With `meta` the clicked one is put in or taken out and becomes the anchor. With either, an id that is no artboard does nothing |
| `paragraph_justification_confirm`, `paragraph_hyphenation_confirm` | write the fields of the dialog to the paragraphs in question, in one undo step, and close it (see TEXT_PANELS.md) |
