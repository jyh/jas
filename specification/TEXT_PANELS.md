# The Character and Paragraph panels

This page says what the fields of the two text panels show, what an edit of each writes and where, what their menus do, and how the dialogs Justification and Hyphenation work. It leans on TEXT.md (what a piece and a paragraph marker piece can say, how a range is cut and tidied, what each attribute does to the drawing), TYPING.md (the session, the caret, the pending style) and WIDGET_EVENTS.md (which texts a field takes, limits, refusals).

"Plain value" is the value a text has when nothing is said. It is written as an empty string on the element and as null on a piece.

## The Character panel

### Where an edit goes

| while | the edit goes to |
|---|---|
| no text is being edited | every `text` and `text_path` that is **itself an entry of the selection**: its own attributes |
| a text is being edited, with a range | the pieces of the range |
| a text is being edited, with a bare caret | the pending style: the letters typed next (TYPING.md, *What typed letters look like*). The document does not change |

- **A text inside a selected group is not reached**: with only a group selected nothing is written. A text that is being edited is reached wherever it stands.
- **An edit writes only the attribute of its own field** and leaves every other as each element has it. So a font size given to three texts leaves three different fonts.
- **On an element the pieces keep their own values.** A piece of size 20 in a text of 12 stays 20 when the text gets 30, and also when it gets 20. (For paint it is otherwise: TEXT.md, *A setting for the whole text*.)
- One edit is one undo step for all texts. When nothing changes, there is none.
- Without a selected text the edit only changes the panel's own state, which the fields show whenever no text is selected. **The panel is not disabled then**, although the YAML says so.
- Locked and hidden texts are not selected by a click. A hidden one that is in the selection all the same is written, a locked one is not (not so yet: EDITING.md, *Locked elements*).

### What each field writes on an element

Numbers are written with **at most four decimals**, zeros at the end cut off, `-0` as `0`. Percent and thousandths are those of the field.

| field | attribute | value written | plain (empty) |
|---|---|---|---|
| `font_family` | `font_family` | the name | |
| `font_size` | `font_size` | the number itself, not rounded | |
| `style_name` | `font_weight`, `font_style` | see below | |
| `leading` | `line_height` | `"18pt"` | when less than 0.000001 from 1.2 · the text's size; that is **automatic** |
| `kerning` | `jas_kerning_mode` | N/1000 with `em`: 25 gives `"0.025em"`. `Optical` and `Metrics` as words | `Auto`, 0, empty, or a word that is no number |
| `tracking` | `letter_spacing` | N/1000 with `em` | 0 |
| `vertical_scale`, `horizontal_scale` | the same names | `"150"` | 100 |
| `baseline_shift`, `superscript`, `subscript` | `baseline_shift` | see below | |
| `character_rotation` | `rotate` | `"15"` | 0 |
| `all_caps`, `small_caps` | `text_transform`, `font_variant` | see below | |
| `underline`, `strikethrough` | `text_decoration` | see below | |
| `language` | `xml_lang` | the code | `(none)` |
| `anti_aliasing` | `jas_aa_mode` | the word | `Sharp` |
| `no_break` (only in the menu) | `jas_no_break` of **every piece**, for the text has none | true | false |

Because of the four decimals a tracking of 7.77777 is stored as `"0.0078em"`, and a leading of 33.33333 as `"33.3333pt"`.

**Style names.** `Regular` is weight `normal`, style `normal`; `Italic` is `normal`, `italic`; `Bold` is `bold`, `normal`; `Bold Italic` and `Italic Bold` are `bold`, `italic`. An unknown name writes nothing. Each name writes both: `Italic` on a bold text makes it normal in weight.

**Automatic leading.** The field emptied is null and means automatic: the attribute goes away. A size changed later then moves the leading along, while a written leading stays. A leading typed that happens to be 1.2 · size is automatic too. The 120 % here never listens to `jas_auto_leading` of the Justification dialog, nor to the smaller size of `super` and `sub`, although the drawing does (TEXT_LAYOUT.md, *Heights and baselines*).

**Superscript, Subscript and the shift** share one attribute.

- Switching Superscript on writes `super`, whatever stood there; so `sub` or a number is gone. Subscript likewise `sub`.
- Switching off the one that is on leaves the attribute empty.
- A number other than 0 writes `"3pt"` and so takes `super` or `sub` away.
- **The number 0** takes away a number with pt. It leaves `super`, `sub` and a value that jas cannot read (`4px`, `30%`) as they are.

**All Caps and Small Caps** exclude each other. All Caps on writes `text_transform` `uppercase` and empties a `font_variant` of `small-caps`. Small Caps on writes `font_variant` `small-caps` and empties `uppercase`. Off empties the one. Other words, such as `lowercase`, are kept: Small Caps on a `lowercase` text leaves both.

**Underline and Strikethrough** add or take away the word `underline` or `line-through`; the other one and foreign words such as `overline` stay, `none` goes. The words of an element stand in the order of the alphabet: `line-through`, `overline`, `underline`.

**Fields without an attribute**, the Snap to Glyph boxes, change only the panel. They write nothing, make no undo step and have no other effect.

### What each field writes on a range

The range is cut out, the value written on each of its pieces, then everything that says the same as the text is taken off and the pieces are joined (TEXT.md, *Setting an attribute on a range*). It is one undo step of the document, which also cuts the typing before it; it is no step of the session.

What is written is worked out **for each piece, on what this piece looks like**: its own values over those of the text. The forms are those of pieces:

| field | on a piece |
|---|---|
| `font_size`, `character_rotation`, `baseline_shift` | numbers; the last two and the leading with four decimals |
| `leading` | `line_height` in points; automatic is 1.2 · the **piece's** size. The field emptied gives 1.2 · the size **shown**, or 1.2 · the text's own size where the sizes of the range differ; this number is then compared with 1.2 · the size of each piece |
| `tracking` | `letter_spacing` in em, N/1000 with four decimals |
| `style_name`, `all_caps`, `small_caps` | both attributes of the pair are written, then the needless ones taken off |
| `underline`, `strikethrough` | the whole list: foreign words first, in their order, then `line-through`, then `underline`. `[]` in an underlined text switches the line off |
| `anti_aliasing` | the word; `Sharp` in a text of another mode is `""` |
| `no_break` | `jas_no_break` true, or null when switched off |
| `kerning` | `jas_kerning_mode`: the same words as on an element; Auto is `""` |
| `vertical_scale`, `horizontal_scale` | the numbers, with four decimals |
| `superscript`, `subscript` switched on | `jas_script` `super` or `sub`, and a `baseline_shift` is taken away |
| the same switched off, or a number in `baseline_shift` | `jas_script` `none` and the number, which for a button switched off is 0. In a text without a `baseline_shift` the `none` is then taken off as needless, and so is a number 0 everywhere |

An unknown style name gives no value.

**"No value" is not "nothing".** A field that gives no value still does the rest: the range is cut, what says the same as the text is taken off its pieces, and equal pieces are joined; if that changes something, it is an undo step.

*Examples.* The text `abcd`, Arial 12, range 1 to 3:

| edits | pieces |
|---|---|
| `font_size` 18, `tracking` 50, `underline`, `superscript` | `a`; `bc` with `font_size` 18, `letter_spacing` 0.05, `text_decoration` `["underline"]`, `jas_script` `super`; `d` |
| `underline`, `superscript`, in a text that is underlined and `super` | `a`; `bc` with `text_decoration` `[]`, `jas_script` `none`; `d` |
| `kerning` `Optical`, `horizontal_scale` 50 | `a`; `bc` with `jas_kerning_mode` `Optical`, `horizontal_scale` 50; `d` |

With `ab` of 12 and `cd` of its own size 20, `font_size` 12 on 2 to 4 gives one piece `abcd` again.

**At a bare caret** the same is worked out on the piece that a typed letter would join, with what is pending already, and waits. A field that gives no value does start a pending style, an empty one: the letters typed next are cut out, and what says the same as the text is taken off them.

*Example.* The text is `normal` in weight; `ab` is plain, `cd` says `normal` of its own. A style name the panel does not know gives no value: on the range 1 to 3 it leaves `abc` plain and `d` with `normal`; at caret 3, and then `x` typed: `ab`; `c` with `normal`; `x` plain; `d` with `normal`. Superscript at caret 3, then `x`, gives the same pieces, and `x` has `jas_script` `super`.

*Another.* `ab`, plain, the caret between them; Bold, then `x` and `y` typed, then Italic, then `z` typed: `a`; `xy` with `font_weight` `bold`; `z` with `font_style` `italic`; `b`. The panel shows `Italic`.

### What the fields show

**Nothing being edited:** what the selected texts share, as the elements have it; their pieces are not looked at (but for No Break, which only pieces have). Each field goes by itself: where the texts differ it is blank, and the others show their value. **A button is on only when all of them have it.** Entries of the selection that are no text (a rect, a group) are passed over. If none is a text, or nothing is selected, the panel's own state is shown: at first the values of `character.yaml` (`sans-serif`, `Regular`, 12, 14.4, `Auto`, 0, 100, `en`, `Sharp`), later what was last set in the panel.

**A range:** each field shows the value on which all pieces with letters in the range agree, else it is blank. **The buttons are never blank: a button is on only when all pieces have it.** What is compared, here and between texts, is the value as shown, not the attribute: `bold` and `700` agree as `Bold`, and two automatic leadings of different sizes disagree.

**A caret:** what the next letter will look like: the piece it would join, and the pending style over it.

How an attribute is shown (a piece's own leading, tracking in em, shift, rotation and scales are first rounded to four decimals, its size is not):

| field | shown |
|---|---|
| `style_name` | bold when the weight is `bold` or a number of 600 or more; italic when the style is `italic` or `oblique`. One of the four names |
| `leading` | the number of `line_height`, bare or in pt; else 1.2 · size |
| `kerning` | `Auto` for nothing; `Optical`, `Metrics`; a value in em as a **string** of thousandths, `"25"`; what cannot be read as it stands |
| `tracking` | thousandths of em, a number; 0 when it cannot be read |
| `vertical_scale`, `horizontal_scale` | the number; 100 when empty or not to be read |
| `baseline_shift` | the number of a pt value, bare numbers too; 0 for `super`, `sub` and what cannot be read |
| `character_rotation` | the number, else 0 |
| `superscript`, `subscript` | whether the attribute is `super`, `sub`. On a piece `jas_script` is asked first: with `super` or `sub` that button is on and `baseline_shift` shows 0, whatever number stands beside it; with `none`, or with a number alone, both are off and the number is shown |
| `all_caps`, `small_caps` | whether `text_transform` is `uppercase`; whether `font_variant` is `small-caps` |
| `underline`, `strikethrough` | whether the word is in the list |
| `language` | the code, `""` for none |
| `anti_aliasing` | the word, `Sharp` for none |
| `no_break` | whether every piece with letters says it; an empty text does not |

**An automatic value stands in parentheses**: a leading that is 1.2 · size, as `(14.4 pt)`, and the kerning `(Auto)`. By this rule a leading that somebody wrote as exactly 1.2 · size looks automatic too. A value typed with one pair of parentheses around it is taken without them. Values that are only the plain ones, such as a tracking of 0, stand bare.

**A press on a button writes the opposite of what it shows.** So Underline on a range in which only some letters are underlined underlines all; pressed again it takes the line from all. It is the same with several texts: an underlined and a plain one, in either order, both get the line, and both lose it at the next press. Without a selected text the panel's own state is turned round.

*Example.* `ab` (bold) and `cd` (size 20, underlined) in a text of 12, range 1 to 3: `style_name`, `font_size` and `leading` are blank, `underline` is off. Underline pressed gives `a` (bold); `b` (bold, underlined); `cd` as before.

### The widgets

The panel is `character_panel_content`; a widget's id is its field with `ch_` before it. Which values they offer and their limits are in the YAML. Beyond that:

- **Size, leading and tracking have a list of common values** beside the field; every other number can be typed as before. Size and leading: 6, 8, 9, 10, 11, 12, 14, 18, 24, 36, 48, 60, 72, and for the leading `Auto` above them, which is the field emptied. Tracking: −100, −75, −50, −25, −10, 0, 10, 25, 50, 75, 100, 200. A pick is the same as the value typed.
- **Kerning** is a field for words and numbers with the list `Auto`, `Optical`, `Metrics`. A number is in thousandths of em. Empty text is refused, and 0 and any other word are automatic. The three words are told apart in the document and in files but **drawn alike**, with the kerning that the font itself has; jas does not work out a kerning from the shapes of the letters.
- **Leading** takes units (`10mm`) and can be emptied; the number fields cannot. A leading of 0 is written as `"0pt"`.
- Size is held to 1 to 1296, the scales to 1 to 10000; kerning, tracking, shift and rotation have no limits.
- **A blank field that is left as it is writes nothing**, and one that is blank cannot be emptied: a leading that differs is made automatic by typing a number and then emptying the field. A value typed into a blank field goes to all.

### The menu

| item | does |
|---|---|
| Show Snap to Glyph Options | shows or hides the rows of the Snap boxes: `snap_to_glyph_visible`, a matter of the panel alone |
| All Caps, Small Caps, Superscript, Subscript | the same as the buttons, with the same check marks; on a range and at a caret too |
| No Break | switches No Break for the letters, with a check mark when all have it: on a text, a range, or for the letters typed next. No line ends between held letters (TEXT_LAYOUT.md, *Letters held together*) |
| Reset Panel | gives the letters all the plain values, see below |

**Reset Panel** makes the letters what a text is about which the panel says nothing: `sans-serif`, Regular, 12, automatic leading and kerning, tracking 0, scales 100, no shift and no turn, no capitals, no lines, no language, `Sharp`, breaking allowed. The panel's own values become those of `character.yaml`; what the Snap to Glyph boxes say stays.

- **On a selected text** all these attributes of the element become plain, and those of its pieces go. Colour, ids, `dx`, `transform` and the paragraphs stay. One undo step for all texts; none when nothing changes.
- **On a range** each piece gets the plain values where the text says something else. Kerning and the two scales stay, as they belong to the whole text.
- **At a caret** they wait for the letters typed next.

*Example.* A text of Arial 18, underlined, with `a` and a bold `bc` of size 30: Reset Panel gives one piece `abc` in `sans-serif` 12. On the range 0 to 1 instead: `a` with `font_family` `sans-serif`, `font_size` 12, `line_height` 14.4 and `text_decoration` `[]`; `bc` as before.

## The Paragraph panel

### Where an edit goes

**To every paragraph of every `text` and `text_path` that is itself an entry of the selection.** The range and the caret do not matter: while a text is edited, an indent goes to all its paragraphs, not to the one with the caret. **A text inside a selected group is not reached**, and since the selection is then the group, this holds while it is edited too: the panel is greyed.

The panel is `paragraph_panel_content`; a widget's id is its field with `pg_` before it.

The attributes stand on the paragraph marker pieces (TEXT.md, *Paragraphs*). For each text:

1. A marker that holds letters is repaired: an empty marker with its paragraph attributes, all of them, is put before it, and the piece keeps its letters and its character attributes and is no marker any more. The new id is the greatest plus 1; if several need it, the last one in the text gets the first number.
2. If there is no marker, one is put in at the very beginning, with the greatest id plus 1.
3. The value is written on **every** marker. Letters before the first of several markers have no marker and get none.

Only the attribute of the edited field is written; the others stay as each paragraph has them. One edit is one undo step for all texts. **Putting in or repairing a marker is a change**, also when the value itself is plain: a left indent of 0 given to a text without a marker makes an undo step and leaves a marker without attributes. The next time it changes nothing.

### What each field writes

| field | attribute on the marker | plain, written as null |
|---|---|---|
| `align_left` | `text_align` and `text_align_last` null | |
| `align_center`, `align_right` | `text_align` `center`, `right`; `text_align_last` null | |
| `justify_left`, `_center`, `_right`, `_all` | `text_align` `justify`; `text_align_last` `left`, `center`, `right`, `justify` | |
| `bullets`, `numbered_list` | `jas_list_style`: the option's value | `""`, None |
| `left_indent`, `right_indent` | `jas_left_indent`, `jas_right_indent`, 0 to 1296 pt | 0 |
| `first_line_indent` | `text_indent`, −1296 to 1296 pt | 0 |
| `space_before`, `space_after` | `jas_space_before`, `jas_space_after`, 0 to 1296 pt | 0 |
| `hyphenate` | `jas_hyphenate` true | false |
| `hanging_punctuation` (only in the menu) | `jas_hanging_punctuation` true | false |

- **Alignment works like a row of radio buttons.** A press on a button that is off writes it; a press on the one that is on does nothing.
- **For point text** an alignment also writes the element's `text_anchor`: Center `middle`, Right `end`, all others empty (start). The anchor of an area text stays as it is, and a `text_path` gets only the marker's value.
- **Bullets and numbers share one attribute.** A bullet style replaces a number style and the other way round, and None in either list takes away **whatever** style there is, also the other's.
- Numbers are written as they are, not rounded. Out of the limits they are brought to the nearest limit. The fields take bare numbers, no units.
- **Each number field has a list of common values:** the left and right indent 0, 9, 18, 27, 36, 72; the first-line indent −36, −18, 0, 9, 18, 27, 36; the spaces before and after 0, 3, 6, 9, 12, 18, 24.

*Example.* An area text whose marker has `jas_left_indent` 9 and `jas_auto_leading` 150, and a point text `xyz` with the anchor `end` and no marker, both selected. Bullets Disc, then Numbered list Decimal, then Space before 6: the first marker has 9, 150, `num-decimal` and 6; the second text gets a marker (id 1) with `num-decimal` and 6, its anchor stays. Then Align Right: `text_align` `right` on both markers.

*Example of a repair.* A marker (id 0) with `jas_left_indent` 9 that holds a bold `ab`, then `c` (id 1). Space after 2 gives: a marker (id 2) with 9 and 2; `ab` (id 0, bold); `c` (id 1).

### What the panel shows

Every marker of the selected texts counts as one paragraph, and a text without a marker as one with plain values. In a point text, a paragraph that has no `text_align` shows the anchor: `middle` as Center, `end` as Right.

- A field shows the value on which **all** paragraphs agree.
- **Where the alignments differ, in `text_align` or in `text_align_last`, all seven buttons are off**, and a press on any of them writes. `text_align` `justify` lights the button of its last line; without a `text_align_last` that jas knows, and for `text_align` `left` with any last line, it is Align Left.
- **Where a number differs**, its field is blank. Left as it is it writes nothing; a number typed there goes to all paragraphs.
- **Where the list style or Hyphenate differs**, there is no blank. The panel shows what it held after the last edit made in it, and the plain value if there was none. A press on Hyphenate writes the opposite of that: it turns it on in all paragraphs when the box is empty, and off in all when it is ticked.
- The list fields show the style in the list it belongs to and None in the other. A style that begins neither with `bullet-` nor with `num-` shows None in both.

**What is greyed.** `text_selected` is true when any entry of the selection is a `text` or `text_path`; other elements in the selection do not matter. `area_text_selected` is true when there is one and **every** selected text is area text; a `text_path` never is. The four Justify buttons, the three indents, Hyphenate and the menu's Hanging Punctuation need the second, all others in the panel the first. A press on a greyed one does nothing. What stands in the document stays: a text that had an indent keeps it when it becomes point text.

### The menu

- **Hanging Punctuation** turns round what all paragraphs agree on (false when they differ) and writes it on every marker. It is grey while `area_text_selected` is false: only a text with a frame has an edge to hang over.
- **Justification…** and **Hyphenation…** open the dialogs below, also with nothing selected.
- **Reset Panel** takes all the attributes of the table above off every marker, at once and in one undo step, and empties the anchor of point texts. A text without a marker gets an empty one. **What only the dialogs set stays**: `jas_auto_leading`, the word, letter and glyph spacing, the hyphenation limits.
- Without a selected text Reset Panel changes nothing.

## The dialogs Justification and Hyphenation

**On opening** each field looks at the markers of the selected texts: an attribute that is missing counts as its plain value; the shared value is shown, and a field on which they differ is blank. Without any marker the plain values stand there. Here a text without a marker beside one with a marker does not count.

| dialog field | plain | limits |
|---|---|---|
| `word_spacing_min`, `_desired`, `_max` | 80, 100, 133 | 0 to 1000 |
| `letter_spacing_min`, `_desired`, `_max` | 0, 0, 0 | −100 to 500 |
| `glyph_scaling_min`, `_desired`, `_max` | 100, 100, 100 | 50 to 200 |
| `auto_leading` | 120 | 0 to 500 |
| `single_word_justify` | `justify` | `justify`, `left`, `center`, `right` |
| `hyphenate` | false | |
| `hyphenate_min_word` | 6 | 2 to 25 |
| `hyphenate_min_before`, `hyphenate_min_after` | 2, 2 | 1 to 10 |
| `hyphenate_limit` | 0 | 0 to 25 |
| `hyphenate_zone` | 0 | 0 to 1296 |
| `hyphenate_bias` | 0 | 0 to 6, a slider: whole numbers, 4.5 gives 5 |
| `hyphenate_capitalized` | false | |

The attributes have the same names with `jas_` before them. The widgets have `pj_` before the field in Justification; in Hyphenation it is `ph_` with `hyphenate_` left out, and `ph_master` is Hyphenate. (Where the YAML's words speak of other plain values, such as 3 letters, these numbers hold.)

**OK** writes **all** fields of the dialog on every marker of every selected text, with the repair and the new marker described above:

- **A blank field is left alone:** each paragraph keeps its own value.
- A value less than 0.000001 from the plain one is written as null, `false` too.
- It is one undo step. OK in a dialog in which nothing was changed still writes: on a text without a marker it puts an empty one in; on texts with markers it changes nothing and makes no step.
- Without a selected text nothing is written and the dialog closes.

Other rules:

- The values need not fit each other: a least word spacing above the greatest is taken.
- The fields under Hyphenate are greyed while it is off in the dialog; their values are written by OK all the same. The dialog's Hyphenate and the panel's are the same attribute.
- Both dialogs work for point text and text on a path too, though nothing is seen there of most fields.
- An emptied number field is refused: a blank one can be filled in, but not made blank again.
- **Preview**, while it is ticked, shows in the drawing what OK would write, and follows each change of a field. Without the tick the drawing is as it was before the dialog, and so it is after Cancel or Escape. A preview is no undo step.

- Cancel and Escape change nothing.

*Example.* An area text of two paragraphs: the first with `jas_auto_leading` 150 and `jas_word_spacing_min` 70, the second with `jas_word_spacing_min` 90. Justification opens with `auto_leading` and `word_spacing_min` blank and `single_word_justify` `justify`. Auto leading 130 and OK: both paragraphs have 130, and still 70 and 90. If instead `word_spacing_min` is set to 80 and OK pressed, both lose that attribute, and 150 stays on the first.
