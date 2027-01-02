# Laying out text

This page says where each letter of a text stands: how lines are broken, how paragraphs are indented, aligned, justified, hyphenated and numbered, where the lines and the caret lie, which letter a point hits, the box of any text, and where letters stand along a path. It leans on TEXT.md (pieces, paragraphs, what the attributes do) and DOCUMENT.md (length and places along a path).

## What goes in

1. The **drawn letters**: the content of all pieces, each in its capitals or small letters (TEXT.md). "Position" on this page is a place in the drawn letters, counted in code points.
2. The **width of each code point**, below.
3. The **line width** W: the `width` of an area text; none for point text.
4. The **leading**, the distance from one line to the next: the text's `line_height` in points; if there is none, `jas_auto_leading` (120) percent of the size after `super` or `sub`.
5. The **paragraphs**: ranges of positions with their settings.

### How wide a letter is

Let m(s) be the width of a string s in the font of its piece: on the page as the browser's canvas measures it, with `style weight size family` as the font (size in document units and `px`; a family of the list whose words could not stand bare in CSS goes into double quotes, an empty one is `sans-serif`); in jas without a browser (its tests) 0.55 · size for each code point.

The font's size is the one the piece is drawn at (TEXT.md, `jas_script`). Cut the letters of each piece into user-seen letters g₁, g₂, …

- width(gᵢ) = m(gᵢgᵢ₊₁) − m(gᵢ₊₁): so what a pair sets closer is taken off its **first** letter. The space counts as a letter here.
- The last letter of a piece, a line end, and the letter before a line end are m(gᵢ) wide. Pairs across two pieces do not count.
- The whole width belongs to the **first** code point of the letter; its other code points are 0 wide. So a line does not break inside a letter, but for one that is wider than the line (*Breaking into lines*, rule 4).
- A piece's share of the horizontal scale (TEXT.md) multiplies the widths of its letters and the spacing it has.
- Letter spacing (TEXT.md) is added to the **last** code point of the letter. When a letter lies in two pieces, `e` in the one and U+0301 in the next, each piece measures its part, but the spacing comes once, behind the whole.

In scripts with a virama (a sign of combining class 9) two neighbouring user-seen letters are one when the script lets them join there and the font does: the first ends in the virama, or in it and U+200D, and m(both) differs from the sum of the two by more than 0.001 of that sum. Tamil joins only U+0B95 with U+0BB7, and U+0BB8 or U+0BB6 with U+0BB0 U+0BC0; Sinhala only with U+200D; Gurmukhi only before the consonants U+0A17, 1A, 1F, 20, 24, 25, 26, 28, 2E, 2F, 30, 35, 39; the signs U+0E3A, U+0EBA, U+0F84 and U+103A never join. This holds for widths, spacing and turned letters, not for the caret.

*Example.* `AV` with 10 for each letter and −2 for the pair: `A` from 0 to 8, `V` from 8 to 18.

## Breaking into lines

These are the rules for everything but justified paragraphs. They work from left to right and never look back over a finished line.

A **space** is any character with Unicode's property White_Space, so also the tab, U+00A0 (no-break space), U+2009 and U+3000. A **word** is a row of characters without spaces. **Only spaces allow a break**; a hyphen, a slash, U+00AD, U+200B or a border between two Chinese signs does not.

A line begins at x = 0. Then, until the end:

1. **Line end** (U+000A): the line is finished there; the next begins behind it.
2. **Spaces** are set on the line at their full widths, however far they reach beyond W. A tab is a character as wide as the font makes it; there are no tab stops.
3. **A word** of width w: if x > 0 and x + w > W, the line is finished before the word (or the word is hyphenated, see *Hyphenation*), and the word begins the next line. All spaces at the end of the finished line become **trailing spaces**.
4. **A word that is wider than W by itself** and stands at x = 0 is broken **code point by code point**: one whose right edge would lie beyond W begins the next line, unless x is 0 there. After its last letter the text goes on in that line. Since the later code points of a letter are 0 wide, they stay with it as long as the letter fits. When a letter alone is wider than W, they begin a line of their own.

Exactly W still fits. Without a line width only line ends break.

- **Spaces at the end** of a line keep their places. Trailing spaces do not count for alignment, box or press. Spaces before a line end, or at the end of the text, are no trailing spaces and do count for alignment.
- Spaces at the beginning of a text or after a line end stay. If the first word after them does not fit, they are a line of their own.
- **There is always one line more than line ends**: an empty text has one line, `ab⏎` two, and the second is empty.
- **Nothing falls out.** Lines below the `height` of an area text are laid out and drawn like the others, beyond its lower edge; there is no clipping, no mark and no linking to a second text.

A line has a **start** and an **end** (positions; the line end itself is not in it) and is **hard** when a line end finishes it. Every code point but the line ends has a place in its line, from a left to a right edge.

*Examples*, 10 for each letter:

| content | W | lines |
|---|---|---|
| `one two three` | 60 | `one␣`, `two␣`, `three`; the space of line 0 lies from 30 to 40 |
| `ab␣␣cde f` | 30 | `ab␣␣`, `cde␣`, `f`; the second space lies from 30 to 40 |
| `abcdefgh` | 30 | `abc`, `def`, `gh` |
| `e`, U+0301, `e`, U+0301, `x` | 15 | `e` from 0 to 20; the accent, 0 wide, and `e`; the accent and `x` |

### Letters held together

No line ends between two neighbouring code points whose pieces both say `jas_no_break` (No Break in the Character panel); a line end in the text still does.

- **A row of spaces is held** when all of it, the letter before it and the letter after it have No Break. A held row is no place for a break, and the words at its two sides count as one word in rules 3 and 4. A row at the end of the held letters is not held: the line may end there.
- **In rule 4** a line may only begin between two code points that do not both have No Break. So held letters that are wider than W stand on one line and reach beyond its right edge.
- A word with a held letter in it is not hyphenated.
- In a justified paragraph a held row gives way like any other space.

*Examples*, 10 for each letter, `new york` held in `in new york now`: with W 90 the lines are `in␣`, `new york␣`, `now`; with W 50 they are the same, and `new york` reaches from 0 to 80.

## Paragraphs

The ranges are taken in their order, each held to begin where the one before ended and to end inside the text. Empty ranges are dropped, but the letters before and behind the place of one are parted there all the same: `abcd` with nothing but the range 2 to 2 is `ab` and `cd`. Letters that no range covers, before, between or behind, form paragraphs with the plain settings. A text without any letters is one paragraph with the settings of the first range, if there is one; this is how it gets its indent and alignment.

Each paragraph is broken **by itself**, beginning on a new line, whether or not the one before ended with a line end. If it did, the empty line after that line end belongs to the first of the two.

Let L, R be the left and right indents, F the first line's, G the marker gap: 12 pt when the paragraph has a list style, else 0. **In a list F is 0.**

- **Room:** E = W − L − G − R, not below 0. **When E comes out 0, the paragraph is not broken at all.** Without a line width there is no room to align in either.
- **First line:** if F > 0, its room for breaking is E − F, not below 0. (Here 0 is a room: the line takes one letter by rule 4, and the rest goes on below.) A negative F does not make the first line longer in breaking; it only begins further left. (In a justified paragraph it is then stretched to the right edge: *Justified paragraphs*.) Only the first line of the range is indented, not each line after a line end.
- **Where a line begins:** L + G, plus F in the first line, plus the alignment's shift.

*Example.* `ab cd`, W 40, 10 for each letter, a list with a gap of 12: E is 28, so the lines are `ab␣` and `cd`, both beginning at 12.

### Alignment

For each line let v be the right edge of its last letter that is no trailing space (measured from the line's own start; 0 for an empty line), and A the room to align in: E, in the first line E − F (also for a negative F), not below 0. With hanging punctuation, h and k are the widths that hang at the left and at the right, else 0, and u = v − h − k, not below 0.

| alignment | shift |
|---|---|
| `left`, `justify` | −h |
| `center` | (A − u)/2 − h if A > u, else −h |
| `right` | A − u if A > u, else 0 |

A line that is wider than its room begins at the left. In point text A is 0, so `center` and `right` do nothing there; point text is aligned by its anchor. An unknown word is `left`, and `justify` in point text is `left`.

The last line of a **justified** range takes `text_align_last` in place of `justify` in this table; the other lines, also those before a line end inside the range, stay at the left edge.

### Hanging punctuation

| hangs at the left | hangs at the right |
|---|---|
| `"` `'` `“` `‘` `«` `‹` `(` `[` `{` | `"` `'` `”` `’` `»` `›` `)` `]` `}` `.` `,` `-` `–` `—` |

Only the **one** first and the **one** last character of a line are looked at, trailing spaces aside. The left side hangs in `left`, `center` and `justify`, the right side in `right`, `center` and the stretched lines of `justify`. **A stretched line fills its room with what stands between the hanging characters**: it begins h to the left of the room and ends k to the right of it. In the last line of a justified range that is not stretched the side still goes by the `text_align` of the range: with `text_align_last` `right` the left side still hangs, and the right side does not. h and k are the width of that character. A line that begins with a space does not hang. The hyphen that hyphenation adds does not hang.

*Example.* `"Hi, there."`, W 80, 10 for each letter, `right`: `"Hi,␣` has v = 40 and k = 10, so the line begins at 50 and the comma lies from 80 to 90; `there."` begins at 20 and its quote lies from 80 to 90. With `center` the first begins at 20 and the second at 10.

*Example.* `"ab cd, ef`, W 70, `justify`: the first line is `"ab cd,`. It goes from −10 to 80, its space 30 wide, so that `ab cd` lies from 0 to 70.

### Spaces between

Going down, each line takes the leading. Before a paragraph that is not the first stands its `jas_space_before`, after every paragraph its `jas_space_after`; both add up, neither swallows the other. **A line end inside a range counts as the border of a paragraph:** there both spaces of the range are added. The first paragraph's space before is left out, and the last one's space after moves nothing.

*Example.* Size 20, leading 24, one marker with 7 before and 3 after, content `a⏎b⏎c`: the tops lie at 0, 34 and 68.

## Justified paragraphs

An area text's paragraph with `justify`, and E above 0, is not broken word by word: the best lines for the whole stretch are looked for. Each stretch between line ends is done by itself. **Every stretched line ends at the right edge, the first one too.** Let E′ be the width a line is broken for: E, but for the first line of the range E − F if F > 0, not below 0. With F < 0 the first line is broken for E, so no later than if it did not hang, and then stretched to the width E − F. A line after a line end is no first line.

### The items

Turn the stretch into a row of items:

- **A box** for each word, as wide as its letters.
- **A space** for each row of spaces, one or many alike. With s = m(space) in the text's own font: natural width s · desired/100, stretch s · (max − desired)/100, shrink s · (desired − min)/100.
- Where a word may be hyphenated, it is parted into boxes, and between them stands **a hyphen**: width m(`-`), penalty p = 50 + `jas_hyphenate_bias` · (950/6), the bias held to at most 6.
- At the end **a filler**, a space with width 0, stretch 1,000,000,000 and shrink 0, and then **the end**, which must be a break.

### The search

A line can end at a hyphen, at the end, and at a space (or the filler) that follows directly on a box. It cannot end at a held row of spaces (*Letters held together*). The next line begins with the item behind that one.

For a line of items, w is the sum of the widths of its boxes and spaces, y of the stretches, z of the shrinks. A space at which the line ends counts in none of the three; a hyphen at which it ends adds its width; other hyphens add nothing. Then

- r = 0 if |w − E′| < 10⁻⁹;
- r = (E′ − w)/y if w < E′; impossible if y is 0;
- r = (E′ − w)/z, a negative number, if w > E′; impossible if z is 0.

A line is allowed for −1 ≤ r ≤ 10. Its cost is

(10 + 100 · |r|³ + p)²

with p the penalty of the hyphen it ends at, else 0. If this line and the line before both end at a hyphen, 3000 is added after squaring.

Go through the possible ends from left to right. For each, take the cheapest way to get there: over all earlier ends that can be reached, in order from the left with the beginning first, the cost up to there plus the cost of the line between. **On a tie the earliest stays**: a later one must be cheaper. Only this one way is remembered for each end, also whether it is a hyphen. The way remembered for the end item is the result.

If the end cannot be reached, search again with r up to 100. If it still cannot, the **whole range** is broken by the rules of *Breaking into lines*, without hyphenation and with F, and only its last line follows `text_align_last`. An indent F of E or more always leads there.

Equal costs do occur with letters of one width, so for the same choice add up in the same order: running sums of widths, stretches and shrinks from the start of the stretch; a line's sum is the difference of two running sums, with the space at which it ends taken off or its hyphen added after that; |r|³ is |r|·|r|·|r|.

### Setting the lines

- Letters stand side by side at their widths. A space becomes natural + r · stretch for r ≥ 0, natural + r · shrink for r < 0. In a row of several spaces the first gets this width and the others are 0 wide at its right edge.
- The spaces at which a line ends are trailing spaces, 0 wide, at the right edge of the last word. Only in a last line that is not stretched do they keep their natural width.
- **The last line of each stretch** (not only of the range) has r = 0, so natural spaces, if `text_align_last` is not `justify`. If it is, r is worked out for that line without the filler, whatever its size, and for the width E, in the first line of the range E − F, whichever sign F has; a line with a single word stays as it is.
- **A stretched line that hangs** (*Hanging punctuation*) gets its r in the same way for its width and h + k, a hyphen at its end taken off first. The search for the breaks knows nothing of hanging.
- **The first line with F < 0**, when it is not the last of its stretch, gets its r in the same way for the width E − F, a hyphen at its end taken off first.
- `jas_letter_spacing_*`, `jas_glyph_scaling_*` and `jas_single_word_justify` have no effect: only spaces give way, and a line of a single word stays at the left.

*Example.* `aa bb cc dd`, W 70, 10 for each letter, plain word spacing, `text_align_last` `right`: the first line is `aa bb`, its space 30 wide from 20 to 50; its r is 20/3.3 = 6.06. The second, `cc dd`, has a space of 10 and begins at 20.

*Example.* `ab cd ef gh ij kl mn op`, W 100. With F 24 the first line is `ab cd ef` from 24 to 100, its spaces 8 wide. With F −24 and a left indent of 10 it is again `ab cd ef`, from −14 to 100, its spaces 27 wide.

## Hyphenation

It is done when `jas_hyphenate` is true and there is room (E above 0). Below, `min_word`, `min_before`, `min_after` and `capitalized` are the attributes `jas_hyphenate_…` of these names (TEXT.md, *Paragraphs*).

**Which words.** Those with at least `min_word` characters; signs that stand on the word, such as a comma or a bracket, count as part of it. A word whose first character is a capital is left whole unless `capitalized` is true. A word with a letter that has No Break is always left whole.

**Where.** There is one list of patterns, for every language:

- `1ti` `2tion` `1men` `2ment` `1ness` `2ness` `3able` `1able`
- at the start of a word: `.un1` `.re1` `.dis1` `.pre1` `.pro1`
- `2` before each of `bl br cl cr dr fl fr gl gr pl pr sc sl sm sn sp st sw tr tw wr`
- `1` before each consonant of `b c d f g h l m n p r s t v` followed by each vowel of `a e i o u`

A pattern is laid on the word, in small letters with a dot before and behind, wherever its letters fit. A number belongs to the place where it stands between the letters. For each place between two letters of the word the greatest number counts; an odd one allows a break, an even one or none does not. A break also needs at least `min_before` characters before it and `min_after` behind it.

*Example.* `reputable`: `.re1` and `1pu` allow a break before the `p`, `1ta` one before the `t`, `3able` one before the `a`, `1le` one before the `l`, and `2bl` forbids one before the `b`. With 2 and 2 the places are `re-pu-t-ab-le`. In `a reputable` with W 80 and 10 for each letter, `reput-` is what fits: `a reput-` and `able`.

**In paragraphs that are not justified**, a word is parted only when it does not fit behind something else on its line: take the break furthest to the right at which the first part and a hyphen, m(`-`) in the text's own font, still fit. The rest begins the next line and is not parted again; if it is wider than the line it is broken between letters. If no break fits, the word goes to the next line whole. A word at the beginning of a line is never hyphenated.

**In justified paragraphs** the search decides.

**The hyphen** is not in the content. It stands behind the last letter of the line, at the position of the first letter of the next one, and counts in the width of its line.

`jas_hyphenate_limit` and `jas_hyphenate_zone` are kept and have no effect; the language has none either.

## Lists

| style | marker | | style | marker for 1, 2, … |
|---|---|---|---|---|
| `bullet-disc` | • U+2022 | | `num-decimal` | `1.` `2.` |
| `bullet-open-circle` | ○ U+25CB | | `num-lower-alpha` | `a.` … `z.` `aa.` `ab.` |
| `bullet-square` | ■ U+25A0 | | `num-upper-alpha` | `A.` … `Z.` `AA.` |
| `bullet-open-square` | □ U+25A1 | | `num-lower-roman` | `i.` `ii.` `iii.` `iv.` |
| `bullet-dash` | – U+2013 | | `num-upper-roman` | `I.` `II.` `III.` `IV.` |
| `bullet-check` | ✓ U+2713 | | any other | empty: nothing is drawn, but the gap stays |

Alphabetic numbers go on like the columns of a spreadsheet: 26 `z.`, 27 `aa.`, 703 `aaa.` Roman numbers above 3999 are the number in brackets: 4000 is `(4000).` The number 0 gives `0.`, and `.` in the alphabetic and Roman styles.

**Counting:** going through the paragraphs in order, a style that begins with `num-` gets one more than the paragraph before if that had the very same style, else 1. Every other paragraph gets 0 and ends the row. So decimal, decimal, disc, decimal is 1, 2, 0, 1. Nothing sets another first number, and there are no levels.

**Which lines get a marker.** Every line that begins a paragraph: the first of a range, and each line after a line end. A line that only wrapped gets none. An empty line between two others has a marker and is counted; the empty line after a line end that is the last character of its range has none and ends the row, unless another list follows at once: then it takes the marker of that next range and is counted there.

The marker stands at x = L from the text's `x`, on the baseline of its line, whatever the alignment and the anchor; the letters begin 12 behind it, however wide the marker is.

## Heights and baselines

Let S be the text's size, k = 0.7 for `super` and `sub`, else 1, and d the move of its `baseline_shift`, down positive: −0.35 S, 0.2 S, or minus the points (TEXT.md). Let t be a line's distance from the top of the first, by the leading and the spaces between. Measured from the text's `y`:

- **baseline** = t + 0.8 · S + d;
- **top of the line** (for a press, and for the highlight of selected letters) = t + 0.8 · S · (1 − k) + d;
- height of the line = the leading.

So the first baseline is always 0.8 S below `y`, whatever the leading. Sizes and shifts of pieces do not move lines.

## The anchor

In point text each line is moved by itself: by 0 for `start`, by −b/2 for `middle`, by −b for `end`, with b the distance from the left edge of its first letter to the right edge of its last. Spaces at the end and letter spacing after the last letter are part of b. A line without letters is not moved. The shift comes on top of indents. Markers are not moved.

## The box of any text

**Area text:** `x`, `y`, `width`, `height`, whatever the letters do.

**Text on a path:** the box of its path (DOCUMENT.md).

**Point text.** Let each line go from the left edge of its first letter to the right edge of its last, after the anchor; a line without letters is the point where its first letter would stand. Then with H and V the scales as factors:

- left = the least left edge, or the x of a list marker if that is less; right = the greatest right edge, or a marker's x. How wide a marker is does not count;
- box x = `x` + left · H; width = (right − left) · H;
- box y = `y` + (0.8 · S · (1 − k) + d) · V; height = (t of the last line + S) · V.

Turning letters, a piece's `baseline_shift`, `jas_script`, vertical scale and size do not change the height.

**A moved text** (TEXT.md, *How a moved text is drawn*): the smallest box around all pieces with letters, each a rectangle from 0 to its width and from −0.8 to 0.2 of the size it is drawn at, taken through its frame. The text's scales do not count.

*Examples*, without a browser, at 10, 20, size 20:

| text | box |
|---|---|
| `abc` and a piece `de` of size 40 | 10, 20, 77, 20 |
| `ab⏎cd` with `line_height` `30pt` | 10, 20, 22, 50 |
| a marker with `jas_left_indent` 15, `abc` | 25, 20, 33, 20 |
| two markers `num-decimal`, indent 5, the second with 7 before; `abc`, `abcde` | 15, 20, 67, 51 |
| `abc⏎d`, `end`, `letter_spacing` `0.1em` | −29, 20, 39, 44 |
| `abc⏎d`, scales 50 and 200 | 10, 20, 16.5, 88 |
| `ab`, then `cd` of size 40 with `dx` 0.5 and `baseline_shift` 5; `middle` | −33, −1, 86, 41 |

## The caret

A caret at position c belongs to one line: the first whose end is after c; if c is exactly a line's end, that line when it is hard or the last, else the next one. So at a wrap the caret stands at the beginning of the lower line, never at the end of the upper, and so it does between two paragraphs without a line end between them.

Its x is: at the start of the line, the left edge of the first letter, or where the first letter would stand; at the end of the line, the right edge of the last letter, trailing spaces included; else the left edge of the letter at c. It reaches from 0.8 above the baseline to 0.2 below, of the size after `super` or `sub`, always that of the text and not of the piece. Both are scaled by the text's scales about `x`, `y`.

### From a point to a position

The point is first taken back through all transforms into the text's own frame, `x`, `y` subtracted and the scales divided out.

1. **The line** is the first whose lower edge (top + leading) lies below the point; under all lines the last, above all the first.
2. Left of the first letter, or on it exactly: the line's start. A line without letters, trailing spaces aside: its start.
3. Then the user-seen letters from the left: the point is before the first letter whose middle lies to the right of it. A letter's middle is halfway from the left edge of its first to the right edge of its last code point.
4. Right of all middles: on a hard line its end; else behind the last letter that is no trailing space. In a word broken between letters or by a hyphen, that is the beginning of the next line.

The result is translated from drawn to stored letters (TEXT.md, *Letters that grow*).

In a **moved text** each user-seen letter is a rectangle in its piece's frame, from −0.8 to 0.2 of the piece's size. The nearest rectangle counts, the later one where the point is inside two, the earlier one for other ties; left of its middle, in its own frame, the caret goes before the letter, else behind it. The caret stands in the frame of the piece that holds the letter at c, at the end in the last piece's, and has that piece's size.

### Up, down, start and end

- **Up:** from the first line to position 0. Else the line above is asked with the x of the caret by rules 2 and 3; right of all middles the result is the **end of the line**, trailing spaces included.
- **Down** in the same way; from the last line to the end of the text.
- The x is that of the caret as it stands now. It is not remembered over several presses.
- Since the end of a wrapped line is the beginning of the next, **Up onto a wrapped line that is shorter leaves the caret at the start of the line it came from.**
- **Home and End** go to the start and the end of the caret's line. End on a wrapped line so lands at the beginning of the next.

Left and Right go by one user-seen letter of the content. All other keys are in TYPING.md.

*Example.* An area text whose lines are `hello␣` and `abcdefgh`: with the caret behind the `h`, Up leads to position 6, before the `a`.

## Text on a path

The path is measured as DOCUMENT.md, *Length and places along a path*, says. Let T be its length; the widths are those of *How wide a letter is*, with the letter spacing kept apart.

1. The text begins at the distance `start_offset` · T, moved back by half of the advance for `middle` and by all of it for `end`. The advance is the sum of all widths and all spacings, the last one too. The beginning may lie before the path or behind its end; `start_offset` is not held to 0–1.
2. Each code point has its **middle** at the distance reached plus half its width; then its width and the spacing after it are added. The spacing is not part of the letter, so it does not move its middle.
3. Its place cx, cy is the point of the path at that distance, and its angle the direction there, clockwise positive. A distance outside the path gives the place and the direction of its end.
4. A letter **overflows** when its middle lies before 0 or beyond T. Such letters are not drawn and cannot be hit. Exactly 0 and T are on the path. There is no wrapping and no second line; a line end is a letter like others.

A letter is drawn with its baseline on the path: its frame is moved to cx, cy and turned by the angle, and it begins half its width before 0. Decoration lies in that frame.

**Details of the path.** A distance that is exactly the border between two pieces belongs to the earlier one, with its direction. On a curve, let D(τ) be its derivative without the constant factor, for `C` (1−τ)²(P₁−P₀) + 2(1−τ)τ(P₂−P₁) + τ²(P₃−P₂), for `Q` (1−τ)(P₁−P₀) + τ(P₂−P₁). At the part s of the small piece from i/20 to (i+1)/20 the direction is that of (1−s) · D(i/20) + s · D((i+1)/20); if this is 0, that of the small piece itself. On a path of length 0 no letter has a place, and there is no caret.

**The caret on a path.** Before letter c it stands at the letter's cx, cy moved back by half its width in the letter's direction (cos angle, sin angle), so on the tangent and not on the curve itself. Behind the last letter it is moved forward by half the width and the spacing. A text without letters has it at the beginning of step 1. It reaches from 0.8 of the text's size above the path to 0.2 below.

**From a point to a position.** For every user-seen letter that has a part on the path, take the two carets: before its first code point, and behind its last with the spacing. The nearest of all to the point wins, the earliest on a tie. Without letters it is 0.

*Example.* The path M 0,0 L 100,0, content `abc`, offset 0.5, 10 for each letter, spacing 2: the middles lie at 55, 67 and 79, the caret at 50, 0. With offset 0.9 they lie at 95, 107 and 119; the last two overflow.
