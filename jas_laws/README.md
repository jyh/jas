# The laws of jas

A program that makes random drawings, edits them at random, and holds each one against sentences that must always be true: a drawing saved and opened again is the same drawing, one deed is one undo step, what is locked is not changed by a tool. When a sentence is broken, it makes the drawing smaller until nothing more can be left out, and writes down how to see it again.

The tests elsewhere in this repository say what comes out of one given drawing. This one needs no expected result, so it can try drawings that nobody thought of.

It works on the Rust core and on the web app's menus, panels and tools, without a window. It knows nothing of the Mac app.

## Running it

In this folder:

| Command | What it does |
|---|---|
| `cargo run -- change` | What runs with every change: the fixed cases, then 3,000 drawings that are always the same. A few seconds after the build |
| `cargo run -- night --minutes 30` | As many new drawings as fit into the time. `--seed N` begins at a seed of your choice |
| `cargo run -- seed 2909` | Makes the drawing of one seed again and says what breaks |
| `cargo run -- case FILE` | Asks the laws of one case |
| `cargo run -- show FILE` | Prints the drawing of a case before and after each step |
| `cargo run -- small FILE` | Makes a case smaller, in its file |
| `cargo run -- fields` | Which fields of a drawing a comparison does not see |

`cargo test` tries the small parts of the program itself: the reader of the list, the shrinker, the report.

`--count N`, `--threads N` and `--out FOLDER` go with the first two; `--deeds` prints how often each operation, action and tool was done, and how often it changed something. The exit code is 0 when nothing new is broken.

**Seeing a finding again.** A red run names the seed: `cargo run -- seed N` gives the same drawing and the same steps on every machine, as long as the maker (`src/make_*.rs`) has not changed. The case file has the whole drawing and all steps in it and does not depend on the maker. A run writes one for each kind of break into `found/`, with an SVG of the drawing before the steps, and `found/REPORT.md` with a text for each that can go into an issue.

**When the run with your change is red,** it says one of three things.

- *NEW:* a law is broken in a way that the list of known breaks does not have. Look at the case in the app. Most often your change did it. If the pages in `specification/` say that jas is right, the law is wrong: mend the law.
- *… is broken again:* a bug that was mended once is back.
- *… no longer breaks the law:* you have mended a known bug. Take its line out of `KNOWN.tsv`, move its case to `cases/mended/`, and take the bug out of `specification/BUGS.md`.

Changing the maker changes all drawings behind the fixed seed, and so can bring up a bug that has nothing to do with the change. Then it goes into the list like any other.

## The list of known breaks

`KNOWN.tsv` is the only place where a break is excused. Each line has five fields, parted by tabs: the bug's number in `specification/BUGS.md` (or the date of the ruling, or the row of the table *Where these pages do not agree*), the law, words that the break must contain, a circumstance that must hold in the drawing (`-` for none), and a case in `cases/known/`.

Every run asks each case first, and is red when one no longer breaks. So a line can not outlive its bug. The circumstance (`CIRCUMSTANCES` in `src/found.rs`) keeps a line from covering more than its bug: "the selected thing is changed" is excused only when something locked was selected.

Two of the known bugs stop the program: boolean operations that do not end. A hunt that met them again and again would find nothing else, so `Run::step` passes such steps over (`ENDLESS_BOOLEANS` in `src/found.rs`). Only their own cases do them, with `"waits": true`. When one is mended, its line there goes too.

## The laws

`src/laws/mod.rs` has the list. Each says in its file what it allows and which page says so.

| Law | The sentence |
|---|---|
| save, save twice | A drawing saved and opened again is the same drawing; saving that one writes the same file |
| reload | Leaving the page and coming back gives the same drawing, the selection too |
| undo, redo, all the way | One deed is one step. Undo gives back exactly what was there, Redo what was taken, and the whole way back and forth works too |
| others | An edit leaves alone what it does not speak of |
| locked | What is locked is not selected on the canvas and not changed by a tool |
| keys | Shift holds a line and a move to steps of 45°. Alt draws a shape from its middle, or leaves the originals as they are and makes copies |
| place | What only gets another place in the tree stays where it is on the page |
| there and back | A deed and its opposite give the drawing back |
| box | The box pulls and turns what is selected and nothing else, keeps the shape as it was drawn with its stroke and its round corners, and pulled back gives it again; its turn is that of the Rotate tool |
| one step | The same operations give the same drawing, whether each is a step or all are one |
| nothing | What is refused changes nothing |
| order | No id stands twice; the selection and the active layer exist; nothing is selected together with what it stands in |
| ways | The menu's action does what the operation does |
| boolean | A boolean operation keeps the area it should, its curves, its anchors, the order and the colours |
| no crash | Nothing stops the program: no panic, no full stack, no drawing that takes more than 15 seconds |

**Adding one.**

1. Find the sentence in `specification/`. A law that no page says is an opinion.
2. Write a function in a file in `src/laws/` that is given the drawing before and after, or only one drawing. It says `found.asked("name")` when it really asks, and `found.add("name", what, detail)` when the law is broken. In `what` stand words that are the same for the same fault in every drawing: the operation, the kind of element, the field; no numbers and no paths. These go into `detail`.
3. Put the name and the sentence into `LAWS`, and call it: from `src/run.rs` after a step, or from `ask_at_the_end` in `src/case.rs`.
4. Run `night --minutes 1`. Expect most of what it finds to be the law's fault, and read the page again before you change the law. If the counts say that it was hardly ever asked, teach the maker to draw what it needs.
5. Put a fault into jas that the law should find, and see that it does. A law that was never seen to fail says nothing.

## How it is built

`make_drawing.rs`, `make_shapes.rs` and `make_steps.rs` make the drawing and the steps from the seed. `case.rs` joins them to a case, which is plain JSON. `run.rs` does the steps, in the core or in the app (`jas_dioxus/src/app_driver.rs`), and asks the laws. `compare.rs` tells two drawings apart field by field. `saved_form.rs` works out what a file must give back where the pages say that saving changes something. `on_page.rs` and `colours.rs` work out, without jas's own painting, where things are seen and in what colour. `shrink.rs` makes cases smaller. `hunt.rs` spreads the seeds over threads, in a child process, because an endless drawing or a full stack takes its process with it.

## What it can not see

- **What a drawing looks like.** No pixel is compared. A wrong painting of a right document is not found; a wrong colour only after a boolean operation.
- **The Mac app,** the clicks on panels and dialogs themselves, dialogs that ask back, the keyboard, typing text on the canvas, files in the browser, printing, PDF.
- **A fault that is there in both ways of doing a thing,** or that the pages describe as right.
- **What the maker does not draw.** `--deeds` tells what it does. Text is short and in few fonts; there are no images, few masks in masks, no drawing with thousands of elements. A stroke of the Blob Brush goes no farther than 2,000 points from its press.
- **What a comparison allows.** A file has four decimals, a clipboard rounds, and so numbers are compared with the tolerance that the pages give. `cargo run -- fields` changes each field a little and prints those whose change a comparison lets pass.
- **Slowness,** as long as a drawing takes less than 15 seconds. The run prints which was the slowest.
