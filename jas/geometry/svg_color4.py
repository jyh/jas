"""CSS Color 4 & 5 parser and color-space converter for SVG import (row 744).

Mirrors Rust `jas_dioxus/src/geometry/svg/color4.rs` and Swift
`JasSwift/Sources/Geometry/SvgColor4.swift` so all three ports resolve
`hsl()`/`hsla()` angle units (`deg`/`rad`/`grad`/`turn`), `hwb()`, `lab()`,
`lch()`, `oklab()`, `oklch()`, `color(...)`, `color-mix(...)`, `light-dark(...)`,
relative color syntax (`fn(from <origin> ...)`), CSS Color 4 system colors, and
`calc()`/`none` channel components identically to Chrome 159.
"""
from __future__ import annotations

import math
from typing import Callable

# Type alias: (r, g, b, a) in sRGB [0, 1] (alpha clamped to [0, 1])
RGBA = tuple[float, float, float, float]

_MAX_DEPTH = 16
_SVG_WS = frozenset((" ", "\t", "\n", "\r", "\f"))

# CSS Color 4 light-scheme system color defaults (matches Chrome 159).
SYSTEM_COLORS: dict[str, tuple[int, int, int]] = {
    "accentcolor": (0, 117, 255),
    "accentcolortext": (255, 255, 255),
    "activetext": (255, 0, 0),
    "buttonborder": (118, 118, 118),
    "buttonface": (239, 239, 239),
    "buttontext": (0, 0, 0),
    "canvas": (255, 255, 255),
    "canvastext": (0, 0, 0),
    "field": (255, 255, 255),
    "fieldtext": (0, 0, 0),
    "graytext": (128, 128, 128),
    "highlight": (0, 117, 255),
    "highlighttext": (255, 255, 255),
    "linktext": (0, 0, 238),
    "mark": (255, 255, 0),
    "marktext": (0, 0, 0),
    "selecteditem": (0, 117, 255),
    "selecteditemtext": (255, 255, 255),
    "visitedtext": (85, 26, 139),
}

# Official CSS Color 4 matrices.
_M_SRGB_TO_D65 = (
    0.4123907992659595, 0.357584339383878, 0.1804807884018343,
    0.21263900587151036, 0.715168678767756, 0.07219231536073371,
    0.01933081871559185, 0.11919477979462599, 0.9505321522496607,
)
_M_D65_TO_SRGB = (
    3.2409699419045226, -1.537383177570094, -0.4986107602930034,
    -0.9692436362808796, 1.8759675015077202, 0.04155505740717559,
    0.05563007969699366, -0.20397695888897652, 1.0569715142428786,
)
_M_D65_TO_D50 = (
    1.0479298208405488, 0.022946793341019088, -0.05019222954313557,
    0.029627815688159344, 0.990434484573249, -0.01707382502938514,
    -0.009243058152591178, 0.015055144896577895, 0.7518742899580008,
)
_M_D50_TO_D65 = (
    0.9554734527042182, -0.023098536874261423, 0.0632593086610217,
    -0.028369706963208136, 1.0099954580058226, 0.021041398966943008,
    0.012314001688319899, -0.020507696433477912, 1.3303659366080753,
)
_M_P3_TO_D65 = (
    0.4865709486482162, 0.26566769316909306, 0.1982172852343625,
    0.2289745640697488, 0.6917385218365064, 0.079286914093745,
    0.0, 0.04511338185890264, 1.043944368900976,
)
_M_D65_TO_P3 = (
    2.493496911941425, -0.9313836179191239, -0.40271078445071684,
    -0.8294889695615747, 1.9103568273514772, 0.02496426699850164,
    0.03584583024378447, -0.07617238926804182, 0.9568845240076872,
)
_M_A98_TO_D65 = (
    0.5766690429101305, 0.1855582379065463, 0.1882286462349947,
    0.29734497525053605, 0.6273635662554661, 0.07529145849399788,
    0.02703136138641234, 0.07068885253582723, 0.9913375368376388,
)
_M_D65_TO_A98 = (
    2.0415879038107465, -0.5650069742788596, -0.34473135077832956,
    -0.9692436362808795, 1.8759675015077202, 0.04155505740717557,
    0.013444280632031142, -0.11836239223101838, 1.0151749943912054,
)
_M_PROPHOTO_TO_D50 = (
    0.7977604896723027, 0.13518583717574031, 0.0313493495815248,
    0.2880711282292934, 0.7118432178101014, 0.00008565396060525902,
    0.0, 0.0, 0.8251046025104601,
)
_M_D50_TO_PROPHOTO = (
    1.3457989731028281, -0.25558010007997534, -0.05110628506753401,
    -0.5446224939028347, 1.5082327413132781, 0.02053603239147973,
    0.0, 0.0, 1.2119675456389454,
)
_M_REC2020_TO_D65 = (
    0.6369580483012914, 0.14461690358620832, 0.1688809751641721,
    0.2627002120112671, 0.6779980715188708, 0.05930171646986196,
    0.0, 0.028072693049087428, 1.060985057710791,
)
_M_D65_TO_REC2020 = (
    1.7166511879712674, -0.35567078377639233, -0.25336628137365974,
    -0.6666843518324892, 1.6164812366349395, 0.01576854581391113,
    0.017639857445310783, -0.042770613257808524, 0.9421031212354738,
)

_D50_WHITE = (0.3457 / 0.3585, 1.0, (1.0 - 0.3457 - 0.3585) / 0.3585)
_LAB_EPS = 216.0 / 24389.0
_LAB_KAPPA = 24389.0 / 27.0
_R2020_ALPHA = 1.09929682680944
_R2020_BETA = 0.018053968510807


def _trim_ws(s: str) -> str:
    lo = 0
    hi = len(s)
    while lo < hi and s[lo] in _SVG_WS:
        lo += 1
    while hi > lo and s[hi - 1] in _SVG_WS:
        hi -= 1
    return s[lo:hi]


def _clamp01(v: float) -> float:
    if math.isnan(v) or v <= 0.0:
        return 0.0
    if v >= 1.0:
        return 1.0
    return v


def _mat3(m: tuple[float, ...], x: float, y: float, z: float) -> tuple[float, float, float]:
    return (
        m[0] * x + m[1] * y + m[2] * z,
        m[3] * x + m[4] * y + m[5] * z,
        m[6] * x + m[7] * y + m[8] * z,
    )


def _srgb_to_lin(c: float) -> float:
    sign = -1.0 if c < 0.0 else 1.0
    a = abs(c)
    return sign * (((a + 0.055) / 1.055) ** 2.4) if a > 0.04045 else c / 12.92


def _lin_to_srgb(c: float) -> float:
    sign = -1.0 if c < 0.0 else 1.0
    a = abs(c)
    return sign * (1.055 * (a ** (1.0 / 2.4)) - 0.055) if a > 0.0031308 else 12.92 * c


def _a98_to_lin(c: float) -> float:
    return math.copysign(abs(c) ** (563.0 / 256.0), c)


def _lin_to_a98(c: float) -> float:
    return math.copysign(abs(c) ** (256.0 / 563.0), c)


def _prophoto_to_lin(c: float) -> float:
    a = abs(c)
    if a <= 16.0 / 512.0:
        return c / 16.0
    return math.copysign(a ** 1.8, c)


def _lin_to_prophoto(c: float) -> float:
    a = abs(c)
    if a < 1.0 / 512.0:
        return 16.0 * c
    return math.copysign(a ** (1.0 / 1.8), c)


def _rec2020_to_lin(c: float) -> float:
    a = abs(c)
    if a < _R2020_BETA * 4.5:
        return c / 4.5
    return math.copysign(((a + _R2020_ALPHA - 1.0) / _R2020_ALPHA) ** (1.0 / 0.45), c)


def _lin_to_rec2020(c: float) -> float:
    a = abs(c)
    if a < _R2020_BETA:
        return 4.5 * c
    return math.copysign(_R2020_ALPHA * (a ** 0.45) - (_R2020_ALPHA - 1.0), c)


def _cbrt(x: float) -> float:
    return math.copysign(abs(x) ** (1.0 / 3.0), x)


def _xyz_d65_to_srgb_unclamped(x: float, y: float, z: float) -> tuple[float, float, float]:
    lr, lg, lb = _mat3(_M_D65_TO_SRGB, x, y, z)
    return (_lin_to_srgb(lr), _lin_to_srgb(lg), _lin_to_srgb(lb))


def _srgb_to_xyz_d65(r: float, g: float, b: float) -> tuple[float, float, float]:
    return _mat3(_M_SRGB_TO_D65, _srgb_to_lin(r), _srgb_to_lin(g), _srgb_to_lin(b))


def _lab_to_srgb(L: float, a: float, b: float) -> tuple[float, float, float]:
    f1 = (L + 16.0) / 116.0
    f0 = a / 500.0 + f1
    f2 = f1 - b / 200.0
    x = f0 ** 3 if f0 ** 3 > _LAB_EPS else (116.0 * f0 - 16.0) / _LAB_KAPPA
    y = ((L + 16.0) / 116.0) ** 3 if L > _LAB_KAPPA * _LAB_EPS else L / _LAB_KAPPA
    z = f2 ** 3 if f2 ** 3 > _LAB_EPS else (116.0 * f2 - 16.0) / _LAB_KAPPA
    x50, y50, z50 = x * _D50_WHITE[0], y * _D50_WHITE[1], z * _D50_WHITE[2]
    x65, y65, z65 = _mat3(_M_D50_TO_D65, x50, y50, z50)
    r, g, bl = _xyz_d65_to_srgb_unclamped(x65, y65, z65)
    return (_clamp01(r), _clamp01(g), _clamp01(bl))


def _srgb_to_lab(r: float, g: float, b: float) -> tuple[float, float, float]:
    x65, y65, z65 = _srgb_to_xyz_d65(r, g, b)
    x50, y50, z50 = _mat3(_M_D65_TO_D50, x65, y65, z65)
    def f(t: float) -> float:
        return _cbrt(t) if t > _LAB_EPS else (_LAB_KAPPA * t + 16.0) / 116.0
    fx = f(x50 / _D50_WHITE[0])
    fy = f(y50 / _D50_WHITE[1])
    fz = f(z50 / _D50_WHITE[2])
    return (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))


def _oklab_to_srgb(L: float, a: float, b: float) -> tuple[float, float, float]:
    l_ = L + 0.3963377773761749 * a + 0.2158037573099136 * b
    m_ = L - 0.1055613458156586 * a - 0.0638541728258133 * b
    s_ = L - 0.0894841775298119 * a - 1.2914855480194092 * b
    l, m, s = l_ ** 3, m_ ** 3, s_ ** 3
    lr = 4.076741661347994 * l - 3.307711590408193 * m + 0.230969928729428 * s
    lg = -1.2684380040921763 * l + 2.6097574006633715 * m - 0.3413193963102197 * s
    lb = -0.004196086541837188 * l - 0.7034186144594493 * m + 1.7076147009309444 * s
    return (_clamp01(_lin_to_srgb(lr)), _clamp01(_lin_to_srgb(lg)), _clamp01(_lin_to_srgb(lb)))


def _srgb_to_oklab(r: float, g: float, b: float) -> tuple[float, float, float]:
    lr, lg, lb = _srgb_to_lin(r), _srgb_to_lin(g), _srgb_to_lin(b)
    l = 0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb
    m = 0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb
    s = 0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb
    l_, m_, s_ = _cbrt(l), _cbrt(m), _cbrt(s)
    return (
        0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
        1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
        0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
    )


def _hsl_to_srgb(h: float, s: float, l: float) -> tuple[float, float, float]:
    hue = h % 360.0
    sat = max(0.0, min(1.0, s / 100.0))
    light = max(0.0, min(1.0, l / 100.0))
    def at(n: float) -> float:
        k = (n + hue / 30.0) % 12.0
        return light - sat * min(light, 1.0 - light) * max(-1.0, min(1.0, min(k - 3.0, 9.0 - k)))
    return (_clamp01(at(0.0)), _clamp01(at(8.0)), _clamp01(at(4.0)))


def _srgb_to_hsl(r: float, g: float, b: float) -> tuple[float, float, float, bool]:
    """Return (h_deg, s_pct, l_pct, hue_is_powerless)."""
    mx = max(r, g, b)
    mn = min(r, g, b)
    d = mx - mn
    l = (mx + mn) * 0.5
    if d <= 1e-12:
        return (0.0, 0.0, l * 100.0, True)
    s = d / (1.0 - abs(2.0 * l - 1.0)) if (0.0 < l < 1.0) else 0.0
    if mx == r:
        h = ((g - b) / d) % 6.0
    elif mx == g:
        h = (b - r) / d + 2.0
    else:
        h = (r - g) / d + 4.0
    return ((h * 60.0) % 360.0, s * 100.0, l * 100.0, False)


def _hwb_to_srgb(h: float, w: float, b: float) -> tuple[float, float, float]:
    wf = w / 100.0
    bf = b / 100.0
    if wf + bf >= 1.0:
        gray = _clamp01(wf / (wf + bf)) if (wf + bf) > 0.0 else 0.0
        return (gray, gray, gray)
    r, g, bl = _hsl_to_srgb(h, 100.0, 50.0)
    scale = 1.0 - wf - bf
    return (_clamp01(r * scale + wf), _clamp01(g * scale + wf), _clamp01(bl * scale + wf))


def _srgb_to_hwb(r: float, g: float, b: float) -> tuple[float, float, float, bool]:
    h, _, _, powerless = _srgb_to_hsl(r, g, b)
    w = min(r, g, b) * 100.0
    bl = (1.0 - max(r, g, b)) * 100.0
    return (h, w, bl, powerless or (w + bl >= 100.0 - 1e-9))


def _space_to_srgb(space: str, c0: float, c1: float, c2: float) -> tuple[float, float, float] | None:
    if space == "srgb":
        return (_clamp01(c0), _clamp01(c1), _clamp01(c2))
    if space == "srgb-linear":
        return (_clamp01(_lin_to_srgb(c0)), _clamp01(_lin_to_srgb(c1)), _clamp01(_lin_to_srgb(c2)))
    if space == "display-p3":
        x, y, z = _mat3(_M_P3_TO_D65, _srgb_to_lin(c0), _srgb_to_lin(c1), _srgb_to_lin(c2))
        r, g, b = _xyz_d65_to_srgb_unclamped(x, y, z)
        return (_clamp01(r), _clamp01(g), _clamp01(b))
    if space == "a98-rgb":
        x, y, z = _mat3(_M_A98_TO_D65, _a98_to_lin(c0), _a98_to_lin(c1), _a98_to_lin(c2))
        r, g, b = _xyz_d65_to_srgb_unclamped(x, y, z)
        return (_clamp01(r), _clamp01(g), _clamp01(b))
    if space == "prophoto-rgb":
        x50, y50, z50 = _mat3(_M_PROPHOTO_TO_D50, _prophoto_to_lin(c0), _prophoto_to_lin(c1), _prophoto_to_lin(c2))
        x65, y65, z65 = _mat3(_M_D50_TO_D65, x50, y50, z50)
        r, g, b = _xyz_d65_to_srgb_unclamped(x65, y65, z65)
        return (_clamp01(r), _clamp01(g), _clamp01(b))
    if space == "rec2020":
        x, y, z = _mat3(_M_REC2020_TO_D65, _rec2020_to_lin(c0), _rec2020_to_lin(c1), _rec2020_to_lin(c2))
        r, g, b = _xyz_d65_to_srgb_unclamped(x, y, z)
        return (_clamp01(r), _clamp01(g), _clamp01(b))
    if space in ("xyz", "xyz-d65"):
        r, g, b = _xyz_d65_to_srgb_unclamped(c0, c1, c2)
        return (_clamp01(r), _clamp01(g), _clamp01(b))
    if space == "xyz-d50":
        x65, y65, z65 = _mat3(_M_D50_TO_D65, c0, c1, c2)
        r, g, b = _xyz_d65_to_srgb_unclamped(x65, y65, z65)
        return (_clamp01(r), _clamp01(g), _clamp01(b))
    if space == "lab":
        return _lab_to_srgb(max(0.0, min(100.0, c0)), c1, c2)
    if space == "lch":
        c = max(0.0, c1)
        hr = math.radians(c2 % 360.0)
        return _lab_to_srgb(max(0.0, min(100.0, c0)), c * math.cos(hr), c * math.sin(hr))
    if space == "oklab":
        return _oklab_to_srgb(max(0.0, min(1.0, c0)), c1, c2)
    if space == "oklch":
        c = max(0.0, c1)
        hr = math.radians(c2 % 360.0)
        return _oklab_to_srgb(max(0.0, min(1.0, c0)), c * math.cos(hr), c * math.sin(hr))
    if space == "hsl":
        return _hsl_to_srgb(c0, c1, c2)
    if space == "hwb":
        return _hwb_to_srgb(c0, c1, c2)
    return None


def _srgb_to_space(space: str, r: float, g: float, b: float) -> tuple[float, float, float, int, bool] | None:
    """Return (c0, c1, c2, hue_idx_or_neg1, hue_is_powerless)."""
    if space == "srgb":
        return (r, g, b, -1, False)
    if space == "srgb-linear":
        return (_srgb_to_lin(r), _srgb_to_lin(g), _srgb_to_lin(b), -1, False)
    if space == "display-p3":
        x, y, z = _srgb_to_xyz_d65(r, g, b)
        pr, pg, pb = _mat3(_M_D65_TO_P3, x, y, z)
        return (_lin_to_srgb(pr), _lin_to_srgb(pg), _lin_to_srgb(pb), -1, False)
    if space == "a98-rgb":
        x, y, z = _srgb_to_xyz_d65(r, g, b)
        ar, ag, ab = _mat3(_M_D65_TO_A98, x, y, z)
        return (_lin_to_a98(ar), _lin_to_a98(ag), _lin_to_a98(ab), -1, False)
    if space == "prophoto-rgb":
        x65, y65, z65 = _srgb_to_xyz_d65(r, g, b)
        x50, y50, z50 = _mat3(_M_D65_TO_D50, x65, y65, z65)
        pr, pg, pb = _mat3(_M_D50_TO_PROPHOTO, x50, y50, z50)
        return (_lin_to_prophoto(pr), _lin_to_prophoto(pg), _lin_to_prophoto(pb), -1, False)
    if space == "rec2020":
        x, y, z = _srgb_to_xyz_d65(r, g, b)
        rr, rg, rb = _mat3(_M_D65_TO_REC2020, x, y, z)
        return (_lin_to_rec2020(rr), _lin_to_rec2020(rg), _lin_to_rec2020(rb), -1, False)
    if space in ("xyz", "xyz-d65"):
        x, y, z = _srgb_to_xyz_d65(r, g, b)
        return (x, y, z, -1, False)
    if space == "xyz-d50":
        x65, y65, z65 = _srgb_to_xyz_d65(r, g, b)
        x50, y50, z50 = _mat3(_M_D65_TO_D50, x65, y65, z65)
        return (x50, y50, z50, -1, False)
    if space == "lab":
        L, a, bl = _srgb_to_lab(r, g, b)
        return (L, a, bl, -1, False)
    if space == "lch":
        L, a, bl = _srgb_to_lab(r, g, b)
        c = math.hypot(a, bl)
        h = math.degrees(math.atan2(bl, a)) % 360.0
        return (L, c, h, 2, c < 1e-6)
    if space == "oklab":
        L, a, bl = _srgb_to_oklab(r, g, b)
        return (L, a, bl, -1, False)
    if space == "oklch":
        L, a, bl = _srgb_to_oklab(r, g, b)
        c = math.hypot(a, bl)
        h = math.degrees(math.atan2(bl, a)) % 360.0
        return (L, c, h, 2, c < 1e-6)
    if space == "hsl":
        h, s, l, p = _srgb_to_hsl(r, g, b)
        return (h, s, l, 0, p)
    if space == "hwb":
        h, w, bl, p = _srgb_to_hwb(r, g, b)
        return (h, w, bl, 0, p)
    return None


# ---------------------------------------------------------------------------
# Paren-aware token / delimiter splitting & mini color calc() evaluator
# ---------------------------------------------------------------------------

def _extract_fn_call(s: str) -> tuple[str, str] | None:
    """Parse `name(body)` with CSS EOF-auto-close. Rejects whitespace in `name`,
    mismatched `)`, or trailing characters after the closing `)`."""
    open_idx = s.find("(")
    if open_idx <= 0:
        return None
    name = s[:open_idx]
    if not all((c.isascii() and (c.isalpha() or c == "-")) for c in name):
        return None
    depth = 1
    i = open_idx + 1
    n = len(s)
    close_idx = -1
    while i < n:
        c = s[i]
        if c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
            if depth == 0:
                close_idx = i
                break
        i += 1
    if close_idx >= 0:
        if close_idx != n - 1:
            return None
        return (name.lower(), s[open_idx + 1:close_idx])
    # CSS EOF-auto-close: balance unclosed `(` at end of string
    return (name.lower(), s[open_idx + 1:])


def _split_top_commas(body: str) -> list[str] | None:
    out: list[str] = []
    depth = 0
    start = 0
    for i, c in enumerate(body):
        if c == "(":
            depth += 1
        elif c == ")":
            if depth == 0:
                return None
            depth -= 1
        elif c == "," and depth == 0:
            out.append(_trim_ws(body[start:i]))
            start = i + 1
    out.append(_trim_ws(body[start:]))
    return out


def _split_top_slash(body: str) -> tuple[str, str | None] | None:
    depth = 0
    slash_idx = -1
    for i, c in enumerate(body):
        if c == "(":
            depth += 1
        elif c == ")":
            if depth == 0:
                return None
            depth -= 1
        elif c == "/" and depth == 0:
            if slash_idx >= 0:
                return None
            slash_idx = i
    if slash_idx < 0:
        return (body, None)
    return (body[:slash_idx], body[slash_idx + 1:])


def _split_top_tokens(body: str) -> list[str] | None:
    out: list[str] = []
    depth = 0
    start = -1
    for i, c in enumerate(body):
        if c == "(":
            if start < 0:
                start = i
            depth += 1
        elif c == ")":
            if depth == 0:
                return None
            depth -= 1
        elif c in _SVG_WS and depth == 0:
            if start >= 0:
                out.append(body[start:i])
                start = -1
        else:
            if start < 0:
                start = i
    if start >= 0:
        out.append(body[start:])
    return out


def _has_top_comma(body: str) -> bool:
    depth = 0
    for c in body:
        if c == "(":
            depth += 1
        elif c == ")":
            if depth > 0:
                depth -= 1
        elif c == "," and depth == 0:
            return True
    return False


_COLOR_CALC_PREFIXES = ("-webkit-calc(", "clamp(", "calc(", "min(", "max(")


def _match_calc_prefix(buf: str, pos: int) -> str | None:
    rem = len(buf) - pos
    for pref in _COLOR_CALC_PREFIXES:
        plen = len(pref)
        if rem >= plen and buf[pos:pos + plen].lower() == pref:
            return pref
    return None


def _eval_color_calc(
    raw: str,
    *,
    num_strict: Callable[[str], float | None],
    pct_scale: float | None,
    allow_angle: bool = False,
    require_pct: bool = False,
    env: dict[str, float] | None = None,
) -> float | None:
    """Evaluate CSS `calc()`/`min()`/`max()`/`clamp()` inside a color channel,
    angle, or `color-mix()` percentage (with optional relative-color `env`)."""
    buf = _trim_ws(raw)
    if _match_calc_prefix(buf, 0) is None:
        return None
    n = len(buf)
    pos = [0]
    # dim: 0=number, 1=pct, 2=angle
    DIM_NUM, DIM_PCT, DIM_ANG = 0, 1, 2

    def skip_ws() -> bool:
        s = pos[0]
        while pos[0] < n and buf[pos[0]] in _SVG_WS:
            pos[0] += 1
        return pos[0] > s

    def close_paren_or_eof() -> bool:
        skip_ws()
        if pos[0] >= n:
            return True
        if buf[pos[0]] == ")":
            pos[0] += 1
            return True
        return False

    def parse_math_fn(depth: int) -> tuple[float, int] | None:
        if depth > 32:
            return None
        pref = _match_calc_prefix(buf, pos[0])
        if pref is None:
            return None
        pos[0] += len(pref)
        if pref in ("calc(", "-webkit-calc("):
            val = parse_expr(depth + 1)
            if val is None or not close_paren_or_eof():
                return None
            return val
        args: list[tuple[float, int]] = []
        while True:
            v = parse_expr(depth + 1)
            if v is None:
                return None
            args.append(v)
            skip_ws()
            if pos[0] < n and buf[pos[0]] == ",":
                pos[0] += 1
                continue
            if not close_paren_or_eof():
                return None
            break
        if pref == "clamp(":
            if len(args) != 3:
                return None
        elif not args:
            return None
        d0 = args[0][1]
        if any(a[1] != d0 for a in args):
            return None
        vals = [a[0] for a in args]
        if any(math.isnan(v) for v in vals):
            return (math.nan, d0)
        if pref == "min(":
            return (min(vals), d0)
        if pref == "max(":
            return (max(vals), d0)
        return (max(vals[0], min(vals[1], vals[2])), d0)

    def parse_factor(depth: int) -> tuple[float, int] | None:
        if depth > 32:
            return None
        skip_ws()
        if pos[0] >= n:
            return None
        if _match_calc_prefix(buf, pos[0]) is not None:
            return parse_math_fn(depth + 1)
        if buf[pos[0]] == "(":
            pos[0] += 1
            v = parse_expr(depth + 1)
            if v is None or not close_paren_or_eof():
                return None
            return v
        i = pos[0]
        if (buf[i].isascii() and buf[i].isalpha()) or (
            buf[i] == "-" and i + 1 < n and buf[i + 1].isascii() and buf[i + 1].isalpha()
        ):
            j = i + 1
            while j < n and buf[j].isascii() and (buf[j].isalnum() or buf[j] in "-_"):
                j += 1
            if j < n and buf[j] == "(":
                return None
            kw = buf[i:j].lower()
            pos[0] = j
            if env is not None and kw in env:
                return (env[kw], DIM_NUM)
            if kw == "pi":
                return (math.pi, DIM_NUM)
            if kw == "e":
                return (math.e, DIM_NUM)
            if kw == "infinity":
                return (math.inf, DIM_NUM)
            if kw == "-infinity":
                return (-math.inf, DIM_NUM)
            if kw == "nan":
                return (math.nan, DIM_NUM)
            return None
        num_start = i
        if i < n and buf[i] in "+-":
            i += 1
        int_start = i
        while i < n and "0" <= buf[i] <= "9":
            i += 1
        has_d = i > int_start
        if i < n and buf[i] == ".":
            i += 1
            f_start = i
            while i < n and "0" <= buf[i] <= "9":
                i += 1
            has_d = has_d or (i > f_start)
        if not has_d:
            return None
        if i < n and buf[i] in "eE":
            j = i + 1
            if j < n and buf[j] in "+-":
                j += 1
            e_start = j
            while j < n and "0" <= buf[j] <= "9":
                j += 1
            if j > e_start:
                i = j
        v = num_strict(buf[num_start:i])
        if v is None:
            return None
        u_start = i
        if i < n and buf[i] == "%":
            i += 1
        else:
            while i < n and buf[i].isascii() and buf[i].isalpha():
                i += 1
        unit = buf[u_start:i].lower()
        pos[0] = i
        if not unit:
            return (v, DIM_NUM)
        if unit == "%":
            if pct_scale is None:
                return None
            return (v * (pct_scale / 100.0), DIM_PCT if require_pct else DIM_NUM)
        if allow_angle:
            if unit == "deg":
                return (v, DIM_ANG)
            if unit == "rad":
                return (v * (180.0 / math.pi), DIM_ANG)
            if unit == "grad":
                return (v * 0.9, DIM_ANG)
            if unit == "turn":
                return (v * 360.0, DIM_ANG)
        return None

    def parse_term(depth: int) -> tuple[float, int] | None:
        lhs = parse_factor(depth)
        if lhs is None:
            return None
        while True:
            saved = pos[0]
            skip_ws()
            if pos[0] < n and buf[pos[0]] in "*/":
                op = buf[pos[0]]
                pos[0] += 1
                rhs = parse_factor(depth)
                if rhs is None:
                    return None
                if op == "*":
                    if lhs[1] == DIM_NUM:
                        lhs = (lhs[0] * rhs[0], rhs[1])
                    elif rhs[1] == DIM_NUM:
                        lhs = (lhs[0] * rhs[0], lhs[1])
                    else:
                        return None
                else:
                    if rhs[1] == DIM_NUM:
                        dim = lhs[1]
                    elif lhs[1] == rhs[1]:
                        dim = DIM_NUM
                    else:
                        return None
                    if rhs[0] == 0.0:
                        if lhs[0] == 0.0 or math.isnan(lhs[0]):
                            val = math.nan
                        else:
                            val = math.copysign(math.inf, lhs[0]) * math.copysign(1.0, rhs[0])
                    else:
                        val = lhs[0] / rhs[0]
                    lhs = (val, dim)
            else:
                pos[0] = saved
                break
        return lhs

    def parse_expr(depth: int) -> tuple[float, int] | None:
        lhs = parse_term(depth)
        if lhs is None:
            return None
        while True:
            saved = pos[0]
            ws_b = skip_ws()
            if pos[0] < n and buf[pos[0]] in "+-":
                if not ws_b:
                    return None
                op = buf[pos[0]]
                pos[0] += 1
                if not skip_ws():
                    return None
                rhs = parse_term(depth)
                if rhs is None or lhs[1] != rhs[1]:
                    return None
                lhs = ((lhs[0] + rhs[0]) if op == "+" else (lhs[0] - rhs[0]), lhs[1])
            else:
                pos[0] = saved
                break
        return lhs

    res = parse_math_fn(0)
    skip_ws()
    if res is None or pos[0] != n:
        return None
    val, dim = res
    if require_pct:
        if dim != DIM_PCT:
            return None
    elif allow_angle:
        if dim not in (DIM_NUM, DIM_ANG):
            return None
    else:
        if dim != DIM_NUM:
            return None
    if math.isnan(val):
        return 0.0
    if math.isinf(val):
        if allow_angle:
            return 0.0
        return 1e9 if val > 0.0 else -1e9
    return val


# ---------------------------------------------------------------------------
# Component & color parsers
# ---------------------------------------------------------------------------

def _parse_angle_tok(
    tok: str,
    num_strict: Callable[[str], float | None],
    allow_none: bool,
    env: dict[str, float] | None,
) -> float | None:
    low = tok.lower()
    if low == "none":
        return 0.0 if allow_none else None
    if env is not None and low in env:
        return env[low]
    if _match_calc_prefix(tok, 0) is not None:
        return _eval_color_calc(tok, num_strict=num_strict, pct_scale=None, allow_angle=True, env=env)
    for suf, mult in (("turn", 360.0), ("grad", 0.9), ("deg", 1.0), ("rad", 180.0 / math.pi)):
        if low.endswith(suf):
            v = num_strict(tok[:-len(suf)])
            return None if v is None else v * mult
    return num_strict(tok)


def _parse_channel_tok(
    tok: str,
    num_strict: Callable[[str], float | None],
    pct_scale: float,
    allow_none: bool,
    env: dict[str, float] | None,
) -> tuple[float, bool] | None:
    """Return (value, was_percent) or None."""
    low = tok.lower()
    if low == "none":
        return (0.0, False) if allow_none else None
    if env is not None and low in env:
        return (env[low], False)
    if _match_calc_prefix(tok, 0) is not None:
        v = _eval_color_calc(tok, num_strict=num_strict, pct_scale=pct_scale, allow_angle=False, env=env)
        return None if v is None else (v, False)
    if tok.endswith("%"):
        v = num_strict(tok[:-1])
        return None if v is None else (v * (pct_scale / 100.0), True)
    v = num_strict(tok)
    return None if v is None else (v, False)


def _parse_alpha_tok(
    tok: str,
    num_strict: Callable[[str], float | None],
    allow_none: bool,
    env: dict[str, float] | None,
) -> float | None:
    res = _parse_channel_tok(tok, num_strict, 1.0, allow_none, env)
    if res is None:
        return None
    return _clamp01(res[0])


def _interp_hue(h1: float, h2: float, w1: float, w2: float, method: str) -> float:
    a = h1 % 360.0
    b = h2 % 360.0
    diff = b - a
    if method == "shorter":
        if diff > 180.0:
            a += 360.0
        elif diff < -180.0:
            b += 360.0
    elif method == "longer":
        if 0.0 < diff < 180.0:
            a += 360.0
        elif -180.0 < diff <= 0.0:
            b += 360.0
    elif method == "increasing":
        if b < a:
            b += 360.0
    elif method == "decreasing":
        if a < b:
            a += 360.0
    return (a * w1 + b * w2) % 360.0


_POLAR_SPACES = frozenset(("hsl", "hwb", "lch", "oklch"))
_ALL_MIX_SPACES = frozenset((
    "srgb", "srgb-linear", "display-p3", "a98-rgb", "prophoto-rgb", "rec2020",
    "xyz", "xyz-d65", "xyz-d50", "lab", "lch", "oklab", "oklch", "hsl", "hwb",
))
_COLOR_FN_SPACES = frozenset((
    "srgb", "srgb-linear", "display-p3", "a98-rgb", "prophoto-rgb", "rec2020",
    "xyz", "xyz-d65", "xyz-d50",
))


def parse_css_color4(
    raw: str,
    *,
    named_colors: dict[str, tuple[int, int, int]],
    num_strict: Callable[[str], float | None],
    allow_transparent: bool = False,
    depth: int = 0,
) -> RGBA | None:
    """Parse any CSS Color 4/5 color string into sRGB `(r, g, b, a)` in `[0, 1]`.

    Handles named colors, CSS Color 4 system colors, `#RGB/#RGBA/#RRGGBB/#RRGGBBAA`,
    `rgb()`/`rgba()`, `hsl()`/`hsla()` (all angle units, modern/legacy syntax,
    `none`, `calc()`), `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`,
    `color(...)`, `color-mix(...)`, `light-dark(...)`, and relative colors
    (`fn(from <origin> ...)`).
    """
    if depth > _MAX_DEPTH:
        return None
    s = _trim_ws(raw)
    if not s:
        return None
    low = s.lower()
    if low == "none":
        return None
    if low == "transparent":
        return (0.0, 0.0, 0.0, 0.0) if allow_transparent else None
    named = named_colors.get(low)
    if named is not None:
        return (named[0] / 255.0, named[1] / 255.0, named[2] / 255.0, 1.0)
    sys_c = SYSTEM_COLORS.get(low)
    if sys_c is not None:
        return (sys_c[0] / 255.0, sys_c[1] / 255.0, sys_c[2] / 255.0, 1.0)
    if s.startswith("#"):
        h = s[1:]
        if not h or not all(c in "0123456789abcdefABCDEF" for c in h):
            return None
        if len(h) == 3:
            return (int(h[0]*2, 16)/255.0, int(h[1]*2, 16)/255.0, int(h[2]*2, 16)/255.0, 1.0)
        if len(h) == 4:
            return (int(h[0]*2, 16)/255.0, int(h[1]*2, 16)/255.0, int(h[2]*2, 16)/255.0, int(h[3]*2, 16)/255.0)
        if len(h) == 6:
            return (int(h[0:2], 16)/255.0, int(h[2:4], 16)/255.0, int(h[4:6], 16)/255.0, 1.0)
        if len(h) == 8:
            return (int(h[0:2], 16)/255.0, int(h[2:4], 16)/255.0, int(h[4:6], 16)/255.0, int(h[6:8], 16)/255.0)
        return None

    call = _extract_fn_call(s)
    if call is None:
        return None
    kind, inner = call
    body = _trim_ws(inner)
    if not body:
        return None

    def rec(sub: str) -> RGBA | None:
        return parse_css_color4(
            sub, named_colors=named_colors, num_strict=num_strict,
            allow_transparent=True, depth=depth + 1,
        )

    # --- light-dark(c1, c2) ---
    if kind == "light-dark":
        parts = _split_top_commas(body)
        if parts is None or len(parts) != 2 or not parts[0] or not parts[1]:
            return None
        c1 = rec(parts[0])
        c2 = rec(parts[1])
        if c1 is None or c2 is None:
            return None
        return c1

    # --- color-mix(in <space> [<hue-method>], <c1> [<p1>], <c2> [<p2>]) ---
    if kind == "color-mix":
        parts = _split_top_commas(body)
        if parts is None or len(parts) != 3:
            return None
        hdr = _split_top_tokens(parts[0])
        if hdr is None or len(hdr) not in (2, 4) or hdr[0].lower() != "in":
            return None
        space = hdr[1].lower()
        if space not in _ALL_MIX_SPACES:
            return None
        hue_method = "shorter"
        if len(hdr) == 4:
            if space not in _POLAR_SPACES or hdr[3].lower() != "hue":
                return None
            hm = hdr[2].lower()
            if hm not in ("shorter", "longer", "increasing", "decreasing"):
                return None
            hue_method = hm

        def parse_stop(seg: str) -> tuple[RGBA, float | None] | None:
            toks = _split_top_tokens(seg)
            if toks is None or len(toks) not in (1, 2):
                return None
            if len(toks) == 1:
                c = rec(toks[0])
                return None if c is None else (c, None)
            def try_pct(t: str) -> float | None:
                if _match_calc_prefix(t, 0) is not None:
                    v = _eval_color_calc(t, num_strict=num_strict, pct_scale=100.0, require_pct=True)
                elif t.endswith("%"):
                    v = num_strict(t[:-1])
                else:
                    return None
                if v is None or v < 0.0 or v > 100.0:
                    return None
                return v
            p0 = try_pct(toks[0])
            if p0 is not None:
                c = rec(toks[1])
                return None if c is None else (c, p0)
            p1 = try_pct(toks[1])
            if p1 is not None:
                c = rec(toks[0])
                return None if c is None else (c, p1)
            return None

        st1 = parse_stop(parts[1])
        st2 = parse_stop(parts[2])
        if st1 is None or st2 is None:
            return None
        (r1, g1, b1, a1), p1 = st1
        (r2, g2, b2, a2), p2 = st2
        if p1 is None and p2 is None:
            p1, p2 = 50.0, 50.0
        elif p1 is None:
            p1 = 100.0 - p2
        elif p2 is None:
            p2 = 100.0 - p1
        total = p1 + p2
        if total == 0.0:
            w1, w2, alpha_mult = 0.5, 0.5, 0.0
        elif total < 100.0:
            alpha_mult = total / 100.0
            w1, w2 = p1 / total, p2 / total
        else:
            alpha_mult = 1.0
            w1, w2 = p1 / total, p2 / total

        s1 = _srgb_to_space(space, r1, g1, b1)
        s2 = _srgb_to_space(space, r2, g2, b2)
        if s1 is None or s2 is None:
            return None
        v1 = [s1[0], s1[1], s1[2]]
        v2 = [s2[0], s2[1], s2[2]]
        hue_idx = s1[3]
        h1_none, h2_none = s1[4], s2[4]
        out_a = a1 * w1 + a2 * w2
        res = [0.0, 0.0, 0.0]
        for idx in range(3):
            if idx == hue_idx:
                if h1_none and h2_none:
                    res[idx] = 0.0
                elif h1_none:
                    res[idx] = v2[idx]
                elif h2_none:
                    res[idx] = v1[idx]
                else:
                    res[idx] = _interp_hue(v1[idx], v2[idx], w1, w2, hue_method)
            else:
                if out_a <= 0.0:
                    res[idx] = v1[idx] * w1 + v2[idx] * w2
                else:
                    res[idx] = (v1[idx] * a1 * w1 + v2[idx] * a2 * w2) / out_a
        rgb = _space_to_srgb(space, res[0], res[1], res[2])
        if rgb is None:
            return None
        return (rgb[0], rgb[1], rgb[2], _clamp01(out_a * alpha_mult))

    # --- Space-separated or comma-separated functional colors ---
    if kind not in ("rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch", "color"):
        return None

    # Comma syntax is ONLY valid for legacy rgb/rgba/hsl/hsla (and never relative `from`).
    if _has_top_comma(body):
        if kind not in ("rgb", "rgba", "hsl", "hsla"):
            return None
        if "/" in body:
            # Reject commas mixed with top-level `/`
            sl = _split_top_slash(body)
            if sl is None or sl[1] is not None:
                return None
        parts = _split_top_commas(body)
        if parts is None or len(parts) not in (3, 4):
            return None
        # Each comma-separated arg must be a single top-level token (reject `255,0 0`)
        for p in parts:
            toks = _split_top_tokens(p)
            if toks is None or len(toks) != 1:
                return None
        a = _parse_alpha_tok(parts[3], num_strict, False, None) if len(parts) == 4 else 1.0
        if a is None:
            return None
        if kind in ("rgb", "rgba"):
            c0 = _parse_channel_tok(parts[0], num_strict, 255.0, False, None)
            c1 = _parse_channel_tok(parts[1], num_strict, 255.0, False, None)
            c2 = _parse_channel_tok(parts[2], num_strict, 255.0, False, None)
            if c0 is None or c1 is None or c2 is None:
                return None
            # Legacy comma rgb() forbids mixing numbers and percentages (unless calc)
            has_pct = (c0[1], c1[1], c2[1])
            has_calc = tuple(_match_calc_prefix(parts[i], 0) is not None for i in range(3))
            if not any(has_calc) and any(has_pct) and not all(has_pct):
                return None
            return (_clamp01(c0[0] / 255.0), _clamp01(c1[0] / 255.0), _clamp01(c2[0] / 255.0), a)
        # Legacy comma hsl()/hsla(): S and L require `%` (or calc)
        h = _parse_angle_tok(parts[0], num_strict, False, None)
        s_ch = _parse_channel_tok(parts[1], num_strict, 100.0, False, None)
        l_ch = _parse_channel_tok(parts[2], num_strict, 100.0, False, None)
        if h is None or s_ch is None or l_ch is None:
            return None
        if (not s_ch[1] and _match_calc_prefix(parts[1], 0) is None) or (
            not l_ch[1] and _match_calc_prefix(parts[2], 0) is None
        ):
            return None
        r, g, b = _hsl_to_srgb(h, s_ch[0], l_ch[0])
        return (r, g, b, a)

    # Space-separated modern syntax (with optional `from <origin>` and optional `/ <alpha>`).
    sl = _split_top_slash(body)
    if sl is None:
        return None
    lhs_s, rhs_s = sl
    lhs = _split_top_tokens(lhs_s)
    if lhs is None or not lhs:
        return None
    rhs_tok: str | None = None
    if rhs_s is not None:
        rhs_toks = _split_top_tokens(rhs_s)
        if rhs_toks is None or len(rhs_toks) != 1:
            return None
        rhs_tok = rhs_toks[0]

    env: dict[str, float] | None = None
    origin_rgba: RGBA | None = None
    idx = 0
    if lhs[0].lower() == "from":
        if len(lhs) < 5:
            return None
        origin_rgba = rec(lhs[1])
        if origin_rgba is None:
            return None
        idx = 2

    if kind == "color":
        if len(lhs) - idx != 4:
            return None
        space = lhs[idx].lower()
        if space not in _COLOR_FN_SPACES:
            return None
        if origin_rgba is not None:
            conv = _srgb_to_space(space, origin_rgba[0], origin_rgba[1], origin_rgba[2])
            if conv is None:
                return None
            if space.startswith("xyz"):
                env = {"x": conv[0], "y": conv[1], "z": conv[2], "alpha": origin_rgba[3]}
            else:
                env = {"r": conv[0], "g": conv[1], "b": conv[2], "alpha": origin_rgba[3]}
        c0 = _parse_channel_tok(lhs[idx + 1], num_strict, 1.0, True, env)
        c1 = _parse_channel_tok(lhs[idx + 2], num_strict, 1.0, True, env)
        c2 = _parse_channel_tok(lhs[idx + 3], num_strict, 1.0, True, env)
        if c0 is None or c1 is None or c2 is None:
            return None
        a = _parse_alpha_tok(rhs_tok, num_strict, True, env) if rhs_tok is not None else (
            origin_rgba[3] if origin_rgba is not None else 1.0
        )
        if a is None:
            return None
        rgb = _space_to_srgb(space, c0[0], c1[0], c2[0])
        return None if rgb is None else (rgb[0], rgb[1], rgb[2], a)

    if len(lhs) - idx != 3:
        return None
    t0, t1, t2 = lhs[idx], lhs[idx + 1], lhs[idx + 2]

    if origin_rgba is not None:
        or_, og, ob, oa = origin_rgba
        if kind in ("rgb", "rgba"):
            env = {"r": or_ * 255.0, "g": og * 255.0, "b": ob * 255.0, "alpha": oa}
        elif kind in ("hsl", "hsla"):
            oh, os_, ol, _ = _srgb_to_hsl(or_, og, ob)
            env = {"h": oh, "s": os_, "l": ol, "alpha": oa}
        elif kind == "hwb":
            oh, ow, obl, _ = _srgb_to_hwb(or_, og, ob)
            env = {"h": oh, "w": ow, "b": obl, "alpha": oa}
        elif kind == "lab":
            ol, oa_, ob_ = _srgb_to_lab(or_, og, ob)
            env = {"l": ol, "a": oa_, "b": ob_, "alpha": oa}
        elif kind == "lch":
            conv = _srgb_to_space("lch", or_, og, ob)
            assert conv is not None
            env = {"l": conv[0], "c": conv[1], "h": conv[2], "alpha": oa}
        elif kind == "oklab":
            ol, oa_, ob_ = _srgb_to_oklab(or_, og, ob)
            env = {"l": ol, "a": oa_, "b": ob_, "alpha": oa}
        elif kind == "oklch":
            conv = _srgb_to_space("oklch", or_, og, ob)
            assert conv is not None
            env = {"l": conv[0], "c": conv[1], "h": conv[2], "alpha": oa}

    a = _parse_alpha_tok(rhs_tok, num_strict, True, env) if rhs_tok is not None else (
        origin_rgba[3] if origin_rgba is not None else 1.0
    )
    if a is None:
        return None

    if kind in ("rgb", "rgba"):
        c0 = _parse_channel_tok(t0, num_strict, 255.0, True, env)
        c1 = _parse_channel_tok(t1, num_strict, 255.0, True, env)
        c2 = _parse_channel_tok(t2, num_strict, 255.0, True, env)
        if c0 is None or c1 is None or c2 is None:
            return None
        return (_clamp01(c0[0] / 255.0), _clamp01(c1[0] / 255.0), _clamp01(c2[0] / 255.0), a)
    if kind in ("hsl", "hsla"):
        h = _parse_angle_tok(t0, num_strict, True, env)
        c1 = _parse_channel_tok(t1, num_strict, 100.0, True, env)
        c2 = _parse_channel_tok(t2, num_strict, 100.0, True, env)
        if h is None or c1 is None or c2 is None:
            return None
        r, g, b = _hsl_to_srgb(h, c1[0], c2[0])
        return (r, g, b, a)
    if kind == "hwb":
        h = _parse_angle_tok(t0, num_strict, True, env)
        c1 = _parse_channel_tok(t1, num_strict, 100.0, True, env)
        c2 = _parse_channel_tok(t2, num_strict, 100.0, True, env)
        if h is None or c1 is None or c2 is None:
            return None
        r, g, b = _hwb_to_srgb(h, c1[0], c2[0])
        return (r, g, b, a)
    if kind == "lab":
        c0 = _parse_channel_tok(t0, num_strict, 100.0, True, env)
        c1 = _parse_channel_tok(t1, num_strict, 125.0, True, env)
        c2 = _parse_channel_tok(t2, num_strict, 125.0, True, env)
        if c0 is None or c1 is None or c2 is None:
            return None
        r, g, b = _lab_to_srgb(max(0.0, min(100.0, c0[0])), c1[0], c2[0])
        return (r, g, b, a)
    if kind == "lch":
        c0 = _parse_channel_tok(t0, num_strict, 100.0, True, env)
        c1 = _parse_channel_tok(t1, num_strict, 150.0, True, env)
        h = _parse_angle_tok(t2, num_strict, True, env)
        if c0 is None or c1 is None or h is None:
            return None
        rgb = _space_to_srgb("lch", c0[0], c1[0], h)
        return None if rgb is None else (rgb[0], rgb[1], rgb[2], a)
    if kind == "oklab":
        c0 = _parse_channel_tok(t0, num_strict, 1.0, True, env)
        c1 = _parse_channel_tok(t1, num_strict, 0.4, True, env)
        c2 = _parse_channel_tok(t2, num_strict, 0.4, True, env)
        if c0 is None or c1 is None or c2 is None:
            return None
        r, g, b = _oklab_to_srgb(max(0.0, min(1.0, c0[0])), c1[0], c2[0])
        return (r, g, b, a)
    if kind == "oklch":
        c0 = _parse_channel_tok(t0, num_strict, 1.0, True, env)
        c1 = _parse_channel_tok(t1, num_strict, 0.4, True, env)
        h = _parse_angle_tok(t2, num_strict, True, env)
        if c0 is None or c1 is None or h is None:
            return None
        rgb = _space_to_srgb("oklch", c0[0], c1[0], h)
        return None if rgb is None else (rgb[0], rgb[1], rgb[2], a)
    return None
