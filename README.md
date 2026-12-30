# Jas — one vector editor, written five times

[![arXiv](https://img.shields.io/badge/arXiv-2606.07828-b31b1b.svg)](https://arxiv.org/abs/2606.07828)
[![Try it on the web](https://img.shields.io/badge/%E2%9C%A8%20Try%20it%20on%20the%20web-jyh.github.io%2Fjas-blue)](https://jyh.github.io/jas/)

### ✨ [**Try it on the web → jyh.github.io/jas**](https://jyh.github.io/jas/)

No install — the full editor (the Rust/Dioxus port compiled to WebAssembly)
runs entirely in your browser. ~2.5 MB download, no accounts, no analytics,
no third-party requests; static hosting on GitHub Pages.

Jas is a small, inspectable vector-illustration editor (shapes, a full Pen/Pencil path suite, native in-place text, SVG files that it can open again) built as **four parallel native implementations held to one behaviour by a shared corpus** — Rust, Swift, OCaml, and Python — plus a thin Flask web reference renderer, all driven from one shared executable YAML specification ([`workspace/`](workspace/)). Cross-language differential testing against the shared spec is how correctness is enforced, rather than trusting any single implementation. As of the `five-port-parity` tag (2026-07-22), active development continues in the **Rust and Swift** ports; the OCaml and Python-Qt ports are preserved at that tag as the N-version study concluded, verified by tag-pinned CI canaries in [`.github/workflows/test.yml`](.github/workflows/test.yml) (see `POLICY.md` §1). New features start in the shared spec and its test corpus, land in Rust, get tuned, then propagate to Swift with matching tests.

This repository is the artifact for the paper **"Jas: AI-Paired Engineering as a Revival of N-Version Programming"** (Jason Hickey) — [read it on arXiv](https://arxiv.org/abs/2606.07828). (Its working source in [`article/`](article/) still carries the draft title, "Five Implementations, One Spec"; the published v1 prints the title above.) **What jas does is written in [`specification/`](specification/README.md)**; where another text disagrees, that folder is right. The founding vision lives in [`transcripts/AI.md`](transcripts/AI.md), the original prompts in [`transcripts/TRANSCRIPT.md`](transcripts/TRANSCRIPT.md), and the older design texts, feature by feature, in [`transcripts/`](transcripts/). Status: actively maintained, Apache-2.0.
*(The paper's “five” are the four native ports plus the Flask reference renderer, and the count was accurate at publication — arXiv v1 stands as the published record; development has since narrowed to Rust and Swift per `POLICY.md` §1. The difference is evolution, not error.)*

## The five ports, one panel

The Color panel, rendered by each implementation from the shared spec (pictures added in May 2026; Rust and Flask are in RGB mode, the others in HSB). The shared corpus compares the panel's layout across the native apps, not its pixels:

| Rust (Dioxus) | Swift (AppKit) | Python (Qt) | OCaml (GTK) | Flask (web ref.) |
|:---:|:---:|:---:|:---:|:---:|
| ![Rust / Dioxus color panel](article/figures/color_panel/jas_dioxus.png) | ![Swift / AppKit color panel](article/figures/color_panel/jas_swift.png) | ![Python / Qt color panel](article/figures/color_panel/jas_python.png) | ![OCaml / GTK color panel](article/figures/color_panel/jas_ocaml.png) | ![Flask web color panel](article/figures/color_panel/jas_flask.png) |

Jas is a vector graphics editor — a small, inspectable vector illustration
application — built as **four parallel native implementations** of the
same application, held to one behaviour by a shared corpus (what it compares
is said below the table), one per language, each tracking
the same architecture, the same document model, the same tool set, and the
same tests. A fifth implementation, **Flask** (`jas_flask/`), is a thin,
non-gating web reference renderer of the shared YAML/JSON artifacts — it is
*not* a source of truth and *not* an interactive-parity target (see
`TESTING_STRATEGY.md` §6), so it is no part of the
agreement stated below.

| Implementation | UI framework           | Directory      | Status | How to run                |
|----------------|------------------------|----------------|--------|---------------------------|
| Rust           | Dioxus (HTML5 canvas)  | [`jas_dioxus/`](jas_dioxus/) | **active** | `cd jas_dioxus && dx serve`   |
| Swift          | SwiftUI + AppKit       | [`JasSwift/`](JasSwift/)     | **active** | `cd JasSwift && swift run Jas` |
| Python         | Qt / PySide6           | [`jas/`](jas/)               | frozen at `five-port-parity` | `cd jas && python jas_app.py` ([from the tag](#running)) |
| OCaml          | GTK 3 / lablgtk3       | [`jas_ocaml/`](jas_ocaml/)   | frozen at `five-port-parity` | `cd jas_ocaml && ./run.sh` ([from the tag](#running)) |
| Flask (ref.)   | Flask + JS (web)       | [`jas_flask/`](jas_flask/)   | reference renderer | `cd jas_flask && flask run`   |

A Windows app is in progress in [`prototypes/sb_winui/`](prototypes/sb_winui/):
a C#/WinUI 3 shell over the Rust core. CI builds a zip of it on every push to
`main` and keeps the zip as a workflow artifact
([`installer.yml`](.github/workflows/installer.yml)); no release carries it yet.

As of the `five-port-parity` tag the four native apps agree on everything
that the shared corpus compares: the document model, the operations,
expressions, ten tool gestures and the panel layout. Canvas drawing was not
compared across them (the layer table in
[`TESTING_STRATEGY.md`](TESTING_STRATEGY.md)). Since then the two active apps
are each tested against the painting corpora (`test_fixtures/paint/`), in which
every case says how it must look: by a twin drawing, or by the colours or the
opacity expected. The N-version study those four ports served
is complete (see the paper); ongoing development continues in Rust and
Swift, with the frozen ports preserved exactly as tagged and verified by
tag-pinned CI canaries in [`.github/workflows/test.yml`](.github/workflows/test.yml)
(`POLICY.md` §1). The canaries check out the tag itself. The Python app's
domain layer (`jas/document`, `jas/geometry`, `jas/algorithms`) is shared with
the live reference interpreter, so it is not frozen on `main` (same section). New features start in the
shared spec and its test corpus (`POLICY.md` §3), land in Rust, get tuned, and
are then propagated to Swift with matching tests. Because of
this, *Rust is the most complete application*.

## Why four copies?

Building the same program four ways was a deliberate design
constraint, not a historical accident. It enforces:

- **A small, portable architecture** — anything that would be easy in
  one language and awkward in the others tends to get removed, so the
  design converges on ideas that work everywhere.
- **Framework-independent logic** — the model, document, geometry,
  text layout, and tool state machines are all pure code, testable
  without a window or a running event loop.
- **Framework-specific edges** — rendering, cursor overrides, menus,
  and file dialogs are native code in each app, mostly in its
  `canvas/`, `menu/` and `workspace/` modules (the Rust app also has
  `painter/`).
- **Cross-language equivalence as a test** — when one port diverges
  from the others (kerning, UTF-8 handling, SVG y-convention), the
  comparison shows it. A bug that every port shares compares equal, so
  the cross-language runners also check pinned expected results, and
  count the two kinds of check apart (`TESTING_STRATEGY.md` §1.1).

## What it does

Jas is a single-window editor for SVG-shaped documents. It currently
supports:

- **Shapes** — Rectangle, Rounded Rectangle, Ellipse, Line, Polygon,
  and Star primitives, each draggable into place.
- **Paths** — a full Pen tool with smooth/corner/cusp anchor points;
  Add/Delete/Anchor-Point editors; a freehand Pencil tool with Bezier
  curve fitting; a Path Eraser that splits curves while preserving
  their shape; and a Smooth tool that regularizes anchor points along
  a drag.
- **Text and Type on a Path** — a fully native in-place text editor
  with word-wrap, soft-wrap navigation, per-character hit-testing,
  undo/redo (collapsed to a single document undo step per session,
  unless another command runs in the middle of it), a
  blinking caret, selection highlighting, multi-line area text, and a
  Type-on-Path variant where glyphs flow along a curve with an
  interactive start-offset handle.
- **Selection** — three modes (Selection, Partial Selection, Interior
  Selection) covering element selection, control-point selection, and
  group-traversal selection, with marquee, shift-extend, alt-copy,
  keyboard nudge (Rust and Swift), and hit-testing against filled,
  stroked, and curved shapes.
- **More tools** — Paintbrush, Blob Brush, Magic Wand, Lasso,
  Eyedropper, Artboard, Scale, Rotate, Shear, Hand, and Zoom; and, in
  Rust and Swift, a Gradient tool.
- **Panels** — sixteen: Align, Artboards, Boolean, Brushes, Character,
  Color, Concepts, Gradient, Layers, Magic Wand, Opacity, Paragraph,
  Properties, Stroke, Swatches, and Symbols.
- **Document model** — immutable `Document` with nested layers and
  groups, an observable `Model` with an undo/redo stack, and a
  `Controller` for every mutation operation. Documents are never
  mutated; every edit produces a new `Document`.
- **SVG I/O** — each app can export its current document to SVG and
  reopen SVGs it wrote; the active apps also open SVG files written by
  other programs. Text y-coordinates are converted between the
  SVG baseline and the layout-box top so files round-trip stably.
- **PDF export** — each app can export its current document to PDF.
- **Menu and keyboard** — a standard menu bar plus keyboard
  shortcuts for tools and common edit commands.

## Design

**[`specification/`](specification/README.md) says what jas does**, page by
page: the drawing, files, operations, tools, the window, and what is not
built. A change to the program changes its page
([CONTRIBUTING.md](CONTRIBUTING.md)).

The older design documents say how the ports are built and how things
came to be. Where one of them describes what jas does, it is history:

- [ARCH.md](ARCH.md) — MVC architecture, Model/Controller/Canvas
  boundaries, the `CanvasTool` interface, and the directory layout
  the ports follow.
- [DOCUMENT.md](DOCUMENT.md) — the immutable `Document`, layers,
  element types, path commands, bounds, and control-point conventions.
- [SELECTION.md](SELECTION.md) — selection state, the three modes, hit
  testing, marquee intersection, and selection operations.
- [TOOLS.md](TOOLS.md) — the `CanvasTool` interface, shared constants,
  and seventeen of the thirty tools in detail (state machines, overlays,
  keyboard handling), last revised in April 2026. The other thirteen are
  described in [`transcripts/`](transcripts/). Every tool but Type and
  Type on a Path is defined in [`workspace/tools/`](workspace/tools/).
- [WORKSPACE.md](WORKSPACE.md) — the workspace layout system: pane
  positioning, dock panels, snap constraints, the working-copy save
  pattern, and persistence across all four implementations.
- [MENU.md](MENU.md) — the menu bar structure, commands, and the
  keyboard shortcuts they expose.
- [KEYBOARD_SHORTCUTS.md](KEYBOARD_SHORTCUTS.md) — the target
  shortcut set used as a reference.
- [REQUIREMENTS.md](REQUIREMENTS.md) — the high-level product
  requirements the project started from.
- [`transcripts/`](transcripts/) — the older design texts, feature by
  feature, kept as history; the manual test scripts; and the original
  prompts ([`TRANSCRIPT.md`](transcripts/TRANSCRIPT.md)).

## Project structure

The four native apps follow one module layout. Names differ slightly per
language, and some parts sit elsewhere in some ports: for example, the
Rust menu code is in `workspace/`, and Swift and OCaml keep the
`CanvasTool` interface in `canvas/`.

| Directory         | Contents                                                                                     |
|-------------------|----------------------------------------------------------------------------------------------|
| `geometry/`       | Element types, `PathCommand`, bounds, control-point positions, SVG import/export, unit conversion |
| `document/`       | Immutable `Document`, observable `Model` with undo/redo, `Controller` with all mutation operations |
| `tools/`          | `CanvasTool` interface (with a `ToolContext` facade in Swift, Python and OCaml), shared constants, the runtime for the tools that are written once in the shared spec ([`workspace/tools/`](workspace/tools/)), and the two native tools, Type and Type on a Path, with their shared `text_edit` session |
| `workspace/`      | Workspace layout: pane positions and snap constraints, dock/panel management, persistence, and the working-copy save pattern |
| `canvas/`         | Rendering via the platform 2D API, hit-testing, cursor management, and event dispatch to the active tool |
| `panels/`         | Dock-panel bodies and panel-specific glue over the shared YAML panel interpreter             |
| `algorithms/`     | Text layout (word-wrap, UTF-8, glyph index), path-text layout (arc-length glyph placement), curve fitting, and path/geometry algorithms (booleans, offset, simplify, brush outlines, planar map), pinned by the cross-language corpus |
| `interpreter/`    | The YAML workspace/expression interpreter (the Python app consumes the shared `workspace_interpreter/` directly instead of an in-app copy) |
| `menu/`           | The application menu bar and its command table                                              |
| `assets/icons/`   | PNG/SVG cursor and icon artwork; the Swift, Python and OCaml apps load their cursors from here, and the Rust app embeds its own |

## Running

The Python and OCaml apps are preserved at the `five-port-parity` tag. To
run or test them as they were frozen, check the tag out beside your clone
and use the commands for those two there:

```bash
git worktree add ../jas-parity five-port-parity
```

On `main` they meet a newer spec and newer test fixtures, and part of the
Python suite is known to fail.

### Python (Qt)

```bash
cd jas
python jas_app.py
```

Requires PySide6 and the other packages in the root `requirements.txt`
(`pip install -r ../requirements.txt`).

### OCaml (GTK)

```bash
cd jas_ocaml
./run.sh       # wraps `dune exec bin/main.exe`
```

Requires a recent OCaml (CI uses 5.2) with `dune`, `lablgtk3`, `xmlm`,
`yojson`, `msgpck`, and `camlzip` (see `lib/dune`); the tests also need
`alcotest`.

### Rust (Dioxus, browser)

```bash
cd jas_dioxus
dx serve       # opens the app in a browser via WebAssembly
```

Requires the Dioxus CLI (`dx`; CI uses 0.7.9) and a recent Rust toolchain.

### Swift (AppKit)

```bash
cd JasSwift
swift run Jas
```

The product name is required: the package declares four executable targets
(`Jas`, `SvgRoundtrip`, `WorkspaceRoundtrip`, `AlgorithmRoundtrip`), so a bare
`swift run` exits with *"multiple executable products available"*.

Requires macOS 13 or later and a recent Swift toolchain; the tests need
Swift 6.2 or later (Xcode 26).

## Tests

Each port has its own test runner. On every pull request and every push
to `main`, CI runs the Rust, Swift, and `workspace_interpreter/`
reference suites, the cross-language comparison of Rust and Swift, and
Windows and WebAssembly jobs; a failure in any of them turns the run
red. The frozen OCaml and Python-Qt suites run beside them as canaries
against the `five-port-parity` tag (`POLICY.md` §1), and their result
does not change the run's.

```bash
# Python (from the tag)
cd jas && PYTHONPATH=. python -m pytest

# OCaml (from the tag)
cd jas_ocaml && dune runtest

# Rust
cd jas_dioxus && cargo test

# Swift
cd JasSwift && swift test
```

Rust and Swift counts continue to grow; the Python and OCaml suites are
pinned green at the `five-port-parity` tag. Tests are organized by
module. Most of them exercise the pure model, geometry, text layout,
SVG, and tool state machines directly, without opening a window; some
start Qt or GTK, or draw to a bitmap. In CI, once compiled, the Python
and Rust suites take under a minute, and the Swift suite two to three
minutes.

## Terminology

Three house terms recur in the transcripts, the design notes, and many
source comments, and are defined here so that none of them is a name
without a referent:

- **JYH** — Jason Hickey, the project's author and maintainer. Design
  decisions attributed to JYH (often written as "RULED" or "ratified" with
  a date) are the maintainer's calls, recorded so a later reader can see
  *when* a behaviour was chosen and *why*, not just what the code does.
- **fleet council** — this project's design-review session: a working
  meeting between the maintainer and the AI pair in which open questions
  are put, decided, and written down. A comment citing a fleet council
  gives the date of the meeting. The minutes are not in this repository;
  some of the decisions are written up in [`transcripts/`](transcripts/),
  for example in
  [`EDIT_SEMANTICS_FREEZE.md`](transcripts/EDIT_SEMANTICS_FREEZE.md).
- **row N** — in a comment such as “row 533”, usually the number of an
  item in the project's work list: the item that the code or the test
  came from. The list is not in this repository.

## Who made it

Most of the code was written by Claude models of Anthropic under Jason Hickey's
direction, and since December 2026 some of it by Gemini models of Google; the
co-author lines of the commits name them (97 commits of 3 to 11 December 2026 by
"agy-exec worker" are Gemini's too, and have no such line). The algorithms are
published ones where the source says so: Schneider's curve fitting, Knuth and
Plass's line breaking, Liang's hyphenation, Martínez's polygon clipping.

## License

Apache License 2.0. See [LICENSE](LICENSE). What other people wrote is in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
