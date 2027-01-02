# Widgets: what they show, what a press and a commit do

A widget is one node in the YAML tree of a panel, a dialog or the toolbar. This page says for every kind what it shows, what it takes from a person, in which order its writes and behaviors run and when it refuses. It leans on SCHEMA.md (expressions, `{{ }}`, `foreach`, what a place sees) and EFFECTS.md (what actions and effects do). What a dialog adds is in DIALOGS.md, what a panel's fields mean for the drawing in PANELS.md, LAYERS.md and TEXT_PANELS.md.

`workspace.json` has the YAML's `template:` nodes already filled in, with `${name}` replaced; read that and templates need no work. An unfilled parameter leaves an empty binding (`"disabled": ""`), whose value is null.

## Parts of a widget

| Key | Meaning |
|---|---|
| `type`, `id`, `children` | the kind, the name, what lies in it |
| `bind` | an object from names to expressions: `value`, `checked`, `disabled`, `visible`, `icon`, `label`, `color` and others. In a few widgets `bind` is itself one expression: then it is the value |
| `behavior` | a list of `{event, condition?, effects?, action?, params?}`; without `event` it is `click` |
| `action`, `params` on the widget | what a click does, **only if no `click` behavior is declared at all** |
| `summary` | the name for a screen reader and the tip; may hold `{{ }}` |
| `style` | sizes, gaps, colours |

- **Disabled** is exactly: `bind.disabled` is a text and its value counts as true. `disabled: true` written elsewhere does nothing. A disabled container (`bo_type_radio`, the brush rows of the Blob Brush options) disables nothing inside it.
- **On the page `text_input` does not look at `bind.disabled`.** It is not greyed and takes what is typed. So a hex code gives a colour to an element that had none.
- **A widget's own `enabled_when` is never asked.** The three Gradient buttons that carry it (`grad_freeform_button` and two more) look live and do nothing because they have no behavior. The `enabled_when` of an action is not asked by a widget either; the buttons repeat it in `bind.disabled`.
- **Hidden** is `bind.visible` that does not count as true. Hiding is only a matter of the picture: the field that a hidden widget is bound to keeps its value. On the page a hidden container, row, text or text field stays in the DOM and is not displayed; any other hidden widget is not in the DOM, and a hidden repeat has no rows.

## Numbers a person types

One grammar serves `number_input`, `slider`, `combo_box` and the numbers of the colour planes: **an optional `-`, one or more of the digits 0 to 9, and optionally a point with one or more digits after it.** Nothing else.

| Taken | Refused |
|---|---|
| `5`, `-5`, `0012` (12), `00.50` (0.5), `-0` | empty, ` 5`, `5 `, `+5`, `.5`, `5.`, `1,5`, `1e3`, `--1`, `75%`, `inf`, digits of other scripts |

Then the number is held between the limits: first raised to `min`, then lowered to `max` (with `min` 6 and `max` 4 every number gives 4). A limit that is not declared does not limit. **Nothing is rounded, and `step` is not applied to a typed number**: 5.55555 in Miter limit stays so. The limits stand on the widget or, as expressions, in `bind.min` and `bind.max`.

## Lengths

`length_input` takes a length with a unit and hands on points.

| Unit | pt | px | in | mm | cm | pc |
|---|---|---|---|---|---|---|
| in points | 1 | 0.75 | 72 | 72/25.4 | 720/25.4 | 12 |

**Reading.** White space at both ends is cut off. Then: an optional `+` or `-`, digits with at most one point and at least one digit (`.5` and `5.` are right here), optional white space, optionally a unit in letters, capital or small. No unit: the default unit. Refused are: empty text, a unit not in the table (the default unit too, but only when it is needed), `.`, `1.2.3`, `1e3`, `- 5`, `5 000`, `12 pts`, `3"`, `1+1`. There is no arithmetic. `1 px` with any default is 0.75; `12` with default `mm` is 34.01574803149607.

**A commit** takes the widget's `unit` as default (`pt` if none). Empty text (or blanks) commits null where the widget says `nullable: true` and is `BadValue` elsewhere. `min` and `max` are in points and hold the result.

**Showing.** The points are divided by the unit, written with `precision` decimals (2 on a widget that says nothing), zeros at the end and a bare point are dropped, and a space and the unit in small letters follow. An unknown unit shows points. Null shows as empty text.

- The rounding takes the number as the machine holds it, and an exact half goes to the even digit: 0.125 is `0.12 pt`, 0.375 `0.38 pt`, 2.675 `2.67 pt`; with precision 0, 0.5 is `0 pt` and 1.5 `2 pt`.
- −0.001 is `0 pt`, never `-0 pt`. 72 in `in` is `1 in`, 12 in `px` is `16 px`, 1200 with precision 0 is `1200 pt`.

## What each kind takes in a commit

A commit is a text: what was typed or picked. The kinds that are not in this table take none.

| Kind | Accepts | Commits |
|---|---|---|
| `text_input` | any text, blanks and empty too, not trimmed | the text |
| `number_input` | the number grammar | the number, held in the limits |
| `length_input` | a length | points, or null when emptied and `nullable` |
| `slider` | the number grammar | held in the limits, moved to the nearest step, held again. Steps count from `min` (0 without); half a step goes up: with step 1, 2.5 gives 3; with step 51 from 0, 100 gives 102. No `step`, or one that is not positive: no steps |
| `select`, `icon_select`, `icon_button_group` | exactly the value of one of the `options`, as text, but not of one with `disabled: true` | the option's own value: a number stays a number |
| `combo_box` | blanks only: `BadValue`. The number grammar: a number held in the limits. **Everything else: the text itself**, `abc`, `+5`, ` 50`, `75%`, `12.` | number or text |
| `reference_point_widget` | `top_left`, `top_center`, `top_right`, `middle_left`, `center`, `middle_right`, `bottom_left`, `bottom_center`, `bottom_right` | the text |
| `color_hue_bar` | one number | held in 0 to 1 |
| `color_bar`, `color_gradient` | `u,v`: two numbers, a comma, no space | `[u, v]`, each held in 0 to 1 |

**Options.** An option is an object with `value` and `label`, or a bare value that is its own label. The bare item `separator` is a dividing line and never a value; an object without `value` is not offered. True and false have the texts `True` and `False`. Where `options` is an expression every text is accepted. The options of a combo box are only proposals, and so are those of a `number_input` or a `length_input`, which may have a list of common values: a pick is the option's value committed as if it had been typed, so an option with an empty value empties a `nullable` length.

**A number that goes round.** A `combo_box` with `wrap: true` does not hold a number at its limits. One beyond `max` or `min` is brought back by whole turns of `max` − `min`, no more of them than are needed; the limits themselves stay. *Examples.* From −180 to 180: 370 is 10, 181 is −179, 540 is 180, −190 is 170, −540 is −180, and 180 and −180 are themselves. Without both limits `wrap` does nothing.

**An automatic value.** Where `bind.automatic` counts as true, a `length_input` or a `combo_box` shows its text in parentheses, `(14.4 pt)`; a blank field stays blank. On a widget that has `bind.automatic`, whatever it says, a text in one pair of parentheses is committed as the text between them.

## What a commit does, step by step

1. The widget is looked up. Inside a `foreach` it cannot be named by its id alone.
2. It is disabled: refused, `Disabled`. This is asked **before** the value is looked at.
3. No value, or null: `MissingValue`. A value that is no text (the number 5): `BadValue`. A text its kind does not accept: `BadValue`. **After a refusal everything stands as it was, and no behavior runs.**
4. **The bound field is written.** It is what `bind.value` names, else `bind.checked`, else a `bind` that is one text. Only a plain `panel.key` or `dialog.key` is written; a longer expression, such as `panel.stops[0].opacity` or the `if` of Artboard Options' Fill, only shows; the behaviors run all the same.
5. **Its mirror is written.** If the panel's `init` gives that very key exactly `state.name`, the global key `name` gets the same value: Weight (`panel.weight`) writes `state.stroke_width` too, although the YAML of the widget has no behavior.
6. **The behaviors with `event: commit` or `event: change` run, in the order of the YAML.** The two names mean the same. A `condition` is asked when its turn comes, so it sees the field already written and all that the behaviors before it did. Of each behavior the effects run first, then the action.
7. All this is one undo step at most.

With neither a field to write nor a behavior the commit is refused, `EmptyBehavior`.

Behaviors see `event`: `alt`, `shift`, `ctrl`, `meta`, each true or false, and `value`, the value committed (not the text typed). So the arrowhead scale, with the chain on, commits 50, writes its own field, its mirror, and then by its behavior the other end's two.

## What a press does

**`button`, `icon_button`, `color_swatch`, `gradient_tile`, `text`, `icon`, `container` and all others that declare a `click`.** The behaviors with `event: click` whose `condition` holds are picked out first, **all of them before anything runs**; then they run in order, effects before action. Unlike a commit, a later condition does not see what an earlier behavior did. If the YAML declares `click` behaviors but no condition holds, nothing runs, and the widget's own `action` does not step in. Here `event` has the four modifier keys and no `value`.

An action's `params` are expressions. A single name that is null stands for itself: `target: fill` gives the text `fill`. (Not in the buttons of a dialog, see DIALOGS.md.)

**`toggle` and `checkbox`** (the same kind under two names). The new value is the opposite of the bound expression; null counts as false. If a `click` or `change` behavior is declared, that is the whole press: it gets the new value as `event.value`, and the bound field is **not** written by itself. Without one, the field and its mirror are written. All Caps writes only `panel.all_caps`; what this does to Small Caps on the drawing is in TEXT_PANELS.md.

**`radio`.** Already checked: refused, `AlreadyChecked`; a press never takes the check away. Else its `on_check` effects run, or, without any, true is written to the field; then its `click` and `change` behaviors.

**`radio_group`** (event `toggle`, the value names an option's `id`). The option in force: `AlreadyChecked`; an unknown id: `BadValue`; else the id is written and `toggle` behaviors run.

**`dropdown`** (the type filter of Layers). It takes `toggle` with the `value` of an item, and `alt_toggle` when Alt is held. An item with `type: action` runs its own action. For the others the behaviors of that event run with `item` bound to the item. The two events do not stand in for each other.

**`disclosure`**: a press on the header runs its `click` behavior, which folds and unfolds. **`tabs`**: a press on a tab writes its id to the bound field.

**A double click** first makes its two clicks, then runs the behaviors with `event: double_click`.

**Typing in a `text_input`** may have behaviors of its own: `input` after every change, `keydown` before a key acts, `blur` on leaving. All carry the present text as `event.value`, `keydown` also `event.key`. They are no commit and write no field; the search of Layers and the renaming fields work with them. Without a text, or a `keydown` without a key: `MissingValue`.

**A row menu** (`context_menu`) belongs to the nearest widget around the pointer that declares one, and sees the names of the row. An item whose `enabled_when` does not hold is greyed out.

`mouse_down` and `mouse_up` with timers: see EFFECTS.md, *Timers*.

## Refusals

A refused press or commit changes nothing. The page does not show the names of these classes.

| Class | When |
|---|---|
| `Disabled` | `bind.disabled` holds; asked before all else but the lookup |
| `MissingValue` | a commit, or a pick, without a value; typing without its text or key |
| `BadValue` | the value is no text, or not one the kind takes |
| `EmptyBehavior` | nothing is declared for this event, or no condition holds: a press on a `number_input`, a commit on a button, a press on a button without behaviors |
| `WrongEvent` | a `dropdown`, `radio_group` or `gradient_slider` got an event that is not its own (a plain press or commit) |
| `AlreadyChecked` | radios, above |
| `MissingTarget` | no such widget |
| `NotAddressable` | it stands in a `foreach`, or is one's row |

A name that has no value is null for every expression, so a widget may be disabled because something was never set.

*Examples.*

| Widget, commit | What is written |
|---|---|
| Miter limit `9999`, the join is `miter` | `panel.miter_limit` and `state.stroke_miter_limit` 500 |
| `stk_weight` commits `2 mm` | `panel.weight` and `state.stroke_width` 5.669291338582678 |
| `stk_weight` commits empty | nothing: `BadValue` |
| `ch_leading` commits empty | `panel.leading` 1.2 times the size, as a number that stays when the size changes. The `line_height` of a selected text becomes null |
| `grad_angle_combo` commits `500` | `panel.angle` 140, then by its behavior `state.gradient_angle` 140 |
| `op_mode` commits `separator` | nothing: `BadValue` |
| `op_opacity` and `op_opacity_slider` commit `55.5` | 55.5 and 56 |
| `align_to_artboard_button` pressed | `align_to` `artboard` in the panel and in the state, `panel.key_object_path` null |

**In the Stroke panel** an edit of `dashed` or of one of the six lengths writes all seven, with the values that are shown, to the panel and to the keys `state.stroke_…`.

**In the Color panel** a value widget only hands its value on, and the panel makes the new colour from it (PANELS.md, *Editing a channel*). Its limits and steps are as above: the slider `cp_h` turns `120.6` into 121, the field `cp_h_val` keeps 120.6. `cp_hex` takes six hex digits after trimming and dropping one `#`; anything else is refused and changes nothing.

## What each kind shows on the page

| Kind | Shows | Notes |
|---|---|---|
| `container`, `row`, `col` | its children; `layout` `column` (also without one) or `row`, and in a repeat `wrap`; a `col` is `col` twelfths wide | `bind.background` lies over `style.background`; may have click and double click |
| `grid` | its children in `cols` columns of one width, `gap` px apart | the tools of the toolbar |
| `text` | `content` | clickable if it has a behavior; without one a click on it is one on the container that it stands in, and so for an `element_preview` |
| `button` | `bind.label` if it gives a string, else `label` | ground `button_checked`, a border of 1 px, corners of 4 px |
| `icon` | the picture `name` of `icons.yaml`, or the one `bind.icon` names, as large as its `style` says | takes no press; hidden from screen readers |
| `icon_button` | the picture `bind.icon`, else `icon`, from `icons.yaml`; `label` at its right in 12 px when there is one; with neither, the `summary` | see *Buttons with a picture*; Enter and Space press it |
| `icon_button_group` | one button of 24 by 20 px for each option, 4 px apart, its picture 14 px | lit is the option whose value is the bound string; the roles are `radiogroup` and `radio` |
| `toggle`, `checkbox` | a box and `label`; with `icon` a picture without a box, on the ground `button_checked` while it is on | on when the bound value counts as true. **Null, what the box tells of differs:** with a `label` an empty box with a dash in it, `aria-checked="mixed"`; with an `icon` it is off. A press on a dash gives true |
| `radio`, `radio_group` | circles | see above for what is on |
| `number_input` | the number with at most four decimals, no zeros at the end | on the page an `<input type="number">` with the widget's `min`, `max` and `step`. Null is blank, which is how "the selected elements differ" looks; any other value that is no number shows `min` or 0 |
| `length_input` | the length as above | null is blank |
| `slider` | whole numbers from `min` (0) to `max` (100) in steps of `step` (1); decimals are cut off for the handle | no number: `min` |
| `text_input` | a string, a colour or a number as text; else blank | `placeholder` in grey |
| `select` | the option whose value is the bound string | dividers are greyed lines, and an option with `disabled: true` is grey and cannot be picked; if it is the bound one, it is shown. An empty text for which there is no option shows a blank, which cannot be picked: "the selected elements differ" |
| `icon_select` | a transparent `<select>` over the `icon`, or over the option's `glyph`, else the first word of its label, else `—` | |
| `combo_box` | a text field with a list of proposals; shows a string or a number, else a blank | the list is a second control at the field's right end, `▾`, a `<select>` of its own with the field's name; a `number_input` or `length_input` with `options` has the same. It always offers all its entries, dividers as greyed lines, and shows none as picked |
| `reference_point_widget` | nine cells of 8 px, 2 px apart, the bound one filled with `accent`; `center` when the value is no string | roles as for `icon_button_group` |
| `dropdown` | a button of 20 px with the picture `icon`; a press opens the list of `items` under it, each with ☑ or ☐ before it | the list stays open after a pick; a press beside it closes it |
| `color_swatch` | see below | |
| `gradient_tile` | the gradient `bind.gradient`, a square of 64 px, or by `size`: linear at its angle, or radial as a circle, with the colours and opacities at their places; midpoints and aspect are left out | fewer than two stops: grey `#888` |
| `gradient_slider`, `color_bar`, `color_gradient`, `color_hue_bar` | see below, and for the last two DIALOGS.md, *The colour picker* | while `bind.pale` of a `gradient_slider` counts as true, all of it has the opacity 0.5. It can be used all the same |
| `disclosure` | a header with `label`, bold, and its children unless `bind.collapsed` | |
| `tabs` | the names under each other at the left, and at their right the page whose id is bound; the first page if none is | taken as soon as the button goes down; other pages are not in the DOM |
| `placeholder` | with `preview` one of the two pictures of the Opacity panel, 40 px high | outlined while `bind.checked` holds |
| `brush_preview`, `element_preview` | the sample of a brush, the picture of an element: CANVAS.md, *Thumbnails* | |
| `page_preview` | the picture of a printed page with its two buttons: ARTBOARDS_PRINT.md, *The Print dialog* | `style` says the picture's place, `job` the action whose field writes the picture shows before they are made |
| `tree_view` | the rows of LAYERS.md | |
| `separator`, `spacer` | a line across, or upright with `orientation: vertical`; empty room that takes what is left, or just `style.width` where that is given | |
| a kind not named here | a box with its `summary` in square brackets, `[Layers]` | |

**Styles.** Of `style` these keys are drawn; a string may hold `{{ }}`, and a bare number is pixels.

| Key | Meaning |
|---|---|
| `width`, `height`, `min_…` and `max_…` of them; `size` | as named; `size` is width and height at once |
| `padding`, `margin` | one number, or a text such as `4 8`: above and below 4, at the sides 8 |
| `gap`, `flex`, `flex_shrink`, `overflow`, `overflow_y`, `background`, `color`, `border`, `border_radius`, `font_size`, `opacity`, `z_index` | as in CSS |
| `alignment`; `align_self` | where the children, or this one child, stand across the run of the row or column: `start`, `center`, `end`, `stretch` |
| `justify` | where they stand along it: `start`, `center`, `end`, `between` |
| `position: {x, y}` | the place in the container, outside the run of the others |

`font_weight`, `text_align`, `border_top`, `hover` and any other key change nothing in jas; the plane of the colour picker is a square of 180 px without them.

**Buttons with a picture.** `style.size` is the box, 32 px without it. The picture takes three quarters of that, on a button that takes a tool all of it. It stands in the middle, but at the left when there is a label. A lit button has the ground `style.checked_bg`, else `button_checked`, and inside its edge a ring of 2 px in `accent`. What `alternates` adds is in TOOLS.md. `bind.badge` is not drawn.

**What cannot be used** is pale: `button` and `icon_button` have the opacity 0.35, `toggle`, `checkbox`, `radio` and `icon_select` 0.4, `placeholder` 0.5. A colour swatch keeps its look. Lists, combo boxes, sliders, number and length fields look as the browser shows a disabled one; text fields look as always (*Parts of a widget*).

**Fields** (numbers, lengths, texts, lists) have the ground `pane_bg_dark`, a border of 1 px in `border` and letters in `text`. These names, and `accent` and `button_checked`, are colours of the theme (WORKSPACE.md, *Appearances*).

**A colour swatch** shows a colour (with or without `#`); `size` `small` and `small_list` 16 px, `medium` 32, `large` and `large_list` 64, a number, else 16. A null is one of two things: for a colour that may be none (the fill, the stroke) a white face with a red diagonal from bottom left to top right; for a slot with nothing in it, such as a missing recent colour, an empty square with a dashed edge. `hollow` draws a ring of 6 px, the stroke swatch. Of two that overlap, the greater `bind.z_index` lies on top.

**Selected tiles.** With `bind.selected_in` a tile has an edge of 2 px in `#007aff` when the list holds its own value, which is the `target` of the `select` effect in its click; and if that effect has a `scope`, only when the panel's key of that name equals `scope_value`. So swatch 3 of one library is not lit when 3 is selected in another.

**The gradient slider** has the stops as circles under a bar and the midpoints as diamonds above it, at a + (b − a) · midpoint / 100. All places are per cent of the bar. The slider is 44 px high: the diamonds have the upper 14 px, the bar the next 16, so its middle is at 22, and a stop is a circle of 14 px below that. A press in the band of the diamonds takes the nearest one, if it is not more than 7 px to the side. The bar is painted without regard to the midpoints.

- A press on a stop selects it, and a drag moves it by as much as the pointer moves, held in 0 to 100. Released more than 20 px above or below the middle of the bar it is deleted, if at least two others remain; its left neighbour is then selected.
- A drag on a diamond sets that midpoint, 0 to 100 per cent of the way between its neighbours.
- A press on the empty bar adds a stop there with the colour and opacity that the gradient has at that place, midpoint 50, and selects it.
- Keys: Left and Right move the selected stop or midpoint by 1, with Shift by 10; Home and End send it to 0 and 100; Delete and Backspace remove a stop.
- Stops stay sorted by location. A stop whose next neighbour becomes another one gets the midpoint 50.
- While a drag lasts only the panel's stops change. On release, on adding and on each key the `commit` behaviors run with the new list as `event.value`: one undo step. A double click on a stop selects it and runs `double_click` with its colour.

With red at 0 and white at 100, a press on the bar at 50 adds a stop `#ff8080`. A drag that takes hold of stop 0 at 2 per cent and lets go at 32 leaves it at 30.

**The colour bar** has hue 0 to 360 from left to right. In the upper half saturation rises from 0 to 100 and brightness falls from 100 to 80; in the lower half saturation is 100 and brightness falls from 80 to 0. The formula is in PANELS.md, *The colour bar*.

## Using them on the page

- **A field takes its text on Enter and when it is left.** A refused text goes away and the old value is shown again. While a person types, a change from elsewhere does not overwrite the text.
- **Enter in a panel's field of one line gives the keys back to the drawing**, whether the text was changed or not and whether it was taken or refused: the next letter picks a tool, and Ctrl+Z takes back the value. Tab keeps them in the panel. In a dialog Enter goes on to the default button (DIALOGS.md, *Enter in a field*), and after a name typed in a row of a panel the panel has the keys.
- **A list, a slider or a check box of a panel gives the keys back too, once it was changed with the mouse**: the next letter picks a tool and chooses nothing in the list. One that is used by keys keeps them.
- **A slider shows the value as it is**, also when it changes without the slider, as when another shape is selected; while a person holds the knob it stands where they hold it.

- **The colour sliders and the colour planes work while they are dragged**; the release is the commit, and the whole drag is one undo step. A slider in a dialog writes its field at every move; that of the Opacity panel acts only when it is let go.
- In a dialog a number field writes each valid text at once, and a text field without a `set` each letter; behaviors wait for the commit (see DIALOGS.md).
- Keys typed in a field stay there; Ctrl+Z in it does not undo the drawing (see APP.md).
- Tab goes through the widgets that can be used; a disabled one is passed over, but not a text field.

**Names in the DOM.** Every widget has its YAML `id` as DOM id, on the element that takes the event: the `<input>`, the `<select>` (for `icon_select` and `color_swatch` the outer box). `color_bar` too, `cp_color_bar`. The options of a radio group are `<group>_<option id>`. In a repeat each row has the YAML's id, filled in from the row's own names, once in each row, in order under the element of the `foreach`; an id without `{{ }}` is then found several times. A disabled widget has `disabled`, or `aria-disabled="true"` where it is no form element, and takes no press; text fields have neither. A toggle drawn by hand has `role="checkbox"` and `aria-checked`. The options of a `<select>` have the YAML's values.

The accessible name is `summary`, filled in; a labelled toggle, checkbox or radio, a `button` and a `text` are named by the words they show. An option of an `icon_button_group` or a `reference_point_widget` has its own `label`. A container with a `summary` has the role `group`, unless it scrolls.

## Room in a panel

The YAML gives `gap`, `padding`, `style` sizes and `col`; the rest is this. A panel's body is 228 px wide, less the browser's scroll bar. A column puts its children under each other, `gap` apart. A row gives each child its natural width and shares what is left among those with `style.flex`; if there is too little, all shrink alike, none below its `min_width`. The children stand in the middle of the row's height; if the row has no `alignment`, or `stretch`, those without a height of their own fill it. A `row` of twelve columns breaks when the next cell would go past 12. Where room is shared out, each letter counts 10 px in width, a button 16 more, a checkbox 20 more. A line of text, a field and a checkbox are 20 px high, buttons 24, sliders 12, a placeholder 40, a separator 1. The header of a disclosure is 24. What is hidden takes no room.

## Where the YAML says something else

- `enabled_when` on a widget (three buttons of `gradient.yaml`) has no effect.
- `status: pending_stylus` on options is a remark; the options can be picked.
- The unit in `unit:` of a `number_input` is not shown and not read.
- `nullable` counts only for `length_input`.
