"""Immutable document elements conforming to SVG element types.

All elements are immutable value objects. To modify an element, create a new
one with the desired changes. Element types and attributes follow the SVG 1.1
specification.
"""

from __future__ import annotations

import math
from abc import ABC, abstractmethod
from collections.abc import Iterator
import dataclasses
from dataclasses import dataclass
from enum import Enum


# Geometry constants
FLATTEN_STEPS = 20  # line segments per Bezier curve when flattening paths

# The four-cubic circle's control distance, 4/3 * (sqrt(2) - 1): jas_dioxus's
# `ELLIPSE_KAPPA`, the same literal so the three ports make the same floats.
ELLIPSE_KAPPA = 0.5522847498307933
APPROX_CHAR_WIDTH_FACTOR = 0.6  # average character width as a fraction of font size

# SVG presentation attributes

class Color:
    """Color with support for RGB, HSB, and CMYK color spaces."""

    @staticmethod
    def rgb(r: float, g: float, b: float, a: float = 1.0) -> "Color":
        return RgbColor(r, g, b, a)

    @staticmethod
    def hsb(h: float, s: float, b: float, a: float = 1.0) -> "Color":
        return HsbColor(h, s, b, a)

    @staticmethod
    def cmyk(c: float, m: float, y: float, k: float, a: float = 1.0) -> "Color":
        return CmykColor(c, m, y, k, a)

    @property
    def alpha(self) -> float:
        return self.a

    def with_alpha(self, a: float) -> "Color":
        """Return a copy of this color with the alpha component replaced."""
        raise NotImplementedError

    def to_rgba(self) -> tuple[float, float, float, float]:
        raise NotImplementedError

    def to_hsba(self) -> tuple[float, float, float, float]:
        raise NotImplementedError

    def to_cmyka(self) -> tuple[float, float, float, float, float]:
        raise NotImplementedError

    def to_hex(self) -> str:
        """Convert to 6-char lowercase hex string (no #)."""
        r, g, b, _a = self.to_rgba()
        ri = max(0, min(255, round(r * 255)))
        gi = max(0, min(255, round(g * 255)))
        bi = max(0, min(255, round(b * 255)))
        return f"{ri:02x}{gi:02x}{bi:02x}"

    @staticmethod
    def from_hex(s: str) -> "Color | None":
        """Parse a 6-char hex string (optional single # prefix).
        Returns None on invalid input. Mirrors Rust `Color::from_hex` and Swift `Color.fromHex`.
        """
        if s.startswith("#"):
            s = s[1:]
        # `int` alone also takes a sign, a space and a digit of another script.
        if len(s) != 6 or not all(c in "0123456789abcdefABCDEF" for c in s):
            return None
        ri = int(s[0:2], 16)
        gi = int(s[2:4], 16)
        bi = int(s[4:6], 16)
        return RgbColor(ri / 255.0, gi / 255.0, bi / 255.0)


@dataclass(frozen=True)
class RgbColor(Color):
    """RGBA color with components in [0, 1]."""
    r: float
    g: float
    b: float
    a: float = 1.0

    def with_alpha(self, a: float) -> "RgbColor":
        return RgbColor(self.r, self.g, self.b, a)

    def to_rgba(self) -> tuple[float, float, float, float]:
        return (self.r, self.g, self.b, self.a)

    def to_hsba(self) -> tuple[float, float, float, float]:
        r, g, b = self.r, self.g, self.b
        max_c = max(r, g, b)
        min_c = min(r, g, b)
        delta = max_c - min_c
        brightness = max_c
        saturation = 0.0 if max_c == 0.0 else delta / max_c
        if delta == 0.0:
            hue = 0.0
        elif max_c == r:
            hue = 60.0 * (((g - b) / delta) % 6.0)
        elif max_c == g:
            hue = 60.0 * (((b - r) / delta) + 2.0)
        else:
            hue = 60.0 * (((r - g) / delta) + 4.0)
        if hue < 0.0:
            hue += 360.0
        return (hue, saturation, brightness, self.a)

    def to_cmyka(self) -> tuple[float, float, float, float, float]:
        r, g, b = self.r, self.g, self.b
        k = 1.0 - max(r, g, b)
        if k >= 1.0:
            return (0.0, 0.0, 0.0, 1.0, self.a)
        c = (1.0 - r - k) / (1.0 - k)
        m = (1.0 - g - k) / (1.0 - k)
        y = (1.0 - b - k) / (1.0 - k)
        return (c, m, y, k, self.a)


@dataclass(frozen=True)
class HsbColor(Color):
    """HSB/HSV color. h in [0, 360), s and b in [0, 1]."""
    h: float
    s: float
    b: float
    a: float = 1.0

    def with_alpha(self, a: float) -> "HsbColor":
        return HsbColor(self.h, self.s, self.b, a)

    def to_rgba(self) -> tuple[float, float, float, float]:
        h, s, v = self.h, self.s, self.b
        if s == 0.0:
            return (v, v, v, self.a)
        hi = int(h / 60.0) % 6
        f = h / 60.0 - int(h / 60.0)
        p = v * (1.0 - s)
        q = v * (1.0 - s * f)
        t = v * (1.0 - s * (1.0 - f))
        if hi == 0:
            r, g, b = v, t, p
        elif hi == 1:
            r, g, b = q, v, p
        elif hi == 2:
            r, g, b = p, v, t
        elif hi == 3:
            r, g, b = p, q, v
        elif hi == 4:
            r, g, b = t, p, v
        else:
            r, g, b = v, p, q
        return (r, g, b, self.a)

    def to_hsba(self) -> tuple[float, float, float, float]:
        return (self.h, self.s, self.b, self.a)

    def to_cmyka(self) -> tuple[float, float, float, float, float]:
        r, g, b, a = self.to_rgba()
        return RgbColor(r, g, b, a).to_cmyka()


@dataclass(frozen=True)
class CmykColor(Color):
    """CMYK color with components in [0, 1]."""
    c: float
    m: float
    y: float
    k: float
    a: float = 1.0

    def with_alpha(self, a: float) -> "CmykColor":
        return CmykColor(self.c, self.m, self.y, self.k, a)

    def to_rgba(self) -> tuple[float, float, float, float]:
        r = (1.0 - self.c) * (1.0 - self.k)
        g = (1.0 - self.m) * (1.0 - self.k)
        b = (1.0 - self.y) * (1.0 - self.k)
        return (r, g, b, self.a)

    def to_hsba(self) -> tuple[float, float, float, float]:
        r, g, b, a = self.to_rgba()
        return RgbColor(r, g, b, a).to_hsba()

    def to_cmyka(self) -> tuple[float, float, float, float, float]:
        return (self.c, self.m, self.y, self.k, self.a)


# Convenience constants
Color.BLACK = RgbColor(0.0, 0.0, 0.0)
Color.WHITE = RgbColor(1.0, 1.0, 1.0)


class Visibility(Enum):
    """Per-element visibility mode.

    Ordered from minimum visibility (INVISIBLE) to maximum (PREVIEW)
    by integer value, so ``min(a, b)`` picks the more restrictive of
    two modes — the rule used to combine an element's own visibility
    with the cap inherited from its parent Group or Layer.

    - PREVIEW: the element is fully drawn.
    - OUTLINE: drawn as a thin black outline (stroke 0, no fill).
      Hit detection ignores fill and stroke width. Text is the single
      exception and still renders as PREVIEW.
    - INVISIBLE: not drawn and not hittable.

    In the SVG file: ``display="none"``, or ``jas:visibility="outline"``.
    """
    INVISIBLE = 0
    OUTLINE = 1
    PREVIEW = 2

    def __lt__(self, other: "Visibility") -> bool:
        if not isinstance(other, Visibility):
            return NotImplemented
        return self.value < other.value

    def __le__(self, other: "Visibility") -> bool:
        if not isinstance(other, Visibility):
            return NotImplemented
        return self.value <= other.value


class BlendMode(Enum):
    """Blend mode for compositing an element against its parent layer.

    Values mirror the Opacity panel mode dropdown. Default is ``NORMAL``.
    String values are snake_case for cross-language JSON equivalence
    (match ``opacity.yaml`` mode ids and the BlendMode enum in
    jas_dioxus, JasSwift, jas_ocaml).
    """
    NORMAL       = "normal"
    DARKEN       = "darken"
    MULTIPLY     = "multiply"
    COLOR_BURN   = "color_burn"
    LIGHTEN      = "lighten"
    SCREEN       = "screen"
    COLOR_DODGE  = "color_dodge"
    OVERLAY      = "overlay"
    SOFT_LIGHT   = "soft_light"
    HARD_LIGHT   = "hard_light"
    DIFFERENCE   = "difference"
    EXCLUSION    = "exclusion"
    HUE          = "hue"
    SATURATION   = "saturation"
    COLOR        = "color"
    LUMINOSITY   = "luminosity"


@dataclass(frozen=True)
class Mask:
    """Opacity mask attached to an element. See OPACITY.md § Document model.

    Storage-only in Phase 3a — renderer wiring and the mask UI controls
    (MAKE_MASK_BUTTON, CLIP_CHECKBOX, INVERT_MASK_CHECKBOX, LINK_INDICATOR)
    land in Phase 3b.

    Fields:
      subtree:          artwork whose luminance drives the owning element's alpha.
      clip:             also clip the element to the mask bounds.
      invert:           invert the luminance mapping.
      disabled:         element renders as if no mask were attached; subtree preserved.
      linked:           when true, mask follows element's transform; when false
                        it uses ``unlink_transform`` as its fixed baseline.
      unlink_transform: captured at unlink time; cleared on relink.
    """
    subtree: "Element"
    clip: bool = True
    invert: bool = False
    disabled: bool = False
    linked: bool = True
    unlink_transform: "Transform | None" = None


class FillRule(Enum):
    """How a path's interior is decided where its rings overlap or nest.
    ``NONZERO`` is the default and SVG's; ``EVENODD`` is what a multi-ring
    boolean result needs so its holes stay holes. Values are the canonical
    test-JSON and SVG spellings. Mirrors the Rust ``FillRule``."""
    NONZERO = "nonzero"
    EVENODD = "evenodd"


class LineCap(Enum):
    """SVG stroke-linecap."""
    BUTT = "butt"
    ROUND = "round"
    SQUARE = "square"


class LineJoin(Enum):
    """SVG stroke-linejoin."""
    MITER = "miter"
    ROUND = "round"
    BEVEL = "bevel"


class StrokeAlign(Enum):
    """Stroke alignment relative to the path."""
    CENTER = "center"
    INSIDE = "inside"
    OUTSIDE = "outside"


class Arrowhead(Enum):
    """Arrowhead shape for stroke start/end."""
    NONE = "none"
    SIMPLE_ARROW = "simple_arrow"
    OPEN_ARROW = "open_arrow"
    CLOSED_ARROW = "closed_arrow"
    STEALTH_ARROW = "stealth_arrow"
    BARBED_ARROW = "barbed_arrow"
    HALF_ARROW_UPPER = "half_arrow_upper"
    HALF_ARROW_LOWER = "half_arrow_lower"
    CIRCLE = "circle"
    OPEN_CIRCLE = "open_circle"
    SQUARE = "square"
    OPEN_SQUARE = "open_square"
    DIAMOND = "diamond"
    OPEN_DIAMOND = "open_diamond"
    SLASH = "slash"

    @classmethod
    def from_string(cls, s: str) -> "Arrowhead":
        for member in cls:
            if member.value == s:
                return member
        return cls.NONE

    @property
    def name_str(self) -> str:
        return self.value


class ArrowAlign(Enum):
    """Arrowhead alignment mode."""
    TIP_AT_END = "tip_at_end"
    CENTER_AT_END = "center_at_end"


class GradientType(Enum):
    """Gradient type. See transcripts/GRADIENT.md §Gradient types."""
    LINEAR = "linear"
    RADIAL = "radial"
    FREEFORM = "freeform"


class GradientMethod(Enum):
    """Gradient interpolation / topology method. classic / smooth apply
    to linear/radial; points / lines apply to freeform."""
    CLASSIC = "classic"
    SMOOTH = "smooth"
    POINTS = "points"
    LINES = "lines"


class StrokeSubMode(Enum):
    """Stroke sub-mode: how a gradient on a stroke maps onto the path."""
    WITHIN = "within"
    ALONG = "along"
    ACROSS = "across"


class SpreadMethod(Enum):
    """What a linear or a radial gradient does past its last stop, as SVG's
    `spreadMethod` (GRADIENT.md)."""
    PAD = "pad"
    REFLECT = "reflect"
    REPEAT = "repeat"


@dataclass(frozen=True)
class GradientStop:
    """A single color stop inside a linear/radial gradient.

    Color is stored as a hex string (e.g. "#rrggbb") to match the wire
    format used by the Rust, Swift, and OCaml ports.
    """
    color: str
    location: float
    opacity: float = 100.0
    midpoint_to_next: float = 50.0


@dataclass(frozen=True)
class GradientNode:
    """A single node of a freeform gradient."""
    x: float
    y: float
    color: str
    opacity: float = 100.0
    spread: float = 25.0


@dataclass(frozen=True)
class Gradient:
    """A gradient value usable as a fill or stroke. See GRADIENT.md
    §Document model."""
    type: GradientType = GradientType.LINEAR
    angle: float = 0.0
    aspect_ratio: float = 100.0
    method: GradientMethod = GradientMethod.CLASSIC
    dither: bool = False
    stroke_sub_mode: StrokeSubMode = StrokeSubMode.WITHIN
    stops: tuple[GradientStop, ...] = ()
    nodes: tuple[GradientNode, ...] = ()
    # Where a radial stands: its first half-axis in percent of half the longer
    # side of the box (`aspect_ratio` is the second in percent of the first),
    # its centre and its focus as fractions of the box. No focus is the centre.
    radius: float = 100.0
    center_x: float = 0.5
    center_y: float = 0.5
    focus_x: float | None = None
    focus_y: float | None = None
    spread_method: SpreadMethod = SpreadMethod.PAD

    def placed(self) -> list[tuple[str, float]]:
        """The numbers of a radial's place that are written: each that is not
        its default, and the radius of an oval always. A radial with an
        aspect ratio and no radius is one from before there was a radius
        (`from_before`)."""
        oval = self.type == GradientType.RADIAL and self.aspect_ratio != 100.0
        return [(k, v) for k, v, said in (
            ("radius", self.radius, self.radius != 100.0 or oval),
            ("center_x", self.center_x, self.center_x != 0.5),
            ("center_y", self.center_y, self.center_y != 0.5),
            ("focus_x", self.focus_x, self.focus_x is not None),
            ("focus_y", self.focus_y, self.focus_y is not None),
        ) if said]

    def from_before(self, says_radius: bool) -> "Gradient":
        """This gradient as it was meant. Until 2026-12 a radial's aspect ratio
        was its radius, and nothing drew its angle (GRADIENT.md, *A file from
        before*)."""
        if says_radius or self.type != GradientType.RADIAL or self.aspect_ratio == 100.0:
            return self
        return dataclasses.replace(self, radius=self.aspect_ratio, aspect_ratio=100.0, angle=0.0)

    def to_json(self) -> dict:
        spread = {} if self.spread_method == SpreadMethod.PAD else {"spread_method": self.spread_method.value}
        return {
            **dict(self.placed()),
            **spread,
            "type": self.type.value,
            "angle": self.angle,
            "aspect_ratio": self.aspect_ratio,
            "method": self.method.value,
            "dither": self.dither,
            "stroke_sub_mode": self.stroke_sub_mode.value,
            "stops": [
                {
                    "color": s.color,
                    "opacity": s.opacity,
                    "location": s.location,
                    "midpoint_to_next": s.midpoint_to_next,
                }
                for s in self.stops
            ],
            "nodes": [
                {
                    "x": n.x, "y": n.y,
                    "color": n.color, "opacity": n.opacity, "spread": n.spread,
                }
                for n in self.nodes
            ],
        }

    @classmethod
    def from_json(cls, data: dict) -> "Gradient":
        return cls(
            type=GradientType(data.get("type", "linear")),
            angle=float(data.get("angle", 0)),
            aspect_ratio=float(data.get("aspect_ratio", 100)),
            method=GradientMethod(data.get("method", "classic")),
            dither=bool(data.get("dither", False)),
            stroke_sub_mode=StrokeSubMode(data.get("stroke_sub_mode", "within")),
            **gradient_place(data),
            stops=tuple(
                GradientStop(
                    color=s["color"],
                    location=float(s["location"]),
                    opacity=float(s.get("opacity", 100)),
                    midpoint_to_next=float(s.get("midpoint_to_next", 50)),
                )
                for s in data.get("stops") or []
            ),
            nodes=tuple(
                GradientNode(
                    x=float(n["x"]),
                    y=float(n["y"]),
                    color=n["color"],
                    opacity=float(n.get("opacity", 100)),
                    spread=float(n.get("spread", 25)),
                )
                for n in data.get("nodes") or []
            ),
        ).from_before(says_radius="radius" in data)


def gradient_place(data: dict) -> dict:
    """The fields of a `Gradient` that say where a radial stands and how far a
    gradient goes, out of its JSON. A spread nobody knows is a pad."""
    def number(key: str, default: float | None) -> float | None:
        v = data.get(key)
        if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
            return float(v)
        return default
    spread = data.get("spread_method")
    return {
        "radius": number("radius", 100.0),
        "center_x": number("center_x", 0.5),
        "center_y": number("center_y", 0.5),
        "focus_x": number("focus_x", None),
        "focus_y": number("focus_y", None),
        "spread_method": (
            next((s for s in SpreadMethod if s.value == spread), SpreadMethod.PAD)
            if isinstance(spread, str) else SpreadMethod.PAD
        ),
    }


@dataclass(frozen=True)
class Fill:
    """SVG fill presentation attribute. None means fill='none'."""
    color: Color
    opacity: float = 1.0


@dataclass(frozen=True)
class Stroke:
    """SVG stroke presentation attributes."""
    color: Color
    width: float = 1.0
    linecap: LineCap = LineCap.BUTT
    linejoin: LineJoin = LineJoin.MITER
    opacity: float = 1.0
    miter_limit: float = 10.0
    align: StrokeAlign = StrokeAlign.CENTER
    dash_pattern: tuple[float, ...] = ()
    # When True, per-segment dash and gap lengths flex so a dash is
    # centered on every anchor and a full dash sits at each open path
    # end. When False (default), the dash pattern lays out by exact
    # length along the path. See DASH_ALIGN.md.
    dash_align_anchors: bool = False
    start_arrow: Arrowhead = Arrowhead.NONE
    end_arrow: Arrowhead = Arrowhead.NONE
    start_arrow_scale: float = 100.0
    end_arrow_scale: float = 100.0
    arrow_align: ArrowAlign = ArrowAlign.TIP_AT_END
    # SVG `stroke-dashoffset` in points (0.0 = start at pattern origin).
    # Ignored when `dash_align_anchors` is True (STROKE.md).
    dash_offset: float = 0.0


@dataclass(frozen=True)
class StrokeWidthPoint:
    """A width control point for variable-width stroke profiles."""
    t: float
    width_left: float
    width_right: float


def profile_to_width_points(profile: str, width: float, flipped: bool) -> tuple[StrokeWidthPoint, ...]:
    """Convert a named profile preset to width control points."""
    hw = width / 2.0
    if profile == "taper_both":
        pts = (StrokeWidthPoint(t=0, width_left=0, width_right=0),
               StrokeWidthPoint(t=0.5, width_left=hw, width_right=hw),
               StrokeWidthPoint(t=1, width_left=0, width_right=0))
    elif profile == "taper_start":
        pts = (StrokeWidthPoint(t=0, width_left=0, width_right=0),
               StrokeWidthPoint(t=1, width_left=hw, width_right=hw))
    elif profile == "taper_end":
        pts = (StrokeWidthPoint(t=0, width_left=hw, width_right=hw),
               StrokeWidthPoint(t=1, width_left=0, width_right=0))
    elif profile == "bulge":
        pts = (StrokeWidthPoint(t=0, width_left=hw, width_right=hw),
               StrokeWidthPoint(t=0.5, width_left=hw * 1.5, width_right=hw * 1.5),
               StrokeWidthPoint(t=1, width_left=hw, width_right=hw))
    elif profile == "pinch":
        pts = (StrokeWidthPoint(t=0, width_left=hw, width_right=hw),
               StrokeWidthPoint(t=0.5, width_left=hw * 0.5, width_right=hw * 0.5),
               StrokeWidthPoint(t=1, width_left=hw, width_right=hw))
    else:
        return ()  # "uniform" or unknown
    if flipped:
        return tuple(StrokeWidthPoint(t=1.0 - p.t, width_left=p.width_left,
                                       width_right=p.width_right)
                     for p in reversed(pts))
    return pts


@dataclass(frozen=True)
class Transform:
    """SVG transform as a 2D affine matrix [a b c d e f].

    Represents the matrix:
        | a c e |
        | b d f |
        | 0 0 1 |
    Default is the identity transform.
    """
    a: float = 1.0
    b: float = 0.0
    c: float = 0.0
    d: float = 1.0
    e: float = 0.0
    f: float = 0.0

    @staticmethod
    def translate(tx: float, ty: float) -> "Transform":
        return Transform(e=tx, f=ty)

    @staticmethod
    def scale(sx: float, sy: float | None = None) -> "Transform":
        if sy is None:
            sy = sx
        return Transform(a=sx, d=sy)

    @staticmethod
    def rotate(angle_deg: float) -> "Transform":
        rad = math.radians(angle_deg)
        cos_a = math.cos(rad)
        sin_a = math.sin(rad)
        return Transform(a=cos_a, b=sin_a, c=-sin_a, d=cos_a)

    def apply_point(self, x: float, y: float) -> tuple[float, float]:
        """Apply this transform to a point."""
        return (self.a * x + self.c * y + self.e,
                self.b * x + self.d * y + self.f)

    def inverse(self) -> Transform | None:
        """Return the inverse transform, or None if the matrix is singular."""
        det = self.a * self.d - self.b * self.c
        if abs(det) < 1e-12:
            return None
        inv_det = 1.0 / det
        return Transform(
            a=self.d * inv_det,
            b=-self.b * inv_det,
            c=-self.c * inv_det,
            d=self.a * inv_det,
            e=(self.c * self.f - self.d * self.e) * inv_det,
            f=(self.b * self.e - self.a * self.f) * inv_det,
        )

    @staticmethod
    def shear(kx: float, ky: float) -> "Transform":
        """Shear matrix with horizontal factor kx (x ← x + kx·y) and
        vertical factor ky (y ← y + ky·x)."""
        return Transform(a=1.0, b=ky, c=kx, d=1.0)

    def multiply(self, other: "Transform") -> "Transform":
        """Return self * other — applies other first, then self."""
        return Transform(
            a=self.a * other.a + self.c * other.b,
            b=self.b * other.a + self.d * other.b,
            c=self.a * other.c + self.c * other.d,
            d=self.b * other.c + self.d * other.d,
            e=self.a * other.e + self.c * other.f + self.e,
            f=self.b * other.e + self.d * other.f + self.f,
        )

    def around_point(self, rx: float, ry: float) -> "Transform":
        """Conjugate self around (rx, ry): T(rx, ry) · self · T(-rx, -ry).

        The result, applied to any point, behaves as if self were
        applied with (rx, ry) as the origin. Used by the transform-
        tool family (Scale / Rotate / Shear) to pivot a base
        transform around the user-set reference point.
        """
        pre = Transform.translate(-rx, -ry)
        post = Transform.translate(rx, ry)
        return post.multiply(self).multiply(pre)


# SVG path commands (the 'd' attribute)

@dataclass(frozen=True)
class MoveTo:
    """M x y"""
    x: float
    y: float


@dataclass(frozen=True)
class LineTo:
    """L x y"""
    x: float
    y: float


@dataclass(frozen=True)
class CurveTo:
    """C x1 y1 x2 y2 x y (cubic Bezier)"""
    x1: float
    y1: float
    x2: float
    y2: float
    x: float
    y: float


@dataclass(frozen=True)
class SmoothCurveTo:
    """S x2 y2 x y (smooth cubic Bezier)"""
    x2: float
    y2: float
    x: float
    y: float


@dataclass(frozen=True)
class QuadTo:
    """Q x1 y1 x y (quadratic Bezier)"""
    x1: float
    y1: float
    x: float
    y: float


@dataclass(frozen=True)
class SmoothQuadTo:
    """T x y (smooth quadratic Bezier)"""
    x: float
    y: float


@dataclass(frozen=True)
class ArcTo:
    """A rx ry x-rotation large-arc-flag sweep-flag x y"""
    rx: float
    ry: float
    x_rotation: float
    large_arc: bool
    sweep: bool
    x: float
    y: float


@dataclass(frozen=True)
class ClosePath:
    """Z"""
    pass


# Union type for path commands
PathCommand = MoveTo | LineTo | CurveTo | SmoothCurveTo | QuadTo | SmoothQuadTo | ArcTo | ClosePath


def _inflate_bounds(bbox: tuple[float, float, float, float], stroke: "Stroke | None",
                    closed: bool = True) -> tuple[float, float, float, float]:
    """Expand a box (x, y, w, h) by what the stroke puts outside its path: half of its
    width in the center, nothing inside, all of it outside. An open path has no inside,
    so its stroke is on the middle whatever ``align`` says. Rust ``inflate_bounds``."""
    if stroke is None:
        return bbox
    align = stroke.align if closed else StrokeAlign.CENTER
    out = {StrokeAlign.CENTER: stroke.width / 2.0, StrokeAlign.INSIDE: 0.0,
           StrokeAlign.OUTSIDE: stroke.width}[align]
    return (bbox[0] - out, bbox[1] - out, bbox[2] + 2 * out, bbox[3] + 2 * out)


# SVG Elements

class Element(ABC):
    """Abstract base class for all SVG document elements.

    Elements are immutable. All concrete subclasses use frozen dataclasses.
    """
    locked: bool

    @abstractmethod
    def bounds(self) -> tuple[float, float, float, float]:
        """Return the bounding box as (x, y, width, height)."""
        ...

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        """Geometric bounding box — bbox of the path / shape geometry
        alone, ignoring stroke width and any fill bleed. Align
        operations read it when Use Preview Bounds is off, the default
        per ALIGN.md §Bounding box selection.

        Default implementation falls back to bounds() — correct for
        text-like variants that carry no stroke. Shape variants
        override to skip stroke inflation.
        """
        return self.bounds()


@dataclass(frozen=True)
class Line(Element):
    """SVG <line> element."""
    x1: float
    y1: float
    x2: float
    y2: float
    stroke: Stroke | None = None
    width_points: tuple[StrokeWidthPoint, ...] = ()
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    stroke_gradient: Gradient | None = None
    name: str | None = None
    # Stable, opaque element identity. Additive: None means the element
    # has no id yet, so every existing document remains valid. Where the
    # tree-path encodes *where* an element sits, the id names *which*
    # element it is, surviving reorder and edit. A plain string so it
    # serializes and compares identically across all five implementations.
    # Round-trips through test_json (emitted only when set, so id-less
    # elements stay byte-identical). See VISION.md §6.2.
    id: str | None = None

    def bounds(self) -> tuple[float, float, float, float]:
        min_x = min(self.x1, self.x2)
        min_y = min(self.y1, self.y2)
        return _inflate_bounds(
            (min_x, min_y, abs(self.x2 - self.x1), abs(self.y2 - self.y1)),
            self.stroke, closed=False)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        min_x = min(self.x1, self.x2)
        min_y = min(self.y1, self.y2)
        return (min_x, min_y, abs(self.x2 - self.x1), abs(self.y2 - self.y1))


@dataclass(frozen=True)
class Rect(Element):
    """SVG <rect> element."""
    x: float
    y: float
    width: float
    height: float
    rx: float = 0.0
    ry: float = 0.0
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    fill_gradient: Gradient | None = None
    stroke_gradient: Gradient | None = None
    name: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None

    def bounds(self) -> tuple[float, float, float, float]:
        return _inflate_bounds((self.x, self.y, self.width, self.height), self.stroke)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        return (self.x, self.y, self.width, self.height)


@dataclass(frozen=True)
class Circle(Element):
    """SVG <circle> element."""
    cx: float
    cy: float
    r: float
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    fill_gradient: Gradient | None = None
    stroke_gradient: Gradient | None = None
    name: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None

    def bounds(self) -> tuple[float, float, float, float]:
        return _inflate_bounds(
            (self.cx - self.r, self.cy - self.r, self.r * 2, self.r * 2),
            self.stroke)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        return (self.cx - self.r, self.cy - self.r, self.r * 2, self.r * 2)


@dataclass(frozen=True)
class Ellipse(Element):
    """SVG <ellipse> element."""
    cx: float
    cy: float
    rx: float
    ry: float
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    fill_gradient: Gradient | None = None
    stroke_gradient: Gradient | None = None
    name: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None

    def bounds(self) -> tuple[float, float, float, float]:
        return _inflate_bounds(
            (self.cx - self.rx, self.cy - self.ry, self.rx * 2, self.ry * 2),
            self.stroke)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        return (self.cx - self.rx, self.cy - self.ry, self.rx * 2, self.ry * 2)


@dataclass(frozen=True)
class Polyline(Element):
    """SVG <polyline> element (open shape of straight segments)."""
    points: tuple[tuple[float, float], ...]
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    fill_gradient: Gradient | None = None
    stroke_gradient: Gradient | None = None
    name: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None

    def bounds(self) -> tuple[float, float, float, float]:
        if not self.points:
            return (0, 0, 0, 0)
        xs = [p[0] for p in self.points]
        ys = [p[1] for p in self.points]
        min_x, min_y = min(xs), min(ys)
        return _inflate_bounds(
            (min_x, min_y, max(xs) - min_x, max(ys) - min_y), self.stroke,
            closed=False)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        if not self.points:
            return (0, 0, 0, 0)
        xs = [p[0] for p in self.points]
        ys = [p[1] for p in self.points]
        min_x, min_y = min(xs), min(ys)
        return (min_x, min_y, max(xs) - min_x, max(ys) - min_y)


@dataclass(frozen=True)
class Polygon(Element):
    """SVG <polygon> element (closed shape of straight segments)."""
    points: tuple[tuple[float, float], ...]
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    fill_gradient: Gradient | None = None
    stroke_gradient: Gradient | None = None
    name: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None

    def bounds(self) -> tuple[float, float, float, float]:
        if not self.points:
            return (0, 0, 0, 0)
        xs = [p[0] for p in self.points]
        ys = [p[1] for p in self.points]
        min_x, min_y = min(xs), min(ys)
        return _inflate_bounds(
            (min_x, min_y, max(xs) - min_x, max(ys) - min_y), self.stroke)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        if not self.points:
            return (0, 0, 0, 0)
        xs = [p[0] for p in self.points]
        ys = [p[1] for p in self.points]
        min_x, min_y = min(xs), min(ys)
        return (min_x, min_y, max(xs) - min_x, max(ys) - min_y)


@dataclass(frozen=True)
class Path(Element):
    """SVG <path> element defined by path commands (the 'd' attribute)."""
    d: tuple[PathCommand, ...]
    fill: Fill | None = None
    stroke: Stroke | None = None
    width_points: tuple[StrokeWidthPoint, ...] = ()
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    fill_gradient: Gradient | None = None
    stroke_gradient: Gradient | None = None
    name: str | None = None
    # Active brush reference as "<library_slug>/<brush_slug>", or None
    # for plain native-stroke. Consumed by the canvas renderer's brush
    # dispatch. See transcripts/BRUSHES.md §Stroke styling interaction.
    stroke_brush: str | None = None
    # Per-instance brush parameter overrides as compact JSON.
    stroke_brush_overrides: str | None = None
    # Optional jas:tool-origin tag identifying the tool that produced
    # this element. Blob Brush sets "blob_brush" on its commits so
    # subsequent sweeps can merge / erase into the same element.
    # Preserved by mutations; optional on export. See
    # BLOB_BRUSH_TOOL.md §Fill and stroke.
    tool_origin: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None
    # The carried fill rule, part of what a path MEANS: a multi-ring boolean
    # result needs evenodd to keep its holes. Last, so no positional
    # construction moves. Mirrors the Rust ``PathElem::fill_rule``.
    fill_rule: FillRule = FillRule.NONZERO

    def bounds(self) -> tuple[float, float, float, float]:
        return _inflate_bounds(_path_bounds(self.d), self.stroke, is_closed_path(self.d))

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        return _path_bounds(self.d)


def _cubic_extrema(p0: float, p1: float, p2: float, p3: float) -> list[float]:
    """Return the t-values in (0,1) where a cubic Bezier is at an extremum.

    The derivative of the cubic B(t) = (1-t)^3*p0 + 3(1-t)^2*t*p1 +
    3(1-t)*t^2*p2 + t^3*p3 is a quadratic at^2 + bt + c where:
      a = -3p0 + 9p1 - 9p2 + 3p3
      b =  6p0 - 12p1 + 6p2
      c = -3p0 + 3p1
    """
    a = -3*p0 + 9*p1 - 9*p2 + 3*p3
    b = 6*p0 - 12*p1 + 6*p2
    c = -3*p0 + 3*p1
    ts: list[float] = []
    if abs(a) < 1e-12:
        if abs(b) > 1e-12:
            t = -c / b
            if 0 < t < 1:
                ts.append(t)
    else:
        disc = b*b - 4*a*c
        if disc >= 0:
            sq = math.sqrt(disc)
            for t in ((-b + sq) / (2*a), (-b - sq) / (2*a)):
                if 0 < t < 1:
                    ts.append(t)
    return ts


def _quadratic_extremum(p0: float, p1: float, p2: float) -> list[float]:
    """Return the t-value in (0,1) where a quadratic Bezier is at an extremum."""
    denom = p0 - 2*p1 + p2
    if abs(denom) < 1e-12:
        return []
    t = (p0 - p1) / denom
    return [t] if 0 < t < 1 else []


def _cubic_eval(p0: float, p1: float, p2: float, p3: float, t: float) -> float:
    """Evaluate cubic Bezier at parameter t."""
    u = 1 - t
    return u*u*u*p0 + 3*u*u*t*p1 + 3*u*t*t*p2 + t*t*t*p3


def _quadratic_eval(p0: float, p1: float, p2: float, t: float) -> float:
    """Evaluate quadratic Bezier at parameter t."""
    u = 1 - t
    return u*u*p0 + 2*u*t*p1 + t*t*p2


def _arc_extrema_points(
    x0: float, y0: float,
    rx: float, ry: float, x_rotation_deg: float,
    large_arc: bool, sweep: bool,
    x: float, y: float,
) -> list[tuple[float, float]]:
    """Candidate (x, y) extrema for an SVG arc: the two endpoints plus any
    cardinal-tangent points of the underlying ellipse that fall within the
    arc's actual sweep range. Used by path bounds to fix the "ArcTo bbox
    skips the peak" gap. Degenerate arcs (zero radius) collapse to the
    endpoint pair. SVG 1.1 §F.6 endpoint-to-center parameterization.

    Mirrors jas_dioxus geometry/element.rs::arc_extrema_points exactly so
    path bounds are byte-equivalent across all apps (gated by the
    element_bounds conformance corpus)."""
    if abs(rx) < 1e-12 or abs(ry) < 1e-12:
        return [(x0, y0), (x, y)]
    two_pi = 2.0 * math.pi
    phi = math.radians(x_rotation_deg)
    cos_phi = math.cos(phi)
    sin_phi = math.sin(phi)

    dx = (x0 - x) / 2.0
    dy = (y0 - y) / 2.0
    x1p = cos_phi * dx + sin_phi * dy
    y1p = -sin_phi * dx + cos_phi * dy
    rx_eff = abs(rx)
    ry_eff = abs(ry)
    lam = (x1p * x1p) / (rx_eff * rx_eff) + (y1p * y1p) / (ry_eff * ry_eff)
    if lam > 1.0:
        s = math.sqrt(lam)
        rx_eff *= s
        ry_eff *= s
    sign = -1.0 if large_arc == sweep else 1.0
    num = max(
        rx_eff * rx_eff * ry_eff * ry_eff
        - rx_eff * rx_eff * y1p * y1p
        - ry_eff * ry_eff * x1p * x1p,
        0.0,
    )
    den = rx_eff * rx_eff * y1p * y1p + ry_eff * ry_eff * x1p * x1p
    factor = 0.0 if den < 1e-12 else sign * math.sqrt(num / den)
    cxp = factor * (rx_eff * y1p) / ry_eff
    cyp = -factor * (ry_eff * x1p) / rx_eff
    cx_arc = cos_phi * cxp - sin_phi * cyp + (x0 + x) / 2.0
    cy_arc = sin_phi * cxp + cos_phi * cyp + (y0 + y) / 2.0

    theta1 = math.atan2((y1p - cyp) / ry_eff, (x1p - cxp) / rx_eff)
    theta2 = math.atan2((-y1p - cyp) / ry_eff, (-x1p - cxp) / rx_eff)
    delta = theta2 - theta1
    if not sweep and delta > 0.0:
        delta -= two_pi
    elif sweep and delta < 0.0:
        delta += two_pi

    tx = math.atan2(-ry_eff * sin_phi, rx_eff * cos_phi)
    ty = math.atan2(ry_eff * cos_phi, rx_eff * sin_phi)
    candidates = (tx, tx + math.pi, ty, ty + math.pi)

    def in_sweep(t: float) -> bool:
        dt = t - theta1
        if delta >= 0.0:
            while dt < 0.0:
                dt += two_pi
            while dt > two_pi:
                dt -= two_pi
            return dt <= delta + 1e-9
        else:
            while dt > 0.0:
                dt -= two_pi
            while dt < -two_pi:
                dt += two_pi
            return dt >= delta - 1e-9

    points = [(x0, y0), (x, y)]
    for t in candidates:
        if in_sweep(t):
            px = cx_arc + rx_eff * cos_phi * math.cos(t) - ry_eff * sin_phi * math.sin(t)
            py = cy_arc + rx_eff * sin_phi * math.cos(t) + ry_eff * cos_phi * math.sin(t)
            points.append((px, py))
    return points


def _path_bounds(d) -> tuple[float, float, float, float]:
    """Compute tight bounds by finding Bezier extrema."""
    xs: list[float] = []
    ys: list[float] = []
    cx, cy = 0.0, 0.0  # current point
    sx, sy = 0.0, 0.0  # subpath start (for ClosePath)
    prev_x2, prev_y2 = 0.0, 0.0  # previous CurveTo control point (for Smooth)
    prev_cmd = None
    for cmd in d:
        match cmd:
            case MoveTo(x, y):
                xs.append(x); ys.append(y)
                cx, cy = x, y
                sx, sy = x, y
            case LineTo(x, y):
                xs.append(x); ys.append(y)
                cx, cy = x, y
            case CurveTo(x1, y1, x2, y2, x, y):
                # Endpoints
                xs.extend((cx, x)); ys.extend((cy, y))
                # Extrema
                for t in _cubic_extrema(cx, x1, x2, x):
                    xs.append(_cubic_eval(cx, x1, x2, x, t))
                for t in _cubic_extrema(cy, y1, y2, y):
                    ys.append(_cubic_eval(cy, y1, y2, y, t))
                prev_x2, prev_y2 = x2, y2
                cx, cy = x, y
            case SmoothCurveTo(x2, y2, x, y):
                # Reflected control point
                if isinstance(prev_cmd, (CurveTo, SmoothCurveTo)):
                    rx1, ry1 = 2*cx - prev_x2, 2*cy - prev_y2
                else:
                    rx1, ry1 = cx, cy
                xs.extend((cx, x)); ys.extend((cy, y))
                for t in _cubic_extrema(cx, rx1, x2, x):
                    xs.append(_cubic_eval(cx, rx1, x2, x, t))
                for t in _cubic_extrema(cy, ry1, y2, y):
                    ys.append(_cubic_eval(cy, ry1, y2, y, t))
                prev_x2, prev_y2 = x2, y2
                cx, cy = x, y
            case QuadTo(x1, y1, x, y):
                xs.extend((cx, x)); ys.extend((cy, y))
                for t in _quadratic_extremum(cx, x1, x):
                    xs.append(_quadratic_eval(cx, x1, x, t))
                for t in _quadratic_extremum(cy, y1, y):
                    ys.append(_quadratic_eval(cy, y1, y, t))
                cx, cy = x, y
            case SmoothQuadTo(x, y):
                xs.append(x); ys.append(y)
                cx, cy = x, y
            case ArcTo(rx, ry, x_rotation, large_arc, sweep, x, y):
                for px, py in _arc_extrema_points(
                    cx, cy, rx, ry, x_rotation, large_arc, sweep, x, y
                ):
                    xs.append(px); ys.append(py)
                cx, cy = x, y
            case ClosePath():
                cx, cy = sx, sy
        prev_cmd = cmd
    if not xs:
        return (0, 0, 0, 0)
    min_x, min_y = min(xs), min(ys)
    return (min_x, min_y, max(xs) - min_x, max(ys) - min_y)


def _percent(scale: str) -> float:
    """A scale as the Character panel writes it; 1 where none is, does not read,
    or is non-positive / non-finite."""
    try:
        v = float(scale)
    except ValueError:
        return 1.0
    return v / 100 if math.isfinite(v) and v > 0 else 1.0


@dataclass(frozen=True)
class Text(Element):
    """SVG <text> element.

    When width and height are set (> 0), the text wraps within that area
    (area text). Otherwise it is point text (single line).

    The 11 Character-panel attribute fields (``text_transform``,
    ``font_variant``, ``baseline_shift``, ``line_height``,
    ``letter_spacing``, ``xml_lang``, ``aa_mode``, ``rotate``,
    ``horizontal_scale``, ``vertical_scale``, ``kerning``) mirror the
    Rust ``TextElem`` shape. Empty string means "omit / inherit
    default" per CHARACTER.md's identity-omission rule.

    Carries an ordered, non-empty ``tspans`` tuple per TSPAN.md.
    Invariant at construction time: ``concat_content(tspans) ==
    content``; ``__post_init__`` derives a single-tspan tuple from
    ``content`` when the caller omits the field. Record-updates that
    only change ``content`` currently leave ``tspans`` stale — call
    ``sync_tspans_from_content`` when consistency is required.
    """
    x: float
    y: float
    content: str
    font_family: str = "sans-serif"
    font_size: float = 16.0
    font_weight: str = "normal"
    font_style: str = "normal"
    text_decoration: str = "none"
    text_transform: str = ""
    font_variant: str = ""
    baseline_shift: str = ""
    line_height: str = ""
    letter_spacing: str = ""
    xml_lang: str = ""
    aa_mode: str = ""
    rotate: str = ""
    horizontal_scale: str = ""
    vertical_scale: str = ""
    kerning: str = ""
    # SVG `text-anchor` for POINT text: which point of each line sits at `x`.
    # Empty = `start` (the default); `"middle"` or `"end"` otherwise. Area text
    # aligns inside its box through the paragraph `text-align` and ignores this.
    # Mirrors Rust `TextElem::text_anchor` (PARAGRAPH.md §Storage).
    text_anchor: str = ""
    width: float = 0.0
    height: float = 0.0
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    name: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None
    # Sentinel default: an empty tuple means "derive from content in
    # __post_init__". Late-import avoids the geometry.element <->
    # geometry.tspan circular dep.
    tspans: tuple = ()

    def __post_init__(self):
        if not self.tspans:
            from geometry.tspan import tspans_from_content
            object.__setattr__(self, "tspans", tspans_from_content(self.content))

    @property
    def is_area_text(self) -> bool:
        return self.width > 0 and self.height > 0

    def anchor_shift(self, line_width: float) -> float:
        """How far a line ``line_width`` wide starts LEFT of ``x`` under this
        element's anchor: ``0`` for start, ``-w/2`` for middle, ``-w`` for end.
        Always ``0`` for area text. Mirrors Rust ``TextElem::anchor_shift``.
        """
        if self.is_area_text:
            return 0.0
        if self.text_anchor == "middle":
            return -line_width / 2.0
        if self.text_anchor == "end":
            return -line_width
        return 0.0

    def render_is_flat(self) -> bool:
        """Returns ``True`` when every tspan can be rendered by the
        flat / paragraph-aware fast path:

        - Empty paragraph wrappers (``jas_role == "paragraph"``) are
          metadata only — ``build_segments_from_text`` reads them; their
          character-level fields are ignored at render time, so an
          empty wrapper never forces the segmented path.
        - Body tspans (no ``jas_role``) must carry no character-level
          overrides; otherwise the per-tspan font / decoration / dx /
          transform must go through the segmented draw path.

        Without this, the moment the Paragraph panel inserts an empty
        wrapper before existing flat content, the renderer flips to
        the segmented path (single-line) and the paragraph collapses
        visually. Mirrors ``jas_dioxus/.../TextElem::render_is_flat``
        and ``JasSwift/.../renderIsFlat``.
        """
        for t in self.tspans:
            if t.jas_role == "paragraph":
                if t.content:
                    return False
            else:
                if not t.has_no_overrides():
                    return False
        return True

    def measure_line_widths(self, lines: list[str]) -> list[float]:
        """Measure each line with Qt's ``QFontMetricsF`` when a
        ``QGuiApplication`` is running, else the ``APPROX_CHAR_WIDTH_FACTOR``
        stub (constructing ``QFontMetricsF`` without a ``QGuiApplication``
        aborts the process inside ``QFontDatabase`` rather than raising
        ``RuntimeError``). Shared by ``bounds`` and the point-text bounds
        conformance test so both always read the same measurer.
        """
        try:
            from PySide6.QtGui import QFont, QFontMetricsF, QGuiApplication
            if isinstance(QGuiApplication.instance(), QGuiApplication):
                font = QFont(self.font_family, int(self.font_size))
                if self.font_weight == "bold":
                    font.setBold(True)
                if self.font_style == "italic":
                    font.setItalic(True)
                fm = QFontMetricsF(font)
                return [fm.horizontalAdvance(l) for l in lines]
        except (ImportError, RuntimeError):
            pass
        return [len(l) * self.font_size * APPROX_CHAR_WIDTH_FACTOR
                for l in lines]

    def _baseline_shift(self) -> tuple[float, float]:
        """Parse Character-panel ``baseline_shift`` -> ``(size_scale, dy)``
        matching Rust ``baseline_shift`` and Swift ``parseBaselineShift``."""
        s = self.baseline_shift.strip()
        if s == "super":
            return (0.7, -self.font_size * 0.35)
        if s == "sub":
            return (0.7, self.font_size * 0.2)
        if s:
            try:
                v = float(s.removesuffix("pt").strip())
                if math.isfinite(v):
                    return (1.0, -v)
            except ValueError:
                pass
        return (1.0, 0.0)

    def _leading(self, size: float) -> float:
        """Distance between baselines for an element drawn at ``size``."""
        wrapper = next((t for t in self.tspans if t.jas_role == "paragraph"), None)
        try:
            return float(self.line_height.strip().removesuffix("pt"))
        except ValueError:
            auto = wrapper.jas_auto_leading if wrapper else None
            return size * (120 if auto is None else auto) / 100

    def _point_text_height(self, lines: int) -> float:
        """From ``y`` to 0.2 of the size under the last baseline (TYPE_TOOL.md
        "Where the lines and the caret are"). Mirrors Rust ``point_text_height``."""
        scale, _ = self._baseline_shift()
        size = self.font_size * scale
        wrapper = next((t for t in self.tspans if t.jas_role == "paragraph"), None)
        leading = self._leading(size)
        if wrapper is None:
            return self.font_size + (lines - 1) * leading
        # Paragraphs have space between them. No line of a point text wraps, so
        # how wide its letters are changes nothing here.
        from algorithms.text_layout import build_paragraph_segments, layout_with_paragraphs
        segments = build_paragraph_segments(self.tspans, self.content, False)
        layout = layout_with_paragraphs(self.content, 0.0, leading, segments, lambda s: 0.0)
        return layout.lines[-1].top + self.font_size

    def face_measurer(self, family: str, weight: str, style: str, size: float):
        """Measure text in the given face, matching ``measure_line_widths``."""
        try:
            from PySide6.QtGui import QFont, QFontMetricsF, QGuiApplication
            if isinstance(QGuiApplication.instance(), QGuiApplication):
                font = QFont(family, int(size))
                if weight == "bold":
                    font.setBold(True)
                if style in ("italic", "oblique"):
                    font.setItalic(True)
                fm = QFontMetricsF(font)
                return fm.horizontalAdvance
        except (ImportError, RuntimeError):
            pass
        return lambda s: len(s) * size * APPROX_CHAR_WIDTH_FACTOR

    def bounds(self) -> tuple[float, float, float, float]:
        if self.is_area_text:
            return (self.x, self.y, self.width, self.height)
        from algorithms.text_layout import moved_letters_box
        moved = moved_letters_box(self, self.face_measurer)
        if moved is not None:
            left, top, width, height = moved
            return (self.x + left, self.y + top, width, height)
        # Treat self.y as the top of the run (matching the in-place
        # editor's rendering of (e.x, e.y) at the layout origin). Each line
        # sits at `x + anchor_shift(its width)`. One anchor governs every
        # line, so the union of the line boxes is the widest line's box:
        # `(x + anchor_shift(wmax), wmax)`. The width is `wmax` itself,
        # never `right - left`: `(x + w) - x` is not `w` at the last bit
        # (row 414), and under the default anchor this is exactly the old
        # `(x, widest line)` box. Same formula as Rust and Swift.
        lines = self.content.split('\n') if self.content else [""]
        wmax = max(self.measure_line_widths(lines))
        scale, dy = self._baseline_shift()
        top_shift = 0.8 * self.font_size * (1.0 - scale) + dy
        v_scale = _percent(self.vertical_scale)
        height = self._point_text_height(len(lines)) * v_scale
        return (self.x + self.anchor_shift(wmax), self.y + top_shift * v_scale, wmax, height)


@dataclass(frozen=True)
class TextPath(Element):
    """SVG <text><textPath> element — text rendered along a path.

    See ``Text`` for the 11 Character-panel attribute fields and the
    ``tspans`` invariant.
    """
    d: tuple[MoveTo | LineTo | CurveTo | QuadTo | SmoothCurveTo
             | SmoothQuadTo | ArcTo | ClosePath, ...] = ()
    name: str | None = None
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    id: str | None = None
    content: str = "Lorem Ipsum"
    start_offset: float = 0.0
    font_family: str = "sans-serif"
    font_size: float = 16.0
    font_weight: str = "normal"
    font_style: str = "normal"
    text_decoration: str = "none"
    text_transform: str = ""
    font_variant: str = ""
    baseline_shift: str = ""
    line_height: str = ""
    letter_spacing: str = ""
    xml_lang: str = ""
    aa_mode: str = ""
    rotate: str = ""
    horizontal_scale: str = ""
    vertical_scale: str = ""
    kerning: str = ""
    # SVG `text-anchor` for text along a path: empty = `start` (default),
    # `"middle"` or `"end"` otherwise. Mirrors Rust `TextPathElem::text_anchor`.
    text_anchor: str = ""
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    tspans: tuple = ()

    def __post_init__(self):
        if not self.tspans:
            from geometry.tspan import tspans_from_content
            object.__setattr__(self, "tspans", tspans_from_content(self.content))

    def anchor_shift(self, advance: float) -> float:
        """How far along the path the text shifts from `start_offset * total`
        under this element's anchor: `0` for start, `-advance / 2` for middle,
        `-advance` for end. Mirrors Rust `TextPathElem::anchor_shift`.
        """
        if self.text_anchor == "middle":
            return -advance / 2.0
        if self.text_anchor == "end":
            return -advance
        return 0.0

    def start_arc(self, total: float, advance: float) -> float:
        """Starting arc length along a path of length `total` for text of total
        `advance`: `start_offset * total + anchor_shift(advance)`. May be
        negative when a centred or end-anchored line begins before the path.
        Mirrors Rust `TextPathElem::start_arc`.
        """
        return self.start_offset * total + self.anchor_shift(advance)

    def bounds(self) -> tuple[float, float, float, float]:
        # Approximate from path bounds
        return _inflate_bounds(_path_bounds(self.d), self.stroke)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        return _path_bounds(self.d)


@dataclass(frozen=True)
class Group(Element):
    """SVG <g> element."""
    children: tuple[Element, ...] = ()
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None
    name: str | None = None
    # Opacity panel "Page Isolated Blending" flag. Storage-only in Phase 2;
    # renderer support is deferred. Inherited by Layer.
    isolated_blending: bool = False
    # Opacity panel "Page Knockout Group" flag. Storage-only in Phase 2;
    # renderer support is deferred. Inherited by Layer.
    knockout_group: bool = False
    # Stable, opaque element identity. See Line.id. Additive: None = no id.
    # Inherited by Layer.
    id: str | None = None

    def bounds(self) -> tuple[float, float, float, float]:
        if not self.children:
            return (0, 0, 0, 0)
        all_bounds = [box_in_parent(c, c.bounds()) for c in self.children]
        min_x = min(b[0] for b in all_bounds)
        min_y = min(b[1] for b in all_bounds)
        max_x = max(b[0] + b[2] for b in all_bounds)
        max_y = max(b[1] + b[3] for b in all_bounds)
        return (min_x, min_y, max_x - min_x, max_y - min_y)

    def geometric_bounds(self) -> tuple[float, float, float, float]:
        if not self.children:
            return (0, 0, 0, 0)
        all_bounds = [box_in_parent(c, c.geometric_bounds()) for c in self.children]
        min_x = min(b[0] for b in all_bounds)
        min_y = min(b[1] for b in all_bounds)
        max_x = max(b[0] + b[2] for b in all_bounds)
        max_y = max(b[1] + b[3] for b in all_bounds)
        return (min_x, min_y, max_x - min_x, max_y - min_y)


@dataclass(frozen=True)
class Layer(Group):
    """A top-level container.

    After the Layer.name → common-name merge, Layer carries no extra
    fields beyond Group. The Layer/Group distinction survives at the
    type level so the layers panel can still tell "top-level
    container" from "nested container", and so the SVG codec can
    emit ``inkscape:groupmode="layer"`` for Layers only.

    ``color`` (STATUS-jas row 53(b)) is the layer's own optional colour, a
    lowercase ``#rrggbb``; None means the layer has none, and no reader
    invents one (the Layers row falls back to the selection colour). Layer
    Options writes it; Group has no such field.
    """
    color: str | None = None


def normalize_layer_color(v) -> str | None:
    """A layer colour as stored: ``#rrggbb`` lowercased, or None for
    anything else (absent, empty, a name, a short form). Every codec reads
    through this, so an unparsable value drops the colour and keeps the
    layer. Mirrors Rust ``normalize_layer_color`` and Swift
    ``normalizeLayerColor``."""
    if not isinstance(v, str) or len(v) != 7 or v[0] != "#":
        return None
    hexpart = v[1:]
    if not all(c in "0123456789abcdefABCDEF" for c in hexpart):
        return None
    return "#" + hexpart.lower()


# ─── Reference resolution seam ─────────────────────────────────
# REFERENCE_GRAPH.md §2.1. A by-id reference to another element's
# stable id, resolved through an ElementResolver at evaluate time
# (never stored as a hard pointer), so a reference survives
# insert / delete / reorder of its target.

# An ElementRef is just the target element's stable id. A plain `str`
# alias keeps it serialization- and comparison-identical across all
# five implementations (Rust wraps it in a transparent newtype;
# Python uses the bare string and relies on sorted-id determinism).
ElementRef = str


@dataclass(frozen=True)
class ConceptDef:
    """A resolved concept definition the geometry layer needs to evaluate a
    ``GeneratedElem``: the generator expression and whether its point list
    closes into a polygon (CONCEPTS.md). Mirrors the Rust ``ConceptDef``."""
    generator: str
    closed: bool


class ElementResolver:
    """Resolves a stable element id to the element it currently names.

    Lets the geometry layer evaluate by-id references without depending
    on Model / Document. Phase 1 backs this with a rebuild-on-demand
    resolver; the persistent-incremental index is Phase 4
    (REFERENCE_GRAPH.md §2.4). Mirrors the Rust ``ElementResolver``
    trait — a ``resolve`` method, plus a defaulted ``resolve_concept``.
    """

    def resolve(self, ref: "ElementRef") -> "Element | None":
        raise NotImplementedError

    def resolve_concept(self, concept_id: str) -> "ConceptDef | None":
        """Resolve a concept pack by id from the workspace registry
        (CONCEPTS.md). Defaulted to ``None`` so resolver-unaware paths (and
        tests with no concept registry) treat a ``GeneratedElem`` as empty,
        never an error. Mirrors the Rust ``ElementResolver::resolve_concept``."""
        return None


class Within(ElementResolver):
    """The resolver inside an original: everything ``outside`` resolves, but
    for the original being read, so one that draws itself stops there. Mirrors
    Rust ``Within``."""

    def __init__(self, outside: ElementResolver, original: ElementRef) -> None:
        self.outside, self.original = outside, original

    def resolve(self, id: ElementRef) -> "Element | None":
        return None if id == self.original else self.outside.resolve(id)

    def resolve_concept(self, concept_id: str):
        return self.outside.resolve_concept(concept_id)


class NullResolver(ElementResolver):
    """A resolver that resolves nothing. Used on the resolver-unaware
    call paths (and wherever no live references are present) so existing
    geometry behavior is unchanged: a reference resolved through it is
    treated as dangling. Mirrors the Rust ``NullResolver``."""

    def resolve(self, ref: "ElementRef") -> "Element | None":
        return None


# The cycle-guard set threaded through evaluation. Carried as an
# explicit parameter (never instance / thread state) so all five apps
# break reference cycles identically (REFERENCE_GRAPH.md §3). A plain
# ``set[str]`` here; the Rust port uses a BTreeSet for the same role.
VisitSet = set


# ─── LiveElement framework ─────────────────────────────────────
# See transcripts/BOOLEAN.md § Live element framework. CompoundShape
# is the first conformer (non-destructive boolean over an operand
# tree). Future Live Effects (drop shadow, blend, ...) add a new
# subclass of LiveElement.

class CompoundOperation(Enum):
    """Which boolean operation a CompoundShape evaluates to. Only
    the four Shape Mode operations can be compound."""
    UNION = "union"
    SUBTRACT_FRONT = "subtract_front"
    INTERSECTION = "intersection"
    EXCLUDE = "exclude"


class LiveElement(Element):
    """Abstract base for non-destructive element kinds that store
    source inputs and evaluate them on demand. Subclasses implement
    ``bounds`` and any kind-specific rendering.

    See BOOLEAN.md § Live element framework.
    """

    def dependencies(self) -> list["ElementRef"]:
        """Stable-id inputs reached by reference rather than containment,
        in deterministic order. Default empty: containment kinds (e.g.
        ``CompoundShape``) own their inputs and expose them as operands.
        The reference-graph index reads this; it is the only by-id edge
        source. Mirrors the Rust ``LiveElement::dependencies`` default.
        See REFERENCE_GRAPH.md §1.1.
        """
        return []


@dataclass(frozen=True)
class CompoundShape(LiveElement):
    """A live, non-destructive boolean element: stores the operation
    and its operand tree; evaluates to a polygon set on demand.
    See BOOLEAN.md § Compound shape data model.
    """
    operation: CompoundOperation = CompoundOperation.UNION
    operands: tuple[Element, ...] = ()
    # Stable id, mirroring the Rust CompoundShape's ``common`` id. A
    # compound is a first-class element that can be a reference target
    # (REFERENCE_GRAPH.md §4) and must be stampable by assign_id, so it
    # needs its own id. None by default.
    id: str | None = None
    # The user-visible name (SVG inkscape:label), as every element has.
    name: str | None = None
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None

    def evaluate(self, precision: float):
        """Flatten operands to polygon sets, apply the boolean
        operation, return the result. Pure — no cache today.

        Convenience wrapper that resolves no references (a compound's
        operands are owned, not referenced); see ``evaluate_with`` for
        the resolver-aware form used when an operand subtree may contain
        by-id references.
        """
        return self.evaluate_with(precision, NullResolver(), set())

    def evaluate_with(self, precision: float, resolver: ElementResolver,
                      visiting: set):
        """Resolver-aware evaluation: flattens each operand where the compound
        sees it, through the operand's own transform (threading the resolver +
        cycle-guard set so a referenced operand resolves through
        ``resolver``), then applies the boolean operation.
        Mirrors the Rust ``CompoundShape::evaluate_with``.
        """
        from geometry.live import (
            apply_operation, element_to_placed_polygon_set_with)
        operand_sets = [
            element_to_placed_polygon_set_with(op, precision, resolver, visiting)
            for op in self.operands
        ]
        return apply_operation(self.operation, operand_sets)

    def bounds(self) -> tuple[float, float, float, float]:
        """Bounding box of the evaluated geometry."""
        from geometry.live import DEFAULT_PRECISION, bounds_of_polygon_set
        return bounds_of_polygon_set(self.evaluate(DEFAULT_PRECISION))

    def expand(self, precision: float) -> list["Element"]:
        """Replace the compound shape with static Polygon element(s)
        derived from its evaluated geometry. Each emitted polygon
        carries the compound shape's own fill / stroke / common
        props (opacity, transform, locked, visibility, blend_mode,
        mask); the operand tree is discarded. Rings with fewer than
        3 points are dropped.

        Identity law (EDIT_SEMANTICS_FREEZE §3.6, mirroring Rust's
        ``CompoundShape::expand``): a 1 -> 1 expansion (one surviving
        ring) keeps ``self.id``; a 1 -> N split (two or more rings)
        clears ``id`` to ``None`` so the document layer mints fresh
        distinct ids. ``name`` rides to every ring; Python's
        ``CompoundShape`` has no ``tool_origin`` field, so that one is not
        carried. See BOOLEAN.md § Expand and Release semantics.
        """
        rings = [ring for ring in self.evaluate(precision) if len(ring) >= 3]
        identity_dies = len(rings) > 1
        frag_id = None if identity_dies else self.id
        return [
            Polygon(
                points=tuple(ring),
                fill=self.fill,
                stroke=self.stroke,
                opacity=self.opacity,
                transform=self.transform,
                locked=self.locked,
                visibility=self.visibility,
                blend_mode=self.blend_mode,
                mask=self.mask,
                name=self.name,
                id=frag_id,
            )
            for ring in rings
        ]

    def release(self) -> tuple["Element", ...]:
        """Return the operand tree as independent elements (inverse
        of Make), each where the compound showed it: the compound's own
        transform composes onto the operand's. Each operand keeps its own
        paint; the compound shape's paint is discarded.
        """
        w = self.transform
        if w is None:
            return self.operands
        return tuple(
            dataclasses.replace(
                op, transform=w if op.transform is None else w.multiply(op.transform))
            for op in self.operands)


@dataclass(frozen=True)
class ReferenceElem(LiveElement):
    """A live element that evaluates to another element's geometry,
    resolved by stable id at evaluate time — the "instance of"
    primitive (mirrored eyes, connector-follows-block). Its target is
    named by id, not embedded, so it is a ``dependencies()`` edge
    rather than a contained operand. See REFERENCE_GRAPH.md §1.1.

    ``transform`` / ``fill`` / ``stroke`` are declared now but always
    None until Phase 3 (instance transform, Fork F2) and the paint-
    inheritance forks (Fork F3) wire them. Mirrors the Rust
    ``ReferenceElem``.
    """
    target: ElementRef = ""
    # Stable id / display name, mirroring the Rust ReferenceElem's
    # ``common`` (id + name). A reference is a first-class element that
    # can itself be a reference target (REFERENCE_GRAPH.md §4), so it
    # needs its own id; create_reference stamps ``ref_id`` here.
    id: str | None = None
    name: str | None = None
    # The render CTM (common.transform): how the instance is placed on the
    # canvas. None means identity. This is the render-only transform, distinct
    # from the instance transform below; the render composition is
    # transform (CTM) ∘ instance_transform (SYMBOLS.md §4 / Fork F2).
    transform: Transform | None = None
    # Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance transform applied to
    # the resolved target geometry, letting an instance be mirrored / scaled
    # relative to its shared master. Distinct from the render CTM above; it is
    # applied at the eval seam (evaluate_with), so every consumer of the
    # resolved set inherits it. None ⇒ the geometry is returned unchanged.
    # Mirrors the Rust ReferenceElem.transform field.
    instance_transform: Transform | None = None
    # Own paint; None inherits the resolved target's paint (Fork F3).
    fill: Fill | None = None
    stroke: Stroke | None = None
    opacity: float = 1.0
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None

    def drawn(self, resolver: ElementResolver) -> "Element | None":
        """What the copy draws: its original, standing in the copy's own frame.
        Every reader of a live copy reads this in its place, so a copy is
        drawn, measured, hit and printed as the original itself is (SYMBOLS.md
        section 3). It keeps everything about how the original looks, its own
        transform too (the instance transform goes over it), under the copy's
        own paint where the copy sets one; it is neither locked nor hidden,
        which are about the original's own place. None when there is no such
        original. Read it through :class:`Within`. Mirrors Rust
        ``ReferenceElem::drawn``."""
        original = resolver.resolve(self.target)
        if original is None:
            return None

        def painted(leaf):
            # What stands under a scale of its own is painted too.
            if isinstance(leaf, TransformedElem):
                return dataclasses.replace(leaf, child=map_paintable(leaf.child, painted))
            wears = {}
            for field, own in (("fill", self.fill), ("stroke", self.stroke)):
                if own is not None and hasattr(leaf, field):
                    wears[field] = own
                    if hasattr(leaf, f"{field}_gradient"):
                        wears[f"{field}_gradient"] = None
            return dataclasses.replace(leaf, **wears) if wears else leaf
        if self.fill is not None or self.stroke is not None:
            original = map_paintable(original, painted)
        own = getattr(original, "transform", None)
        over = self.instance_transform
        if over is not None:
            own = over.multiply(own) if own is not None else over
        return dataclasses.replace(original, locked=False, visibility=Visibility.PREVIEW, transform=own)

    def detached(self, resolver: ElementResolver) -> "Element | None":
        """What Detach leaves in the copy's place (SYMBOLS.md section 7): what
        the copy draws, wearing what the copy wore. The original wears it
        itself, or, where it cannot, a group round it does. The ids are the
        caller's to clear. Mirrors Rust ``ReferenceElem::detached``, which says
        why."""
        plain = self.drawn(resolver)
        if plain is None:
            return None
        normal = BlendMode.NORMAL
        blends = plain.blend_mode != normal
        worn = dict(opacity=self.opacity, transform=self.transform, locked=self.locked,
                    visibility=self.visibility, blend_mode=self.blend_mode, mask=self.mask, name=self.name)
        if (blends and (self.blend_mode != normal or self.opacity < 1.0)
                or self.mask is not None and (blends or plain.mask is not None or plain.transform is not None)):
            return Group(children=(plain,), **worn)
        worn["opacity"] *= plain.opacity
        if self.transform is None:
            worn["transform"] = plain.transform
        elif plain.transform is not None:
            worn["transform"] = self.transform.multiply(plain.transform)
        for field, unsaid in (("blend_mode", normal), ("mask", None), ("name", None)):
            if worn[field] == unsaid:
                worn[field] = getattr(plain, field)
        return dataclasses.replace(plain, **worn)

    def evaluate_with(self, precision: float, resolver: ElementResolver,
                      visiting: set):
        """Resolver-aware evaluation: resolve the target and return its
        geometry. A cycle (target already being visited) or a dangling
        reference (unresolved) yields an empty set — never an error
        (REFERENCE_GRAPH.md §3). Mirrors the Rust
        ``ReferenceElem::evaluate_with``.
        """
        from geometry.live import element_to_polygon_set_with
        if self.target in visiting:
            return []  # cycle: break at the re-entry edge
        target = resolver.resolve(self.target)
        if target is None:
            return []  # dangling: target not found
        visiting.add(self.target)
        ps = element_to_polygon_set_with(target, precision, resolver, visiting)
        visiting.discard(self.target)
        # The original stands as it stands where it is drawn.
        own = getattr(target, "transform", None)
        if own is not None:
            ps = [[own.apply_point(x, y) for (x, y) in ring] for ring in ps]
        # Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance transform (distinct
        # from the render CTM ``transform``) is applied to the resolved geometry
        # here, so an instance can be mirrored / scaled relative to its master.
        # This single seam covers every consumer of the resolved set — both
        # render sites, polygon-set, and compound-operand use. None ⇒ return the
        # geometry unchanged (no transform, no double-apply).
        if self.instance_transform is not None:
            t = self.instance_transform
            return [[t.apply_point(x, y) for (x, y) in ring] for ring in ps]
        return ps

    def dependencies(self) -> list[ElementRef]:
        """A reference's single by-id input is its target."""
        return [self.target]

    def bounds(self) -> tuple[float, float, float, float]:
        """Resolver-free bounds are degenerate for a reference (its
        geometry lives elsewhere); the resolver-aware bounds lands with
        the render wiring (Phase 1b). Mirrors the Rust placeholder."""
        return (0.0, 0.0, 0.0, 0.0)


@dataclass(frozen=True)
class RecordedElem(LiveElement):
    """A recorded (history-based) live element (RECORDED_ELEMENTS.md): a
    normalized, input-addressed op-segment captured from the journal,
    replayed against the *current* inputs to produce derived geometry.
    Edit a source input and the derivative re-derives live. This is the
    op-log spine made visible (RECORDED_ELEMENTS.md §intro).

    It stores ``ops`` (the normalized recipe, replayed verbatim in order)
    and ``inputs`` (the source element ids the recipe rebinds against, by
    stable id), like a reference's by-id ``dependencies()`` edges rather
    than owned operands. Output (produced) elements are keyed by capture-
    stable ``$0``, ``$1``, … handles in production order, so the recipe is
    independent of this element's own id (portable across re-id).

    The recipe draws from a replay-safe subset of the op vocabulary
    (input-addressed, side-effect-free). 3b-A.1 supports ``copy`` (clone
    inputs at an offset, producing the output) and ``translate`` (move
    named working elements). Mirrors the Rust ``RecordedElem``.
    """
    # The normalized, input-addressed recipe ops, replayed verbatim in order.
    ops: tuple["PrimitiveOp", ...] = ()
    # Source element ids the recipe rebinds against (by stable id). These are
    # the by-id ``dependencies()`` edges, like a reference's target.
    inputs: tuple[ElementRef, ...] = ()
    # Own paint. None until the paint forks wire it, like a reference.
    fill: Fill | None = None
    stroke: Stroke | None = None
    # Common props, mirroring the Rust RecordedElem's ``common``. A recorded
    # element is a first-class element that can itself be a reference target
    # (REFERENCE_GRAPH.md §4), so it needs its own id.
    id: str | None = None
    name: str | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None

    def evaluate_with(self, precision: float, resolver: ElementResolver,
                      visiting: set):
        """Replay the recipe against the resolved inputs and return the
        derived output geometry. A dangling input or a cycle (an input
        already being visited) yields an empty set — never an error
        (REFERENCE_GRAPH.md §3). Replay is a pure, deterministic function
        of the inputs (OP_LOG.md §7). Mirrors the Rust
        ``RecordedElem::evaluate_with``.
        """
        from algorithms.boolean import boolean_union
        from geometry.live import element_to_placed_polygon_set

        # Resolve inputs into a working set keyed by stable id. A cycle breaks
        # to empty at the re-entry edge; a dangling input yields empty.
        working: dict[str, Element] = {}
        for ref in self.inputs:
            if ref in visiting:
                return []  # cycle: break at the re-entry edge
            el = resolver.resolve(ref)
            if el is None:
                return []  # dangling: input not found
            working[ref] = el

        # Replay. Derived (produced) elements are keyed by a capture-stable
        # production-index handle ``$n``, so the recipe is independent of this
        # element's own id. Geometry replay here needs only the internal handle.
        output_ids: list[str] = []
        counter = 0

        def _str_ids(v) -> list[str]:
            if isinstance(v, list):
                return [x for x in v if isinstance(x, str)]
            return []

        def _num(params: dict, k: str) -> float:
            val = params.get(k)
            return float(val) if isinstance(val, (int, float)) else 0.0

        for op in self.ops:
            if op.op == "copy":
                dx, dy = _num(op.params, "dx"), _num(op.params, "dy")
                for src in _str_ids(op.params.get("from")):
                    el = working.get(src)
                    if el is not None:
                        derived_id = f"${counter}"
                        counter += 1
                        working[derived_id] = translate_element(el, dx, dy)
                        output_ids.append(derived_id)
            elif op.op == "translate":
                dx, dy = _num(op.params, "dx"), _num(op.params, "dy")
                for eid in _str_ids(op.params.get("ids")):
                    el = working.get(eid)
                    if el is not None:
                        working[eid] = translate_element(el, dx, dy)
            # Else: outside the replay-safe subset — skip.

        # Output = the UNION of the derived elements' regions, each where it is
        # seen (RECORDED_ELEMENTS.md §2).
        # Flatten each produced element through the NullResolver / fresh-visiting
        # form (as Rust does), NOT the live
        # resolver/visiting: the recipe already resolved every input by id above,
        # so an input that itself resolved to a live element stays unexpanded on
        # replay — matching the Rust reference exactly (live.rs evaluate_with).
        out: list | None = None
        for eid in output_ids:
            el = working.get(eid)
            if el is not None:
                placed = element_to_placed_polygon_set(el, precision)
                out = placed if out is None else boolean_union(out, placed)
        return out if out is not None else []

    def dependencies(self) -> list[ElementRef]:
        """A recorded element's by-id inputs are the recipe's source ids."""
        return list(self.inputs)

    def bounds(self) -> tuple[float, float, float, float]:
        """Resolver-free bounds are degenerate (geometry is replayed from
        inputs); resolver-aware bounds land with the render wiring, like a
        reference. Mirrors the Rust placeholder."""
        return (0.0, 0.0, 0.0, 0.0)


@dataclass(frozen=True)
class GeneratedElem(LiveElement):
    """A generated (parametric concept-instance) live element (CONCEPTS.md §6):
    stores a concept pack id + parameter values; its geometry is produced by
    evaluating the concept's generator expression with the parameters bound
    under ``param``. Unlike Recorded / Reference it has no by-id inputs — a
    generator is self-contained — so it needs only the concept registry, not
    element resolution. Mirrors the Rust ``GeneratedElem``.
    """
    # The concept pack this instance is generated from.
    concept_id: str = ""
    # Parameter values, bound under ``param`` when the generator runs.
    params: dict = dataclasses.field(default_factory=dict)
    # Own paint, like a recorded element.
    fill: Fill | None = None
    stroke: Stroke | None = None
    # Common props, mirroring RecordedElem.
    id: str | None = None
    name: str | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None

    def evaluate_with(self, precision: float, resolver: ElementResolver,
                      visiting: set):
        """Resolve the concept via the registry, evaluate its generator with
        ``params`` bound under ``param``, and turn the resulting list of
        [x, y] points into a ring. An unknown concept, or a generator that does
        not produce a point list, yields an empty set — never an error. Pure and
        deterministic. Mirrors the Rust ``GeneratedElem::evaluate_with``.
        """
        cdef = resolver.resolve_concept(self.concept_id)
        if cdef is None:
            return []
        from workspace_interpreter.expr import evaluate as _evaluate
        from workspace_interpreter.expr_types import ValueType
        result = _evaluate(cdef.generator, {"param": self.params})
        if result.type != ValueType.LIST:
            return []
        ring = []
        for item in result.value:
            if isinstance(item, (list, tuple)) and len(item) == 2:
                try:
                    ring.append((float(item[0]), float(item[1])))
                except (TypeError, ValueError):
                    continue
        return [] if len(ring) < 2 else [ring]

    def dependencies(self) -> list[ElementRef]:
        """A generated element is self-contained — no by-id inputs."""
        return []

    def bounds(self) -> tuple[float, float, float, float]:
        """Resolver-free bounds are degenerate (geometry comes from the
        concept generator); resolver-aware bounds land with the render
        wiring, like a reference. Mirrors the Rust placeholder."""
        return (0.0, 0.0, 0.0, 0.0)


def aabb_through(
    b: tuple[float, float, float, float],
    t: Transform,
) -> tuple[float, float, float, float]:
    """Axis-aligned box of ``b``'s four corners mapped through ``t``.
    Mirrors Rust ``aabb_through`` in ``geometry/element.rs``.
    """
    bx, by, bw, bh = b
    corners = (
        t.apply_point(bx, by),
        t.apply_point(bx + bw, by),
        t.apply_point(bx + bw, by + bh),
        t.apply_point(bx, by + bh),
    )
    min_x = min(x for x, _ in corners)
    min_y = min(y for _, y in corners)
    max_x = max(x for x, _ in corners)
    max_y = max(y for _, y in corners)
    return (min_x, min_y, max_x - min_x, max_y - min_y)


@dataclass(frozen=True)
class TransformedElem(LiveElement):
    """A live transform wrapper around a single child element (route 4).

    Carries ``matrix`` (the operation's matrix in wrapper coordinates) and
    ``scale_strokes`` (Scale Strokes ON/OFF). Mirrors Rust ``TransformedElem``.
    """
    child: Element
    matrix: Transform = dataclasses.field(default_factory=Transform)
    scale_strokes: bool = False
    id: str | None = None
    name: str | None = None
    opacity: float = 1.0
    transform: Transform | None = None
    locked: bool = False
    visibility: Visibility = Visibility.PREVIEW
    blend_mode: BlendMode = BlendMode.NORMAL
    mask: "Mask | None" = None

    def child_to_wrapper(self) -> Transform:
        """The operation's whole matrix over the child's local geometry:
        the child's own transform first, then the wrapper's ``matrix``."""
        t = getattr(self.child, "transform", None)
        return self.matrix.multiply(t) if t is not None else self.matrix

    def bounds(self) -> tuple[float, float, float, float]:
        """The child's bounds, boxed through its own transform and then
        ``self.matrix``."""
        return aabb_through(self.child.bounds(), self.child_to_wrapper())

    def evaluate_with(self, precision: float, resolver: ElementResolver,
                      visiting: set):
        """The child's region, mapped into the wrapper's coordinates. Mirrors
        Rust ``TransformedElem::evaluate_with``."""
        from geometry.live import element_to_polygon_set_with
        local = element_to_polygon_set_with(self.child, precision, resolver, visiting)
        m = self.child_to_wrapper()
        return [[m.apply_point(x, y) for (x, y) in ring] for ring in local]

    def release(self) -> tuple["Element", ...]:
        """Releasing the operation returns the child unchanged."""
        return (self.child,)

    def released(self) -> Element:
        """Release Transform: the child alone, with the operation composed in
        so the picture is unchanged. Mirrors Rust ``TransformedElem::released``.

        * Scale Strokes ON composes ``matrix`` outside the child's own transform.
        * OFF bakes ``matrix`` into the child's coordinates via
          ``geometry.transformed.map_element_geometry``.
        * The wrapper's own transform composes on top and the child wears its
          looks (``geometry.transformed.wearing``).
        * OFF over a live copy, a recorded or a generated shape is not ended:
          the child has no coordinates to hold it, so the wrapper stays.
        """
        from geometry.transformed import keeps_its_operation, map_element_geometry, placed_under, wearing
        if not self.scale_strokes and keeps_its_operation(self.child):
            return self
        if self.scale_strokes:
            out = placed_under(self.matrix, self.child)
        else:
            out = map_element_geometry(self.child, self.matrix)
        return wearing(self, out, self.transform)


def box_in_parent(elem: Element, box):
    """``box``, measured in the element's own coordinates, as its PARENT sees
    it: through the element's transform, boxed again. Mirrors the Rust
    ``box_in_parent``.
    """
    t = getattr(elem, "transform", None)
    return box if t is None else aabb_through(box, t)


def moves_by_its_transform(elem: Element) -> bool:
    """Whether a move of the whole element is written onto its ``transform``:
    the live kinds with no coordinates of their own. Mirrors the Rust
    ``moves_by_its_transform``.
    """
    return isinstance(
        elem, (ReferenceElem, RecordedElem, GeneratedElem, TransformedElem))


def translate_element(elem: Element, dx: float, dy: float) -> Element:
    """Move the element by (dx, dy) as its PARENT sees it.

    An element wearing a transform stores points that the transform then maps,
    so the offset is turned back through it first. A transform with no inverse
    squashes the element onto a line; its points take the offset unchanged, as
    a drag's do. Mirrors the Rust ``translate_element``.
    """
    t = getattr(elem, "transform", None)
    if t is not None and not moves_by_its_transform(elem):
        inv = t.inverse()
        if inv is not None:
            dx, dy = inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy
    return translate_own_points(elem, dx, dy)


def _mask_goes_along(elem: Element, moved: Element, dx: float, dy: float) -> Element:
    """A linked mask is in the element's own space (OPACITY.md), so where the
    element's points went by (dx, dy) its artwork goes too. An unlinked one stays
    where it is; an element that moves by its transform takes its mask with it."""
    mask = getattr(elem, "mask", None)
    if mask is None or not mask.linked or moves_by_its_transform(elem):
        return moved
    return dataclasses.replace(
        moved,
        mask=dataclasses.replace(mask, subtree=translate_element(mask.subtree, dx, dy)),
    )


def translate_own_points(elem: Element, dx: float, dy: float) -> Element:
    return _mask_goes_along(elem, _translate_own_points(elem, dx, dy), dx, dy)


def _translate_own_points(elem: Element, dx: float, dy: float) -> Element:
    """Add (dx, dy) to the element's own coordinates, INSIDE its transform.

    A container's members, and a compound shape's operands, move by it as their
    parent's offset, so a turned one goes the same way as a flat one. A live
    element with no coordinates moves on its ``transform``.
    Mirrors the Rust ``translate_own_points``.
    """
    from dataclasses import replace
    if isinstance(elem, Line):
        return replace(elem, x1=elem.x1 + dx, y1=elem.y1 + dy,
                       x2=elem.x2 + dx, y2=elem.y2 + dy)
    if isinstance(elem, Rect):
        return replace(elem, x=elem.x + dx, y=elem.y + dy)
    if isinstance(elem, Circle):
        return replace(elem, cx=elem.cx + dx, cy=elem.cy + dy)
    if isinstance(elem, Ellipse):
        return replace(elem, cx=elem.cx + dx, cy=elem.cy + dy)
    if isinstance(elem, Polyline):
        return replace(elem,
                       points=tuple((x + dx, y + dy) for x, y in elem.points))
    if isinstance(elem, Polygon):
        return replace(elem,
                       points=tuple((x + dx, y + dy) for x, y in elem.points))
    if isinstance(elem, (Path, TextPath)):
        return replace(elem, d=_translate_path_commands(elem.d, dx, dy))
    if isinstance(elem, Text):
        return replace(elem, x=elem.x + dx, y=elem.y + dy)
    if isinstance(elem, (Group, Layer)):  # Layer is a Group subclass
        return replace(elem,
                       children=tuple(translate_element(c, dx, dy)
                                      for c in elem.children))
    if isinstance(elem, CompoundShape):
        return replace(elem,
                       operands=tuple(translate_element(c, dx, dy)
                                      for c in elem.operands))
    if moves_by_its_transform(elem):
        existing = elem.transform if elem.transform is not None else Transform()
        return replace(elem, transform=replace(
            existing, e=existing.e + dx, f=existing.f + dy))
    return elem


def _translate_path_commands(d, dx: float, dy: float):
    """Offset every coordinate in a path-command tuple by (dx, dy). Arc
    radii / flags are unchanged; only the endpoint moves (matching the Rust
    ``translate_path_commands``)."""
    out = []
    for cmd in d:
        if isinstance(cmd, MoveTo):
            out.append(MoveTo(cmd.x + dx, cmd.y + dy))
        elif isinstance(cmd, LineTo):
            out.append(LineTo(cmd.x + dx, cmd.y + dy))
        elif isinstance(cmd, CurveTo):
            out.append(CurveTo(cmd.x1 + dx, cmd.y1 + dy,
                               cmd.x2 + dx, cmd.y2 + dy,
                               cmd.x + dx, cmd.y + dy))
        elif isinstance(cmd, SmoothCurveTo):
            out.append(SmoothCurveTo(cmd.x2 + dx, cmd.y2 + dy,
                                     cmd.x + dx, cmd.y + dy))
        elif isinstance(cmd, QuadTo):
            out.append(QuadTo(cmd.x1 + dx, cmd.y1 + dy,
                              cmd.x + dx, cmd.y + dy))
        elif isinstance(cmd, SmoothQuadTo):
            out.append(SmoothQuadTo(cmd.x + dx, cmd.y + dy))
        elif isinstance(cmd, ArcTo):
            out.append(ArcTo(cmd.rx, cmd.ry, cmd.x_rotation,
                             cmd.large_arc, cmd.sweep,
                             cmd.x + dx, cmd.y + dy))
        elif isinstance(cmd, ClosePath):
            out.append(ClosePath())
    return tuple(out)


def sync_tspans_from_content(element: Element) -> Element:
    """Rebuild a Text / TextPath element's ``tspans`` field from its
    ``content`` field. The resulting tuple has a single entry with
    empty overrides (the plain-text base case). Non-Text elements
    pass through unchanged. Mirrors the OCaml / Rust / Swift helpers.
    """
    if not isinstance(element, (Text, TextPath)):
        return element
    from geometry.tspan import tspans_from_content
    return dataclasses.replace(element, tspans=tspans_from_content(element.content))


def with_fill(element: Element, fill: Fill | None) -> Element:
    """Return a copy of element with fill replaced. Line/Group/Layer unchanged.

    For Text and TextPath (TSPAN.md, Row 623): a fill chosen for a whole text
    applies to every letter, so per-tspan fill overrides are cleared to inherit
    and adjacent equal tspans are merged.
    """
    if isinstance(element, (Line, Group)):
        return element
    if isinstance(element, TransformedElem):
        return dataclasses.replace(element, child=with_fill(element.child, fill))
    if isinstance(element, (Text, TextPath)):
        if any(t.fill is not None for t in element.tspans):
            from geometry.tspan import merge
            cleared = [dataclasses.replace(t, fill=None) for t in element.tspans]
            return dataclasses.replace(element, fill=fill, tspans=tuple(merge(cleared)))
        return dataclasses.replace(element, fill=fill)
    if hasattr(element, 'fill'):
        return dataclasses.replace(element, fill=fill)
    return element


def map_element_fills(element: Element, fn) -> Element:
    """Transform every solid fill carried by ``element`` through ``fn(Fill) -> Fill``.

    For Text and TextPath (TSPAN.md, Row 623): colour edits (invert, complement,
    grayscale) and fill-opacity edits act on each range's own effective fill.
    The parent fill (when present) and every explicit paint override on a tspan
    are transformed independently, explicit ``"none"`` overrides stay ``"none"``
    (unless the transformed parent is also ``None``), overrides that now equal
    the transformed parent are omitted, and adjacent equal tspans merge.
    """
    if isinstance(element, (Line, Group)):
        return element
    if isinstance(element, TransformedElem):
        return dataclasses.replace(element, child=map_element_fills(element.child, fn))
    if isinstance(element, (Text, TextPath)):
        from geometry.tspan import TSPAN_FILL_NONE, merge
        new_parent = fn(element.fill) if element.fill is not None else None
        new_tspans = []
        for t in element.tspans:
            if t.fill is None:
                nf = None
            elif t.fill == TSPAN_FILL_NONE:
                nf = None if new_parent is None else TSPAN_FILL_NONE
            else:
                mapped = fn(t.fill)
                nf = None if mapped == new_parent else mapped
            new_tspans.append(dataclasses.replace(t, fill=nf))
        return dataclasses.replace(
            element, fill=new_parent, tspans=tuple(merge(new_tspans)))
    if hasattr(element, 'fill'):
        if element.fill is None:
            return element
        return dataclasses.replace(element, fill=fn(element.fill))
    return element


def _strip_tspan_stroke_arrows(stroke: Stroke) -> Stroke:
    """Drop arrowheads from a per-tspan stroke (TSPAN.md: tspans carry no arrows)."""
    if (stroke.start_arrow == Arrowhead.NONE
            and stroke.end_arrow == Arrowhead.NONE
            and stroke.start_arrow_scale == 100.0
            and stroke.end_arrow_scale == 100.0
            and stroke.arrow_align == ArrowAlign.TIP_AT_END):
        return stroke
    return dataclasses.replace(
        stroke,
        start_arrow=Arrowhead.NONE,
        end_arrow=Arrowhead.NONE,
        start_arrow_scale=100.0,
        end_arrow_scale=100.0,
        arrow_align=ArrowAlign.TIP_AT_END,
    )


def with_stroke(element: Element, stroke: Stroke | None) -> Element:
    """Return a copy of element with stroke replaced. Group/Layer unchanged.

    For Text and TextPath (TSPAN.md, Row 754): clearing the stroke (``None``)
    or stamping a whole stroke clears every per-tspan stroke override to inherit
    and merges adjacent equal tspans.
    """
    if isinstance(element, Group):
        return element
    if isinstance(element, TransformedElem):
        return dataclasses.replace(element, child=with_stroke(element.child, stroke))
    if isinstance(element, (Text, TextPath)):
        if any(t.stroke is not None for t in element.tspans):
            from geometry.tspan import merge
            cleared = [dataclasses.replace(t, stroke=None) for t in element.tspans]
            return dataclasses.replace(element, stroke=stroke, tspans=tuple(merge(cleared)))
        return dataclasses.replace(element, stroke=stroke)
    if hasattr(element, 'stroke'):
        return dataclasses.replace(element, stroke=stroke)
    return element


def map_element_strokes(element: Element, fn) -> Element:
    """Transform every solid stroke carried by ``element`` through ``fn(Stroke) -> Stroke``.

    For Text and TextPath (TSPAN.md, Row 754): colour edits (invert, complement,
    grayscale) and stroke-opacity edits act on each range's own stroke. The
    parent stroke (when present) and every explicit paint override on a tspan
    are transformed independently, explicit ``"none"`` overrides stay ``"none"``
    (unless the transformed parent is also ``None``), overrides that now equal
    the transformed parent are omitted, and adjacent equal tspans merge.
    """
    if isinstance(element, Group):
        return element
    if isinstance(element, TransformedElem):
        return dataclasses.replace(element, child=map_element_strokes(element.child, fn))
    if isinstance(element, (Text, TextPath)):
        from geometry.tspan import TSPAN_STROKE_NONE, merge
        new_parent = fn(element.stroke) if element.stroke is not None else None
        new_tspans = []
        for t in element.tspans:
            if t.stroke is None:
                ns = None
            elif t.stroke == TSPAN_STROKE_NONE:
                ns = None if new_parent is None else TSPAN_STROKE_NONE
            else:
                mapped = _strip_tspan_stroke_arrows(fn(t.stroke))
                ns = None if mapped == new_parent else mapped
            new_tspans.append(dataclasses.replace(t, stroke=ns))
        return dataclasses.replace(
            element, stroke=new_parent, tspans=tuple(merge(new_tspans)))
    if hasattr(element, 'stroke'):
        if element.stroke is None:
            return element
        return dataclasses.replace(element, stroke=fn(element.stroke))
    return element


def map_element_strokes_opt(
    element: Element, fn, *, clear_none: bool = False,
) -> Element:
    """Rewrite an element's stroke (and per-tspan strokes on Text/TextPath)
    through ``fn(Stroke | None) -> Stroke | None`` (TSPAN.md, Row 754).

    - ``clear_none=True`` (**choosing a stroke colour**): applies to the element
      stroke (creating one if absent) and every explicit paint override on a
      tspan, returns explicit ``"none"`` ranges back to inherit, drops overrides
      equal to the new element stroke, and merges. If ``fn`` returns ``None``
      for the element, clears everything as ``with_stroke(element, None)``.
    - ``clear_none=False`` (**editing one stroke property**): applies to the
      element stroke (when present, or when the whole text has no stroke at all)
      and every explicit paint override on a tspan, leaves explicit ``"none"``
      ranges intact, drops overrides equal to the new element stroke, and merges.
    """
    if isinstance(element, Group):
        return element
    if isinstance(element, TransformedElem):
        return dataclasses.replace(
            element,
            child=map_element_strokes_opt(element.child, fn, clear_none=clear_none),
        )
    if isinstance(element, (Text, TextPath)):
        from geometry.tspan import TSPAN_STROKE_NONE, merge
        if clear_none:
            new_parent = fn(element.stroke)
            if new_parent is None:
                return with_stroke(element, None)
            new_tspans = []
            for t in element.tspans:
                if t.stroke is None or t.stroke == TSPAN_STROKE_NONE:
                    ns = None
                else:
                    mapped = fn(t.stroke)
                    if mapped is None:
                        ns = TSPAN_STROKE_NONE
                    else:
                        mapped = _strip_tspan_stroke_arrows(mapped)
                        ns = None if mapped == new_parent else mapped
                new_tspans.append(dataclasses.replace(t, stroke=ns))
            return dataclasses.replace(
                element, stroke=new_parent, tspans=tuple(merge(new_tspans)))
        has_tspan_paint = any(isinstance(t.stroke, Stroke) for t in element.tspans)
        if element.stroke is None and not has_tspan_paint:
            return with_stroke(element, fn(None))
        new_parent = fn(element.stroke) if element.stroke is not None else None
        new_tspans = []
        for t in element.tspans:
            if t.stroke is None:
                ns = None
            elif t.stroke == TSPAN_STROKE_NONE:
                ns = None if new_parent is None else TSPAN_STROKE_NONE
            else:
                mapped = fn(t.stroke)
                if mapped is None:
                    ns = None if new_parent is None else TSPAN_STROKE_NONE
                else:
                    mapped = _strip_tspan_stroke_arrows(mapped)
                    ns = None if mapped == new_parent else mapped
            new_tspans.append(dataclasses.replace(t, stroke=ns))
        return dataclasses.replace(
            element, stroke=new_parent, tspans=tuple(merge(new_tspans)))
    if hasattr(element, 'stroke'):
        return dataclasses.replace(element, stroke=fn(element.stroke))
    return element


def path_pieces(d: tuple[PathCommand, ...]) -> list[tuple[PathCommand, ...]]:
    """The pieces of a path, each a path of its own. A move begins one; so does whatever
    is drawn right after a close, at the point where the closed piece began (SVG 2,
    9.3.4). Rust ``path_pieces``."""
    pieces: list[list[PathCommand]] = []
    for c in d:
        if isinstance(c, MoveTo) or not pieces:
            pieces.append([c])
        elif isinstance(pieces[-1][-1], ClosePath):
            pieces.append([pieces[-1][0], c])
        else:
            pieces[-1].append(c)
    return [tuple(piece) for piece in pieces]


def is_closed_path(d: tuple[PathCommand, ...]) -> bool:
    """Whether every part of the path ends where it began. Rust ``is_closed_path``."""
    start = at = (0.0, 0.0)
    for c in d:
        if isinstance(c, ClosePath):
            at = start
        elif isinstance(c, MoveTo):
            if at != start:
                return False
            start = at = (c.x, c.y)
        else:
            at = (c.x, c.y)
    return at == start


def is_closed_shape(element: Element) -> bool:
    """Whether ``element`` has an inside. Rust ``is_closed_shape``."""
    if isinstance(element, (Line, Polyline)):
        return False
    return is_closed_path(element.d) if isinstance(element, Path) else True


def _swapped_paints(fill: Fill | None, stroke: Stroke | None,
                    like: Stroke | None = None) -> tuple[Fill | None, Stroke | None]:
    """The two colours exchanged. Every other setting stays on its side, the
    opacities too; a paint that comes to an empty side brings its opacity, and
    a new stroke is as wide as ``like`` (plain when there is none)."""
    if fill is None and stroke is None:
        return None, None
    if stroke is None:
        return None, dataclasses.replace(like or Stroke(fill.color), color=fill.color, opacity=fill.opacity)
    if fill is None:
        return Fill(stroke.color, stroke.opacity), None
    return dataclasses.replace(fill, color=stroke.color), dataclasses.replace(stroke, color=fill.color)


def _first_stop(gradient: Gradient | None) -> Color | None:
    return Color.from_hex(gradient.stops[0].color) if gradient is not None and gradient.stops else None


def swap_paint(element: Element) -> Element:
    """``element`` with its own fill and stroke exchanged, gradients too
    (actions.yaml ``swap_fill_stroke``; STROKE.md, The swap).

    An element with no inside (a line, a polyline, a path with an open part)
    that has ONE paint is left as it is: its line would vanish. So is a live
    copy with one, whose missing paint is its original's and not none. In a
    Text or TextPath each range exchanges the two paints it wears, one without
    a stroke by the element's own, and says again only what differs from the
    element's. Rust ``swap_paint``.
    """
    if isinstance(element, TransformedElem):
        return dataclasses.replace(element, child=map_paintable(element.child, swap_paint))
    if not (hasattr(element, "fill") and hasattr(element, "stroke")):
        return element
    fill, stroke = element.fill, element.stroke
    over, along = getattr(element, "fill_gradient", None), getattr(element, "stroke_gradient", None)
    # A gradient with no solid under it brings the solid of its first stop, as
    # the Color button would: a stroke's gradient is drawn on a solid one alone.
    if fill is None and (first := _first_stop(over)) is not None:
        fill = Fill(first)
    if stroke is None and (first := _first_stop(along)) is not None:
        stroke = Stroke(first)
    if (fill is None) != (stroke is None) and (
            isinstance(element, ReferenceElem) or not is_closed_shape(element)):
        return element
    new_fill, new_stroke = _swapped_paints(fill, stroke)
    if isinstance(element, (Text, TextPath)):
        from geometry.tspan import TSPAN_FILL_NONE, TSPAN_STROKE_NONE, merge
        tspans = []  # a range has no arrowheads, so it wears the element's stroke without them
        bare = None if new_stroke is None else _strip_tspan_stroke_arrows(new_stroke)
        for t in element.tspans:
            f = fill if t.fill is None else None if t.fill == TSPAN_FILL_NONE else t.fill
            s = stroke if t.stroke is None else None if t.stroke == TSPAN_STROKE_NONE else t.stroke
            f, s = _swapped_paints(f, s, stroke)
            s = None if s is None else _strip_tspan_stroke_arrows(s)
            tspans.append(dataclasses.replace(
                t, fill=None if f == new_fill else TSPAN_FILL_NONE if f is None else f,
                stroke=None if s == bare else TSPAN_STROKE_NONE if s is None else s))
        return dataclasses.replace(element, fill=new_fill, stroke=new_stroke, tspans=tuple(merge(tspans)))
    element = dataclasses.replace(element, fill=new_fill, stroke=new_stroke)
    return with_stroke_gradient(with_fill_gradient(element, along), over)


def swap_arrowheads(element: Element) -> Element:
    """``element`` with the two arrowheads of its own stroke exchanged, each
    with its scale (actions.yaml ``swap_arrowheads``). An element without a
    stroke is left as it is. A text's ranges wear no arrowheads (TSPAN.md), so
    they are left alone too. Rust ``swap_arrowheads``."""
    if isinstance(element, TransformedElem):
        return dataclasses.replace(element, child=map_paintable(element.child, swap_arrowheads))
    stroke = getattr(element, "stroke", None)
    if stroke is None:
        return element
    return dataclasses.replace(element, stroke=dataclasses.replace(
        stroke, start_arrow=stroke.end_arrow, end_arrow=stroke.start_arrow,
        start_arrow_scale=stroke.end_arrow_scale, end_arrow_scale=stroke.start_arrow_scale))


def promote_to_path_for_brush(element: Element) -> Element:
    """Promote a Line (or open Polyline) to a geometry-identical Path, so it
    can carry Path-only attributes such as ``stroke_brush``.

    The "upgrade naturally" convention (JYH 2026-07-25), mirroring the
    Rect-to-Polygon corner-drag promotion. The caller replaces the element in
    place at its tree path, so identity is preserved. Every field the source
    kind shares with Path is carried WHOLE (stroke, width profile, opacity,
    transform, lock, visibility, blend mode, mask, gradients, name, id). The
    shared set is read from the dataclasses rather than listed, so a field
    both kinds gain later cannot be dropped here. A Line has no fill, so the
    Path's fill is None; a Polyline's fill carries across. Anything else,
    including a degenerate Polyline with fewer than two points, is returned
    unchanged. Mirrors the Rust ``promote_to_path_for_brush``. See
    BRUSHES.md §Stroke styling interaction.
    """
    if isinstance(element, Line):
        d = (MoveTo(element.x1, element.y1), LineTo(element.x2, element.y2))
    elif isinstance(element, Polyline) and len(element.points) >= 2:
        (x0, y0), rest = element.points[0], element.points[1:]
        d = (MoveTo(x0, y0),) + tuple(LineTo(x, y) for x, y in rest)
    else:
        return element
    path_fields = {f.name for f in dataclasses.fields(Path)}
    carried = {f.name: getattr(element, f.name)
               for f in dataclasses.fields(element) if f.name in path_fields}
    return Path(d=d, **carried)


def with_stroke_brush(element: Element, slug: str | None) -> Element:
    """Return a copy of element with stroke_brush replaced. A Path carries
    the brush directly. Applying a brush (a non-None slug) to a Line or open
    Polyline PROMOTES it to a Path that then carries the brush; see
    ``promote_to_path_for_brush``. Clearing (None) is not a brush
    application, so it never promotes. Other elements are returned
    unchanged. Mirrors the Rust ``with_stroke_brush``. See BRUSHES.md."""
    if slug is not None:
        element = promote_to_path_for_brush(element)
    if isinstance(element, Path):
        return dataclasses.replace(element, stroke_brush=slug)
    return element


def put_stroke_brush_on(element: Element, slug: str | None) -> Element:
    """``with_stroke_brush`` where a person puts the brush on. A brush paints
    with the stroke, so a path without one gets the app's own, black and 1 pt
    (BRUSHES.md, Stroke styling interaction). Clearing gives no stroke."""
    element = with_stroke_brush(element, slug)
    if slug is not None and isinstance(element, Path) and element.stroke is None:
        return with_stroke(element, Stroke(Color.BLACK))
    return element


def with_stroke_brush_overrides(element: Element, overrides: str | None) -> Element:
    """Return a copy of element with stroke_brush_overrides replaced. A
    Line or open Polyline is promoted to a Path first when the value is not
    None, as in ``with_stroke_brush``. Clearing never promotes."""
    if overrides is not None:
        element = promote_to_path_for_brush(element)
    if isinstance(element, Path):
        return dataclasses.replace(element, stroke_brush_overrides=overrides)
    return element


def with_fill_gradient(element: Element, gradient: Gradient | None) -> Element:
    """Phase 5: replace the optional fill_gradient on the element. Pass
    None to clear (demote to solid)."""
    if hasattr(element, 'fill_gradient'):
        return dataclasses.replace(element, fill_gradient=gradient)
    return element


def with_stroke_gradient(element: Element, gradient: Gradient | None) -> Element:
    """Phase 5: replace the optional stroke_gradient on the element."""
    if hasattr(element, 'stroke_gradient'):
        return dataclasses.replace(element, stroke_gradient=gradient)
    return element


def with_width_points(element: Element, width_points: tuple[StrokeWidthPoint, ...]) -> Element:
    """Return a copy of element with width_points replaced.

    Only Line and Path support width points; others are returned unchanged.
    """
    if isinstance(element, (Line, Path)):
        return dataclasses.replace(element, width_points=width_points)
    return element


def with_mask(element: Element, mask: Mask | None) -> Element:
    """Return a copy of element with its opacity mask replaced.

    Passing ``None`` removes the mask; passing a ``Mask`` sets or replaces it.
    Preserves every other field via ``dataclasses.replace``. Storage-only in
    Phase 3a / 3b; renderer support lands in a later phase.
    """
    return dataclasses.replace(element, mask=mask)


def element_fill(element: Element) -> Fill | None:
    """Return the element's fill, or None if it has no fill field."""
    return getattr(element, 'fill', None)


def element_stroke(element: Element) -> Stroke | None:
    """Return the element's stroke, or None if it has no stroke field."""
    return getattr(element, 'stroke', None)


def clear_ids(elem: Element) -> Element:
    """Return a copy of ``elem`` with its stable ``id`` cleared on the element
    and recursively on all of its descendants.

    A DUPLICATED element must not inherit the source's identity — two elements
    cannot share an id — so a copy is born id-less (lazy) and mints a fresh id
    only if/when it later becomes a reference target. Used by every duplication
    path (copy, paste, duplicate). See the stable-identity initiative
    (VISION.md §6.2).

    Elements are frozen dataclasses, so this rebuilds via ``dataclasses.replace``.
    The walk descends Group/Layer ``children`` AND a compound shape's owned
    ``operands``, which are not children, mirroring both active ports
    (``clear_ids`` in element.rs, ``clearingIds`` in Element.swift). Until
    2026-09-21 it walked children alone, so copying a compound cleared the
    compound's own id and left every operand id duplicated on the copy. The
    ports fixed that on 2026-07-27 and the reference never received it.
    """
    kwargs: dict = {}
    if hasattr(elem, "id"):
        kwargs["id"] = None
    if isinstance(elem, Group):  # also matches Layer (a Group subclass)
        kwargs["children"] = tuple(clear_ids(c) for c in elem.children)
    elif isinstance(elem, CompoundShape):
        kwargs["operands"] = tuple(clear_ids(o) for o in elem.operands)
    elif isinstance(elem, TransformedElem):
        kwargs["child"] = clear_ids(elem.child)
    mask = getattr(elem, "mask", None)
    if mask is not None:
        kwargs["mask"] = dataclasses.replace(mask, subtree=clear_ids(mask.subtree))
    return dataclasses.replace(elem, **kwargs) if kwargs else elem


def paintable_leaves(elem: Element) -> list[Element]:
    """The PAINTABLE leaves under ``elem`` in document order: a Group or
    Layer contributes its members, recursively; any other element is its own
    leaf. The read twin of :func:`map_paintable`. Mirrors the Rust
    ``for_each_paintable`` (PAINTSUMMARY, 2026-07-29)."""
    if isinstance(elem, Group):
        return [leaf for c in elem.children for leaf in paintable_leaves(c)]
    return [elem]


def map_paintable(elem: Element, f) -> Element:
    """Apply ``f`` to every PAINTABLE leaf under ``elem``: a Group or Layer
    has no paint of its own, so a paint write on it reaches its members,
    recursively; any other element is passed to ``f`` itself. Mirrors the
    Rust ``map_paintable`` (PAINTRECURSE / BRUSHRECURSE, 2026-07-29)."""
    from dataclasses import replace
    if isinstance(elem, Group):
        return replace(elem, children=tuple(map_paintable(c, f) for c in elem.children))
    return f(elem)


def rounded_rect_corner_runs(x: float, y: float, w: float, h: float,
                             rx_in: float, ry_in: float) -> list[list[tuple[float, float]]]:
    """The rounded rect's outline, split into ONE POINT RUN PER CORNER, in
    the same order as a Rect's four control points: 0 top-left, 1 top-right,
    2 bottom-right, 3 bottom-left. Concatenating the runs in that order gives
    the closed outline.

    A SQUARE rect (both radii <= 0, or a clamp that lands there) gives four
    single-point runs, i.e. exactly the four corners. A ROUNDED rect gives
    four arc runs: each corner's cubic quarter of an ellipse sampled at t = 0 .. FLATTEN_STEPS,
    clamped as the renderer clamps (rx to w/2, ry to h/2).

    Mirrors the Rust ``rounded_rect_corner_runs`` (ratified answer (3),
    EDIT_SEMANTICS_FREEZE.md section 8) in the same operation order, so the
    three implementations produce the same floats;
    ``test_fixtures/algorithms/rect_corner_promotion.json`` pins them."""
    if rx_in <= 0 and ry_in <= 0:
        rx, ry = 0.0, 0.0
    else:
        rx, ry = min(max(rx_in, 0.0), w / 2), min(max(ry_in, 0.0), h / 2)
    if rx <= 0 and ry <= 0:
        return [[(x, y)], [(x + w, y)], [(x + w, y + h)], [(x, y + h)]]
    # (start, control, control, end) of each corner's cubic quarter of an
    # ellipse, walked clockwise (row 591), in the Rust operation order.
    kx, ky = rx * ELLIPSE_KAPPA, ry * ELLIPSE_KAPPA
    corners = [
        ((x, y + ry), (x, y + ry - ky), (x + rx - kx, y), (x + rx, y)),
        ((x + w - rx, y), (x + w - rx + kx, y), (x + w, y + ry - ky), (x + w, y + ry)),
        ((x + w, y + h - ry), (x + w, y + h - ry + ky), (x + w - rx + kx, y + h), (x + w - rx, y + h)),
        ((x + rx, y + h), (x + rx - kx, y + h), (x, y + h - ry + ky), (x, y + h - ry)),
    ]
    runs = []
    for p0, p1, p2, p3 in corners:
        run = []
        for i in range(FLATTEN_STEPS + 1):
            t = i / FLATTEN_STEPS
            mt = 1.0 - t
            a, b, c, d = mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t
            run.append((a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
                        a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]))
        runs.append(run)
    return runs


def remap_cp_selection_after_move(before: Element, after: Element, kind):
    """Remap a control-point selection across a `move_control_points` call
    that changed the element's REPRESENTATION.

    A corner drag is a MULTI-SAMPLE gesture fed an incremental delta per
    mousemove, so the Rect -> Polygon promotion happens on the first sample
    and later samples land on the Polygon. Once the rounding flattens into
    arc runs, corner i is a RUN of indices; without this remap the second
    sample would drag a single arc point and shred the corner.

    Returns `kind` unchanged for every other transition. Mirrors the Rust
    ``remap_cp_selection_after_move``."""
    from document.document import _SelectionPartial, selection_partial
    if not (isinstance(before, Rect) and isinstance(after, Polygon)
            and isinstance(kind, _SelectionPartial)):
        return kind
    runs = rounded_rect_corner_runs(before.x, before.y, before.width,
                                    before.height, before.rx, before.ry)
    out: list[int] = []
    base = 0
    for i, run in enumerate(runs):
        if i in kind.cps:
            out.extend(range(base, base + len(run)))
        base += len(run)
    return selection_partial(out)


def move_control_points(elem: Element, kind, dx: float, dy: float) -> Element:
    """Return a new element with the specified control points moved by (dx, dy).

    `kind` is a `SelectionKind` (`.all` or `.partial(SortedCps)`). For
    Rect/Circle/Ellipse, a kind that covers every CP (`.all`, or a
    `.partial` naming all of them) translates the primitive in place, as
    in both active ports; any other `.partial` converts a Rect to a
    Polygon, flattening its rounding.

    `.partial(empty)` — "element selected, no CPs highlighted" — is a
    no-op: the element is returned unchanged. Without this guard, the
    Rect/Circle/Ellipse branches would fall through to their polygon-
    conversion path (since ``is_all`` is false for an empty set) and
    silently change the primitive type without any visible movement.
    """
    from dataclasses import replace
    from document.document import (
        _SelectionPartial,
        selection_kind_contains as _contains,
        selection_kind_is_all as _is_all,
    )
    if isinstance(kind, _SelectionPartial) and len(kind.cps) == 0:
        return elem
    if _is_all(kind, control_point_count(elem)):
        return translate_own_points(elem, dx, dy)
    match elem:
        case Line(x1=x1, y1=y1, x2=x2, y2=y2):
            return replace(elem,
                x1=x1 + dx if _contains(kind, 0) else x1,
                y1=y1 + dy if _contains(kind, 0) else y1,
                x2=x2 + dx if _contains(kind, 1) else x2,
                y2=y2 + dy if _contains(kind, 1) else y2)
        case Rect(x=x, y=y, width=w, height=h):
            if _is_all(kind, 4):
                return replace(elem, x=x + dx, y=y + dy)
            # RATIFIED ANSWER (3) (EDIT_SEMANTICS_FREEZE.md section 8): rx/ry
            # have no counterpart on Polygon, so the rounding is FLATTENED
            # into the emitted points rather than evaporating. One point run
            # per corner in control-point order, so a dragged corner moves
            # its WHOLE arc; a square rect gives the four corners. The drag
            # pipeline remaps the selection onto the runs
            # (`remap_cp_selection_after_move`, called by `move_selection`).
            pts = []
            for i, run in enumerate(rounded_rect_corner_runs(
                    x, y, w, h, elem.rx, elem.ry)):
                moved = _contains(kind, i)
                pts.extend((px + dx, py + dy) if moved else (px, py)
                           for px, py in run)
            # A 1->1 reshape preserves identity: every field with a
            # counterpart on Polygon is carried (EDIT_SEMANTICS_FREEZE §3.1),
            # derived from the dataclasses so a new shared field is carried
            # without an edit. It used to name four fields, and dropped id,
            # name, lock, visibility, blend mode, mask and both gradients.
            carried = {f.name: getattr(elem, f.name)
                       for f in dataclasses.fields(Polygon)
                       if f.name != "points" and hasattr(elem, f.name)}
            return Polygon(points=tuple(pts), **carried)
        case Circle(cx=cx, cy=cy, r=r):
            if _is_all(kind, 4):
                return replace(elem, cx=cx + dx, cy=cy + dy)
            cps = [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)]
            for i in range(4):
                if _contains(kind, i):
                    cps[i] = (cps[i][0] + dx, cps[i][1] + dy)
            ncx = (cps[1][0] + cps[3][0]) / 2
            ncy = (cps[0][1] + cps[2][1]) / 2
            nr = max(abs(cps[1][0] - ncx), abs(cps[0][1] - ncy))
            return replace(elem, cx=ncx, cy=ncy, r=nr)
        case Ellipse(cx=cx, cy=cy, rx=rx, ry=ry):
            if _is_all(kind, 4):
                return replace(elem, cx=cx + dx, cy=cy + dy)
            cps = [(cx, cy - ry), (cx + rx, cy), (cx, cy + ry), (cx - rx, cy)]
            for i in range(4):
                if _contains(kind, i):
                    cps[i] = (cps[i][0] + dx, cps[i][1] + dy)
            ncx = (cps[1][0] + cps[3][0]) / 2
            ncy = (cps[0][1] + cps[2][1]) / 2
            return replace(elem, cx=ncx, cy=ncy,
                           rx=abs(cps[1][0] - ncx), ry=abs(cps[0][1] - ncy))
        case Polygon(points=pts):
            new_pts = list(pts)
            for i in range(len(new_pts)):
                if _contains(kind, i):
                    new_pts[i] = (new_pts[i][0] + dx, new_pts[i][1] + dy)
            return replace(elem, points=tuple(new_pts))
        case Polyline(points=pts):
            return replace(elem, points=tuple(
                (x + dx, y + dy) if _contains(kind, i) else (x, y)
                for i, (x, y) in enumerate(pts)))
        case Text():
            # Text supports two CPs: (x, y) for point text, or four
            # corners (x, y), (x+w, y), (x+w, y+h), (x, y+h) for area
            # text. SelectionKind.all translates as a whole; partials
            # would mean resizing the area frame, which is a separate
            # concern (TYPE_TOOL.md §Resize) and not handled here.
            if _is_all(kind, 4) or _is_all(kind, 1):
                return translate_own_points(elem, dx, dy)
            return elem
        case Path(d=d) | TextPath(d=d):
            return replace(elem, d=_move_path_command_points(d, kind, dx, dy))
        case ReferenceElem() if _is_all(kind, 0):
            # A reference has no geometry of its own, so a whole-element
            # move (kind=all) rides on its ``transform`` — the only thing
            # to move. Render already applies ``transform`` to a reference
            # (canvas applies elem.transform above the per-kind match), so
            # this makes the move visible without any render change. The
            # offset accumulates onto any existing translation (so "create
            # offset, then drag to reposition" mutates one field). A
            # partial / control-point move is meaningless for a reference,
            # so it falls through to the no-op clone below. Mirrors the
            # Rust Reference arm in move_control_points / translate_element.
            existing = elem.transform if elem.transform is not None else Transform()
            return replace(elem, transform=replace(
                existing, e=existing.e + dx, f=existing.f + dy))
        case (Group() | LiveElement()) if _is_all(kind, control_point_count(elem)):
            # CONTAINERS AND THE REMAINING LIVE KINDS (GROUPMOVE, CPGUARD).
            # A container's full selection is a selection of its subtree, so a
            # move translates its members; `translate_own_points` already does
            # that for every one of these kinds (it is the paste path), so
            # this delegates rather than re-deriving. Until 2026-09-21 this
            # fell to ``case _`` and a group selected as ONE entry did not
            # move. Both active ports have carried the arm since 2026-07-29.
            # The predicate is the element's OWN control-point count (a Group
            # has four bbox corners), so "fully selected" is spelled `all` OR
            # `partial([0, 1, 2, 3])`; one corner is a resize and falls through.
            # A ReferenceElem selected by its four corners lands here too, as
            # in both active ports (measured 2026-09-21: an earlier note that
            # Swift did not move it had read only Swift's reference arm).
            return translate_own_points(elem, dx, dy)
        case _:
            return elem


def closed_path_twins(d: tuple[PathCommand, ...]) -> list[tuple[int, int]]:
    """Anchor-index pairs ``(start, closing)`` of every subpath closed by a
    segment ending exactly on its own ``MoveTo``, then ``ClosePath``.
    Mirrors Rust ``closed_path_twins`` and Swift ``closedPathTwins``."""
    out: list[tuple[int, int]] = []
    anchor_idx = 0
    start: tuple[int, tuple[float, float]] | None = None
    last: tuple[int, tuple[float, float]] | None = None
    for cmd in d:
        if isinstance(cmd, ClosePath):
            if start is not None and last is not None and last[0] != start[0] and last[1] == start[1]:
                out.append((start[0], last[0]))
            start = None
            last = None
            continue
        if isinstance(cmd, MoveTo):
            end = (cmd.x, cmd.y)
            start = (anchor_idx, end)
        else:
            end = (cmd.x, cmd.y)
        last = (anchor_idx, end)
        anchor_idx += 1
    return out


def _move_path_command_points(d: tuple[PathCommand, ...], kind, dx: float, dy: float) -> tuple[PathCommand, ...]:
    """Translate the selected anchors of ``d`` by ``(dx, dy)``.

    All anchors selected delegates directly to ``_translate_path_commands``.
    Otherwise each selected anchor (including closed-path twins) moves with its
    own handles, and a ``QuadTo`` control point moves when both its start and
    end anchors move. Mirrors Rust ``move_path_command_points`` and Swift
    ``movePathCommandPoints``."""
    from document.document import (
        selection_kind_contains as _contains,
        selection_kind_is_all as _is_all,
    )
    anchor_count = sum(1 for cmd in d if not isinstance(cmd, ClosePath))
    if _is_all(kind, anchor_count):
        return _translate_path_commands(d, dx, dy)
    twins = closed_path_twins(d)

    def _selected(i: int) -> bool:
        return _contains(kind, i) or any(
            (i == a and _contains(kind, b)) or (i == b and _contains(kind, a))
            for a, b in twins
        )

    out = []
    anchor_idx = 0
    before = False
    for cmd in d:
        if isinstance(cmd, ClosePath):
            out.append(cmd)
            before = False
            continue
        here = _selected(anchor_idx)
        anchor_idx += 1
        ax, ay = (dx, dy) if here else (0.0, 0.0)
        bx, by = (dx, dy) if before else (0.0, 0.0)
        match cmd:
            case MoveTo(x, y):
                out.append(MoveTo(x + ax, y + ay))
            case LineTo(x, y):
                out.append(LineTo(x + ax, y + ay))
            case CurveTo(x1, y1, x2, y2, x, y):
                out.append(CurveTo(x1 + bx, y1 + by, x2 + ax, y2 + ay, x + ax, y + ay))
            case SmoothCurveTo(x2, y2, x, y):
                out.append(SmoothCurveTo(x2 + ax, y2 + ay, x + ax, y + ay))
            case QuadTo(x1, y1, x, y):
                qx, qy = (dx, dy) if here and before else (0.0, 0.0)
                out.append(QuadTo(x1 + qx, y1 + qy, x + ax, y + ay))
            case SmoothQuadTo(x, y):
                out.append(SmoothQuadTo(x + ax, y + ay))
            case ArcTo(rx, ry, x_rotation, large_arc, sweep, x, y):
                out.append(ArcTo(rx, ry, x_rotation, large_arc, sweep, x + ax, y + ay))
        before = here
    return tuple(out)


def _path_anchor_points(d: tuple[PathCommand, ...]) -> list[tuple[float, float]]:
    """Extract anchor points from path commands."""
    pts: list[tuple[float, float]] = []
    for cmd in d:
        match cmd:
            case MoveTo(x, y):
                pts.append((x, y))
            case LineTo(x, y):
                pts.append((x, y))
            case CurveTo(_, _, _, _, x, y):
                pts.append((x, y))
            case SmoothCurveTo(_, _, x, y):
                pts.append((x, y))
            case QuadTo(_, _, x, y):
                pts.append((x, y))
            case SmoothQuadTo(x, y):
                pts.append((x, y))
            case ArcTo(_, _, _, _, _, x, y):
                pts.append((x, y))
            case ClosePath():
                pass
    return pts


def _path_cmd_anchor(cmd: PathCommand) -> tuple[float, float] | None:
    """Return the anchor endpoint ``(x, y)`` of a path command, or ``None`` for ``ClosePath``."""
    match cmd:
        case (MoveTo(x=x, y=y) | LineTo(x=x, y=y) | CurveTo(x=x, y=y)
              | SmoothCurveTo(x=x, y=y) | QuadTo(x=x, y=y)
              | SmoothQuadTo(x=x, y=y) | ArcTo(x=x, y=y)):
            return (x, y)
        case _:
            return None


def path_handle_positions(d: tuple[PathCommand, ...],
                          anchor_idx: int
                          ) -> tuple[tuple[float, float] | None,
                                     tuple[float, float] | None]:
    """Return (incoming_handle, outgoing_handle) for a path anchor.

    Returns None for a handle that doesn't exist or coincides with its anchor.
    """
    # Map anchor indices to command indices (skip ClosePath)
    cmd_indices: list[int] = []
    for ci, cmd in enumerate(d):
        if not isinstance(cmd, ClosePath):
            cmd_indices.append(ci)
    if anchor_idx < 0 or anchor_idx >= len(cmd_indices):
        return (None, None)
    ci = cmd_indices[anchor_idx]
    cmd = d[ci]
    # Anchor position
    anchor = _path_cmd_anchor(cmd)
    if anchor is None:
        return (None, None)
    ax, ay = anchor
    # Incoming handle: (x2, y2) of this CurveTo or SmoothCurveTo
    h_in = None
    if isinstance(cmd, (CurveTo, SmoothCurveTo)):
        if abs(cmd.x2 - ax) > 0.01 or abs(cmd.y2 - ay) > 0.01:
            h_in = (cmd.x2, cmd.y2)
    # Outgoing handle: (x1, y1) of next CurveTo
    h_out = None
    if ci + 1 < len(d) and isinstance(d[ci + 1], CurveTo):
        nc = d[ci + 1]
        if abs(nc.x1 - ax) > 0.01 or abs(nc.y1 - ay) > 0.01:
            h_out = (nc.x1, nc.y1)
    return (h_in, h_out)


def _reflect_handle_keep_distance(ax: float, ay: float,
                                  new_hx: float, new_hy: float,
                                  opp_hx: float, opp_hy: float
                                  ) -> tuple[float, float]:
    """Rotate the opposite handle to be collinear with (ax,ay)→(new_hx,new_hy),
    but preserve the opposite handle's original distance from the anchor."""
    dist_new = math.hypot(new_hx - ax, new_hy - ay)
    dist_opp = math.hypot(opp_hx - ax, opp_hy - ay)
    if dist_new < 1e-6:
        return (opp_hx, opp_hy)
    # Direction from anchor toward moved handle, then negate for opposite
    scale = -dist_opp / dist_new
    return (ax + (new_hx - ax) * scale, ay + (new_hy - ay) * scale)


def move_path_handle(elem: Path, anchor_idx: int, handle_type: str,
                     dx: float, dy: float) -> Path:
    """Move a specific handle ('in' or 'out') of a path anchor by (dx, dy)."""
    from dataclasses import replace
    d = elem.d
    cmd_indices: list[int] = []
    for ci, cmd in enumerate(d):
        if not isinstance(cmd, ClosePath):
            cmd_indices.append(ci)
    if anchor_idx < 0 or anchor_idx >= len(cmd_indices):
        return elem
    ci = cmd_indices[anchor_idx]
    cmd = d[ci]
    # Get anchor position
    anchor = _path_cmd_anchor(cmd)
    if anchor is None:
        return elem
    ax, ay = anchor
    new_cmds = list(d)
    if handle_type == 'in':
        if isinstance(cmd, (CurveTo, SmoothCurveTo)):
            new_hx = cmd.x2 + dx
            new_hy = cmd.y2 + dy
            new_cmds[ci] = replace(cmd, x2=new_hx, y2=new_hy)
            # Rotate opposite (out) handle to stay collinear, keep its distance
            if ci + 1 < len(d) and isinstance(d[ci + 1], CurveTo):
                nc = d[ci + 1]
                new_cmds[ci + 1] = CurveTo(
                    *_reflect_handle_keep_distance(ax, ay, new_hx, new_hy, nc.x1, nc.y1),
                    nc.x2, nc.y2, nc.x, nc.y)
    elif handle_type == 'out':
        if ci + 1 < len(d) and isinstance(d[ci + 1], CurveTo):
            nc = d[ci + 1]
            new_hx = nc.x1 + dx
            new_hy = nc.y1 + dy
            new_cmds[ci + 1] = CurveTo(new_hx, new_hy,
                                       nc.x2, nc.y2, nc.x, nc.y)
            # Rotate opposite (in) handle to stay collinear, keep its distance
            if isinstance(cmd, (CurveTo, SmoothCurveTo)):
                rx, ry = _reflect_handle_keep_distance(ax, ay, new_hx, new_hy, cmd.x2, cmd.y2)
                new_cmds[ci] = replace(cmd, x2=rx, y2=ry)
    return replace(elem, d=tuple(new_cmds))


def move_path_handle_independent(elem: Path, anchor_idx: int, handle_type: str,
                                 dx: float, dy: float) -> Path:
    """Move a single handle without reflecting the opposite handle (cusp)."""
    from dataclasses import replace
    d = elem.d
    cmd_indices: list[int] = []
    for ci, cmd in enumerate(d):
        if not isinstance(cmd, ClosePath):
            cmd_indices.append(ci)
    if anchor_idx < 0 or anchor_idx >= len(cmd_indices):
        return elem
    ci = cmd_indices[anchor_idx]
    new_cmds = list(d)
    if handle_type == 'in':
        cmd = d[ci]
        if isinstance(cmd, (CurveTo, SmoothCurveTo)):
            new_cmds[ci] = replace(cmd, x2=cmd.x2 + dx, y2=cmd.y2 + dy)
    elif handle_type == 'out':
        if ci + 1 < len(d) and isinstance(d[ci + 1], CurveTo):
            nc = d[ci + 1]
            new_cmds[ci + 1] = CurveTo(nc.x1 + dx, nc.y1 + dy,
                                       nc.x2, nc.y2, nc.x, nc.y)
    return replace(elem, d=tuple(new_cmds))


def is_smooth_point(d: tuple[PathCommand, ...], anchor_idx: int) -> bool:
    """True if a path anchor has at least one non-degenerate handle."""
    h_in, h_out = path_handle_positions(d, anchor_idx)
    return h_in is not None or h_out is not None


def convert_corner_to_smooth(elem: Path, anchor_idx: int,
                             hx: float, hy: float) -> Path:
    """Convert a corner anchor to a smooth one. The outgoing handle is
    placed at (hx, hy) and the incoming handle is reflected through the
    anchor."""
    from dataclasses import replace
    d = elem.d
    cmd_indices: list[int] = []
    for ci, cmd in enumerate(d):
        if not isinstance(cmd, ClosePath):
            cmd_indices.append(ci)
    if anchor_idx < 0 or anchor_idx >= len(cmd_indices):
        return elem
    ci = cmd_indices[anchor_idx]
    cmd = d[ci]
    anchor = _path_cmd_anchor(cmd)
    if anchor is None:
        return elem
    ax, ay = anchor
    rhx = 2.0 * ax - hx
    rhy = 2.0 * ay - hy
    new_cmds = list(d)
    # Set incoming handle (x2, y2) on this command.
    if isinstance(cmd, LineTo):
        # Need x1, y1 from the previous anchor.
        px, py = cmd.x, cmd.y
        if ci > 0:
            prev_pt = _path_cmd_anchor(d[ci - 1])
            if prev_pt is not None:
                px, py = prev_pt
        new_cmds[ci] = CurveTo(px, py, rhx, rhy, cmd.x, cmd.y)
    elif isinstance(cmd, (CurveTo, SmoothCurveTo)):
        new_cmds[ci] = replace(cmd, x2=rhx, y2=rhy)
    # MoveTo has no incoming handle to set.
    # Set outgoing handle (x1, y1) on the next command.
    if ci + 1 < len(d):
        nc = d[ci + 1]
        if isinstance(nc, LineTo):
            new_cmds[ci + 1] = CurveTo(hx, hy, nc.x, nc.y, nc.x, nc.y)
        elif isinstance(nc, CurveTo):
            new_cmds[ci + 1] = CurveTo(hx, hy, nc.x2, nc.y2, nc.x, nc.y)
    return replace(elem, d=tuple(new_cmds))


def convert_smooth_to_corner(elem: Path, anchor_idx: int) -> Path:
    """Convert a smooth anchor to a corner by collapsing both handles to
    the anchor position."""
    from dataclasses import replace
    d = elem.d
    cmd_indices: list[int] = []
    for ci, cmd in enumerate(d):
        if not isinstance(cmd, ClosePath):
            cmd_indices.append(ci)
    if anchor_idx < 0 or anchor_idx >= len(cmd_indices):
        return elem
    ci = cmd_indices[anchor_idx]
    cmd = d[ci]
    anchor = _path_cmd_anchor(cmd)
    if anchor is None:
        return elem
    ax, ay = anchor
    new_cmds = list(d)
    if isinstance(cmd, (CurveTo, SmoothCurveTo)):
        new_cmds[ci] = replace(cmd, x2=ax, y2=ay)
    if ci + 1 < len(d) and isinstance(d[ci + 1], CurveTo):
        nc = d[ci + 1]
        new_cmds[ci + 1] = CurveTo(ax, ay, nc.x2, nc.y2, nc.x, nc.y)
    return replace(elem, d=tuple(new_cmds))


def control_point_count(elem: Element) -> int:
    """Return the number of control points for an element."""
    if isinstance(elem, Line):
        return 2
    if isinstance(elem, (Rect, Circle, Ellipse)):
        return 4
    if isinstance(elem, (Polygon, Polyline)):
        return len(elem.points)
    if isinstance(elem, (Path, TextPath)):
        return len(_path_anchor_points(elem.d))
    return 4  # bounding box corners


def _resolved_live_bounds(elem: Element, resolver: ElementResolver | None) -> tuple[float, float, float, float] | None:
    """Bounds of a LiveElement resolved through *resolver*, or None when a
    reference/recorded/generated element evaluates to nothing (mirrors Rust
    ``resolved_bounds_with``)."""
    if resolver is None or not isinstance(elem, LiveElement):
        return elem.bounds()
    if isinstance(elem, ReferenceElem):
        original = elem.drawn(resolver)
        if original is None:
            return None
        inner = _resolved_live_bounds(original, Within(resolver, elem.target))
        if inner is None:
            return None
        t = getattr(original, "transform", None)
        return aabb_through(inner, t) if t is not None else inner
    if isinstance(elem, TransformedElem):
        inner = _resolved_live_bounds(elem.child, resolver)
        if inner is None:
            return None
        return aabb_through(inner, elem.child_to_wrapper())
    if isinstance(elem, (CompoundShape, RecordedElem, GeneratedElem)):
        from geometry.live import DEFAULT_PRECISION, bounds_of_polygon_set
        rings = elem.evaluate_with(DEFAULT_PRECISION, resolver, set())
        if not rings:
            return None
        return bounds_of_polygon_set(rings)
    return elem.bounds()


def control_points(elem: Element, resolver: ElementResolver | None = None) -> list[tuple[float, float]]:
    """Return the (x, y) positions of each control point for an element."""
    if isinstance(elem, LiveElement) and resolver is not None:
        b = _resolved_live_bounds(elem, resolver)
        if b is None:
            return []
        bx, by, bw, bh = b
        return [(bx, by), (bx + bw, by), (bx + bw, by + bh), (bx, by + bh)]
    match elem:
        case Line(x1=x1, y1=y1, x2=x2, y2=y2):
            return [(x1, y1), (x2, y2)]
        case Rect(x=x, y=y, width=w, height=h):
            return [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        case Circle(cx=cx, cy=cy, r=r):
            return [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)]
        case Ellipse(cx=cx, cy=cy, rx=rx, ry=ry):
            return [(cx, cy - ry), (cx + rx, cy), (cx, cy + ry), (cx - rx, cy)]
        case Polygon(points=pts) | Polyline(points=pts):
            return list(pts)
        case Path(d=d) | TextPath(d=d):
            return _path_anchor_points(d)
        case _:
            bx, by, bw, bh = elem.bounds()
            return [(bx, by), (bx + bw, by), (bx + bw, by + bh), (bx, by + bh)]


# ---------------------------------------------------------------------------
# Path geometry utilities
# ---------------------------------------------------------------------------

def flatten_path_commands(d: tuple) -> list[tuple[float, float]]:
    """Flatten path commands into a polyline by evaluating Bezier curves."""
    return _flatten_with_turns(d)[0]


def _flatten_with_turns(d: tuple) -> tuple[list[tuple[float, float]], list]:
    """The flattened points of `d`, and for each of them how the path goes at the two
    ends of the part that ends there: a line as it goes, a curve by its own direction,
    not by its chord's. None where a move put the point: nothing is drawn to it."""
    pts: list[tuple[float, float]] = []
    turns: list[tuple[tuple[float, float], tuple[float, float]] | None] = []
    cx, cy = 0.0, 0.0
    sx, sy = 0.0, 0.0  # current subpath start (reset on each MoveTo)
    steps = FLATTEN_STEPS

    def line(x: float, y: float) -> None:
        px, py = pts[-1] if pts else (x, y)
        turns.append(((x - px, y - py), (x - px, y - py)))
        pts.append((x, y))

    for cmd in d:
        match cmd:
            case MoveTo(x, y):
                turns.append(None)
                pts.append((x, y))
                cx, cy = x, y
                sx, sy = x, y
            case LineTo(x, y):
                line(x, y)
                cx, cy = x, y
            case CurveTo(x1, y1, x2, y2, x, y):
                goes = (x1 - cx, y1 - cy)
                for i in range(1, steps + 1):
                    t = i / steps
                    mt = 1.0 - t
                    px = mt**3 * cx + 3 * mt**2 * t * x1 + 3 * mt * t**2 * x2 + t**3 * x
                    py = mt**3 * cy + 3 * mt**2 * t * y1 + 3 * mt * t**2 * y2 + t**3 * y
                    pts.append((px, py))
                    came, goes = goes, (
                        mt * mt * (x1 - cx) + 2 * mt * t * (x2 - x1) + t * t * (x - x2),
                        mt * mt * (y1 - cy) + 2 * mt * t * (y2 - y1) + t * t * (y - y2))
                    turns.append((came, goes))
                cx, cy = x, y
            case QuadTo(x1, y1, x, y):
                goes = (x1 - cx, y1 - cy)
                for i in range(1, steps + 1):
                    t = i / steps
                    mt = 1.0 - t
                    px = mt**2 * cx + 2 * mt * t * x1 + t**2 * x
                    py = mt**2 * cy + 2 * mt * t * y1 + t**2 * y
                    pts.append((px, py))
                    came, goes = goes, (mt * (x1 - cx) + t * (x - x1), mt * (y1 - cy) + t * (y - y1))
                    turns.append((came, goes))
                cx, cy = x, y
            case ClosePath():
                # Close to the CURRENT subpath start, not the whole-path first
                # point — matters once there are >=2 subpaths (compound shapes,
                # glyphs-with-holes, boolean outputs). Matches OCaml/Swift.
                if pts:
                    line(sx, sy)
                    cx, cy = sx, sy  # a curve right after the close begins there too (row 828)
            case _:
                # SmoothCurveTo, SmoothQuadTo, ArcTo — approximate as line
                if hasattr(cmd, 'x') and hasattr(cmd, 'y'):
                    line(cmd.x, cmd.y)
                    cx, cy = cmd.x, cmd.y
    return pts, turns


class PathWalk:
    """A path as a line to walk: its flattened points, and how far along the path
    each one stands. A move draws nothing, so the jump from one piece to the next is
    0 long and no part of the path (row 821; SVG 2, 9.6.1, the length of a path)."""

    def __init__(self, d: tuple):
        self.pts, self.turns = _flatten_with_turns(d)
        self.lengths = [0.0]
        for i in range(1, len(self.pts)):
            (ax, ay), (bx, by) = self.pts[i - 1], self.pts[i]
            step = math.sqrt((bx - ax) ** 2 + (by - ay) ** 2) if self.turns[i] else 0.0
            self.lengths.append(self.lengths[-1] + step)
        self.total = self.lengths[-1]

    def parts(self) -> Iterator[int]:
        """The parts that are drawn, each by the number of the point it ends at."""
        return (i for i in range(1, len(self.pts)) if self.lengths[i] > self.lengths[i - 1])

    def segments(self) -> list[tuple[float, float, float, float]]:
        """Every line that is drawn, one of no length too (a dot), and no jump."""
        return [(*self.pts[i - 1], *self.pts[i]) for i in range(1, len(self.pts)) if self.turns[i] is not None]

    def at(self, arc: float) -> tuple[float, float, float]:
        """The point `arc` along the path, held to its two ends, and how the path is
        turned there: on a curve as the curve is, not as the short line that stands for
        it. The end of a piece is on that piece, not on the next one."""
        part = None
        for part in self.parts():
            if self.lengths[part] >= arc:
                break
        if part is None:
            x, y = self.pts[0] if self.pts else (0.0, 0.0)
            return (x, y, 0.0)
        (ax, ay), (bx, by) = self.pts[part - 1], self.pts[part]
        begins = self.lengths[part - 1]
        t = max(0.0, min(1.0, (arc - begins) / (self.lengths[part] - begins)))
        (dx, dy), (ex, ey) = self.turns[part]
        dx, dy = dx + t * (ex - dx), dy + t * (ey - dy)
        if dx == 0.0 and dy == 0.0:  # a curve that stands still there: a handle on its own point
            dx, dy = bx - ax, by - ay
        return (ax + t * (bx - ax), ay + t * (by - ay), math.atan2(dy, dx))


def path_length(d: tuple) -> float:
    """How long a path is, along its flattened line."""
    return PathWalk(d).total


def path_point_at_offset(d: tuple, t: float) -> tuple[float, float]:
    """Return the (x, y) point at fraction t (0..1) along the path."""
    walk = PathWalk(d)
    x, y, _ = walk.at(t * walk.total)
    return (x, y)


def path_closest_offset(d: tuple, px: float, py: float) -> float:
    """Return the offset (0..1) of the closest point on the path to (px, py)."""
    walk = PathWalk(d)
    pts, lengths, total = walk.pts, walk.lengths, walk.total
    best_dist = float('inf')
    best_offset = 0.0
    for i in walk.parts():
        ax, ay = pts[i - 1]
        bx, by = pts[i]
        dx, dy = bx - ax, by - ay
        seg_len_sq = dx * dx + dy * dy
        t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / seg_len_sq))
        qx = ax + t * dx
        qy = ay + t * dy
        dist = math.sqrt((px - qx) ** 2 + (py - qy) ** 2)
        if dist < best_dist:
            best_dist = dist
            seg_arc = lengths[i - 1] + t * (lengths[i] - lengths[i - 1])
            best_offset = seg_arc / total
    return best_offset


def path_distance_to_point(d: tuple, px: float, py: float) -> float:
    """Return the minimum distance from point (px, py) to the path curve."""
    walk = PathWalk(d)
    pts = walk.pts
    if len(pts) < 2:
        if pts:
            return math.sqrt((px - pts[0][0]) ** 2 + (py - pts[0][1]) ** 2)
        return float('inf')
    best_dist = float('inf')
    for i in walk.parts():
        ax, ay = pts[i - 1]
        bx, by = pts[i]
        dx, dy = bx - ax, by - ay
        seg_len_sq = dx * dx + dy * dy
        t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / seg_len_sq))
        qx = ax + t * dx
        qy = ay + t * dy
        dist = math.sqrt((px - qx) ** 2 + (py - qy) ** 2)
        if dist < best_dist:
            best_dist = dist
    return best_dist
