# Dialogs: opening, keys, previews, and what each one does

This page tells how a dialog opens, lives and closes, what Enter, Escape, Tab and Space do in it, how a preview follows it, and then, dialog by dialog, what the YAML leaves open. It leans on EFFECTS.md, *Dialogs* (the steps of `open_dialog` and `close_dialog`), WIDGET_EVENTS.md (what a commit and a press do) and SCHEMA.md (`get`, `set`, `<-`). The two paragraph dialogs are in TEXT_PANELS.md; Artboard Options, Document Setup and Print in ARTBOARDS_PRINT.md.

## The state of an open dialog

- **A plain field** holds a value: its `default`, then what `init` gives. An `init` that gives null leaves null, not the `default`.
- **A field with `get`** holds nothing. It is worked out afresh from the plain fields whenever it is read. A commit into it runs its `set`, a function of the committed value, whose `<-` writes plain fields. With `get` and no `set` it only shows; a commit changes nothing. Beside the plain fields both see `state`, `param` and `panel`: the values of the active panel over those of the Artboards panel, for the reference point of Artboard Options counts whichever panel is active.
- A `set` may write nothing at all: the hex field of the colour picker ignores `nope`. The commit is then not refused; the field shows its old value again.
- **Parameters** stay as they were at the opening and are read as `param.name` for as long as the dialog is open.
- Only the dialog's own `state` is written by a commit. Nothing reaches the document or the global state before a button does it, but for a preview (below) and the few dialogs whose fields have behaviors of their own.
- Closing throws the state away. Opened again, a dialog starts from `default` and `init`; what is remembered is remembered because OK wrote it to `state` and `init` reads it.

The parameters of a button in a dialog see `dialog` and `param`. A bare name does not stand for itself there: write `"\"fill\""`, not `fill`.

## Buttons

A press on a button runs as WIDGET_EVENTS.md says. A button whose `bind.disabled` counts as true is refused (`Disabled`), and the dialog stays open. The action `dismiss_dialog` closes the topmost dialog and nothing else. The order of a button's effects and its action is effects first, so an OK that writes state and then runs `dismiss_dialog` writes before it closes.

## Enter and Escape

Two keys do something in every dialog, each only when it is pressed exactly: without Shift, Ctrl, Alt or Meta, and not when it repeats because it is held down.

- **Escape** closes the dialog, modal or not, whatever has the focus.
- **Enter** presses the primary button, by the rule below.

**Enter presses nothing**

1. when the widget with the focus uses Enter itself (see *Keys on the page*);
2. when the dialog says `modal: false`. A dialog that says nothing is modal.

Otherwise the **first primary button** is looked for: the first object in the dialog's `content` with `type: button` and `variant: primary`, wherever it lies.

- `content` itself is asked first, then all that is in it, depth first. **The keys of an object are visited in the order of their names, not of the file**; the members of a list in their order. So a button under `children` comes before one under `do`. The template of a `foreach` is searched like all else.
- A button that is hidden, or lies in something hidden, counts.
- **Only the first counts.** If it has no `id`, or is disabled, nothing is pressed, and no second button is tried.
- It is disabled when `bind.disabled` is a text whose value counts as true: true, the number 1, the text `no`. Null does not count. A `disabled: true` that is no text, in `bind` or beside it, is not looked at.

*Example.* A dialog has the `content` `{"type": "container", "children": [{"type": "button", "id": "no", "variant": "primary", "bind": {"disabled": "dialog.n == 0"}}, {"type": "button", "id": "yes", "variant": "primary"}]}`. While `n` is 0 Enter does nothing; when `n` is 1 it presses `no`. `yes` is never reached.

## Keys on the page

- **A dialog takes all keys.** None reaches the app behind it: no tool changes, nothing is deleted or undone.
- **Enter in a field** first takes the typed word as a commit, with its behaviors. Then the rule above is asked, with the state as it is now. So a name typed into an empty Save As field and Enter saves, although the button was greyed out before. When nothing is pressed the focus goes back to the dialog.
- A widget uses Enter itself when it is a button, a link, a `<select>`, a text of several lines, or anything with the role of a button. Enter then does what it does there: on Cancel it cancels.
- **Escape** closes the topmost dialog. What was typed and not committed is lost.
- **Tab** and Shift+Tab go round inside the dialog, from the last widget to the first. Disabled ones are passed over; the radios of one group are one stop.
- **Space** works on the widget with the focus only: it presses a button, turns a checkbox, types a blank in a field.

## How it looks and where it stands

A **modal** dialog stands in the middle of the window over a veil, black with the opacity 0.15. Its corners have a radius of 8 px. It has a title bar with the logo, the dialog's title and a ×; the title is `title`, a text with expressions in the scope of the body, or `summary` if there is none or it comes out empty; `width` is its whole width. A **flyout** (`modal: false`, the tool alternates) has no title bar and no veil and stands with its corner where the pointer was when the button was pressed; without such a place it stands in the middle. The box has the DOM id `<dialog id>_dialog` and the role `dialog`.

On opening, the box takes the focus, or a field that asks for it with `autofocus`. After the last dialog has closed the app has it again.

**A press on ×, or outside the box (there as soon as the button goes down), closes everything**: the open dialog and those it lies over. Nothing is written. Escape and Cancel close only the topmost.

While fields are edited on the page, a number field writes each valid text into the dialog at once, a text field without a `set` each letter. A field with a `set` waits for Enter or for being left. Behaviors always wait for the commit.

## One dialog over another

A dialog opened with `result_to` or `nested: true` lies over the open one, which keeps all its fields and comes back when the upper one closes. Only the upper one is seen and answers keys. Any other opening **replaces** the open dialog with all that lies under it: Scale, then Rotate, then Cancel leaves no dialog open.

A dialog lies over another in three places: the colour picker opened from a field of another dialog (`target` `dialog.<field>`); Apply to Strokes over Brush Options; the pickers of Artboard Options and Document Setup, by the first rule.

## Preview: Scale, Rotate and Shear

These declare `doc_preview: true` and an `on_change` action.

1. On opening, the document as it is is kept aside. **Nothing is applied yet**, even if the remembered angle is not 0.
2. After each change of a field the kept document is put back and, if Preview is ticked, the present values are applied to it. So values never add up. Unticking Preview shows the document unchanged; ticking it applies.
3. **OK** and **Copy** put the kept document back, then do the operation once: one undo step.
4. When the dialog goes away in any other way, the kept document comes back and there is no undo step.

A preview is no undo step and does not mark the document as modified.

## Scale, Rotate, Shear

They open in two ways. An Alt+click with the tool on the canvas opens them for that point, and they work about it, in the preview as at OK. A double click on the tool's slot opens them for the middle of the selection, also when a point was clicked before. With nothing selected OK writes the state, closes and leaves the document alone. What the operations do is in EDITING.md.

| | Scale | Rotate | Shear |
|---|---|---|---|
| Remembered from the last OK or Copy | uniform or not, strokes, corners, preview; **the percentages always open at 100** | angle, preview | angle, axis, axis angle, preview |
| Limits | −100000 to 100000 % | −360 to 360° | angle ±89.9°, axis angle ±180° |
| Greyed out | Horizontal and Vertical while Uniform is on, Uniform's field while it is off | | axis angle unless the axis is Custom |
| Does nothing to the document | 100 % both ways | 0° | 0° |

- **A dialog that would do nothing still closes and still writes its state**; there is no undo step, and **Copy makes no copy**. A turn by 360° is not "nothing": Copy with it makes a copy in the same place.
- 0 % is applied, and flattens. Negative percentages mirror.
- **A positive angle turns counter-clockwise** as seen on the canvas: a square of side 15 at the origin, turned by 90° about its middle, gets the matrix a 0, b −1, c 1, d 0, e 0, f 15.
- **Copy** puts the changed copies directly above their originals, which stay as they were, and selects the copies: one undo step.
- Pressing the radio that is on is `AlreadyChecked`.
- **Reset** sets the fields of the dialog to its plain values. The preview follows; `state` does not change until OK.

## The colour picker

**Opened with** `target` (`fill`, `stroke`, `gradient_stop`, or `dialog.<field>`) and perhaps `color`. The starting colour is `color` if given and not null; else the fill for `fill`; else the stroke, whatever the target. No colour (null) shows as black.

**One value is kept: `color`.** All eleven fields are worked out from it, as whole numbers, by the colour functions of SCHEMA.md; each writes a new `color`. This has effects that a person sees:

| Start | Do | Result |
|---|---|---|
| `#336699` | | H 210, S 67, B 60; R 51, G 102, B 153; C 67, M 33, Y 0, K 40 |
| `#336699` | commit H 200 | `#327799`: red moved from 51 to 50, as S and B had been rounded |
| `#336699` | commit C 50 | `#4d6799` |
| `#336699` | commit R 12.5 | `#0c6699` |
| any | S 0, then S 100 | a red: a grey has no hue, H is 0 |
| any | K 100, then K 0 | white |

H goes to 359, not 360. **The hex field** takes six hex digits with or without `#`, capital or small; other text changes nothing.

**The square** (180 by 180 px) always shows saturation from left to right and brightness from bottom to top, in the present hue, whatever the radios say. A point `u,v`, measured 0 to 1 from the top left, gives S = round(100·u) and B = round(100·(1 − v)). Both are then written like typed numbers, S first. From `#336699`, `0.25,0.5` gives `#607080`.

**The strip** (32 by 180 px) shows the channel whose radio is on: H, S, B, R, G or B (blue); it opens on H. **Its top is the channel's greatest value** (359, 100 or 255), its bottom 0, for every channel, and so is the picture on it: for H from the top red, magenta, blue, cyan, green, yellow, red; for the others that channel alone changing, with the rest of the colour as it is. A pick gives round(max·(1 − v)): on H, from `#336699`, `0.25` gives H 269 and `#643299`.

Both follow the pointer while the button is held.

**Only Web Colors.** While it is ticked, a colour typed as hex moves to the nearest web colour: each of red, green and blue to the nearest multiple of 51 (`#336688` becomes `#336699`). Nothing else snaps: R 100 stays 100, and a colour picked in the square or the strip stays as picked. Ticking it also moves the present colour once.

**OK** gives the colour to `state.fill_color`, `state.stroke_color` or `state.gradient_stop_color`, or for `dialog.<field>` to that field of the dialog below, and closes. What a change of the fill or stroke does to the selection is in PANELS.md. **Cancel** gives nothing. **Color Swatches** does nothing. **The eyedropper** makes the Eyedropper the tool in use and closes the dialog; the colour in it is lost.

## Layer Options

The action `open_layer_options` opens it with `mode` and `layer_id`, a tree path as text or null.

- **`create`**: empty name, unlocked, shown, printed, preview. The colour is one of the nine presets in the order of the list, by the number of top layers modulo 9, counted from 0. In a document with one layer that is the second, red `#d94a4a`.
- **`edit`**: the values of the layer. No name shows as empty, no colour as `#4a90d9`. Show is off when it is hidden, Preview when it is shown as outline.

| Preset | Colour | Preset | Colour | Preset | Colour |
|---|---|---|---|---|---|
| `light_blue` | `#4a90d9` | `blue` | `#4a4ad9` | `cyan` | `#4ad9d9` |
| `red` | `#d94a4a` | `yellow` | `#d9d94a` | `light_gray` | `#b0b0b0` |
| `green` | `#4ad94a` | `magenta` | `#d94ad9` | `dark_green` | `#2a7a2a` |

The list always names the colour that is there: the preset, or `custom` for a colour that is none of these, also after the picker has changed it. Picking a preset sets the colour. `custom` cannot be picked.

Preview is greyed out while Show is off. **Print** says whether the layer is meant for paper (EXPORT.md, *What is drawn*). For a drawing to trace over that should not be printed, Print off and Lock do the work. Dim Images and its percentage can be set and are kept nowhere.

**OK** in `create` puts a new, empty layer at `active_document.new_layer_insert_index` (LAYERS.md); in `edit` it writes the same to the layer, wherever that stands. It writes name, lock, print, colour, and visibility: `invisible` without Show, `preview` with Show and Preview, `outline` with Show alone. The name is stored as typed, blanks and the empty text too. One undo step. The new layer does not become the selected one.

## Swatch Options

- **`create`** (New Swatch): empty name, the active colour, RGB, for the library that the panel has selected. OK adds the swatch at the end of that library.
- **`edit`**: the values of the first selected swatch; OK replaces it. With nothing selected the fields are null and OK changes nothing.

A swatch is written as `name`, `color`, `color_mode`, `color_type: process`, `global: false`. An empty name is allowed. **Changes of a library are no undo step** (EFFECTS.md, *Libraries of swatches, brushes and gradients*).

Color Mode only chooses which sliders are seen; it does not change the colour. H goes from 0 to 359, and the numbers have `°` or `%` behind them, as in the Color panel; R, G and B have nothing. **In Web Safe RGB** the sliders move in steps of 51, and a typed hex code goes to the nearest web colour: `1a2b3c` becomes `333333`. A number typed beside a slider stays in the dialog as it is, and so does a colour that was there before the mode was picked; but OK stores the nearest web colour: `643333` is stored as `#663333`. Hex takes six digits, else nothing changes. Color Type and Global are always greyed out. The Preview tick has no effect.

## Brush Options

One dialog, three modes. Only the type Calligraphic can be used; the others are greyed out.

| Mode | Starts from | OK |
|---|---|---|
| `create` | plain values, and the name `Brush N`, N the smallest number from 1 whose name no brush of the library has | greyed out while the name is empty (one blank will do); adds a brush to the library |
| `library_edit` | the brush named by `library` and `brush_slug`; all fields null if there is none | opens Apply to Strokes over this dialog; nothing is written yet |
| `instance_edit` | the same; without parameters the brush of the selected element | writes the element's own values |

- **The title** says what is edited: `New Brush`; `5 pt. Flat Options`, with the name that the brush has in the library; and in `instance_edit` `5 pt. Flat Options — This Stroke Only`. Without a brush of that name it is `Brush Options`.
- **Each of angle, roundness, size** has a base value and a variation: `fixed`, `random`, or one that waits for a pen (`pressure`, `tilt`, `bearing`, `rotation`), which can be picked. Random shows two fields for the least and the greatest value; with a pen variation the base field is greyed out.
- The boxes for the base values take any text. What is no number is stored as the plain value (angle 0).
- **Apply to Strokes** changes the brush, and so every stroke that uses it, and closes both dialogs. Cancel there goes back to Brush Options with what was typed. A new name does not change the slug.
- **`instance_edit`** writes `stroke_brush_overrides` on the selected elements: one JSON text with `angle`, `roundness` and `size`, always all three, `{"angle":0.0,"roundness":100.0,"size":9.0}`. One undo step. A changed name and the variations are not kept. Opened again it shows the brush's values, not the element's own.

## Tool options

They open by a double click on the slot of the tool in use (TOOLS.md). OK stores the values in `state`, Cancel nothing, Reset sets the dialog's fields to plain values. None of this is an undo step.

- **Paintbrush**: fidelity 1 to 5, edit distance 1 to 50.
- **Blob Brush**: angle, roundness and size are boxes that store any text, even `x`. Each has a variation as in Brush Options, but Rotation is greyed out for size and roundness: only an angle can follow the pen's turn. The variations are stored with the rest, are shown again when the dialog opens, and go back to Fixed with blank bounds by Reset. Like those of a brush they change no picture (STROKES.md, *What the brush files hold and jas leaves out*).
- **Eyedropper**: a group's boxes are greyed out while its own box is off. What the choices do on the canvas is in TOOLS.md.
- **Boolean Options** opens from the menu of the Boolean panel and writes the two keys `state.boolean_remove_redundant_points` and `state.boolean_divide_remove_unpainted` (BOOLEAN.md, *The options*). It holds nothing but their two boxes, Remove Redundant Points and Divide and Outline Will Remove Unpainted Artwork, Cancel and OK.

**Tool alternates** are flyouts that open when a slot is held for 250 ms (EFFECTS.md, *Timers*). A press on an entry makes it the tool in use and closes. Enter presses nothing there. What the slot shows afterwards is in TOOLS.md.

## Questions before something is lost

**Orphans.** Delete, Cut and deleting a master ask first when instances would lose their original; so do the boolean operations and Ungroup (for these two not so yet: LIVE.md, *What depends on what*). The text counts them: `{{param.count}} live instance(s)`. Nothing has happened yet when the question stands. The confirming button does the whole deed as one undo step, for Cut including the clipboard; Cancel leaves document and clipboard alone. The instances stay and show nothing.

**Closing a tab with changes** (`save_changes_tab`): Save writes the file and closes the tab, which stays open if nothing was written; Discard closes the tab whose `index` the dialog was opened with; Cancel keeps it.

**Quitting with changes in any document** (`save_changes_window`): Save All closes the dialog and asks the window to save every changed document and then to close; Don't Save asks it to close at once; Save does as in the dialog above; Cancel keeps all. A browser has no window of its own to close. So on the page Save All writes a file for every changed document and leaves them open, and Don't Save does nothing more.

## Notices

- **`open_unread_notice`** ("Some Parts Were Left Out") names what an opened file had that jas does not keep; which, is in LEFT_OUT.md. The parts are joined `a`, `a and b`, `a, b and c`, in the order of the YAML. The second sentence, about saving over the file, is there only with `can_overwrite`.
- **`boolean_left_out_notice`** ("Left As It Was") opens after a boolean operation, or a try to make a compound shape, in the cases that BOOLEAN.md names. It is a plain notice with OK; the operation is done already, or does not take place, and the notice is no undo step. It says one of these, the first that fits:
  - the cutter cannot cut, and nothing was changed: "Nothing was changed: a text cannot cut." or "a line cannot cut.", "a locked element cannot be used up.", "an element that reaches farther than a million points cannot cut.", "an element that shows nothing cannot cut." (also for one without an area); a line that reaches too far is a line; for a group without a shape the sentence of its undermost member, for an empty one the last of these;
  - texts were left out: "A text cannot be joined or cut. It was left as it was."; with several "Texts cannot be joined or cut. They were left as they were.";
  - something that reaches too far was left out: "What reaches farther than a million points cannot be joined or cut. One element was left as it was."; with several "… Several elements were left as they were.";
  - lines were left out of a compound shape: "A line cannot be part of a compound shape. It was left as it was."; with several "Lines cannot be part of a compound shape. They were left as they were."
- **`drawing_refused_notice`** ("Nothing Was Added") opens when a drawing or type tool is pressed while the active layer is locked or hidden, and when the pen finishes a path that its layer takes no more: "Nothing was added: the active layer is locked or hidden. Unlock it or show it in the Layers panel, or choose another layer there."
- **`open_refused_notice`** has two forms: for a file its name and "The file itself was not changed."; with `from_clipboard` "The clipboard" and "Nothing was pasted."

## Saving under a name

**A window layout** (`workspace_save_as`). The field opens with the name of the saved layout in use, all of it selected, so that typing replaces it; it is empty when none is in use. The name is trimmed. Save is greyed out when it is then empty or is `workspace`, in capitals or small letters. If a saved layout has the trimmed name, exactly so written, a warning appears and the button says `Overwrite`. The trimmed name is what is saved.

**An appearance** (`appearance_save_as`): Save is greyed out only for the empty text. It closes the dialog, and **nothing is saved**: jas does not carry out `save_appearance`.

**A library** of swatches, brushes or gradients opens with the name of the library that is selected in its panel. Save is greyed out only for the empty text; a blank is a name.

1. A slug is made: small letters; each run of characters other than a to z and 0 to 9 becomes one `_`; `_` at the ends is dropped; if nothing is left, `library`. `Blue & Green!` gives `blue_green`.
2. If it is the slug of the library itself, this is saved in place under the name typed.
3. If another library has it, `_2`, `_3` and so on is added until it is free. Nothing is overwritten.
4. The new library stands at the end of the panel, unfolded and selected; the selected tiles stay as they were.

## Where the YAML says something else

- **Brush Options** says that `instance_edit` lies over the element's own values; it starts from the brush alone.
- **Swatch Options** has a Preview tick; it changes nothing.
- **Layer Options** offers Dim Images; no layer keeps it.
- **Save Appearance As** says that it saves; it does not.
- `save_swatch_library_confirm` closes the dialog twice in its effects; the second has nothing to close.
