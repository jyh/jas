# The expression language, and what an expression sees

Every condition, binding, value and parameter in the YAML that is not a plain literal is a text in the small language of this page. The page gives the whole language, how it is woven into labels and other texts, and then the names an expression can read at each place where one stands. What is done with the value is on other pages: see EFFECTS.md for effects, WIDGET_EVENTS.md for bindings, DIALOGS.md for the fields of a dialog, TOOLS.md for what only a tool sees.

An expression never fails aloud. Whatever is wrong with it, a value comes out, and nearly always that value is null.

## The nine kinds of value

| Kind | Written | True when | As text |
|---|---|---|---|
| null | `null` | never | the empty text |
| bool | `true`, `false` | it is true | `true`, `false` |
| number | `12`, `0.5` | it is not 0 | see below |
| string | `"a"`, `'a'` | it is not empty | itself |
| colour | `#f80`, `#ff8000` | always (black too) | `#ff8000`: `#` and six small hex digits |
| list | `[1, "a"]` | it is not empty | always `[list]` |
| path | `path(0, 2)` | it is not empty | `0.2`; the empty path gives the empty text |
| object | cannot be written | always, even with no members | its JSON |
| function | `fun x -> x + 1` | always | `[closure]` |

A number is a 64-bit float. As text it is the shortest run of digits that reads back as the same number, with no exponent ever and no `.0`: `2.50` gives `2.5`, `1/3` gives `0.3333333333333333`, ten to the 21st gives a 1 and 21 zeros.

**Values that come in from outside**, from the state, a parameter or a library, are JSON, and are read so:

- A string that is `#` and exactly three or six hex digits is a colour, whatever it was meant for: `"#ABC"` in the state is the colour `#aabbcc`. A string literal inside an expression is not: `"#aabbcc"` stays a string, until it is put into a list. A member taken out of any list, by an item or as the parameter of a function in `map`, `filter`, `any`, `all`, `fold`, is read as if it came from outside, so `["#aabbcc"][0]` is a colour, `mem("#aabbcc", ["#aabbcc"])` is false and `mem(#aabbcc, ["#aabbcc"])` true. A colour that goes out is stored as its text again.
- An object whose only member is `__path__`, a list of whole numbers from 0 up, is a path. Any other object is an **object**. An object counts as a string wherever a kind is asked for, and that string is its JSON with no spaces and the members in the order of their code points, `{"a":1,"b":2}`. Its members can still be read. Put into a list, by `[ ]` or as a result of `map`, it lies there as this string; `filter` and `reverse` leave it an object.

## Tokens

Space, tab and line ends only separate.

- **Colour.** `#` and then every hex digit that follows. Three digits are doubled, six are taken, large letters become small. Any other count spoils the expression.
- **String.** From `"` or `'` to the next one of the same kind. A backslash is dropped and the character after it is taken as it is, so `\"` is a quote and `\n` is the letter n: there is no way to write a line end. A string that is never closed runs to the end of the expression and is accepted.
- **Number.** Digits, then perhaps a point with any digits after it. `1.` is 1. There is no `.5`, no exponent and no sign: a minus is an operator.
- **Name.** An ASCII letter or `_`, then letters, digits and `_`. The words `true false null not and or in fun let if then else` are kept.
- **Signs.** `== != <= >= < > + - * / . , ; ( ) [ ] <- ->`. Other spellings: `&&` is `and`, `||` is `or`, `!` is `not`. `x<-1` is an assignment, and even `x < -1` with its space is always false (see below): write `x < (-1)`.

Any other character spoils the expression. There is no `? :`, no `%` and no single `=`.

## Grammar

From the loosest to the tightest:

| Level | Form | Notes |
|---|---|---|
| sequence | `a; b` | both are worked out, the value is that of `b`; groups to the left |
| let | `let x = a in b` | `a` is a sequence, `b` is not: `let x = 1 in x; x` is `(let x = 1 in x); x` |
| assignment | `x <- a` | groups to the right; the left side is one bare name |
| if | `if a then b else c` | all three are sequences, so `else` takes everything up to the end, `;` too; there is no `if` without `else` |
| or | `a or b` | |
| and | `a and b` | |
| prefix | `not a`, `-a` | **looser than comparison and arithmetic** |
| comparison | `a == b`, `!= < > <= >=` | one only, `1 < 2 < 3` is null |
| sum | `a + b`, `a - b` | to the left |
| product | `a * b`, `a / b` | to the left |
| after a value | `.name`, `.3`, `[a]`, `(a, b)` | any number in a row |
| atom | literal, name, `(a)`, `[a, b]`, `fun` | inside the brackets, a sequence |

`let` and `if` stand only where a sequence may begin: at the start, after `;`, `in`, `then`, `else`, `=`, `->`, a comma or an opening bracket. An `if` may also follow `<-`. After any other operator they need brackets: `1 + if a then 1 else 2` is null, `1 + (if a then 1 else 2)` is well.

**The minus sign is the trap.** At the start of a value it takes the whole comparison that follows, up to the next `and` or `or`; after another arithmetic or comparison operator it is never a sign:

| Expression | Value | Because |
|---|---|---|
| `-1 + 2` | −3 | it is −(1 + 2) |
| `-1 < 2` | null | it is minus a bool |
| `not 1 == 2` | true | it is not (1 == 2) |
| `2 * -3` | null | it is (2 · nothing) − 3, by the next rule |
| `x == -1` | true exactly when `x` is null | it is x == (nothing − 1) |
| `x == (-1)`, `2 * (-3)` | as expected | brackets around the minus |

**Where a value is expected and the next token cannot begin one, null is read there and no token is used up.** So `1 +` is `1 + null`, which is the string `1`; `()` is null; `[1,]` is a list of 1 and null; `f(1,)` has two arguments. A dot with no name and no number after it is dropped and ends the value there: `a.` is `a`, `12..` is 12, and `a..b` is null, since tokens are left over.

**When the whole expression is null.** If tokens are left over at the end, if a bracket, `then`, `else`, `in`, `=` or a lambda's `->` is missing, if the left side of `<-` is not one bare name, or if a character has no meaning (`a & b`, `{}`), then the value is null and nothing in the expression is carried out. An empty expression is null.

A function is `fun x -> body`, `fun (x, y) -> body` or `fun () -> body`, which may also be written `fun -> body`. Its body is a whole sequence, so `fun x -> x; 1` is one function.

After a dot the kept words may stand as member names, all but `let` and `fun`: `a.if` reads the member `if`. A number after a dot swallows a point that follows it: `rows.0.name` is null, always, and `rows.0.1` is just `rows.0`. Write `rows[0].name`.

## Operators

**`+`.** Two numbers are added. Any other pair is joined as text, and the result is a string: `1 + "a"` is `1a`, `true + 1` is `true1`, `null + null` is the empty string, `null + 1` is the string `1`, `#fff + 1` is `#ffffff1`, `[1] + "x"` is `[list]x`, `"3" + 2` is `32`. A string that comes out of `+` is not a colour even if it looks like one.

**`-`, `*`, `/`.** For two numbers; for any other pair null. Dividing by 0 gives null. The prefix `-` of anything but a number is null. Nothing is rounded: `0.1 + 0.2` is 0.30000000000000004.

**`==`.** Two values of different kinds are never equal: `1 == "1"`, `null == false`, `"true" == true` and `"#aabbcc" == #aabbcc` are all false. Null equals null. Colours are equal when their six digits are. Lists are equal when they have the same length and equal members in the same places, but a member that is a whole number and came from outside is not equal to the same number written in an expression: with `l` = `[1, 2]` from the state, `l == [1, 2]` is false and `l == l` is true. Compare such members one by one, or with `mem`. Paths compare by their numbers; a path never equals a list. A function equals nothing, not even itself. `!=` is always the contrary of `==`.

**`<`, `>`, `<=`, `>=`.** For two numbers. Anything else gives false, two strings too.

**`and`, `or`.** They give one of the two values, not a bool. `a and b` is `a` if `a` is not true, else `b`; `a or b` is `a` if `a` is true, else `b`. The right side is worked out only when it is needed. `"" or 5` is 5; `0 and x` is 0. **`not`** always gives a bool.

**`if`** works out only the branch it takes.

## Names, members and items

**A bare name** is looked for first among the names bound by `let` and by functions, the innermost first, and then in the scope of the place (see below). A name that is nowhere is null. The name of a built-in function by itself is null: it can only be called, and to hand it on you wrap it, `map(l, fun x -> abs(x))`.

**A dotted name** `a.b.c` whose start is a name is walked member by member:

- in an object, the member of that name (a member that is not there is null, and so is everything after it);
- in a list, `.length`, or a number: `l.0`;
- in a string, `.length`: the number of bytes in UTF-8, so `"é"` has 2. (Besides, a string that is the JSON of an object can be read like that object, and one that is the JSON of a list by a dotted number: with `state.s` = `"[1,2]"`, `state.s.1` is 2, and `state.s[1]` is null.) A colour that came from outside has the length of the text as it was stored;
- in a path that lies in the scope: only `.__path__`, the list of its numbers. `p.depth` is null when `p` is a name of the scope. The same holds for a name that `let` bound to a path. The four members below need a path that was worked out: by a function, by an item `list[0]`, or as the parameter of a function. So write `as_path(p).depth`.

One trap: if the scope of the place, or a `let` around the function, has a name equal to a **function's parameter**, the bare name `q` is the parameter, but `q.x` reads the outer one: `let r = rows[0] in (fun r -> r.a)(rows[1])` gives the `a` of the first row. With `let` the new value always wins. So never call a parameter `state`, `panel`, `param` or `data`.

**A member of a worked-out value**, `f(x).name` or `rows[1].name`: the same, but `.length` of an object is the length of its JSON, `rows[1].length`; and for a path

| Member | Value of `path(0, 2, 1)` |
|---|---|
| `.depth` | 3 |
| `.parent` | the path 0.2; of the empty path, null |
| `.id` | the string `0.2.1` |
| `.indices` | the list of the three numbers |

A colour written or computed in the expression has no members.

**An item** `a[b]`: `b` is turned into text. For an object that is the name of the member, for a list it must be a whole number from 0 up: `l["1"]` and `l[1]` are the same, `l[(-1)]`, `l[1.5]` and `l["length"]` are null. Strings have none, but for the JSON of an object; paths have none. An index past the end gives null.

## `let`, functions and assignment

`let` binds a name for its body and hides an outer one. A function sees the names that were bound where it was written, not those where it is called: `let x = 1 in let f = fun y -> x + y in let x = 10 in f(1)` is 2. A function does not see its own name, so there is no recursion. A function cannot lie in a list: `[f]` holds null.

Calling a function with the wrong number of arguments, calling something that is no function, and calling a name that does not exist all give null. A name that `let` binds to a function hides the built-in function of that name; bound to anything else it does not: `let abs = 5 in abs(-1)` is 1.

`x <- a` has the value of `a`. It writes only inside the `set` of a dialog's field, where `x` is another field of the dialog (see DIALOGS.md). Anywhere else nothing is written, and reading `x` afterwards gives the old value.

## Built-in functions

These are all of them. A wrong number of arguments gives null; but `trim` and `lower` then give the empty string, `keys` the empty list and `mem` false, the functions that read a part of a colour 0, `hex` the empty string, and those that need a tool the value in the last table. There is no `round`, `ceil`, `len` or `str`: for the nearest whole number write `floor(x + 0.5)`.

### Colours

Where a colour is wanted, a colour or a string is taken. From a string all leading `#` are dropped; if three or six hex digits are not what is left, the colour is black. A number, null or anything else is black too.

| Function | Result |
|---|---|
| `rgb_r(c)`, `rgb_g(c)`, `rgb_b(c)` | the channel, 0 to 255 |
| `hsb_h(c)`, `hsb_s(c)`, `hsb_b(c)` | hue 0 to 359, saturation and brightness 0 to 100, whole numbers |
| `cmyk_c(c)`, `cmyk_m`, `cmyk_y`, `cmyk_k` | 0 to 100, whole numbers |
| `hex(c)` | a string: six small digits without `#` |
| `rgb(r, g, b)` | each part is cut to a whole number toward 0 and held between 0 and 255; what is no number is 0 |
| `hsb(h, s, b)`, `cmyk(c, m, y, k)` | each part is held in its range first (hue 0 to 360) and not rounded; what is no number is 0 |
| `grayscale(k)` | a gray: 0 is white, 100 is black |
| `invert(c)` | each channel is 255 minus itself |
| `complement(c)` | each channel is the largest plus the smallest of the three, minus itself |
| `typed_hex(t, web)` | what a person typed as a hex value: spaces around it and one `#` are dropped, then there must be exactly six hex digits, else null. If `web` is true, each channel goes to the nearest multiple of 51 |

The sums, with r, g, b from 0 to 1 and every last step rounded to the nearest, a half away from zero:

- **To hue, saturation, brightness.** M and m are the largest and smallest channel and d = M − m. Brightness is 100·M. Saturation is 100·d/M, or 0 for black. Hue is 0 for d = 0, else 60 times: (g − b)/d if M is r (plus 6 if negative), (b − r)/d + 2 if M is g, (r − g)/d + 4 if M is b; when two are largest, r goes before g before b. A hue that rounds to 360 is 0.
- **From them.** v = b/100, C = v·s/100, X = C·(1 − |(h/60 mod 2) − 1|); the six sixths of the circle give (C, X, 0), (X, C, 0), (0, C, X), (0, X, C), (X, 0, C), (C, 0, X); v − C is added to each, times 255. A hue of 360 is that of 0.
- **To cyan, magenta, yellow, black.** k = 1 − M. For black: 0, 0, 0, 100. Else c = (1 − r − k)/(1 − k), and so for m and y, times 100.
- **From them.** r = 255·(1 − c)(1 − k), and so on. `grayscale(k)` is `cmyk(0, 0, 0, k)`.

Going there and back is not exact, because the parts are whole numbers: `#336699` has hue 210, saturation 67, brightness 60, and `hsb(210, 67, 60)` is `#326699`; it has 67, 33, 0, 40 as inks, and `cmyk(67, 33, 0, 40)` is `#326799`.

### Numbers

An argument that is not a number makes the result null.

| Function | Result |
|---|---|
| `min(a, …)`, `max(a, …)` | of one or more; with none, null |
| `abs(x)`, `floor(x)` | `floor` goes down: −1.5 gives −2 |
| `sqrt(x)` | null below 0 |
| `mod(a, b)` | a − b·floor(a/b), so it has the sign of `b`: `mod(-7, 3)` is 2; null for b = 0 |
| `hypot(x, y)` | the length of (x, y) |
| `hold_45_x(dx, dy)`, `hold_45_y(dx, dy)` | the two parts of the way (dx, dy) held to steps of 45° (TOOLS.md, *Shift and Alt in a drag*) |
| `sin(a)`, `cos(a)`, `tan(a)` | the angle in degrees |
| `atan2(y, x)` | in degrees, from −180 to 180; `atan2(0, 0)` is 0 |
| `pow(a, b)` | null when the result is no finite number |
| `range(from, to)`, `range(from, to, step)` | a list from `from`, adding `step` (1 if not given) each time, up to but without `to`; a step in the wrong direction gives the empty list, a step of 0 or more than 1,000,000 members null |

### Strings

`trim(t)` drops white space at both ends. `lower(t)` makes A to Z small and leaves every other letter. Both take a string or a colour; from anything else comes the empty string. A result that looks like a colour is one: `trim(" #abc ")` is a colour.

### Lists

| Function | Result |
|---|---|
| `any(l, f)`, `all(l, f)` | whether `f` gives something true for one member, for all; for the empty list false and true |
| `map(l, f)`, `filter(l, f)` | the list of results; the members for which `f` gives something true |
| `fold(l, start, f)` | `f(so_far, member)` over the members in order |
| `reverse(l)` | the list turned round |
| `mem(x, l)` | whether a member equals `x`, by `==` on each; false if `l` is no list |
| `keys(o)` | the names of an object's members in the order of code points; for anything else the empty list |

In all but the last two, something that is no list gives null; so does an `f` that is no function. An `f` with the wrong number of parameters gives null for each member.

### Paths and elements

| Function | Result |
|---|---|
| `path(a, b, …)` | the path of these numbers, cut toward 0; null if one is negative or no number. `path()` is the empty path |
| `as_path(v)` | a path as it is, a list of whole numbers from 0 up as a path, else null |
| `path_child(p, i)` | `p` with `i`, cut toward 0, after it; null if `p` is no path (a list is not taken) or `i` is negative or no number |
| `path_from_id(t)` | the path of a text such as `0.2.1`; the empty text gives the empty path, anything else null |
| `element_at(p)` | the element there, as an entry of `active_document.top_level_layers` (below), or null. A list is not taken: use `as_path` |
| `anchor_offset_x(name, size)`, `anchor_offset_y(name, size)` | how far the reference point `name` (`top_left`, `top_center`, … `bottom_right`) lies from the left or the top of a box of this size: 0, half of `size` or `size`. An unknown name gives 0; a `name` that is no string or a `size` that is no number gives null |

**For the rows of the Layers panel**, whose rows are those of `active_document.element_tree` (see LAYERS.md). A path in the rows, and in a list that comes from outside, may be a path or a plain list of numbers. In a list written in the expression only a path is taken by the first two: `tree_rows_at(rows, [path(0)])`, not `[[0]]`. Without a list of rows the first gives null.

| Function | Result |
|---|---|
| `tree_visible_rows(rows, collapsed, selection, renaming)` | the rows that do not lie under a collapsed row, each with `collapsed` (only a row with `is_container` can be), `panel_selected` and `renaming` added as bools |
| `tree_rows_at(rows, paths)` | the rows at these paths, in the order of the paths; paths with no row are left out |
| `tree_row_range(rows, from, to)` | the paths of the rows from one to the other, both included, in the order of the rows whichever comes first; the empty list if either is not there |
| `tree_row_range(rows, from, to, all_rows)` | the same, and under each collapsed row in the range also everything that `all_rows` has below it |
| `tree_reveal(collapsed, selection)` | the list of collapsed paths without those that lie above a selected path |

**For a gradient's stops** (see PANELS.md): `gradient_reversed(stops)` turns the order round, puts each stop at 100 minus its location, and gives each space between two stops 100 minus its midpoint; the last stop's midpoint is 50. `gradient_distributed(stops)` spreads the stops evenly from 0 to 100 in their order and sets every midpoint to 50. `gradient_midpoints_reset(stops)` sets every midpoint to 50. All three want at least two stops, else null.

**Brushes:** `brush_type_of("library/slug")` is the `type` of that brush, or null. It works only in the body of a dialog.

**Only while a tool runs** (see TOOLS.md). Elsewhere they give the value in the last column.

| Function | Elsewhere |
|---|---|
| `hit_test(x, y)`, `hit_test(x, y, root)`, `hit_test_deep(x, y)`, `hit_test_deep(x, y, include_locked)` | null |
| `is_group(p)`, `selection_contains(p)`, `anchor_buffer_close_hit(name, x, y, r)`, `anchor_buffer_hit(name, x, y, r)` | false |
| `selection_empty()` | true |
| `buffer_length(name)`, `anchor_buffer_length(name)` | 0 |

## Expressions inside texts

In a label, a content or an id, `{{ expression }}` is replaced by the value as text. The spaces around the expression do not count, there may be several, and null leaves nothing. The first `}}` ends the expression, even inside a string literal. A `{{` that is never closed stays as it is, with all that follows it. What comes out is always text, even when the text is nothing but one `{{ }}`.

Whether a string of the YAML is an expression or a text with expressions in it depends on the key. A `bind`, a `condition`, an `enabled_when`, a `visible_when`, a value of an effect, a parameter of an action, a dialog's `init`, `get` and `set` are expressions, without braces. `label`, `content`, `summary`, a style value and an `id` are texts. A value of an effect that is not a string in the YAML (a number, `true`, a list) is taken as it is.

## Repeated widgets

`foreach: {source, as}` with `do` draws `do` once for each member of the list `source`; no list, no rows. The member is seen under the name in `as`, or as `item` when there is none. If the member is an object, it has one more member, `_index`, counted from 0. A member that is a number or a string cannot be read by name in a row; make a list of objects. Several `foreach` may be nested, and each inner one sees the outer names.

An id in a row, such as `swatch_{{item._index}}`, is filled in from the row's own names only.

For the effect `foreach`, which is different, see EFFECTS.md, *Binding, choosing, repeating*.

## What an expression sees

| Place | Names |
|---|---|
| the effects of an action, as they were when it started (EFFECTS.md) | `state`, `panel`, `param` (only if there are any), `active_document`, `preferences`, `data`; `dialog` when a dialog is open |
| the body of a panel | `state` (a few keys), `panel`, `active_document`, `theme`, `icons` (empty), `data`, the five mask names, and the names of the rows |
| the effects of a widget | the same with all of `state`; and `event.value`, what was given over |
| the menu of a panel | `state`, `panel`, `active_document`, `preferences`, `data`, `host`, the five mask names |
| the menu bar | `state.tab_count`, `active_document` (seven fields, below), `workspace.has_saved_layout`, `panels`, `panes` |
| the parameters given to a dialog | those of the action or widget that opens it |
| `init` of a dialog | `state`, `panel`, `param`, `active_document`, `workspace`, `data` |
| the body of a dialog | those, `dialog`, `theme`, `icons`, `brush_libraries` |
| `get` and `set` of a dialog's field | the fields of the dialog by bare name, and the names of `init` |
| a tool | `tool`, `event`, `state`, `panel`, `active_document`, `preferences`: see TOOLS.md |

What is not named for a place is null there.

**`state`** is the global state (EFFECTS.md, *The four stores*). `state.fill_color` and `state.stroke_color` follow the selection: if every selected leaf (those inside a selected group too) has the same colour it is that colour, null for no paint; if they differ, the plain value of `state.yaml`; with nothing selected, the paint the next new element gets. In the body of a panel `state` has only `fill_color`, `stroke_color` and `fill_on_top`, in the Stroke panel only `stroke_width`, `stroke_color`, `stroke_dashed`, `stroke_link_arrowhead_scale` and `stroke_profile_flipped`; a panel that shows more keeps it in its own state.

**`panel`** is the state of the panel in question: the one whose body or menu it is, or for an action the one it was pressed in. In an action the keys `layers_panel_selection`, `collapsed_paths`, `renaming_element`, `isolation_stack`, `solo_path` and `solo_saved` (Layers), `selected_symbol` (Symbols) and `selected_concept` (Concepts) are there whichever panel it came from, and if it came from none, only they. So `toggle_dashed_line`, which reads `panel.dashed`, turns the dashes on and never off when it is called from no panel. In a dialog `panel` has `reference_point` and `artboards_panel_selection`, both of the Artboards panel, and nothing else.

**`host`** says what the system or the browser lends: `host.picks_screen_color`, a picker for the colour of any place on the screen (PANELS.md, *The Color panel*).

**`param`** holds the parameters of the action, the dialog or the template. **`dialog`** holds the fields of the open dialog, those with a `get` worked out afresh, **`tool`** the state of the tools, `tool.pen.mode`.

**`preferences`** is `preferences.yaml` with what the person has changed (EFFECTS.md, *Preferences*). **`data`** has `swatch_libraries`, `brush_libraries`, `gradient_libraries`, each an object from the library's id to the library, and in the body of a panel `concepts`, the list of concepts.

**`theme.colors`** has the colours of `theme.yaml` with those of the chosen appearance laid over them. In styles also `theme.sizes` and the other parts of the theme stand (see WORKSPACE.md).

**The mask names** are `selection_has_mask` (something is selected and every selected element has a mask), `selection_mask_clip`, `selection_mask_invert`, `selection_mask_linked` (of the first selected element's mask; without a mask false, false and true) and `editing_target_is_mask`. They stand bare, without a namespace.

**`panels.<name>`** in the menu bar is whether that panel is in the dock and to be seen, by the short name (`panels.magic_wand`); **`panes.toolbar`** and **`panes.dock`** whether that pane is shown. **`workspace`** in a dialog has `has_saved_layout`, `active_layout_name` and `saved_layouts`, the list of names.

`features.yaml` declares things but no expression can read them.

## `active_document`

The names and kinds are in `runtime_contexts.yaml`. This is how they are worked out where that file leaves it open or says it differently. "Row selection" is the selection of rows in the Layers panel, not the selection on the canvas; in this table it means only those of its rows that a search or a type filter leaves showing (LAYERS.md, *Search*).

| Field | Value |
|---|---|
| `can_undo`, `can_redo`, `active_layer_locked` | **only in the menu bar**, together with `has_selection`, `selection_count`, `is_modified` and `has_filename`. Elsewhere null, so an action must not test them |
| `has_selection`, `selection_count` | the selected paths: a selected group counts as one, a partly selected path as one |
| `element_selection` | the selected paths, as **paths**, not ids |
| `selection_has_compound_shape` | whether one of the selected elements is itself a compound shape |
| `selection_holds_compound_shape` | whether Release or Expand Compound Shape would find one: selected, or in a selected group, and not locked |
| `selection_has_brushed_stroke`, `selection_is_single_brushed_stroke` | whether a selected path has a brush (what lies in a selected group does not count); whether exactly one element is selected and has one |
| `selection_drawn_by_brushes` | whether something selected has a stroke and each such stroke is drawn by its brush: the leaf, at any depth of a group, is a path whose brush is found and has what it needs (STROKES.md, *Brushes*). An element without a stroke does not count |
| `selection_brush_library`, `selection_brush_slug` | the brush of that single one, split at the first `/`; null otherwise |
| `selection_orphan_count` | how many instances would lose their master if the selection were deleted (see LIVE.md) |
| `top_level_layers` | for each layer from the undermost up: `kind` (`Layer`), `name`, `common` with `visibility`, `locked`, `opacity`, `path`, `color` (null for none), `print`, and `children`. A child has `kind` (its type label), `name`, `common` with `visibility` and `locked`, and its own `children`; a child that is a layer has `color` and `print` too |
| `top_level_layer_paths` | their paths |
| `next_layer_name` | `Layer N`, N the smallest number from 1 whose name no layer has |
| `new_layer_insert_index` | one more than the **greatest** top-level index in the row selection; with no layer selected there, the number of layers |
| `layers_panel_selection_showing` | the rows of `panel.layers_panel_selection` that are showing, as paths, in the same order. The commands of the panel act on these |
| `layers_panel_selection_in_order` | the same rows in document order: a container before what it holds, a lower element before a higher one. A command that changes the tree row by row walks this backwards |
| `layers_panel_selection_outermost` | the same in document order, without the rows that stand in another of them. Duplicate acts on these |
| `layers_panel_selection_count`, `layers_panel_selection_orphan_count` | of the row selection |
| `hidden_layers` | the layers whose own visibility is `invisible`, as paths, in document order, without those that stand in another of them. Delete Hidden Layers deletes these |
| `hidden_layers_orphan_count` | how many instances would lose their master with them |
| `layers_panel_selection_is_container` | exactly one row, and it is a group or a layer |
| `layers_panel_selection_has_group` | one of the rows is a group |
| `layers_panel_selection_groupable` | one row or more, none of them a top-level layer, all with the same parent |
| `any_layer_visible`, `any_layer_preview`, `any_layer_unlocked` | over the top-level layers, and groups that stand among them, which `top_level_layers` leaves out: one is not `invisible`, one is `preview`, one is not locked |
| `element_tree` | every element, one row each, topmost first and each container before what it holds. A row has `path` (a plain **list** of numbers), `depth`, `id`, `name` (empty for none), `type`, `type_label`, `name_or_type`, `visibility`, `locked`, `is_container`, `element_selected` (it or a container of it is selected) and `ancestor_layer_color` (the colour of the nearest layer, for a layer its own; empty if that has none) |
| `symbols` | the masters in the order of the document: `id`, `name` (or `Symbol N`, N its place from 1), `usage_count` |
| `redefinable_symbols` | the ids of the masters that Redefine Symbol can give the selected element to (PANELS.md, *The Symbols panel*), in the order of the document; empty unless exactly one element that is no layer is selected whole |
| `selected_instances` | how many wholly selected elements are references that show something |
| `selection_has_stroke_to_outline` | whether Outline Stroke has something to do: a stroke is drawn on something selected, at any depth and through instances too, that is no text and not locked |
| `symbol_usage` | from a master's id to the number of its instances; an object without members if there are none |
| `selected_concept` | when exactly one concept instance is selected: `concept_id`, `name`, `params` (`name`, `value`, and `min`, `max` where declared), `operations` (`id`, `label`, `description`), `violations` (`id`, `message`); else null |
| `artboards` | in their order: `id`, `name`, `number` from 1, `x`, `y`, `width`, `height`, `fill`, the three marks, `video_ruler_pixel_aspect_ratio` |
| `current_artboard` | the first artboard of the list that is selected in the Artboards panel, else the first of all. It has only `id`, `name`, `x`, `y`, `width`, `height`, and no members when there is no artboard |
| `current_artboard_id`, `artboards_count` | its id; how many there are |
| `artboards_panel_selection_ids`, `artboards_panel_anchor` | the selection of the Artboards panel and its anchor |
| `next_artboard_name`, `deletable_empty_artboard_ids` | see ARTBOARDS_PRINT.md |
| `recent_colors` | the newest first, at most ten; not saved with the document |
| `is_modified`, `any_modified` | whether this document, whether any open one differs from its saved state |
| `has_filename`, `filename` | whether it was ever saved or opened under a name; the name, `Untitled-1` and so on for a document that has none |
| `zoom_level`, `view_offset_x`, `view_offset_y` | the view (see CANVAS.md) |
| `isolation_root`, `drawing_refused`, `layer_refuses_drawing` | **only in a tool** (TOOLS.md). `layer_refuses_drawing` says that the target layer is locked or hidden; `drawing_refused` the same, but false while a mask is edited, since the drawing then goes into the mask |
| `document_setup`, `print_preferences`, `artboard_options`, `paragraph_wrappers` | what the document holds: see ARTBOARDS_PRINT.md and TEXT_PANELS.md |

The `type_label` is one of Line, Rectangle, Circle (also an ellipse with equal radii), Ellipse, Polyline, Polygon, Path, Text, Text Path, Group, Layer, Compound Shape, Reference, Recorded, Generated, Transformed.

With no document open the lists are empty, the counts 0 and the yes-or-no fields false; `next_layer_name` is `Layer 1`, `next_artboard_name` `Artboard 1` and `zoom_level` 1.
