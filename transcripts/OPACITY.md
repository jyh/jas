# Opacity

> **History.** What jas does is now written in [specification/PANELS.md](../specification/PANELS.md) and [specification/EDITING.md](../specification/EDITING.md). Where they disagree with this page, they are right.

The Opacity Panel sets opacity properties of the current selection. The
displayed tab title resolves through the i18n key `panel_title.opacity`
(English: "Opacity").

- MODE_DROPDOWN selects the mode
- OPACITY_INPUT is a numeric field for the opacity of the selection (0-100%), with direct text entry and arrow-key stepping
- OPACITY_DISCLOSURE is a chevron that shows or hides an inline row under row 1 containing OPACITY_SLIDER (`panel.slider_shown`; an inline row rather than a popover, decided 2026-11-19, STATUS-jas row 175)
- OPACITY_SLIDER (in the row the OPACITY_DISCLOSURE reveals) is bound to the same `panel.opacity` as OPACITY_INPUT and allows setting the opacity by dragging, from 0-100%
- OPACITY_PREVIEW shows a preview of the selection
- MASK_PREVIEW shows a preview of masked opacity
- LINK_INDICATOR is a small icon between OPACITY_PREVIEW and MASK_PREVIEW showing whether the mask is linked to the element's transform; clicking it toggles the link state
- MAKE_MASK_BUTTON makes an opacity mask
- CLIP_CHECKBOX toggles whether the mask clips
- INVERT_MASK_CHECKBOX toggles whether the mask is inverted

```yaml
panel:
- .row: MODE_DROPDOWN (the whole width: "Color Dodge" stands whole)
- .row: "Opacity:", OPACITY_INPUT (takes the room that is left), "%", OPACITY_DISCLOSURE
- .row:
  - .col-3: OPACITY_PREVIEW
  - .col-1: LINK_INDICATOR
  - .col-3: MASK_PREVIEW
  - .col-5:
    - .row: MAKE_MASK_BUTTON
    - .row: CLIP_CHECKBOX
    - .row: INVERT_MASK_CHECKBOX
```

## Mode values

All sixteen modes below are required in every implementation. The dropdown
renders groups in the order shown, with a divider between groups. The default
value is `normal`. Display labels are resolved through the i18n layer using
the key `mode.<id>` (for example, `mode.color_burn` resolves to "Color Burn"
in English).

```yaml
MODE_DROPDOWN:
  default: normal
  groups:
    - [normal]
    - [darken, multiply, color_burn]
    - [lighten, screen, color_dodge]
    - [overlay, soft_light, hard_light]
    - [difference, exclusion]
    - [hue, saturation, color, luminosity]
```

## Panel menu

The panel exposes a hamburger menu at the top-right. Items are grouped, with
a divider between groups. Labels are resolved through the i18n layer using
the key `opacity_menu.<id>`.

- `hide_thumbnails` collapses the preview row (`OPACITY_PREVIEW` and
  `MASK_PREVIEW`) to save vertical space.
- `show_options` reveals the `page_isolated_blending` and `page_knockout_group`
  controls inline in the panel body, below the preview row.
- `make_mask` and `release_mask` are alternate entry points for
  `MAKE_MASK_BUTTON` in its "No mask" and "Has mask" states respectively; each
  menu item and the button produce the same result.
- `disable_mask` and `unlink_mask` have no button equivalent in the panel
  body; the menu is the only entry point.
- `disable_mask` toggles all selected masks based on the first selected
  element's disabled state. If the first mask is enabled, the action disables
  all selected masks; if the first is disabled, the action enables all. The
  menu label stays "Disable Opacity Mask" regardless of state.
- `unlink_mask` toggles all selected masks based on the first selected
  element's link state. The menu label flips between "Unlink Opacity Mask"
  and "Link Opacity Mask" to reflect the first element's current state.
- `new_masks_clipping` and `new_masks_inverted` are document preferences that
  set the initial state of the **next** mask created; they do not affect
  existing masks. `new_masks_clipping` defaults to `true`.
- `page_isolated_blending` and `page_knockout_group` apply to the whole page:
  they are two booleans on the document (`document_setup.page_isolated_blending`
  and `document_setup.page_knockout_group`), both defaulting to `false`, so a
  document saved before they existed reads as neither. There is no document
  root group; the document's top-level layers are siblings. With
  `page_isolated_blending` on, the top-level layers composite onto a
  transparent backdrop first and the result lands on the page once, so a layer
  with a blending mode blends with the layers beneath it and never with the
  artboard's fill. With `page_knockout_group` on, each top-level layer
  composites against the page as it was before any layer was drawn (the
  artboard's fill), never against the layers beneath it: where a layer paints,
  the layers beneath it are knocked out, however transparent the layer is or
  whatever its blending mode. Per pixel, premultiplied, with `B0` that initial
  backdrop, `f` the layer's shape (its painted geometry under its clips; its
  opacity, blending mode and mask do not reduce it) and `T` the layer drawn
  onto `B0` by the ordinary rules, the page becomes
  `(1 − f)·page + [T − (1 − f)·B0]`, layer by layer (the Painter contract's
  AMENDMENT A7, child term corrected by A7.1): coverage counts once, so at a
  layer's antialiased edge the layers beneath show through in proportion to
  the part of the pixel the layer leaves uncovered. With both on, the knockout
  happens against a transparent backdrop and the result lands on the page once.
  ⚠️ On the web, a page with a top-level layer the shared lowering cannot
  shape (rich text, a freeform gradient) draws without knockout.
- Items carry a `status` field when they are not yet fully landed.
  `status: open_design` means the semantics are still being designed.
  `status: pending_model` means the semantics are settled but the document
  model does not yet carry the required field.
  `status: pending_renderer` means the semantics are settled and the model
  carries the field, but the renderer does not yet support the required
  compositing. In every case the menu entry should be rendered but disabled
  until the status clears.

```yaml
PANEL_MENU:
  groups:
    - - {id: hide_thumbnails,        kind: toggle}
      - {id: show_options,           kind: toggle}
    - - {id: make_mask,              kind: action, enabled_when: "!selection_has_mask"}
      - {id: release_mask,           kind: action, enabled_when: "selection_has_mask"}
      - {id: disable_mask,           kind: action, enabled_when: "selection_has_mask",  status: pending_model}
      - {id: unlink_mask,            kind: action, enabled_when: "selection_has_mask",  status: pending_model}
    - - {id: new_masks_clipping,     kind: toggle, scope: document, default: true}
      - {id: new_masks_inverted,     kind: toggle, scope: document, default: false}
    - - {id: page_isolated_blending, kind: toggle, scope: document, default: false}
      - {id: page_knockout_group,    kind: toggle, scope: document, default: false}
```

## States

The panel derives a predicate `selection_has_mask` from the current selection.
A selection "has a mask" when every element in the selection has an opacity
mask attached. Mixed selections (some masked, some not) count as not having a
mask for the purposes of this predicate.

Control states:

| Control                    | No mask           | Has mask                              |
|----------------------------|-------------------|---------------------------------------|
| MODE_DROPDOWN              | enabled           | enabled                               |
| OPACITY_INPUT / DISCLOSURE | enabled           | enabled                               |
| OPACITY_PREVIEW            | shows selection   | shows selection                       |
| MASK_PREVIEW               | empty-mask glyph  | shows mask contents                   |
| LINK_INDICATOR             | hidden            | visible; linked/unlinked icon         |
| MAKE_MASK_BUTTON           | label "Make Mask" | label "Release"                       |
| CLIP_CHECKBOX              | disabled          | enabled, reflects mask state          |
| INVERT_MASK_CHECKBOX       | disabled          | enabled, reflects mask state          |

`MAKE_MASK_BUTTON` keeps its identifier across both states; only the displayed
label and the verb of its action change. Clicking it in the "No mask" state
creates a mask; clicking it in the "Has mask" state releases the mask.

When a mask is first made, `CLIP_CHECKBOX` and `INVERT_MASK_CHECKBOX` are
initialized from the document defaults `new_masks_clipping` and
`new_masks_inverted`.

`MASK_PREVIEW` in the "No mask" state renders a fixed empty-mask glyph (a
circle with a diagonal slash); implementations should not substitute their
own placeholder artwork.

## Document model

The panel reads and writes the following fields. Every element in the
document carries these; defaults apply when the field is unset.

| Field             | Type                      | Default   |
|-------------------|---------------------------|-----------|
| `element.opacity` | number, 0-100             | `100`     |
| `element.mode`    | mode id (see Mode values) | `normal`  |
| `element.mask`    | optional mask subtree     | *unset*   |

In the SVG file the mode is `style="mix-blend-mode: …"`: the 16 modes are the
ones CSS names, with a hyphen for each underscore.

**The mask in the file.** A mask is saved as `<mask id="jas-mN"
maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse">` with its region
in `<defs>`, and the element says `mask="url(#jas-mN)"`, or
`jas:mask="url(#jas-mN)"` when the mask is disabled. The `<mask>` says
`jas:clip="false"`, `jas:invert="true"`, `jas:disabled="true"`,
`jas:linked="false"` and `jas:unlink-transform="matrix(…)"`, each only where
it is not the default. What is there for other programs alone carries
`data-jas-mask-helper`: the reader leaves out a "ground" and a "bbox", and
takes the shapes out of a "subtree" and an "unlink" group. SVG_FILE.md shows
one.

When `element.mask` is present it carries its own fields:

| Field                   | Type             | Default                                             |
|-------------------------|------------------|-----------------------------------------------------|
| `mask.subtree`          | element subtree  | required                                            |
| `mask.clip`             | boolean          | copy of document `new_masks_clipping` at creation   |
| `mask.invert`           | boolean          | copy of document `new_masks_inverted` at creation   |
| `mask.disabled`         | boolean          | `false`                                             |
| `mask.linked`           | boolean          | `true`                                              |
| `mask.unlink_transform` | matrix, optional | *unset*                                             |

When `mask.disabled` is `true`, the element composites as if no mask exists;
`mask.clip` and `mask.invert` are preserved unchanged so that re-enabling
restores the prior state. `MASK_PREVIEW` renders the mask contents in a
grayed rendering to indicate the mask is inert.

When `mask.linked` is `true`, the mask's coordinate space is the element's
local coordinate space — mask transforms follow the element. When
`mask.linked` is `false`, the mask's effective transform is
`mask.unlink_transform`, which is captured at unlink time; the mask stays
fixed in document coordinates regardless of subsequent element transforms.
Relinking clears `mask.unlink_transform` and restores inheritance.
What is captured is the element's own `transform`. An element that has none
(it was never turned or scaled, or its moves went into its points) gives
nothing to capture: `mask.unlink_transform` stays unset, which stands for
"no transform", and the mask stays fixed all the same.

`mask.disabled` and `mask.linked` are orthogonal; neither implies the other,
and disabling does not restore linkage.

### Clips and masks of another program's file

A `<clipPath>` and a `<mask>` both become `element.mask`. Its `subtree` is made
so:

- The shapes of a `<clipPath>` are white, without a stroke and with opacity 1,
  whatever the file says of their paint: a clip goes by the outline alone.
- The shapes of a `<clipPath>`, texts and uses too, lose their `id` when they
  become the mask of an element, and keep their name. The shapes of a `<mask>`
  keep their `id`; where several elements wear the same `<mask>`, only the
  first keeps it, since an id stands once in a document.
- A child of a `<clipPath>` or a `<mask>` that is not drawn (`display: none`,
  or `visibility: hidden` or `collapse`, also when it takes that from the
  `<clipPath>`) is left out of the mask altogether. If one shape is left, that
  shape is the mask; if none is left, the mask is an empty group and hides
  everything. A hidden shape deeper in a group of a `<mask>` stays there and
  is invisible. `display` on the `<clipPath>` or the `<mask>` itself changes
  nothing.
- A `transform` on the `<clipPath>` itself is kept on a group round its
  shapes, also round a single shape, and so is the box of the clipped element
  in `objectBoundingBox` units (the two are multiplied into one; the numbers
  of the shapes stay parts of the box, ARCH.md, *The laws of opening a file*).
  A `transform` on a shape in the clip stays on that shape. With neither, a
  single shape is the mask by itself and several stand in a plain group.
- The region of a `<mask>` (its `x`, `y`, `width`, `height`) is kept as a
  white rectangle that is the mask of the mask's own artwork, and only where
  it cuts that artwork; where the artwork is several shapes, or one that is
  moved or clipped, a group round it wears the rectangle. A region whose width
  or height is 0 or less is kept as a rectangle of 0 by 0 at its `x`, `y` (the
  default is a tenth of the box outside it); the artwork of the mask stays,
  and nothing shows.
- An element with both a `clip-path` and a `mask` becomes two: the element
  itself keeps its id and its name and wears the clip; a group round it,
  without an id, wears the mask and takes the transform, the opacity, the
  blending mode and the visibility. For a group at the top of the file the
  outer one is the layer.
- An inner `<svg>` wears its edge as such a mask, a white rectangle, also when
  nothing crosses it. If it has a `clip-path` as well, the rectangle wears the
  clip as a mask of its own, so both cut. With `overflow` `visible` or `auto`
  only the clip is there. How large the rectangle is stands in ARCH.md, *The
  laws of opening a file*.

### Blending

**A blending mode blends a thing once, as a whole, with what is under it.** The
thing is whatever was given the mode: a shape, a text, a group, a layer, a live
copy. It is drawn apart first, its members and its stroke over its fill as they
are without a mode, and that one picture is blended. So where two members of a
multiplied group overlap, the upper one hides the lower and is multiplied with
the page; and the stroke of a multiplied shape hides the shape's own fill.

- A member with a mode of its own blends with the members under it, inside the
  group, and not with the page. A live copy's mode is its own; its original's
  mode belongs to what the copy draws.
- The thing's opacity, and its parents', are spent once, on the picture.
- A thing that paints each place once (one fill, or one stroke) is blended as it
  lands, which is the same picture without a layer.
- An outline (outline mode) is never blended: it shows the shape, not its looks.

### Fading

**An opacity fades a thing once, as a whole**, as a blending mode blends it, and
as a browser draws the saved file. Where two members of a half-faded group
overlap, the upper one hides the lower and the page shows through the upper one;
the stroke of a half-faded shape hides the shape's own fill.

- One fade after another is their product: a 50 % member of a 50 % group is a
  quarter there.
- A faded group is a picture of its own, so a member's blending mode blends with
  the members under it and not with the page.
- A thing that paints each place once (one fill, one stroke, members that are
  one such thing) is faded as it lands, which is the same picture without a
  layer.
- An outline is not drawn apart, as it is not blended.
- The dimming of what is outside an isolated group is not an opacity of the
  artist's: it dims each thing as it lands.

Until 2026-12-18 an opacity went into each thing that was painted, and a
half-faded group showed its members through each other.

This is what `mix-blend-mode` says in the file and what a browser draws. Pinned
in pixels by `test_fixtures/paint/blend.json` for the browser, the Mac and
Windows. Until 2026-12-18 a mode on a group, a layer or a live copy changed
nothing unless it had a mask, and a shape's stroke was blended with its own fill.
The printed page does the same since 2026-12-19 (PRINT.md, What is printed).

### Rendering

An opacity mask composites the element body against the mask subtree's
rendered alpha channel. Writing `E(x, y)` for the element's alpha at a
pixel, `M(x, y)` for the mask subtree's rendered alpha, and `B` for the
mask subtree's bounding box — like `M`, `B` is a fact about the mask AS
RENDERED: the axis-aligned bounds of the subtree AFTER the mask's
effective transform (linked: the element's own; unlinked: the captured
`unlink_transform`), in the frame the element composites in. Never the
untransformed bounds, and never the transformed rect as a region (a
rotation makes that non-axis-aligned). Ruled 2026-08-31; renderers derive
`B` with one shared corner-mapping helper per port:

| `clip` | `invert` | Output alpha at `(x, y)`                                    |
|--------|----------|-------------------------------------------------------------|
| true   | false    | `E * M`                                                     |
| true   | true     | `E * (1 - M)`                                               |
| false  | false    | `E * M` inside `B`, `E` outside `B` (reveal-by-default)     |
| false  | true     | `E * (1 - M)` inside `B`, `E` outside `B`                   |

`clip: true` treats the area outside the mask subtree's rendered region as
fully transparent — the element is clipped to the mask shape. `clip: false`
treats it as fully opaque — the element stays visible outside the mask
subtree's bounding box, and the mask only modulates opacity within `B`.

`M` is the mask subtree's **luminance-weighted** alpha:
`M = A * (0.299*R + 0.587*G + 0.114*B) / 255` (ITU-R BT.601 weights), so a
black-opaque shape acts as a fully-transparent mask (element hidden), a
white-opaque shape as a fully-opaque mask (element revealed), and gray
shapes modulate partially. This matches the PDF §11 soft-mask convention.
The jas_dioxus and JasSwift renderers apply this for the
`clip: true, invert: false` (`LuminanceClipIn`) path, matching PDF soft-mask
compositing and ratified A6 (`painter/mod.rs:116-118`); the `ClipOut` /
`RevealOutsideBbox` branches use raw alpha across all ports. The frozen
OCaml / Python Qt renderers are not updated.

#### The masked element is an ISOLATED layer (A6 §6.2, 2026-08-30)

⚠️ **This changed what shipped documents render.** A masked element's *own*
opacity is applied **once**, to the finished composite, and the *ancestor*
group product multiplies into **each body primitive**:

```
  effective alpha = own_opacity  ·  compositeOf( body primitives, each at ∏ ancestor alphas )
```

Since 2026-12-18 an ancestor that is faded, and holds what may paint a place
twice, is drawn apart itself (Fading, above), so the ancestors' alpha that
arrives here is 1 but for the dimming round an isolated group.

The mask artwork is itself isolated: it renders on a fresh transparent
surface at alpha context 1.0, so nothing outside the element modulates it.
Nor is it outlined with the element: a mask is how much of a thing is seen and
not a part of the picture, and an outline of it would hide the rest.

**What this replaced.** The browser renderer previously had the two factors
the other way round — the element's own opacity multiplied into every body
primitive (so overlapping parts of the element compounded), and the ancestor
product was applied once, to the finished scratch. For a masked element whose
body is a single shape the two are identical, at `ancestors × own`. They
differ, in both directions, when the masked element's body **overlaps
itself**: a half-opacity masked group of two overlapping opaque shapes used to
render its overlap at `0.75` alpha and now renders it at `0.50`, while the
same total alpha carried by an ancestor group instead moves from `0.50` to
`0.75`.

⛔ **Not to be confused with the `own²` defect (D-α).** That was a separate
bug — the element's own opacity applied twice while ancestors were discarded —
repaired on 2026-08-24. It had already been fixed when this change landed.

⛔ **A CLAIM THAT STOOD HERE WAS FALSE, AND ITS OWN DISCLAIMER SAID SO.** This
paragraph read: *"The Swift port's masked composite already spends the element's
own opacity once, at a transparency layer — read in `CanvasSubwindow.swift`, not
executed."* It was **executed on 2026-08-31 and it is wrong**. JasSwift set the
transparency layer's composite-back alpha to the element's own opacity and then
re-applied that same opacity inside the layer: a `0.5` element under a full white
mask rendered at **0.25**, with the same element unmasked at `0.5` as the
control. That is the `own²` shape of D-α, alive in the Swift port until the same
day. On the same line it also **discarded the ancestor product**, which the
paragraph's closing sentence had correctly declined to claim.

Both are repaired (`NestedOpacityTests`, `MaskCompositeIsolationTests`): the
ancestors' product composites the layer back, the element's own opacity is spent
once inside it, and a container's opacity now multiplies into its children's
rather than replacing it — `baseAlpha = ancestorAlpha × own`, threaded exactly as
`ancestorVis` and `elementScale` already were, because CoreGraphics exposes no
getter for the current alpha.

**Both halves agree since 2026-12-18.** The Mac, and the web's older painter
(which draws what the newer cannot), still had the two factors the other way
round where a masked body overlaps itself: the own opacity in each thing painted,
the ancestors' on the finished picture. They follow the law above now, each
pinned by the overlap (`aMaskedBodysOwnOpacityIsSpentOnce`,
`a_masked_bodys_own_opacity_is_spent_once_in_both_painters`).

🔑 **The row that hid both defects was the tidy one.** `own²` and a discarded
ancestor cancel exactly when the two opacities are equal, so a half-opaque masked
element inside a half-opaque group — the example anyone would reach for — read
correct under both. It is kept as a regression arm for that reason.

Every group element additionally carries:

| Field                     | Type    | Default |
|---------------------------|---------|---------|
| `group.isolated_blending` | boolean | `false` |
| `group.knockout_group`    | boolean | `false` |

The group flags live on every group so that per-group isolation and knockout
can be added later without a schema migration; no renderer reads them yet.
The only UI hooks today are the page-level menu items, which write the
document's own `document_setup.page_isolated_blending` and
`document_setup.page_knockout_group`, not a group's flags. Page Isolated
Blending and Page Knockout Group are built in every active renderer (the
knockout bracket is the Painter contract's AMENDMENT A7); the per-group
flags stay storage-only.

## Multi-selection

Each control is evaluated independently against the current selection. The
panel is fully editable for mixed selections; any edit applies to every
element in the selection.

| Control              | Uniform selection       | Mixed selection                                    |
|----------------------|-------------------------|----------------------------------------------------|
| MODE_DROPDOWN        | shows the shared mode   | shows blank; picking a value applies to all        |
| OPACITY_INPUT        | shows the shared value  | shows `—`; typing a value applies to all           |
| OPACITY_SLIDER       | thumb at shared value   | thumb at neutral center; dragging applies to all   |
| OPACITY_PREVIEW      | the selected element    | the first selected element                         |
| MASK_PREVIEW         | the shared mask         | empty-mask glyph                                   |
| LINK_INDICATOR       | reflects shared state   | reflects the first element's state                 |
| MAKE_MASK_BUTTON     | Make/Release per States | "Make Mask" (mixed counts as no-mask per States)   |
| CLIP_CHECKBOX        | reflects shared state   | disabled                                           |
| INVERT_MASK_CHECKBOX | reflects shared state   | disabled                                           |

Each control's uniform/mixed evaluation is independent. A selection that is
uniform on opacity but mixed on mode shows the opacity value and a blank
mode — do not collapse these into a single panel-wide "mixed" flag.

## Preview interactions

The document model has an "editing target" — the subtree that drawing tools
operate on. The default editing target is the element's content (its main
subtree). Mask-editing mode switches the target to the mask subtree.

Both previews show a persistent highlight indicating which one is the current
editing target.

Drawing tools route new elements to the editing target via the shared
`Controller.add_element` entry point: in content-mode the element is
appended to the selected layer (the default); in mask-editing mode it is
appended to the masked element's mask subtree instead. When the mask
subtree isn't a container (e.g. a bare shape, created externally), the
add falls back to layer-append so the user's stroke isn't lost.

Primary clicks:

- Click `OPACITY_PREVIEW` → make the element's content the editing target.
  This is the default, so the click matters mainly for exiting mask-editing
  mode.
- Click `MASK_PREVIEW` → make the mask subtree the editing target
  (mask-editing mode). Requires `element.mask` to be present.
- Click `LINK_INDICATOR` → toggle `mask.linked`. Requires `element.mask` to
  be present.

Additional shortcuts on `MASK_PREVIEW`:

| Input                                    | Action                                                         |
|------------------------------------------|----------------------------------------------------------------|
| Option/Alt-click                         | Isolate the mask on the canvas (show only mask contents)       |
| Shift-click                              | Toggle `disable_mask` (keeps mask attached but not rendered)   |
| Drag from `OPACITY_PREVIEW` to this cell | Replace the mask contents with a copy of the element's artwork |

Escape returns to content-editing mode and exits mask-isolation if active.
Priority when both are active: Escape exits isolation first; a second Escape
then leaves mask-editing mode.

## Deferred additions

- `SELECTION_TYPE_LABEL` — a small caption above the preview row showing the
  element kind of the current selection (for example, "Text", "Path", "Group").
  Mixed-kind selections show "Mixed"; an empty selection hides the label.
  Deferred because it introduces a dependency on a centralized element-type
  label registry that does not yet exist.

- **Drag from OPACITY_PREVIEW to MASK_PREVIEW** — replace the mask contents
  with a copy of the element's artwork. Deferred because drag-and-drop is
  platform-specific (HTML5 DnD in Rust/wasm, NSPasteboard / NSDragging in
  Swift, GTK DnD in OCaml, QDrag / QMimeData in Python) — a clean
  cross-app abstraction would need to come first, and a menu-based
  alternative may satisfy the same use case with less plumbing.

- **Luminance-weighted masks for `ClipOut` / `RevealOutsideBbox`** — the
  `ClipIn` path (the default for newly-created masks) uses PDF §11
  luminance promotion in jas_dioxus; the two other compositing plans still
  use raw alpha. Promoting them requires the same two-buffer readback as
  ClipIn and is straightforward per app.

- **Luminance-weighted masks in JasSwift** — RESOLVED in row 607 PR B
  (2026-12-19): the 2026-09-01 council deferral (r.6d, "ripens when a
  consumer needs luminance masks on a non-web port") ripened with SVG
  `<mask>` import. `CanvasSubwindow.swift` now promotes the rendered mask
  artwork to ITU-R BT.601 luminance-weighted alpha (`0.299*R + 0.587*G +
  0.114*B`) via offscreen `CGContext` pixel readback in `compositeMaskArtwork`
  for the `clipIn` (`LuminanceClipIn`) plan on both screen and printed PDF,
  while `clipOut` and `revealOutsideBbox` keep raw alpha per ratified A6
  (`painter/mod.rs:116-118`). The frozen `jas_ocaml` and Python Qt renderers
  remain unchanged. On the Rust side, `crate::surface::promote_to_luminance`
  runs over any `PixelSurface`.

- **MASK_PREVIEW thumbnail and "empty-mask glyph"** — currently the
  previews render as `[Mask preview]` placeholder text. The spec calls
  for a thumbnail of the mask subtree (or a fixed empty-mask glyph when
  no mask exists). Deferred behind the need for a generic
  "render an element subtree to a small bitmap" helper.

- **OPACITY_PREVIEW thumbnail** — same story as MASK_PREVIEW; currently a
  placeholder, spec calls for a thumbnail of the selection's artwork.

- **Path encoding for "inside a mask"** — after a mask-routed
  `Controller.add_element`, the selection points at the mask-target
  element rather than the new element inside the subtree, because
  `ElementPath` has no encoding for "descend into this element's mask".
  A proper fix extends `ElementPath` with a `Mask` marker or similar and
  threads it through `get_element` / `replace_element` / serialization /
  the selection machinery. Moderate architectural change.

- **Swift / Python icon_button SVG rendering** — the `op_link_indicator`
  widget renders as a text button showing the widget's `summary` in Swift
  and Python because their icon_button renderers don't parse the SVG
  strings from `workspace/icons.yaml`. Rust / Flask render the SVG
  directly via `dangerous_inner_html` / Jinja. Swift would use
  `QSvgRenderer` equivalent (macOS 14's NSImage SVG support, or a
  hand-written SVG-path-to-CGPath parser for macOS 13); Python would
  use `QtSvg.QSvgRenderer → QPixmap → QIcon`.
