# Text and its pieces

This page says what a text is made of: pieces, what a piece can say of its own and what it takes from the text, how pieces are cut, joined, replaced and inserted, how paragraphs are marked, how letters are counted, what every character attribute does to size, place, width and look, and in which parts a line is drawn. It leans on DOCUMENT.md (the fields of an element, paint, boxes of plain texts). Where the lines break and where each letter stands is in TEXT_LAYOUT.md; how files hold all this in SVG_TEXT.md.

In the document as JSON the pieces are the list `tspans` (DATA.md).

## What a text is

A `text` or a `text_path` has settings of its own (font, size, paint, …) and an ordered list of **pieces**, never empty. Its content is the content of all pieces, one after the other. There is no separate field for the whole content.

- **Point text** has a `width` or a `height` of 0: only line ends break its lines. **Area text** has both above 0: its lines also break at the width. **Text on a path** has one line, along `d`.
- A new text has one piece without letters. A text whose letters are all deleted keeps one empty piece.
- The settings of the text go on holding for every piece that says nothing else, also for letters typed later.

**Line ends.** The only line end in a text is U+000A. Typed or pasted text gets its others turned into it: carriage return with line feed (one line end), a lone carriage return, U+000B, U+000C, U+0085, U+2028 and U+2029. In pasted pieces, a carriage return that ends one piece and a line feed that begins the next are one line end too.

## Counting letters

Text is counted in two ways, and each place has its own.

| place | counts |
|---|---|
| `char_start`, `char_end` of operations, ranges and carets as numbers, where a line begins and ends, paragraph ranges, `min_word` and the other hyphenation limits | **code points** |
| one step of the arrow keys, Backspace, Delete; where a press or Up and Down can put the caret; spacing after each letter; turned letters and letters along a path; which letters may be parted by a line break | **user-seen letters**: the extended grapheme clusters of Unicode (UAX #29) |

**The clusters are those of Unicode 15.1 or later**, where an Indian conjunct is one letter: U+0915, U+094D, U+0937 are one, in Devanagari, Bengali, Gujarati, Odia, Telugu and Malayalam, while the same in Tamil or Gurmukhi are two. A library with older rules cuts them apart. A letter may begin in one piece and end in the next; it is still one letter for all that the second row names.
So `é` written as `e` and U+0301 counts 2, and an arrow key passes it in one step. An operation can cut a letter apart: `font_weight` on 0 to 2 of `aéb` (four code points) makes `ae` bold, and the accent begins the next piece.

Positions count between code points: 0 is before the first, the number of all is after the last.

## What a piece can say

A piece has an `id`, its `content`, and any of the attributes below. **null means: as the text says.** A value always goes before the text's, never on top of it; nothing adds up.

| attribute | kind | stands for the text's |
|---|---|---|
| `font_family`, `font_weight`, `font_style`, `font_variant`, `text_transform`, `xml_lang`, `jas_aa_mode` | words | the field of the same name |
| `font_size` | points | `font_size` |
| `fill`, `stroke` | paint, or `"none"` | `fill`, `stroke`. Three states: null takes the text's, `"none"` paints nothing, an object is a paint of its own, whole: its opacity and width are not taken from the text |
| `text_decoration` | a list of words | `text_decoration`. `[]` means none, even in an underlined text |
| `rotate` | degrees | `rotate` |
| `line_height` | points | `line_height`; stored, not used (below) |
| `letter_spacing` | em of the piece's own drawn size | `letter_spacing` |
| `jas_kerning_mode` | a number of em with `em`, or a word | `jas_kerning_mode`; `""` is Auto, also in a text with a kerning |
| `horizontal_scale`, `vertical_scale` | percent | the fields of the same names |
| `jas_script` | `super`, `sub`, `none` | the text's `baseline_shift`, whatever that says: with any of the three the piece stands by itself, and the text's raise and smaller size do not count for it |
| `baseline_shift` | points, up is positive | nothing: it **adds** to where the piece stands otherwise |
| `dx` | em of the piece's own size | nothing: a step to the right before the piece |
| `transform` | a transform | nothing: turns or scales the piece about its start |
| `jas_no_break` | true or false | nothing: no line ends between its letters (TEXT_LAYOUT.md, *Letters held together*) |
| `style_name`, `text_rendering`, `jas_fractional_widths` | | stored, not used |
| `jas_role` and the paragraph attributes | | see *Paragraphs* |

On the element the same things are strings with units (DATA.md). A string is read as a number after its unit is taken off: `pt` from `line_height` and `baseline_shift`, `em` from `letter_spacing` and `jas_kerning_mode`; `rotate` and the two scales are bare numbers. `"14"` is therefore 14 pt, and `"14px"` or `"25%"` cannot be read. What a value that cannot be read does is at the end of this page.

An element has no `dx`, `style_name`, `text_rendering`, `jas_no_break`, `jas_script` or `jas_fractional_widths` of its own: these keys are always null there, whatever a document says.

**Ids.** The ids of the pieces are whole numbers, each once in its text; they are not part of a file. A file read gives 0, 1, 2, … A new piece gets the greatest id there is plus 1. Ids are not renumbered: after editing they can be 0, 2, 5.

## Cutting, joining, changing

### Cutting a range out

To change the letters from a to b, the pieces are cut so that the range is covered by whole pieces. In a piece that is cut, the leftmost part keeps the id; each further part gets the greatest id of the whole text plus 1, plus 2, … from left to right. All parts keep all attributes. Pieces that end at a or begin at b stay whole. An empty piece is never part of a range.

### Joining

After every change the list is tidied, from left to right:

1. A piece without letters is dropped, unless it is a paragraph marker.
2. A marker goes as well when no letters stand between it and the next marker, or behind it at the end of the text.
3. A piece is joined to the one before when neither is a marker and both say exactly the same. The left one's id stays.

"The same" compares the attributes of the table above but not `jas_role` and the paragraph attributes. When two neighbours differ only in a paragraph attribute, which only a marker should have, they are joined and the left one's values stay.

If the whole text has no letters, the result is one empty piece with id 0 and no attributes. If it had a marker, its first marker stays, followed by an empty piece with the marker's id plus 1.

*Example.* `ab` (0, bold), a marker (1), an empty piece (2), a marker (3), `cd` (4), `ef` (5): the result is `ab` (0), the marker (3), `cdef` (4).

### Setting an attribute on a range

`set_character_attribute` and the fields of the Character panel work alike: cut, write the value on every piece of the range that has letters, take off again what says the same as the text, tidy. So setting `bold` and then `normal` in a text of normal weight leaves one plain piece.

What "the same as the text" means:

| attribute | same when |
|---|---|
| words | equal; a decoration compares the words as a set, and the text's `none` counts as no word; a kerning of `Auto` counts as an empty word |
| `font_size`, `line_height`, `letter_spacing`, `rotate`, `baseline_shift`, `horizontal_scale`, `vertical_scale` | less than 0.000001 apart |
| `line_height` | against 120 % of the text's size when the text has none |
| `letter_spacing`, `rotate` | against 0 when the text has none |
| `horizontal_scale`, `vertical_scale` | against 100 when the text has none |
| `baseline_shift` of a piece without `jas_script` | against the text's number, or 0 when the text has none; beside `super` or `sub` never the same |
| `jas_script` `super`, `sub` | the text's `baseline_shift` is the same word, and the piece has no `font_size` of its own and no `baseline_shift` |
| `jas_script` `none` | the text has no `baseline_shift`, or its number is that of the piece, whose `baseline_shift` then goes too |
| `fill`, `stroke` | the resulting paint is equal in all its parts; `"none"` in a text without that paint is the same |
| `jas_aa_mode` | equal, where `Sharp` on the text counts as an empty word |

The operation looks only at the one attribute it sets, compares `font_size` exactly, and knows five attributes: see OP_LOG.md. The panel's fields look at all of the table. With an empty range (a = b, inside the text) the operation sets nothing but still tidies the list; if that changes something, there is an undo step.

*Example.* `Hello world`, plain, id 0; `font_weight` `bold` on 2 to 4: `He` (0), `ll` (1, bold), `o world` (2). Then `bold` on 4 to 11: `He` (0), `llo world` (1, bold).

A fill chosen for a range of letters in an editing session keeps each piece's opacity.

### A setting for the whole text

- **Fill or stroke** given to a whole text takes the pieces' own value of that paint away and joins them.
- **One property of the stroke**, set in the Stroke panel (a cap, the dashes, a profile), goes to the text's stroke and to each piece's own. When neither the text nor a piece with letters has a stroke, the text gets one.
- **Swapping** fill and stroke swaps what each piece wears. Paint that is then equal to the text's is taken off. A piece's stroke never has arrowheads.
- What the Character panel does to a whole text is in TEXT_PANELS.md.
- **Dragging a corner of the text's box** scales the text's `font_size` (DOCUMENT.md, *Moving chosen control points*), not the `font_size` of a piece.

### Replacing the content

While a person types, the new content is compared with the old one, and the pieces are kept as far as they are untouched. Take the longest common start of both, then the longest common end of what remains. What lies between is the change.

- **Only letters added** (nothing of the old between): they go into the first piece, not counting empty markers, that ends at or after that place. So letters typed between two pieces join the **left** one; at the very start of the text they join the first piece; at the end of a paragraph they belong to that paragraph. If the text has nothing but a marker, a new piece without attributes takes them.
- **Letters replaced or deleted:** the new letters go into the first piece that lost letters; the others only lose theirs. **A paragraph marker that lies between two deleted letters goes with them**, so what is left of its paragraph joins the paragraph before and takes that one's settings. A marker exactly at the beginning or the end of the deleted range stays.

Then the list is tidied. If nothing is left, the text has one empty piece.

*Example.* `red ` (bold) and `car` (plain). Typing `x` after the space gives `red x` and `car`. Selecting `d c` and typing `-` gives `re-` (bold) and `ar`. Since equal letters cannot be told apart, deleting the first `o` of `foo`, where the first `o` is bold and the second is not, deletes the last one that could have been meant: the plain one.

*Example with paragraphs.* A centred marker (0), `ab` (1), a marker to the right (2), `cd` (3). Deleting `bc` leaves the centred marker (0) and `ad` (1). Deleting only `b` leaves both markers, and deleting `ab` leaves the marker (2) and `cd`.

### Taking pieces out and putting them in

- **Taking a range out** (Copy) gives the parts of the pieces in the range, with their attributes. Ends beyond the text are brought back to it. Empty pieces, and so markers, are not in it.
- **Putting pieces in** at a position: a piece that spans the position is cut around it. At a border they stand between the two pieces, and at the end of a paragraph **before** the next marker; at position 0 they stand after a marker that begins the text. The pieces put in get ids from the greatest plus 1 on, the right half of a cut piece the one after those. Then the list is tidied. Pieces without any letters change nothing.

How typing, the pending style of the next letter and the clipboard use this is in TYPING.md.

## Paragraphs

A **paragraph marker piece** has `jas_role` `paragraph` and no content. It carries the attributes of the paragraph that begins there. **The paragraph's letters are those from the marker to the next marker**, or to the end of the text. Letters before the first marker have the plain settings, and so has a text without markers. A marker's character attributes (a font, a fill) mean nothing.

| attribute | plain | kind |
|---|---|---|
| `text_align`, `text_align_last` | `left` | `left`, `center`, `right`, `justify` |
| `text_indent` | 0 | points, may be negative |
| `jas_left_indent`, `jas_right_indent`, `jas_space_before`, `jas_space_after` | 0 | points |
| `jas_list_style` | none | a marker style |
| `jas_hanging_punctuation` | false | |
| `jas_auto_leading` | 120 | percent of the size. Only the one of the **first** marker counts, for the whole text |
| `jas_word_spacing_min`, `_desired`, `_max` | 80, 100, 133 | percent of a space |
| `jas_hyphenate` | false | |
| `jas_hyphenate_min_word`, `_min_before`, `_min_after` | 6, 2, 2 | letters; cut to whole numbers, below 0 is 0 |
| `jas_hyphenate_bias` | 0 | 0 to 6; cut to a whole number too |
| `jas_hyphenate_capitalized` | false | |
| `jas_letter_spacing_*`, `jas_glyph_scaling_*`, `jas_single_word_justify`, `jas_hyphenate_limit`, `jas_hyphenate_zone` | | stored and shown in the dialogs, not used in laying out |

What they do is in TEXT_LAYOUT.md. In a text on a path none of them does anything.

- **A line end does not make a new marker.** A person who types three lines and sets an indent has one marker and three lines. Spaces before and after, and list markers, then treat every line end as the border of a paragraph; indents of the first line, and the alignment of the last line, do not.
- **A marker makes a new line by itself.** Where a paragraph's letters end without a line end, the next marker's letters still begin a new line. Where they end with one, there is an empty line between the two paragraphs.
- A paragraph without letters does not exist for the layout, except when the whole text has none: then the last marker places the caret.
- **A marker that holds letters** can come from a foreign file. Its letters are drawn, but they are not counted when the ranges of the paragraphs are found, so every range from there on begins and ends too early by that number. The Paragraph panel repairs it when it writes: an empty marker with the paragraph attributes is put before, and the piece keeps its letters and character attributes.

*Example.* A marker with `jas_left_indent` 15 that holds `xy`, then `abc`: the paragraph covers the first three letters, `xya`, and `bc` follows on a second line without an indent.

## A flat text

A text is **flat** when all its letters look alike: every piece that is no marker says nothing of its own, and every marker is empty. A piece that says the same as the text also makes it not flat, until the next tidying takes the value off. Whether a text is flat matters only for how it is drawn (below) and in the file (SVG_TEXT.md).

## What each character attribute does

Sizes and widths below are those of the font at a size; in jas without a browser (its tests) every code point is 0.55 of the size wide.

**`font_size`.** A piece's own size changes the widths of its letters and nothing else: the lines keep the leading and the baselines of the text's size, so large letters can run into the line above. All pieces of a line stand on one baseline.

**`baseline_shift` of the text.**

| value | size | baseline |
|---|---|---|
| `super` | × 0.7 | up by 0.35 of the full size |
| `sub` | × 0.7 | down by 0.2 of the full size |
| `3pt`, `-3pt` | full | up by 3, down by 3 |

The smaller size is that of the letters, the widths, letter spacing, list markers and automatic leading. A piece with a `font_size` of its own keeps that size and is not made smaller, but is moved with the lines. **`baseline_shift` of a piece** moves its letters and their decoration up; it changes no size, no width and no line.

**`jas_script` of a piece.** Let P be the piece's own size, or the text's full size where it has none. `super` draws the piece at 0.7 · P and 0.35 · P above the plain baseline, `sub` at 0.7 · P and 0.2 · P below it, `none` at P on it. The plain baseline is the one the line has without the `baseline_shift` of the text. So a later change of the size takes the raised letters along. The widths, the spacing and the decoration are those of the drawn size; the line and its leading stay. A `baseline_shift` of the piece comes on top.

*Example.* In a text of 20 a piece with `super` is drawn at 14, 7 above the baseline; with a `font_size` of 40 beside it at 28, 14 above.

**`font_variant` and `text_transform`.** `small-caps` and `uppercase` both draw capitals of the **full** size; there are no smaller capitals. `lowercase` draws small letters. Capitals win over `lowercase`. Each piece uses its own two values where it has them. (Only the picture has an exception: in the simplest texts of several pieces a case that stands on a piece is not painted; which texts these are is in CANVAS.md. Box, caret and press use the widths of the capitals there too.) Other words do nothing. The content does not change, only what is measured and drawn.

**Letters that grow.** The capitals are Unicode's full ones, so `ß` becomes `SS` and `ﬁ` becomes `FI`. Lines, places and the caret are then worked out on the drawn letters, and positions are translated: a place in the content is before the first drawn letter of its code point. A drawn place inside a grown letter goes to the nearer side, and from the middle to the end. Paragraph ranges, too, are counted in drawn letters.

**`letter_spacing` (tracking) and `jas_kerning_mode` (kerning).** Both are numbers of em and are added: after every user-seen letter, also the last of a line and spaces, stands tracking + kerning more. What the text says is measured by the text's size after `super` or `sub`, for all pieces alike, whatever their own size. **What a piece says takes the place of the text's**, each of the two for itself, and is measured by the size the piece is drawn at. A letter in two pieces gets the spacing of the piece it ends in. It is part of the width for breaking, centring and the box. The words `Optical` and `Metrics` are kept but have no meaning; an empty value is Auto. On a piece a value that cannot be read adds nothing. In every mode the pairs of the font are set as the font has them. No spacing is added

- after a letter that consists only of invisible signs: U+00AD, U+034F, U+061C, U+115F–1160, U+17B4–17B5, U+180E, U+200B–200F, U+202A–202E, U+2060–206F, U+3164, U+FE00–FE0F, U+FEFF, U+FFA0, U+FFFC; or that begins with U+200C or U+200D;
- after a letter of a joined script (Arabic, Syriac, N'Ko, Mandaic, Mongolian, Phags-pa, Hanifi Rohingya), their digits and signs included. Combining Arabic marks that stand alone, U+064B–0655 and U+0670, do get it. Adlam and Hebrew letters are not joined in this sense and get it.

**`line_height` of a piece** is kept, shown in the panel and written to files, but the layout uses only the text's.

**`horizontal_scale`, `vertical_scale`** (percent) scale the whole drawing of the text, letters, spaces between lines, decoration, strokes and indents alike, about the point `x`, `y`. Lines are broken **before** the scale: an area text of 100 pt with a horizontal scale of 150 draws lines up to 150 wide, while its box stays 100. 0, negative and unreadable values count as 100.

**The scales of a piece take the place of the text's**, each for itself: the piece is drawn as if the text had its scales. Each run of its letters is scaled about its beginning on the baseline, with its strokes and its decoration. As with the text's own scales, letters with a `rotate` are turned first and the turned letters are scaled: across and down the line, not along the letter. The horizontal scale makes the letters and the spacing after them wider, and so counts where lines are broken; the vertical one moves no line. Since the whole drawing has the text's scales already, the piece's share is its own value divided by the text's.

*Example.* A text with a horizontal scale of 200 and in it a piece of 100: the piece's letters are measured at half their width, and come out at their plain width. Without a scale on the text, `ab` of 10 each with 150 is 30 wide.

**`rotate`.** Each user-seen letter turns by itself about its own start on the baseline, clockwise for positive degrees. The letters stay where they were, so neither lines, widths nor the box change. A piece's own `rotate` replaces the text's, also with 0. List markers do not turn.

**`text_decoration`.** `underline` draws a line whose middle is 0.12 of the size below the baseline, `line-through` one 0.3 of the size above it. Both are 0.07 of the size thick, but at least 1. The size is the one the piece is drawn at. `overline` and `blink` are kept and draw nothing.

- The line goes with its letters: up with a piece's `baseline_shift`, turned with a turned letter, along the widened spaces of a justified line. It does not run under the spaces at which a line wrapped, nor under an added hyphen.
- **Its paint is that of whoever says it**: the piece's when the piece has a `text_decoration` of its own, else the text's, also under pieces of another colour.
- With a fill alone it is a plain bar in that fill. With a stroke it is a rectangle of that thickness, filled and stroked like a letter.
- Underlines are painted before the letters of the text, lines through after them (in a moved text piece by piece).

**`dx` and `transform` of a piece** count only in a **moved text**: a point text without a line end in which some piece has a `dx` or a `transform`, even one that changes nothing. In any other text both do nothing. See *How a moved text is drawn*.

**`jas_no_break`** counts where lines are broken: in area text. In a point text and on a path it changes nothing.

**`xml_lang`, `jas_aa_mode`, `text_rendering`, `jas_fractional_widths`** are kept and change neither places nor the picture. The language does not change hyphenation either.

**`text_anchor`** moves each line of a point text by its own width (TEXT_LAYOUT.md, *The anchor*).

## The parts in which a line is drawn

The baseline of each line and the x of each letter come from TEXT_LAYOUT.md. A line is drawn in **runs**, each one string at the x of its first letter, in the font, size and paint of its piece. A line is cut

1. at every border of pieces. The pairs of letters across a border are not kerned;
2. **a justified line**, whose spaces are wider or narrower than the font's, also at every space, so that each word stands at its place; the spaces are not drawn;
3. **turned letters** one by one.

Line ends are never drawn. The hyphen added at the end of a line is a run of its own, in the look of the piece that holds the letter before it, turned if that piece is turned. The letter spacing is applied inside runs.

**List markers** are drawn last, in the font, size and paint of the text itself, on the baseline of their line (TEXT_LAYOUT.md, *Lists*).

A piece is painted when it has a fill or a stroke after falling back to the text's; with neither, its letters keep their place and are not seen. The order of fill and stroke, opacity and what outline view shows are in CANVAS.md.

### How a moved text is drawn

Piece after piece on one baseline, `y` + 0.8 · the text's size. A pen begins at `x`, moved left for the anchor by half or all of the total (all widths and all `dx`). For each piece with letters:

1. the pen goes on by `dx` · the size the piece is drawn at;
2. the piece's frame is: move to the pen and to the baseline, moved by the piece's `jas_script` and `baseline_shift`, then its `transform`, then its `rotate`, then its own scales. The piece turns **as a whole** about its start, not letter by letter;
3. letters and decoration are drawn from 0 in that frame;
4. the pen goes on by the piece's width times its horizontal scale, whatever the transform does.

What the text itself says of spacing, kerning, scales, `baseline_shift`, `rotate` and capitals is **not** drawn in a moved text, nor is the spacing and kerning of a piece. The box, the caret and the press use the widths of the capitals all the same.

### Values that cannot be read

A `letter_spacing`, `jas_kerning_mode`, `baseline_shift`, `rotate` or scale of the text that cannot be read, and a scale of 0 or less (the kerning words `Auto`, `Optical` and `Metrics`, in capitals or small letters, can be read: they add 0):

- in a flat text counts as not there, and all else is drawn as usual;
- in a text that is not flat, makes the whole text be **drawn** as a moved text is: all on one line, unwrapped, line ends as spaces, without what the text says of these fields. Its box and its caret stay those of the lines.

An unreadable `line_height` is as if automatic, in every text.

## Text on a path

Of the attributes above, these count along a path: family, size, weight, style, capitals, fill, stroke, decoration of text and pieces, and the text's `letter_spacing`, `jas_kerning_mode` and `text_anchor`. Everything that would take a letter off its place on the path does not: `baseline_shift`, `rotate`, the scales, `dx`, `transform`, `line_height`, and all paragraph settings. Each letter is drawn by itself, with its marks, and wears its own part of the decoration, as long as the letter and the spacing after it. The places are in TEXT_LAYOUT.md, *Text on a path*.
