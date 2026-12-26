"""Layout for text that flows along a path."""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from collections.abc import Callable

from algorithms.text_layout import grapheme_end_indices, letter_widths, shaped_spacing_after_runs
from geometry.element import PathWalk


@dataclass
class PathGlyph:
    idx: int
    offset: float
    width: float
    cx: float
    cy: float
    angle: float
    overflow: bool = False
    after: float = 0.0  # the spacing after it


@dataclass
class PathTextLayout:
    glyphs: list[PathGlyph] = field(default_factory=list)
    total_length: float = 0.0
    font_size: float = 0.0
    char_count: int = 0
    # Row 112: (x, y, tangent angle) at start_offset so an empty layout still
    # has a caret position; None on a degenerate path (mirrors Rust/Swift).
    start: tuple[float, float, float] | None = None
    cluster_ends: list[int] = field(default_factory=list)

    def cursor_pos(self, cursor: int) -> tuple[float, float, float] | None:
        if not self.glyphs:
            return self.start
        if cursor == 0:
            g = self.glyphs[0]
            dx = -math.cos(g.angle) * g.width / 2.0
            dy = -math.sin(g.angle) * g.width / 2.0
            return (g.cx + dx, g.cy + dy, g.angle)
        if cursor >= len(self.glyphs):
            g = self.glyphs[-1]
            right = g.width / 2.0 + g.after
            dx = math.cos(g.angle) * right
            dy = math.sin(g.angle) * right
            return (g.cx + dx, g.cy + dy, g.angle)
        g = self.glyphs[cursor]
        dx = -math.cos(g.angle) * g.width / 2.0
        dy = -math.sin(g.angle) * g.width / 2.0
        return (g.cx + dx, g.cy + dy, g.angle)

    def hit_test(self, x: float, y: float) -> int:
        if not self.glyphs:
            return 0
        c_ends = self.cluster_ends if self.cluster_ends else list(range(1, len(self.glyphs) + 1))
        best_idx = 0
        best_dist = float("inf")
        cs = 0
        for ce in c_ends:
            if cs >= len(self.glyphs) or ce <= cs:
                break
            hi = min(ce, len(self.glyphs))
            if all(g.overflow for g in self.glyphs[cs:hi]):  # not drawn, so not clicked
                cs = ce
                continue
            g_first = self.glyphs[cs]
            g_last = self.glyphs[hi - 1]
            half_b = g_first.width / 2.0
            bx = g_first.cx - math.cos(g_first.angle) * half_b
            by = g_first.cy - math.sin(g_first.angle) * half_b
            half_a = g_last.width / 2.0 + g_last.after
            ax = g_last.cx + math.cos(g_last.angle) * half_a
            ay = g_last.cy + math.sin(g_last.angle) * half_a
            db = math.hypot(x - bx, y - by)
            da = math.hypot(x - ax, y - ay)
            if db < best_dist:
                best_dist = db
                best_idx = cs
            if da < best_dist:
                best_dist = da
                best_idx = ce
            cs = ce
        return best_idx


def layout_path_text(d: tuple, content: str, start_offset: float,
                     font_size: float, measure: Callable[[str], float],
                     spacing: float = 0.0) -> PathTextLayout:
    walk = PathWalk(d)
    total = walk.total
    glyphs: list[PathGlyph] = []
    n = len(content)
    c_ends = [e + 1 for e in grapheme_end_indices(content)]
    if total <= 0.0:
        return PathTextLayout(glyphs=glyphs, total_length=total,
                              font_size=font_size, char_count=n, cluster_ends=c_ends)
    start_arc = start_offset * total
    start = walk.at(start_arc)
    cur_arc = start_arc
    after = shaped_spacing_after_runs([(content, measure)], spacing)
    for i, (cw, sp) in enumerate(zip(letter_widths(content, measure), after)):
        # The letter's own middle, as it is painted: the spacing after it is
        # no part of it (SVG 2, text on a path; TYPE_TOOL.md).
        center_arc = cur_arc + cw / 2.0
        overflow = center_arc < 0.0 or center_arc > total
        cx, cy, angle = walk.at(center_arc)
        glyphs.append(PathGlyph(idx=i, offset=cur_arc, width=cw,
                                cx=cx, cy=cy, angle=angle, overflow=overflow, after=sp))
        cur_arc += cw + sp
    return PathTextLayout(glyphs=glyphs, total_length=total,
                          font_size=font_size, char_count=n, start=start, cluster_ends=c_ends)
