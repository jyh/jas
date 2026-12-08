"""Pure viewport / zoom math for the five shipped ``doc.zoom.*`` effects.

Line-for-line mirror of Rust's five view arms and ``fit_rect_into_viewport`` in
``jas_dioxus/src/interpreter/effects.rs`` (per ``transcripts/ZOOM_TOOL.md``).
Operates directly on the reference's held ``Model`` (which carries
``zoom_level``, ``view_offset_x``, ``view_offset_y``, ``viewport_w``, and
``viewport_h``). View state is not document content, so none of these writes
journal an undo step or mutate ``model.document``.
"""

from __future__ import annotations

import math


def _clamp(value: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, value))


def fit_rect_into_viewport(
    model,
    rect_x: float,
    rect_y: float,
    rect_w: float,
    rect_h: float,
    padding: float,
    min_zoom: float = 0.1,
    max_zoom: float = 64.0,
) -> None:
    """Compute and write a fit-to-viewport zoom + pan that places the given
    document-space rectangle inside the canvas viewport with ``padding``
    screen-space pixels of breathing room on each side.

    Skips the write if the input rectangle is empty, the viewport is
    degenerate, or the post-padding viewport is non-positive.
    """
    if rect_w <= 0.0 or rect_h <= 0.0:
        return
    vw = float(model.viewport_w)
    vh = float(model.viewport_h)
    if vw <= 0.0 or vh <= 0.0:
        return
    avail_w = vw - 2.0 * padding
    avail_h = vh - 2.0 * padding
    if avail_w <= 0.0 or avail_h <= 0.0:
        return
    z = _clamp(min(avail_w / rect_w, avail_h / rect_h), min_zoom, max_zoom)
    rect_cx = rect_x + rect_w / 2.0
    rect_cy = rect_y + rect_h / 2.0
    viewport_cx = vw / 2.0
    viewport_cy = vh / 2.0
    model.zoom_level = z
    model.view_offset_x = viewport_cx - rect_cx * z
    model.view_offset_y = viewport_cy - rect_cy * z


def zoom_apply(
    model,
    factor: float,
    anchor_x_raw: float,
    anchor_y_raw: float,
    min_zoom: float = 0.1,
    max_zoom: float = 64.0,
) -> None:
    """``doc.zoom.apply``: multiplicative zoom anchored at ``(anchor_x, anchor_y)``
    in viewport-local pixels. A negative anchor (the ``-1`` default sentinel)
    anchors at the viewport centre, or falls back to the current offset when
    the viewport is unmeasured.
    """
    z = float(model.zoom_level)
    px = float(model.view_offset_x)
    py = float(model.view_offset_y)
    viewport_cx = model.viewport_w / 2.0 if model.viewport_w > 0.0 else px
    viewport_cy = model.viewport_h / 2.0 if model.viewport_h > 0.0 else py
    ax = viewport_cx if anchor_x_raw < 0.0 else anchor_x_raw
    ay = viewport_cy if anchor_y_raw < 0.0 else anchor_y_raw
    doc_ax = (ax - px) / z
    doc_ay = (ay - py) / z
    z_new = _clamp(z * factor, min_zoom, max_zoom)
    px_new = ax - doc_ax * z_new
    py_new = ay - doc_ay * z_new
    model.zoom_level = z_new
    model.view_offset_x = px_new
    model.view_offset_y = py_new


def zoom_set(
    model,
    level: float,
    min_zoom: float = 0.1,
    max_zoom: float = 64.0,
) -> None:
    """``doc.zoom.set``: set ``zoom_level`` absolutely, recentring around the
    viewport centre when the viewport is measured and the prior zoom is
    non-zero.
    """
    z_old = float(model.zoom_level)
    z_new = _clamp(level, min_zoom, max_zoom)
    if model.viewport_w > 0.0 and model.viewport_h > 0.0 and z_old != 0.0:
        cx = model.viewport_w / 2.0
        cy = model.viewport_h / 2.0
        doc_cx = (cx - model.view_offset_x) / z_old
        doc_cy = (cy - model.view_offset_y) / z_old
        model.view_offset_x = cx - doc_cx * z_new
        model.view_offset_y = cy - doc_cy * z_new
    model.zoom_level = z_new


def zoom_fit_elements(
    model,
    padding: float,
    min_zoom: float = 0.1,
    max_zoom: float = 64.0,
) -> None:
    """``doc.zoom.fit_elements``: fit the bounding box of all document elements
    into the viewport with ``padding``. On an empty document, reset to 100%
    zoom centred on the document origin.
    """
    bx, by, bw, bh = model.document.bounds()
    if bw <= 0.0 or bh <= 0.0:
        model.zoom_level = 1.0
        model.view_offset_x = model.viewport_w / 2.0
        model.view_offset_y = model.viewport_h / 2.0
    else:
        fit_rect_into_viewport(
            model,
            float(bx),
            float(by),
            float(bw),
            float(bh),
            padding,
            min_zoom=min_zoom,
            max_zoom=max_zoom,
        )


def zoom_fit_all_artboards(
    model,
    padding: float,
    min_zoom: float = 0.1,
    max_zoom: float = 64.0,
) -> None:
    """``doc.zoom.fit_all_artboards``: fit the union of all artboard rectangles
    into the viewport with ``padding``.
    """
    doc = model.document
    if not doc.artboards:
        return
    min_x = math.inf
    min_y = math.inf
    max_x = -math.inf
    max_y = -math.inf
    for ab in doc.artboards:
        min_x = min(min_x, float(ab.x))
        min_y = min(min_y, float(ab.y))
        max_x = max(max_x, float(ab.x) + float(ab.width))
        max_y = max(max_y, float(ab.y) + float(ab.height))
    fit_rect_into_viewport(
        model,
        min_x,
        min_y,
        max_x - min_x,
        max_y - min_y,
        padding,
        min_zoom=min_zoom,
        max_zoom=max_zoom,
    )


def apply_view_effect(
    model,
    verb: str,
    args: dict,
    min_zoom: float = 0.1,
    max_zoom: float = 64.0,
) -> None:
    """Dispatch one of the five shipped ``doc.zoom.*`` view effects on ``model``."""
    if verb == "doc.zoom.apply":
        zoom_apply(
            model,
            args["factor"],
            args["anchor_x"],
            args["anchor_y"],
            min_zoom=min_zoom,
            max_zoom=max_zoom,
        )
    elif verb == "doc.zoom.set":
        zoom_set(
            model,
            args["level"],
            min_zoom=min_zoom,
            max_zoom=max_zoom,
        )
    elif verb == "doc.zoom.fit_rect":
        fit_rect_into_viewport(
            model,
            args["rect_x"],
            args["rect_y"],
            args["rect_w"],
            args["rect_h"],
            args["padding"],
            min_zoom=min_zoom,
            max_zoom=max_zoom,
        )
    elif verb == "doc.zoom.fit_elements":
        zoom_fit_elements(
            model,
            args["padding"],
            min_zoom=min_zoom,
            max_zoom=max_zoom,
        )
    elif verb == "doc.zoom.fit_all_artboards":
        zoom_fit_all_artboards(
            model,
            args["padding"],
            min_zoom=min_zoom,
            max_zoom=max_zoom,
        )
