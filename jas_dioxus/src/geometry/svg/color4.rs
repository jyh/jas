//! CSS Color 4 & 5 parser and color-space converter for SVG import (row 744).
//!
//! Mirrors Python `jas/geometry/svg_color4.py` and Swift
//! `JasSwift/Sources/Geometry/SvgColor4.swift`.

use std::collections::{HashMap, HashSet};
use crate::geometry::element::Color;
use super::{lookup_named_color, parse_svg_number_strict, trim_svg_ws};

/// Uncut CSS Color 4/5 value in its own color space.
/// `None` in `c` or `alpha` denotes a CSS missing (`none`) or powerless component.
#[derive(Clone, Copy, Debug)]
pub(super) struct CssColor {
    space: &'static str,
    c: [Option<f64>; 3],
    alpha: Option<f64>,
}

const MAX_DEPTH: usize = 16;

const M_SRGB_TO_D65: [f64; 9] = [
    0.4123907992659595, 0.357584339383878, 0.1804807884018343,
    0.21263900587151036, 0.715168678767756, 0.07219231536073371,
    0.01933081871559185, 0.11919477979462599, 0.9505321522496607,
];
const M_D65_TO_SRGB: [f64; 9] = [
    3.2409699419045226, -1.537383177570094, -0.4986107602930034,
    -0.9692436362808796, 1.8759675015077202, 0.04155505740717559,
    0.05563007969699366, -0.20397695888897652, 1.0569715142428786,
];
const M_D65_TO_D50: [f64; 9] = [
    1.0479298208405488, 0.022946793341019088, -0.05019222954313557,
    0.029627815688159344, 0.990434484573249, -0.01707382502938514,
    -0.009243058152591178, 0.015055144896577895, 0.7518742899580008,
];
const M_D50_TO_D65: [f64; 9] = [
    0.9554734527042182, -0.023098536874261423, 0.0632593086610217,
    -0.028369706963208136, 1.0099954580058226, 0.021041398966943008,
    0.012314001688319899, -0.020507696433477912, 1.3303659366080753,
];
const M_P3_TO_D65: [f64; 9] = [
    0.4865709486482162, 0.26566769316909306, 0.1982172852343625,
    0.2289745640697488, 0.6917385218365064, 0.079286914093745,
    0.0, 0.04511338185890264, 1.043944368900976,
];
const M_D65_TO_P3: [f64; 9] = [
    2.493496911941425, -0.9313836179191237, -0.4027107844507168,
    -0.8294889695615747, 1.7626640603183459, 0.023624685841943584,
    0.03584583024378436, -0.07617238926804176, 0.9568845240076871,
];
const M_A98_TO_D65: [f64; 9] = [
    0.5766690429101305, 0.1855582379065463, 0.1882286462349947,
    0.29734497525053605, 0.6273635662554661, 0.07529145849399788,
    0.02703136138641234, 0.07068885253582723, 0.9913375368376388,
];
const M_D65_TO_A98: [f64; 9] = [
    2.0415879038107465, -0.5650069742788596, -0.34473135077832956,
    -0.9692436362808795, 1.8759675015077202, 0.04155505740717557,
    0.013444280632031142, -0.11836239223101838, 1.0151749943912054,
];
const M_PROPHOTO_TO_D50: [f64; 9] = [
    0.7977604896723027, 0.13518583717574031, 0.0313493495815248,
    0.2880711282292934, 0.7118432178101014, 0.00008565396060525902,
    0.0, 0.0, 0.8251046025104601,
];
const M_D50_TO_PROPHOTO: [f64; 9] = [
    1.3457989731028281, -0.25558010007997534, -0.05110628506753401,
    -0.5446224939028347, 1.5082327413132781, 0.02053603239147973,
    0.0, 0.0, 1.2119675456389454,
];
const M_REC2020_TO_D65: [f64; 9] = [
    0.6369580483012914, 0.14461690358620832, 0.1688809751641721,
    0.2627002120112671, 0.6779980715188708, 0.05930171646986196,
    0.0, 0.028072693049087428, 1.060985057710791,
];
const M_D65_TO_REC2020: [f64; 9] = [
    1.7166511879712674, -0.35567078377639233, -0.25336628137365974,
    -0.6666843518324892, 1.6164812366349395, 0.01576854581391113,
    0.017639857445310783, -0.042770613257808524, 0.9421031212354738,
];

const D50_WX: f64 = 0.3457 / 0.3585;
const D50_WY: f64 = 1.0;
const D50_WZ: f64 = (1.0 - 0.3457 - 0.3585) / 0.3585;
const LAB_EPS: f64 = 216.0 / 24389.0;
const LAB_KAPPA: f64 = 24389.0 / 27.0;
const R2020_ALPHA: f64 = 1.09929682680944;
const R2020_BETA: f64 = 0.018053968510807;

fn lookup_system_color(low: &str) -> Option<(u8, u8, u8)> {
    match low {
        "accentcolor" | "highlight" | "selecteditem" => Some((0, 117, 255)),
        "accentcolortext" | "canvas" | "field" | "highlighttext" | "selecteditemtext" => Some((255, 255, 255)),
        "activetext" => Some((255, 0, 0)),
        "buttonborder" => Some((118, 118, 118)),
        "buttonface" => Some((239, 239, 239)),
        "buttontext" | "canvastext" | "fieldtext" | "marktext" => Some((0, 0, 0)),
        "graytext" => Some((128, 128, 128)),
        "linktext" => Some((0, 0, 238)),
        "mark" => Some((255, 255, 0)),
        "visitedtext" => Some((85, 26, 139)),
        _ => None,
    }
}

fn clamp01(v: f64) -> f64 {
    if v.is_nan() || v <= 0.0 { 0.0 } else if v >= 1.0 { 1.0 } else { v }
}

fn cut_pct(v: f64) -> f64 { clamp01(v / 100.0) * 100.0 }

fn mat3(m: &[f64; 9], x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    (
        m[0] * x + m[1] * y + m[2] * z,
        m[3] * x + m[4] * y + m[5] * z,
        m[6] * x + m[7] * y + m[8] * z,
    )
}

fn srgb_to_lin(c: f64) -> f64 {
    let a = c.abs();
    if a > 0.04045 { ((a + 0.055) / 1.055).powf(2.4).copysign(c) } else { c / 12.92 }
}

fn lin_to_srgb(c: f64) -> f64 {
    let a = c.abs();
    if a > 0.0031308 { (1.055 * a.powf(1.0 / 2.4) - 0.055).copysign(c) } else { 12.92 * c }
}

fn a98_to_lin(c: f64) -> f64 { c.abs().powf(563.0 / 256.0).copysign(c) }
fn lin_to_a98(c: f64) -> f64 { c.abs().powf(256.0 / 563.0).copysign(c) }

fn prophoto_to_lin(c: f64) -> f64 {
    let a = c.abs();
    if a <= 16.0 / 512.0 { c / 16.0 } else { a.powf(1.8).copysign(c) }
}
fn lin_to_prophoto(c: f64) -> f64 {
    let a = c.abs();
    if a < 1.0 / 512.0 { 16.0 * c } else { a.powf(1.0 / 1.8).copysign(c) }
}

fn rec2020_to_lin(c: f64) -> f64 {
    let a = c.abs();
    if a < R2020_BETA * 4.5 { c / 4.5 } else { ((a + R2020_ALPHA - 1.0) / R2020_ALPHA).powf(1.0 / 0.45).copysign(c) }
}
fn lin_to_rec2020(c: f64) -> f64 {
    let a = c.abs();
    if a < R2020_BETA { 4.5 * c } else { (R2020_ALPHA * a.powf(0.45) - (R2020_ALPHA - 1.0)).copysign(c) }
}

fn xyz_d65_to_srgb_unclamped(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let (lr, lg, lb) = mat3(&M_D65_TO_SRGB, x, y, z);
    (lin_to_srgb(lr), lin_to_srgb(lg), lin_to_srgb(lb))
}

fn srgb_to_xyz_d65(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    mat3(&M_SRGB_TO_D65, srgb_to_lin(r), srgb_to_lin(g), srgb_to_lin(b))
}

fn lab_to_xyz_d65(l_val: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let f1 = (l_val + 16.0) / 116.0;
    let f0 = a / 500.0 + f1;
    let f2 = f1 - b / 200.0;
    let x = if f0 * f0 * f0 > LAB_EPS { f0 * f0 * f0 } else { (116.0 * f0 - 16.0) / LAB_KAPPA };
    let y = if l_val > LAB_KAPPA * LAB_EPS { f1 * f1 * f1 } else { l_val / LAB_KAPPA };
    let z = if f2 * f2 * f2 > LAB_EPS { f2 * f2 * f2 } else { (116.0 * f2 - 16.0) / LAB_KAPPA };
    mat3(&M_D50_TO_D65, x * D50_WX, y * D50_WY, z * D50_WZ)
}

fn xyz_d65_to_lab(x65: f64, y65: f64, z65: f64) -> (f64, f64, f64) {
    let (x50, y50, z50) = mat3(&M_D65_TO_D50, x65, y65, z65);
    let f = |t: f64| if t > LAB_EPS { t.cbrt() } else { (LAB_KAPPA * t + 16.0) / 116.0 };
    let fx = f(x50 / D50_WX);
    let fy = f(y50 / D50_WY);
    let fz = f(z50 / D50_WZ);
    (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
}

fn oklab_to_lin_srgb(l_val: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let l_ = l_val + 0.3963377773761749 * a + 0.2158037573099136 * b;
    let m_ = l_val - 0.1055613458156586 * a - 0.0638541728258133 * b;
    let s_ = l_val - 0.0894841775298119 * a - 1.2914855480194092 * b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let lr = 4.076741661347994 * l - 3.307711590408193 * m + 0.230969928729428 * s;
    let lg = -1.2684380040921763 * l + 2.6097574006633715 * m - 0.3413193963102197 * s;
    let lb = -0.004196086541837188 * l - 0.7034186144594493 * m + 1.7076147009309444 * s;
    (lr, lg, lb)
}

fn lin_srgb_to_oklab(lr: f64, lg: f64, lb: f64) -> (f64, f64, f64) {
    let l = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).cbrt();
    let m = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).cbrt();
    let s = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).cbrt();
    (
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    )
}

fn hsl_to_srgb_unclamped(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let hue = h.rem_euclid(360.0);
    let sat = s / 100.0;
    let light = l / 100.0;
    let a = sat * light.min(1.0 - light);
    let at = |n: f64| {
        let k = (n + hue / 30.0) % 12.0;
        light - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    (at(0.0), at(8.0), at(4.0))
}

fn srgb_to_hsl_unclamped(r: f64, g: f64, b: f64) -> (f64, f64, f64, bool) {
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let l = (mx + mn) * 0.5;
    if d <= 1e-5 {
        return (0.0, 0.0, l * 100.0, true);
    }
    let denom = l.min(1.0 - l);
    let mut s = if denom.abs() > 1e-12 { (mx - l) / denom } else { 0.0 };
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let mut h_deg = (h * 60.0).rem_euclid(360.0);
    if s < 0.0 {
        h_deg = (h_deg + 180.0).rem_euclid(360.0);
        s = -s;
    }
    (h_deg, s * 100.0, l * 100.0, false)
}

fn hwb_to_srgb_unclamped(h: f64, w: f64, b: f64) -> (f64, f64, f64) {
    let wf = w / 100.0;
    let bf = b / 100.0;
    if wf + bf >= 1.0 {
        let gray = if wf + bf > 0.0 { wf / (wf + bf) } else { 0.0 };
        return (gray, gray, gray);
    }
    let (r, g, bl) = hsl_to_srgb_unclamped(h, 100.0, 50.0);
    let scale = 1.0 - wf - bf;
    (r * scale + wf, g * scale + wf, bl * scale + wf)
}

fn srgb_to_hwb_unclamped(r: f64, g: f64, b: f64) -> (f64, f64, f64, bool) {
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let (h_deg, powerless) = if d <= 1e-5 {
        (0.0, true)
    } else {
        let h = if mx == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if mx == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        ((h * 60.0).rem_euclid(360.0), false)
    };
    let w = mn * 100.0;
    let bl = (1.0 - mx) * 100.0;
    (h_deg, w, bl, powerless || (w + bl >= 100.0 - 1e-9))
}

fn norm_space(space: &str) -> Option<&'static str> {
    match space {
        "srgb" => Some("srgb"),
        "srgb-linear" => Some("srgb-linear"),
        "display-p3" => Some("display-p3"),
        "a98-rgb" => Some("a98-rgb"),
        "prophoto-rgb" => Some("prophoto-rgb"),
        "rec2020" => Some("rec2020"),
        "xyz" | "xyz-d65" => Some("xyz-d65"),
        "xyz-d50" => Some("xyz-d50"),
        "lab" => Some("lab"),
        "lch" => Some("lch"),
        "oklab" => Some("oklab"),
        "oklch" => Some("oklch"),
        "hsl" => Some("hsl"),
        "hwb" => Some("hwb"),
        _ => None,
    }
}

fn space_hue_idx(space: &str) -> i8 {
    match space {
        "hsl" | "hwb" => 0,
        "lch" | "oklch" => 2,
        _ => -1,
    }
}

fn space_to_xyz_d65(space: &str, c0: f64, c1: f64, c2: f64) -> Option<(f64, f64, f64)> {
    match space {
        "srgb" => Some(srgb_to_xyz_d65(c0, c1, c2)),
        "srgb-linear" => Some(mat3(&M_SRGB_TO_D65, c0, c1, c2)),
        "display-p3" => Some(mat3(&M_P3_TO_D65, srgb_to_lin(c0), srgb_to_lin(c1), srgb_to_lin(c2))),
        "a98-rgb" => Some(mat3(&M_A98_TO_D65, a98_to_lin(c0), a98_to_lin(c1), a98_to_lin(c2))),
        "prophoto-rgb" => {
            let (x50, y50, z50) = mat3(&M_PROPHOTO_TO_D50, prophoto_to_lin(c0), prophoto_to_lin(c1), prophoto_to_lin(c2));
            Some(mat3(&M_D50_TO_D65, x50, y50, z50))
        }
        "rec2020" => Some(mat3(&M_REC2020_TO_D65, rec2020_to_lin(c0), rec2020_to_lin(c1), rec2020_to_lin(c2))),
        "xyz" | "xyz-d65" => Some((c0, c1, c2)),
        "xyz-d50" => Some(mat3(&M_D50_TO_D65, c0, c1, c2)),
        "lab" => Some(lab_to_xyz_d65(c0, c1, c2)),
        "lch" => {
            let hr = c2.rem_euclid(360.0).to_radians();
            Some(lab_to_xyz_d65(c0, c1 * hr.cos(), c1 * hr.sin()))
        }
        "oklab" => {
            let (lr, lg, lb) = oklab_to_lin_srgb(c0, c1, c2);
            Some(mat3(&M_SRGB_TO_D65, lr, lg, lb))
        }
        "oklch" => {
            let hr = c2.rem_euclid(360.0).to_radians();
            let (lr, lg, lb) = oklab_to_lin_srgb(c0, c1 * hr.cos(), c1 * hr.sin());
            Some(mat3(&M_SRGB_TO_D65, lr, lg, lb))
        }
        "hsl" => {
            let (r, g, b) = hsl_to_srgb_unclamped(c0, c1, c2);
            Some(srgb_to_xyz_d65(r, g, b))
        }
        "hwb" => {
            let (r, g, b) = hwb_to_srgb_unclamped(c0, c1, c2);
            Some(srgb_to_xyz_d65(r, g, b))
        }
        _ => None,
    }
}

fn xyz_d65_to_space(space: &str, x: f64, y: f64, z: f64) -> Option<(f64, f64, f64, i8, bool)> {
    match space {
        "srgb" => {
            let (r, g, b) = xyz_d65_to_srgb_unclamped(x, y, z);
            Some((r, g, b, -1, false))
        }
        "srgb-linear" => {
            let (lr, lg, lb) = mat3(&M_D65_TO_SRGB, x, y, z);
            Some((lr, lg, lb, -1, false))
        }
        "display-p3" => {
            let (pr, pg, pb) = mat3(&M_D65_TO_P3, x, y, z);
            Some((lin_to_srgb(pr), lin_to_srgb(pg), lin_to_srgb(pb), -1, false))
        }
        "a98-rgb" => {
            let (ar, ag, ab) = mat3(&M_D65_TO_A98, x, y, z);
            Some((lin_to_a98(ar), lin_to_a98(ag), lin_to_a98(ab), -1, false))
        }
        "prophoto-rgb" => {
            let (x50, y50, z50) = mat3(&M_D65_TO_D50, x, y, z);
            let (pr, pg, pb) = mat3(&M_D50_TO_PROPHOTO, x50, y50, z50);
            Some((lin_to_prophoto(pr), lin_to_prophoto(pg), lin_to_prophoto(pb), -1, false))
        }
        "rec2020" => {
            let (rr, rg, rb) = mat3(&M_D65_TO_REC2020, x, y, z);
            Some((lin_to_rec2020(rr), lin_to_rec2020(rg), lin_to_rec2020(rb), -1, false))
        }
        "xyz" | "xyz-d65" => Some((x, y, z, -1, false)),
        "xyz-d50" => {
            let (x50, y50, z50) = mat3(&M_D65_TO_D50, x, y, z);
            Some((x50, y50, z50, -1, false))
        }
        "lab" => {
            let (l, a, bl) = xyz_d65_to_lab(x, y, z);
            Some((l, a, bl, -1, false))
        }
        "lch" => {
            let (l, a, bl) = xyz_d65_to_lab(x, y, z);
            let c = a.hypot(bl);
            let h = bl.atan2(a).to_degrees().rem_euclid(360.0);
            Some((l, c, h, 2, c < 1e-3))
        }
        "oklab" => {
            let (lr, lg, lb) = mat3(&M_D65_TO_SRGB, x, y, z);
            let (l, a, bl) = lin_srgb_to_oklab(lr, lg, lb);
            Some((l, a, bl, -1, false))
        }
        "oklch" => {
            let (lr, lg, lb) = mat3(&M_D65_TO_SRGB, x, y, z);
            let (l, a, bl) = lin_srgb_to_oklab(lr, lg, lb);
            let c = a.hypot(bl);
            let h = bl.atan2(a).to_degrees().rem_euclid(360.0);
            Some((l, c, h, 2, c < 1e-5))
        }
        "hsl" => {
            let (r, g, b) = xyz_d65_to_srgb_unclamped(x, y, z);
            let (h, s, l, p) = srgb_to_hsl_unclamped(r, g, b);
            Some((h, s, l, 0, p))
        }
        "hwb" => {
            let (r, g, b) = xyz_d65_to_srgb_unclamped(x, y, z);
            let (h, w, bl, p) = srgb_to_hwb_unclamped(r, g, b);
            Some((h, w, bl, 0, p))
        }
        _ => None,
    }
}

fn analogous_category(space: &str, idx: usize) -> Option<&'static str> {
    match space {
        "srgb" | "srgb-linear" | "display-p3" | "a98-rgb" | "prophoto-rgb" | "rec2020" | "xyz-d65" | "xyz-d50" => {
            Some(["r", "g", "b"][idx])
        }
        "hsl" => Some(["hue", "chroma", "lightness"][idx]),
        "hwb" => if idx == 0 { Some("hue") } else { None },
        "lab" | "oklab" => Some(["lightness", "opp_a", "opp_b"][idx]),
        "lch" | "oklch" => Some(["lightness", "chroma", "hue"][idx]),
        _ => None,
    }
}

fn convert_color(col: CssColor, target_raw: &str) -> Option<CssColor> {
    let src_sp = col.space;
    let dst_sp = norm_space(target_raw)?;
    if src_sp == dst_sp {
        return Some(CssColor { space: dst_sp, c: col.c, alpha: col.alpha });
    }
    if col.c[0].is_none() && col.c[1].is_none() && col.c[2].is_none() {
        return Some(CssColor { space: dst_sp, c: [None, None, None], alpha: col.alpha });
    }
    let s0 = col.c[0].unwrap_or(0.0);
    let s1 = col.c[1].unwrap_or(0.0);
    let s2 = col.c[2].unwrap_or(0.0);
    let mut vals: [Option<f64>; 3] = match (src_sp, dst_sp) {
        ("srgb", "hsl") => {
            let (h, s, l, p) = srgb_to_hsl_unclamped(s0, s1, s2);
            [if p { None } else { Some(h) }, Some(s), Some(l)]
        }
        ("srgb", "hwb") => {
            let (h, w, b, p) = srgb_to_hwb_unclamped(s0, s1, s2);
            [if p { None } else { Some(h) }, Some(w), Some(b)]
        }
        ("hsl", "srgb") => {
            let (r, g, b) = hsl_to_srgb_unclamped(s0, s1, s2);
            [Some(r), Some(g), Some(b)]
        }
        ("hwb", "srgb") => {
            let (r, g, b) = hwb_to_srgb_unclamped(s0, s1, s2);
            [Some(r), Some(g), Some(b)]
        }
        ("lab", "lch") => {
            let c = s1.hypot(s2);
            let h = s2.atan2(s1).to_degrees().rem_euclid(360.0);
            [Some(s0), Some(c), if c < 1e-3 { None } else { Some(h) }]
        }
        ("lch", "lab") => {
            let hr = s2.rem_euclid(360.0).to_radians();
            [Some(s0), Some(s1 * hr.cos()), Some(s1 * hr.sin())]
        }
        ("oklab", "oklch") => {
            let c = s1.hypot(s2);
            let h = s2.atan2(s1).to_degrees().rem_euclid(360.0);
            [Some(s0), Some(c), if c < 1e-5 { None } else { Some(h) }]
        }
        ("oklch", "oklab") => {
            let hr = s2.rem_euclid(360.0).to_radians();
            [Some(s0), Some(s1 * hr.cos()), Some(s1 * hr.sin())]
        }
        _ => {
            let (x, y, z) = space_to_xyz_d65(src_sp, s0, s1, s2)?;
            let (v0, v1, v2, h_idx, h_pow) = xyz_d65_to_space(dst_sp, x, y, z)?;
            let mut arr = [Some(v0), Some(v1), Some(v2)];
            if h_idx >= 0 && h_pow {
                arr[h_idx as usize] = None;
            }
            arr
        }
    };

    // Carry forward analogous missing (`none`) components (CSS Color 4 §12.2).
    for i in 0..3 {
        if col.c[i].is_none() {
            if let Some(cat) = analogous_category(src_sp, i) {
                for j in 0..3 {
                    if analogous_category(dst_sp, j) == Some(cat) {
                        vals[j] = None;
                    }
                }
            }
        }
    }

    Some(CssColor { space: dst_sp, c: vals, alpha: col.alpha })
}

fn css_color_to_srgb_clamped(col: CssColor) -> Option<(f64, f64, f64, f64)> {
    let mat = CssColor {
        space: col.space,
        c: [Some(col.c[0].unwrap_or(0.0)), Some(col.c[1].unwrap_or(0.0)), Some(col.c[2].unwrap_or(0.0))],
        alpha: Some(col.alpha.unwrap_or(0.0)),
    };
    let srgb = convert_color(mat, "srgb")?;
    Some((
        clamp01(srgb.c[0].unwrap_or(0.0)),
        clamp01(srgb.c[1].unwrap_or(0.0)),
        clamp01(srgb.c[2].unwrap_or(0.0)),
        clamp01(srgb.alpha.unwrap_or(0.0)),
    ))
}

fn is_svg_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

fn extract_fn_call(s: &str) -> Option<(String, &str)> {
    let open = s.find('(')?;
    if open == 0 { return None; }
    let name = &s[..open];
    if !name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut depth = 1usize;
    let mut close = None;
    for (i, &b) in bytes.iter().enumerate().skip(open + 1) {
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                close = Some(i);
                break;
            }
        }
    }
    if let Some(cidx) = close {
        if cidx != bytes.len() - 1 {
            return None;
        }
        Some((name.to_ascii_lowercase(), &s[open + 1..cidx]))
    } else {
        Some((name.to_ascii_lowercase(), &s[open + 1..]))
    }
}

fn split_top_commas(body: &str) -> Option<Vec<&str>> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, b) in body.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
                if depth == 0 { return None; }
                depth -= 1;
            }
            b',' if depth == 0 => {
                out.push(trim_svg_ws(&body[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(trim_svg_ws(&body[start..]));
    Some(out)
}

fn split_top_slash(body: &str) -> Option<(&str, Option<&str>)> {
    let mut depth = 0usize;
    let mut slash = None;
    for (i, b) in body.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
                if depth == 0 { return None; }
                depth -= 1;
            }
            b'/' if depth == 0 => {
                if slash.is_some() { return None; }
                slash = Some(i);
            }
            _ => {}
        }
    }
    match slash {
        None => Some((body, None)),
        Some(idx) => Some((&body[..idx], Some(&body[idx + 1..]))),
    }
}

/// The end of the CSS name that goes on at `i`: letters, digits, `-`, `_` and whatever is not ASCII.
fn name_end(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_') || !c.is_ascii()) {
        i += 1;
    }
    i
}

/// A letter, `_` or a character that is not ASCII; or a `-` before one of those or before another `-`.
fn starts_name(b: &[u8], i: usize) -> bool {
    let letter = |k: usize| b.get(k).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_' || !c.is_ascii());
    letter(i) || (b.get(i) == Some(&b'-') && (letter(i + 1) || b.get(i + 1) == Some(&b'-')))
}

fn digits_end(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    i
}

/// The values of a colour function. A value ends where CSS ends it, at a space or
/// not: `10%20%`, `calc(1)2` and `20-30` are two values, `10deg20%` is none.
fn split_top_tokens(body: &str) -> Option<Vec<&str>> {
    let b = body.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if is_svg_ws(b[i]) {
            i += 1;
            continue;
        }
        if b[i] == b')' { return None; }
        let whole = if matches!(b[i], b'+' | b'-') { i + 1 } else { i };
        let mut num = digits_end(b, whole);
        if b.get(num) == Some(&b'.') && digits_end(b, num + 1) > num + 1 {
            num = digits_end(b, num + 1);
        }
        let mut opens = b[i] == b'(';
        let mut j;
        if num > whole {
            if matches!(b.get(num), Some(b'e' | b'E')) {
                let exp = if matches!(b.get(num + 1), Some(b'+' | b'-')) { num + 2 } else { num + 1 };
                if digits_end(b, exp) > exp { num = digits_end(b, exp); }
            }
            j = if b.get(num) == Some(&b'%') {
                num + 1
            } else if starts_name(b, num) {
                name_end(b, num)
            } else {
                num
            };
        } else if b[i] == b'#' {
            j = name_end(b, i + 1);
        } else if starts_name(b, i) {
            j = name_end(b, i);
            opens = b.get(j) == Some(&b'(');
        } else {
            j = if opens { i } else { i + 1 };
        }
        if opens {
            let mut depth = 0usize;
            while j < b.len() {
                match b[j] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
                if depth == 0 { break; }
            }
        }
        out.push(&body[i..j]);
        i = j;
    }
    Some(out)
}

fn has_top_comma(body: &str) -> bool {
    let mut depth = 0usize;
    for b in body.bytes() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalcFnKind { Calc, Min, Max, Clamp }

fn match_calc_prefix(b: &[u8], pos: usize) -> Option<(CalcFnKind, usize)> {
    let rem = b.len().saturating_sub(pos);
    if rem >= 13 && b[pos..pos + 13].eq_ignore_ascii_case(b"-webkit-calc(") { return Some((CalcFnKind::Calc, 13)); }
    if rem >= 6 && b[pos..pos + 6].eq_ignore_ascii_case(b"clamp(") { return Some((CalcFnKind::Clamp, 6)); }
    if rem >= 5 && b[pos..pos + 5].eq_ignore_ascii_case(b"calc(") { return Some((CalcFnKind::Calc, 5)); }
    if rem >= 4 && b[pos..pos + 4].eq_ignore_ascii_case(b"min(") { return Some((CalcFnKind::Min, 4)); }
    if rem >= 4 && b[pos..pos + 4].eq_ignore_ascii_case(b"max(") { return Some((CalcFnKind::Max, 4)); }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CDim { Num, Pct, Ang }

/// `(value, was_percent)`: a percentage is a kind of its own, never added to a number.
fn eval_color_calc(
    raw: &str,
    pct_scale: Option<f64>,
    allow_angle: bool,
    env: Option<&HashMap<&'static str, f64>>,
) -> Option<(f64, bool)> {
    let buf = trim_svg_ws(raw);
    let b = buf.as_bytes();
    match_calc_prefix(b, 0)?;
    struct P<'a> {
        buf: &'a str,
        b: &'a [u8],
        pos: usize,
        pct_scale: Option<f64>,
        allow_angle: bool,
        env: Option<&'a HashMap<&'static str, f64>>,
    }
    impl<'a> P<'a> {
        fn skip_ws(&mut self) -> bool {
            let s = self.pos;
            while self.pos < self.b.len() && is_svg_ws(self.b[self.pos]) { self.pos += 1; }
            self.pos > s
        }
        fn close_paren_or_eof(&mut self) -> bool {
            self.skip_ws();
            if self.pos >= self.b.len() { return true; }
            if self.b[self.pos] == b')' { self.pos += 1; return true; }
            false
        }
        fn parse_math_fn(&mut self, depth: usize) -> Option<(f64, CDim)> {
            if depth > 32 { return None; }
            let (fk, plen) = match_calc_prefix(self.b, self.pos)?;
            self.pos += plen;
            if fk == CalcFnKind::Calc {
                let v = self.parse_expr(depth + 1)?;
                return self.close_paren_or_eof().then_some(v);
            }
            let mut args = Vec::new();
            loop {
                args.push(self.parse_expr(depth + 1)?);
                self.skip_ws();
                if self.b.get(self.pos) == Some(&b',') {
                    self.pos += 1;
                    continue;
                }
                if !self.close_paren_or_eof() { return None; }
                break;
            }
            if fk == CalcFnKind::Clamp {
                if args.len() != 3 { return None; }
            } else if args.is_empty() {
                return None;
            }
            let d0 = args[0].1;
            if args.iter().any(|a| a.1 != d0) { return None; }
            if args.iter().any(|a| a.0.is_nan()) { return Some((f64::NAN, d0)); }
            let out = match fk {
                CalcFnKind::Min => args.iter().map(|a| a.0).fold(f64::INFINITY, f64::min),
                CalcFnKind::Max => args.iter().map(|a| a.0).fold(f64::NEG_INFINITY, f64::max),
                CalcFnKind::Clamp => args[0].0.max(args[1].0.min(args[2].0)),
                CalcFnKind::Calc => unreachable!(),
            };
            Some((out, d0))
        }
        fn parse_factor(&mut self, depth: usize) -> Option<(f64, CDim)> {
            if depth > 32 { return None; }
            self.skip_ws();
            if self.pos >= self.b.len() { return None; }
            if match_calc_prefix(self.b, self.pos).is_some() {
                return self.parse_math_fn(depth + 1);
            }
            if self.b[self.pos] == b'(' {
                self.pos += 1;
                let v = self.parse_expr(depth + 1)?;
                return self.close_paren_or_eof().then_some(v);
            }
            let i = self.pos;
            if self.b[i].is_ascii_alphabetic()
                || (self.b[i] == b'-' && self.b.get(i + 1).is_some_and(u8::is_ascii_alphabetic))
            {
                let mut j = i + 1;
                while self.b.get(j).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_') {
                    j += 1;
                }
                if self.b.get(j) == Some(&b'(') { return None; }
                let kw = self.buf[i..j].to_ascii_lowercase();
                self.pos = j;
                if let Some(env) = self.env && let Some(&ev) = env.get(kw.as_str()) {
                    return Some((ev, CDim::Num));
                }
                return match kw.as_str() {
                    "pi" => Some((std::f64::consts::PI, CDim::Num)),
                    "e" => Some((std::f64::consts::E, CDim::Num)),
                    "infinity" => Some((f64::INFINITY, CDim::Num)),
                    "-infinity" => Some((f64::NEG_INFINITY, CDim::Num)),
                    "nan" => Some((f64::NAN, CDim::Num)),
                    _ => None,
                };
            }
            let num_start = i;
            let mut k = i;
            if matches!(self.b.get(k), Some(b'+' | b'-')) { k += 1; }
            let int_start = k;
            while self.b.get(k).is_some_and(u8::is_ascii_digit) { k += 1; }
            let mut has_d = k > int_start;
            if self.b.get(k) == Some(&b'.') {
                k += 1;
                let f_start = k;
                while self.b.get(k).is_some_and(u8::is_ascii_digit) { k += 1; }
                has_d |= k > f_start;
            }
            if !has_d { return None; }
            if matches!(self.b.get(k), Some(b'e' | b'E')) {
                let mut j = k + 1;
                if matches!(self.b.get(j), Some(b'+' | b'-')) { j += 1; }
                let e_start = j;
                while self.b.get(j).is_some_and(u8::is_ascii_digit) { j += 1; }
                if j > e_start { k = j; }
            }
            let v = parse_svg_number_strict(&self.buf[num_start..k])?;
            let u_start = k;
            if self.b.get(k) == Some(&b'%') {
                k += 1;
            } else {
                while self.b.get(k).is_some_and(u8::is_ascii_alphabetic) { k += 1; }
            }
            let unit = self.buf[u_start..k].to_ascii_lowercase();
            self.pos = k;
            if unit.is_empty() { return Some((v, CDim::Num)); }
            if unit == "%" {
                let ps = self.pct_scale?;
                return Some((v * (ps / 100.0), CDim::Pct));
            }
            if self.allow_angle {
                return match unit.as_str() {
                    "deg" => Some((v, CDim::Ang)),
                    "rad" => Some((v.to_degrees(), CDim::Ang)),
                    "grad" => Some((v * 0.9, CDim::Ang)),
                    "turn" => Some((v * 360.0, CDim::Ang)),
                    _ => None,
                };
            }
            None
        }
        fn parse_term(&mut self, depth: usize) -> Option<(f64, CDim)> {
            let mut lhs = self.parse_factor(depth)?;
            loop {
                let saved = self.pos;
                self.skip_ws();
                if let Some(&op @ (b'*' | b'/')) = self.b.get(self.pos) {
                    self.pos += 1;
                    let rhs = self.parse_factor(depth)?;
                    lhs = if op == b'*' {
                        if lhs.1 == CDim::Num { (lhs.0 * rhs.0, rhs.1) }
                        else if rhs.1 == CDim::Num { (lhs.0 * rhs.0, lhs.1) }
                        else { return None; }
                    } else {
                        let dim = if rhs.1 == CDim::Num { lhs.1 }
                        else if lhs.1 == rhs.1 { CDim::Num }
                        else { return None; };
                        (lhs.0 / rhs.0, dim)
                    };
                } else {
                    self.pos = saved;
                    break;
                }
            }
            Some(lhs)
        }
        fn parse_expr(&mut self, depth: usize) -> Option<(f64, CDim)> {
            let mut lhs = self.parse_term(depth)?;
            loop {
                let saved = self.pos;
                let ws_b = self.skip_ws();
                if let Some(&op @ (b'+' | b'-')) = self.b.get(self.pos) {
                    if !ws_b { return None; }
                    self.pos += 1;
                    if !self.skip_ws() { return None; }
                    let rhs = self.parse_term(depth)?;
                    if lhs.1 != rhs.1 { return None; }
                    lhs = (if op == b'+' { lhs.0 + rhs.0 } else { lhs.0 - rhs.0 }, lhs.1);
                } else {
                    self.pos = saved;
                    break;
                }
            }
            Some(lhs)
        }
    }
    let mut p = P { buf, b, pos: 0, pct_scale, allow_angle, env };
    let (val, dim) = p.parse_math_fn(0)?;
    p.skip_ws();
    if p.pos != p.b.len() { return None; }
    let is_pct = dim == CDim::Pct;
    if val.is_nan() { return Some((0.0, is_pct)); }
    if val.is_infinite() {
        return Some((if allow_angle { 0.0 } else if val.is_sign_positive() { 1e9 } else { -1e9 }, is_pct));
    }
    Some((val, is_pct))
}

fn parse_angle_tok(
    tok: &str,
    allow_none: bool,
    env: Option<&HashMap<&'static str, f64>>,
    env_none: Option<&HashSet<&'static str>>,
) -> Option<Option<f64>> {
    let low = tok.to_ascii_lowercase();
    if low == "none" { return allow_none.then_some(None); }
    if let Some(env) = env && let Some(&v) = env.get(low.as_str()) {
        if env_none.is_some_and(|s| s.contains(low.as_str())) {
            return Some(None);
        }
        return Some(Some(v));
    }
    if match_calc_prefix(tok.as_bytes(), 0).is_some() {
        return eval_color_calc(tok, None, true, env).map(|(v, _)| Some(v));
    }
    for (suf, mult) in [("turn", 360.0), ("grad", 0.9), ("deg", 1.0)] {
        if low.ends_with(suf) {
            return parse_svg_number_strict(&tok[..tok.len() - suf.len()]).map(|v| Some(v * mult));
        }
    }
    if low.ends_with("rad") {
        return parse_svg_number_strict(&tok[..tok.len() - 3]).map(|v| Some(v.to_degrees()));
    }
    parse_svg_number_strict(tok).map(Some)
}

fn parse_channel_tok(
    tok: &str,
    pct_scale: f64,
    allow_none: bool,
    env: Option<&HashMap<&'static str, f64>>,
    env_none: Option<&HashSet<&'static str>>,
) -> Option<(Option<f64>, bool)> {
    let low = tok.to_ascii_lowercase();
    if low == "none" { return allow_none.then_some((None, false)); }
    if let Some(env) = env && let Some(&v) = env.get(low.as_str()) {
        if env_none.is_some_and(|s| s.contains(low.as_str())) {
            return Some((None, false));
        }
        return Some((Some(v), false));
    }
    if match_calc_prefix(tok.as_bytes(), 0).is_some() {
        return eval_color_calc(tok, Some(pct_scale), false, env).map(|(v, p)| (Some(v), p));
    }
    if let Some(num) = tok.strip_suffix('%') {
        return parse_svg_number_strict(num).map(|v| (Some(v * (pct_scale / 100.0)), true));
    }
    parse_svg_number_strict(tok).map(|v| (Some(v), false))
}

fn parse_alpha_tok(
    tok: &str,
    allow_none: bool,
    env: Option<&HashMap<&'static str, f64>>,
    env_none: Option<&HashSet<&'static str>>,
) -> Option<Option<f64>> {
    parse_channel_tok(tok, 1.0, allow_none, env, env_none).map(|(v, _)| v.map(clamp01))
}

fn interp_hue(h1: f64, h2: f64, w1: f64, w2: f64, method: &str) -> f64 {
    let mut a = h1.rem_euclid(360.0);
    let mut b = h2.rem_euclid(360.0);
    let diff = b - a;
    match method {
        "shorter" => {
            if diff > 180.0 { a += 360.0; } else if diff < -180.0 { b += 360.0; }
        }
        "longer" => {
            if diff > 0.0 && diff < 180.0 { a += 360.0; } else if diff > -180.0 && diff <= 0.0 { b += 360.0; }
        }
        "increasing" => { if b < a { b += 360.0; } }
        "decreasing" => { if a < b { a += 360.0; } }
        _ => {}
    }
    (a * w1 + b * w2).rem_euclid(360.0)
}

fn is_polar_space(s: &str) -> bool { matches!(s, "hsl" | "hwb" | "lch" | "oklch") }
fn is_color_fn_space(s: &str) -> bool {
    matches!(s, "srgb" | "srgb-linear" | "display-p3" | "a98-rgb" | "prophoto-rgb" | "rec2020" | "xyz" | "xyz-d65" | "xyz-d50")
}
fn is_mix_space(s: &str) -> bool {
    is_color_fn_space(s) || matches!(s, "lab" | "lch" | "oklab" | "oklch" | "hsl" | "hwb")
}

fn build_env(
    conv: CssColor,
    k0: &'static str,
    k1: &'static str,
    k2: &'static str,
    scale: f64,
) -> (HashMap<&'static str, f64>, HashSet<&'static str>) {
    let mut env = HashMap::new();
    let mut env_none = HashSet::new();
    for (k, v) in [(k0, conv.c[0]), (k1, conv.c[1]), (k2, conv.c[2])] {
        match v {
            Some(x) => { env.insert(k, x * scale); }
            None => { env.insert(k, 0.0); env_none.insert(k); }
        }
    }
    match conv.alpha {
        Some(a) => { env.insert("alpha", a); }
        None => { env.insert("alpha", 0.0); env_none.insert("alpha"); }
    }
    (env, env_none)
}

/// The value that `color` hands down: an `hsl()` or `hwb()` colour is plain sRGB
/// there, so a grey hands down no hue (CSS Color 4, 15.1). One with a part missing keeps
/// its own form (CSS Color 5), unless a part is negative, which that form cannot say.
fn handed_down(col: CssColor) -> Option<CssColor> {
    let missing = col.alpha.is_none() || col.c.iter().any(Option::is_none);
    let negative = col.c.iter().flatten().any(|v| *v < 0.0);
    if !matches!(col.space, "hsl" | "hwb") || (missing && !negative) { return Some(col); }
    convert_color(col, "srgb")
}

fn parse_color_inner(raw: &str, allow_transparent: bool, depth: usize, current_color: Option<CssColor>) -> Option<CssColor> {
    if depth > MAX_DEPTH { return None; }
    let s = trim_svg_ws(raw);
    if s.is_empty() { return None; }
    let low = s.to_ascii_lowercase();
    if low == "none" { return None; }
    let srgb_of = |r: f64, g: f64, b: f64, a: f64| CssColor {
        space: "srgb",
        c: [Some(r), Some(g), Some(b)],
        alpha: Some(a),
    };
    if low == "transparent" { return allow_transparent.then_some(srgb_of(0.0, 0.0, 0.0, 0.0)); }
    if low == "currentcolor" { return current_color.and_then(handed_down); }
    if let Some((r, g, b)) = lookup_named_color(&low) {
        return Some(srgb_of(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0));
    }
    if let Some((r, g, b)) = lookup_system_color(&low) {
        return Some(srgb_of(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0));
    }
    if let Some(h) = s.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        return match h.len() {
            3 => Some(srgb_of(
                u8::from_str_radix(&h[0..1].repeat(2), 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[1..2].repeat(2), 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[2..3].repeat(2), 16).ok()? as f64 / 255.0,
                1.0,
            )),
            4 => Some(srgb_of(
                u8::from_str_radix(&h[0..1].repeat(2), 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[1..2].repeat(2), 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[2..3].repeat(2), 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[3..4].repeat(2), 16).ok()? as f64 / 255.0,
            )),
            6 => Some(srgb_of(
                u8::from_str_radix(&h[0..2], 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[2..4], 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[4..6], 16).ok()? as f64 / 255.0,
                1.0,
            )),
            8 => Some(srgb_of(
                u8::from_str_radix(&h[0..2], 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[2..4], 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[4..6], 16).ok()? as f64 / 255.0,
                u8::from_str_radix(&h[6..8], 16).ok()? as f64 / 255.0,
            )),
            _ => None,
        };
    }

    let (kind, inner) = extract_fn_call(s)?;
    let body = trim_svg_ws(inner);
    if body.is_empty() { return None; }

    if kind == "light-dark" {
        let parts = split_top_commas(body)?;
        if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() { return None; }
        let c1 = parse_color_inner(parts[0], true, depth + 1, current_color)?;
        let _c2 = parse_color_inner(parts[1], true, depth + 1, current_color)?;
        return Some(c1);
    }

    if kind == "color-mix" {
        let parts = split_top_commas(body)?;
        if parts.len() != 3 { return None; }
        let hdr = split_top_tokens(parts[0])?;
        if (hdr.len() != 2 && hdr.len() != 4) || !hdr[0].eq_ignore_ascii_case("in") { return None; }
        let space = hdr[1].to_ascii_lowercase();
        if !is_mix_space(&space) { return None; }
        let sp_out = norm_space(&space)?;
        let mut hue_method = "shorter";
        if hdr.len() == 4 {
            if !is_polar_space(&space) || !hdr[3].eq_ignore_ascii_case("hue") { return None; }
            hue_method = match hdr[2].to_ascii_lowercase().as_str() {
                "shorter" => "shorter",
                "longer" => "longer",
                "increasing" => "increasing",
                "decreasing" => "decreasing",
                _ => return None,
            };
        }
        let try_pct = |t: &str| -> Option<f64> {
            let v = if match_calc_prefix(t.as_bytes(), 0).is_some() {
                // A sum is cut to 0 to 100 %, not refused.
                let (v, is_pct) = eval_color_calc(t, Some(100.0), false, None)?;
                return is_pct.then_some(cut_pct(v));
            } else if let Some(num) = t.strip_suffix('%') {
                parse_svg_number_strict(num)?
            } else {
                return None;
            };
            (0.0..=100.0).contains(&v).then_some(v)
        };
        let parse_stop = |seg: &str| -> Option<(CssColor, Option<f64>)> {
            let toks = split_top_tokens(seg)?;
            if toks.len() == 1 {
                return Some((parse_color_inner(toks[0], true, depth + 1, current_color)?, None));
            }
            if toks.len() != 2 { return None; }
            if let Some(p0) = try_pct(toks[0]) {
                return Some((parse_color_inner(toks[1], true, depth + 1, current_color)?, Some(p0)));
            }
            if let Some(p1) = try_pct(toks[1]) {
                return Some((parse_color_inner(toks[0], true, depth + 1, current_color)?, Some(p1)));
            }
            None
        };
        let (col1, p1_opt) = parse_stop(parts[1])?;
        let (col2, p2_opt) = parse_stop(parts[2])?;
        let (p1, p2) = match (p1_opt, p2_opt) {
            (None, None) => (50.0, 50.0),
            (None, Some(q)) => (100.0 - q, q),
            (Some(p), None) => (p, 100.0 - p),
            (Some(p), Some(q)) => (p, q),
        };
        let total = p1 + p2;
        let (w1, w2, alpha_mult) = if total == 0.0 {
            (0.5, 0.5, 0.0) // nothing of either: half and half, and transparent
        } else if total < 100.0 {
            (p1 / total, p2 / total, total / 100.0)
        } else {
            (p1 / total, p2 / total, 1.0)
        };
        let s1 = convert_color(col1, sp_out)?;
        let s2 = convert_color(col2, sp_out)?;
        let (a1, a2, out_a_num, out_a_opt) = match (s1.alpha, s2.alpha) {
            (None, None) => (1.0, 1.0, 1.0, None),
            (a1_o, a2_o) => {
                let x1 = a1_o.unwrap_or_else(|| a2_o.unwrap());
                let x2 = a2_o.unwrap_or_else(|| a1_o.unwrap());
                let oa = x1 * w1 + x2 * w2;
                (x1, x2, oa, Some(clamp01(oa * alpha_mult)))
            }
        };
        let hue_idx = space_hue_idx(sp_out);
        let mut res: [Option<f64>; 3] = [None, None, None];
        for idx in 0..3 {
            let (v1, v2) = match (s1.c[idx], s2.c[idx]) {
                (None, None) => continue,
                (Some(x), Some(y)) => (x, y),
                (Some(x), None) => (x, x),
                (None, Some(y)) => (y, y),
            };
            res[idx] = Some(if idx as i8 == hue_idx {
                interp_hue(v1, v2, w1, w2, hue_method)
            } else if out_a_num <= 1e-12 {
                0.0
            } else {
                (v1 * a1 * w1 + v2 * a2 * w2) / out_a_num
            });
        }
        if matches!(sp_out, "lab" | "lch" | "oklab" | "oklch") {
            if let Some(l) = res[0] && l < 0.0 { res[0] = Some(0.0); }
        }
        if matches!(sp_out, "lch" | "oklch") {
            if let Some(c) = res[1] && c < 0.0 { res[1] = Some(0.0); }
        }
        return Some(CssColor { space: sp_out, c: res, alpha: out_a_opt });
    }

    if !matches!(kind.as_str(), "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch" | "color") {
        return None;
    }

    if has_top_comma(body) {
        if !matches!(kind.as_str(), "rgb" | "rgba" | "hsl" | "hsla") { return None; }
        let (_, sl_rhs) = split_top_slash(body)?;
        if sl_rhs.is_some() { return None; }
        let parts = split_top_commas(body)?;
        if parts.len() != 3 && parts.len() != 4 { return None; }
        for &p in &parts {
            let toks = split_top_tokens(p)?;
            if toks.len() != 1 { return None; }
        }
        let a = if parts.len() == 4 { parse_alpha_tok(parts[3], false, None, None)? } else { Some(1.0) };
        if matches!(kind.as_str(), "rgb" | "rgba") {
            let c0 = parse_channel_tok(parts[0], 255.0, false, None, None)?;
            let c1 = parse_channel_tok(parts[1], 255.0, false, None, None)?;
            let c2 = parse_channel_tok(parts[2], 255.0, false, None, None)?;
            let any_pct = c0.1 || c1.1 || c2.1;
            let all_pct = c0.1 && c1.1 && c2.1;
            if any_pct && !all_pct { return None; }
            return Some(CssColor {
                space: "srgb",
                c: [c0.0.map(|v| clamp01(v / 255.0)), c1.0.map(|v| clamp01(v / 255.0)), c2.0.map(|v| clamp01(v / 255.0))],
                alpha: a,
            });
        }
        let h = parse_angle_tok(parts[0], false, None, None)?;
        let s_ch = parse_channel_tok(parts[1], 100.0, false, None, None)?;
        let l_ch = parse_channel_tok(parts[2], 100.0, false, None, None)?;
        if !s_ch.1 || !l_ch.1 { return None; }
        // With commas a browser cuts both to 0 to 100 %; with spaces neither has a top (CSS
        // Color 4). Chrome cuts `fill="hsl(120 150% 25%)"` too, and not `style="fill:…"`: left.
        return Some(CssColor {
            space: "hsl",
            c: [h.map(|v| v.rem_euclid(360.0)), s_ch.0.map(cut_pct), l_ch.0.map(cut_pct)],
            alpha: a,
        });
    }

    let (lhs_s, rhs_s) = split_top_slash(body)?;
    let lhs = split_top_tokens(lhs_s)?;
    if lhs.is_empty() { return None; }
    let rhs_tok = match rhs_s {
        None => None,
        Some(rs) => {
            let rt = split_top_tokens(rs)?;
            if rt.len() != 1 { return None; }
            Some(rt[0])
        }
    };

    let mut origin: Option<CssColor> = None;
    let mut idx = 0usize;
    if lhs[0].eq_ignore_ascii_case("from") {
        if lhs.len() < 5 { return None; }
        origin = Some(parse_color_inner(lhs[1], true, depth + 1, current_color)?);
        idx = 2;
    }

    if kind == "color" {
        if lhs.len() - idx != 4 { return None; }
        let space = lhs[idx].to_ascii_lowercase();
        if !is_color_fn_space(&space) { return None; }
        let sp_norm = norm_space(&space)?;
        let env_pair = if let Some(orig) = origin {
            let conv = convert_color(orig, sp_norm)?;
            Some(if sp_norm.starts_with("xyz") {
                build_env(conv, "x", "y", "z", 1.0)
            } else {
                build_env(conv, "r", "g", "b", 1.0)
            })
        } else {
            None
        };
        let env_ref = env_pair.as_ref().map(|p| &p.0);
        let none_ref = env_pair.as_ref().map(|p| &p.1);
        let c0 = parse_channel_tok(lhs[idx + 1], 1.0, true, env_ref, none_ref)?;
        let c1 = parse_channel_tok(lhs[idx + 2], 1.0, true, env_ref, none_ref)?;
        let c2 = parse_channel_tok(lhs[idx + 3], 1.0, true, env_ref, none_ref)?;
        let a_opt = match rhs_tok {
            Some(rt) => parse_alpha_tok(rt, true, env_ref, none_ref)?,
            None => origin.map_or(Some(1.0), |o| o.alpha),
        };
        return Some(CssColor { space: sp_norm, c: [c0.0, c1.0, c2.0], alpha: a_opt });
    }

    if lhs.len() - idx != 3 { return None; }
    let (t0, t1, t2) = (lhs[idx], lhs[idx + 1], lhs[idx + 2]);
    let env_pair = if let Some(orig) = origin {
        match kind.as_str() {
            "rgb" | "rgba" => Some(build_env(convert_color(orig, "srgb")?, "r", "g", "b", 255.0)),
            "hsl" | "hsla" => Some(build_env(convert_color(orig, "hsl")?, "h", "s", "l", 1.0)),
            "hwb" => Some(build_env(convert_color(orig, "hwb")?, "h", "w", "b", 1.0)),
            "lab" => Some(build_env(convert_color(orig, "lab")?, "l", "a", "b", 1.0)),
            "lch" => Some(build_env(convert_color(orig, "lch")?, "l", "c", "h", 1.0)),
            "oklab" => Some(build_env(convert_color(orig, "oklab")?, "l", "a", "b", 1.0)),
            "oklch" => Some(build_env(convert_color(orig, "oklch")?, "l", "c", "h", 1.0)),
            _ => None,
        }
    } else {
        None
    };
    let env_ref = env_pair.as_ref().map(|p| &p.0);
    let none_ref = env_pair.as_ref().map(|p| &p.1);

    let a_opt = match rhs_tok {
        Some(rt) => parse_alpha_tok(rt, true, env_ref, none_ref)?,
        None => origin.map_or(Some(1.0), |o| o.alpha),
    };

    match kind.as_str() {
        "rgb" | "rgba" => {
            let c0 = parse_channel_tok(t0, 255.0, true, env_ref, none_ref)?;
            let c1 = parse_channel_tok(t1, 255.0, true, env_ref, none_ref)?;
            let c2 = parse_channel_tok(t2, 255.0, true, env_ref, none_ref)?;
            let c = if origin.is_some() {
                [c0.0.map(|v| v / 255.0), c1.0.map(|v| v / 255.0), c2.0.map(|v| v / 255.0)]
            } else {
                [c0.0.map(|v| clamp01(v / 255.0)), c1.0.map(|v| clamp01(v / 255.0)), c2.0.map(|v| clamp01(v / 255.0))]
            };
            Some(CssColor { space: "srgb", c, alpha: a_opt })
        }
        "hsl" | "hsla" => {
            let h = parse_angle_tok(t0, true, env_ref, none_ref)?;
            let c1 = parse_channel_tok(t1, 100.0, true, env_ref, none_ref)?;
            let c2 = parse_channel_tok(t2, 100.0, true, env_ref, none_ref)?;
            let sv = if origin.is_some() { c1.0 } else { c1.0.map(|v| v.max(0.0)) };
            Some(CssColor { space: "hsl", c: [h.map(|v| v.rem_euclid(360.0)), sv, c2.0], alpha: a_opt })
        }
        "hwb" => {
            let h = parse_angle_tok(t0, true, env_ref, none_ref)?;
            let c1 = parse_channel_tok(t1, 100.0, true, env_ref, none_ref)?;
            let c2 = parse_channel_tok(t2, 100.0, true, env_ref, none_ref)?;
            let (wv, bv) = if origin.is_some() {
                (c1.0, c2.0)
            } else {
                (c1.0.map(|v| v.max(0.0)), c2.0.map(|v| v.max(0.0)))
            };
            Some(CssColor { space: "hwb", c: [h.map(|v| v.rem_euclid(360.0)), wv, bv], alpha: a_opt })
        }
        "lab" => {
            let c0 = parse_channel_tok(t0, 100.0, true, env_ref, none_ref)?;
            let c1 = parse_channel_tok(t1, 125.0, true, env_ref, none_ref)?;
            let c2 = parse_channel_tok(t2, 125.0, true, env_ref, none_ref)?;
            Some(CssColor { space: "lab", c: [c0.0.map(|v| v.clamp(0.0, 100.0)), c1.0, c2.0], alpha: a_opt })
        }
        "lch" => {
            let c0 = parse_channel_tok(t0, 100.0, true, env_ref, none_ref)?;
            let c1 = parse_channel_tok(t1, 150.0, true, env_ref, none_ref)?;
            let h = parse_angle_tok(t2, true, env_ref, none_ref)?;
            Some(CssColor {
                space: "lch",
                c: [c0.0.map(|v| v.clamp(0.0, 100.0)), c1.0.map(|v| v.max(0.0)), h.map(|v| v.rem_euclid(360.0))],
                alpha: a_opt,
            })
        }
        "oklab" => {
            let c0 = parse_channel_tok(t0, 1.0, true, env_ref, none_ref)?;
            let c1 = parse_channel_tok(t1, 0.4, true, env_ref, none_ref)?;
            let c2 = parse_channel_tok(t2, 0.4, true, env_ref, none_ref)?;
            Some(CssColor { space: "oklab", c: [c0.0.map(|v| v.clamp(0.0, 1.0)), c1.0, c2.0], alpha: a_opt })
        }
        "oklch" => {
            let c0 = parse_channel_tok(t0, 1.0, true, env_ref, none_ref)?;
            let c1 = parse_channel_tok(t1, 0.4, true, env_ref, none_ref)?;
            let h = parse_angle_tok(t2, true, env_ref, none_ref)?;
            Some(CssColor {
                space: "oklch",
                c: [c0.0.map(|v| v.clamp(0.0, 1.0)), c1.0.map(|v| v.max(0.0)), h.map(|v| v.rem_euclid(360.0))],
                alpha: a_opt,
            })
        }
        _ => None,
    }
}

pub(super) const BLACK_CSS: CssColor = CssColor {
    space: "srgb",
    c: [Some(0.0), Some(0.0), Some(0.0)],
    alpha: Some(1.0),
};

pub(super) fn color_uses_current_color(raw: &str) -> bool {
    color_uses_current_color_inner(raw, 0)
}

fn color_uses_current_color_inner(raw: &str, depth: usize) -> bool {
    if depth > MAX_DEPTH { return false; }
    let s = trim_svg_ws(raw);
    if s.is_empty() { return false; }
    if s.eq_ignore_ascii_case("currentcolor") { return true; }
    let Some((kind, inner)) = extract_fn_call(s) else { return false };
    let body = trim_svg_ws(inner);
    if body.is_empty() { return false; }
    if kind == "light-dark" {
        return split_top_commas(body).is_some_and(|parts| {
            parts.len() == 2
                && (color_uses_current_color_inner(parts[0], depth + 1)
                    || color_uses_current_color_inner(parts[1], depth + 1))
        });
    }
    if kind == "color-mix" {
        let Some(parts) = split_top_commas(body) else { return false };
        if parts.len() != 3 { return false; }
        for seg in [parts[1], parts[2]] {
            if let Some(toks) = split_top_tokens(seg) {
                if (toks.len() == 1 || toks.len() == 2)
                    && toks.iter().any(|t| color_uses_current_color_inner(t, depth + 1))
                {
                    return true;
                }
            }
        }
        return false;
    }
    if matches!(kind.as_str(), "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch" | "color") {
        if !has_top_comma(body) {
            if let Some((lhs_s, _)) = split_top_slash(body) {
                if let Some(lhs) = split_top_tokens(lhs_s) {
                    if lhs.len() >= 5 && lhs[0].eq_ignore_ascii_case("from") {
                        return color_uses_current_color_inner(lhs[1], depth + 1);
                    }
                }
            }
        }
    }
    false
}

pub(super) fn format_css_color4(col: CssColor) -> Option<String> {
    let mut col = handed_down(col)?;
    let needs_xyz = (matches!(col.space, "lab" | "lch") && col.c[0].is_some_and(|v| !(0.0..=100.0).contains(&v)))
        || (matches!(col.space, "oklab" | "oklch") && col.c[0].is_some_and(|v| !(0.0..=1.0).contains(&v)))
        || (matches!(col.space, "lch" | "oklch") && col.c[1].is_some_and(|v| v < 0.0));
    if needs_xyz {
        col = convert_color(col, "xyz-d65")?;
    }
    let fmt = |v: Option<f64>| -> Option<String> {
        match v {
            None => Some("none".to_string()),
            Some(x) if x.is_finite() => Some(format!("{}", if x == 0.0 { 0.0 } else { x })),
            Some(_) => None,
        }
    };
    let f0 = fmt(col.c[0])?;
    let f1 = fmt(col.c[1])?;
    let f2 = fmt(col.c[2])?;
    let fa = fmt(col.alpha)?;
    if matches!(col.space, "lab" | "lch" | "oklab" | "oklch" | "hsl" | "hwb") {
        Some(format!("{}({f0} {f1} {f2} / {fa})", col.space))
    } else {
        Some(format!("color({} {f0} {f1} {f2} / {fa})", col.space))
    }
}

pub(super) fn parse_css_color4_raw(s: &str, current_color: Option<CssColor>) -> Option<CssColor> {
    parse_color_inner(s, true, 0, current_color)
}

pub(super) fn parse_css_color4_with_current(s: &str, allow_transparent: bool, current_color: Option<CssColor>) -> Option<Color> {
    let col = parse_color_inner(s, allow_transparent, 0, current_color)?;
    let (r, g, b, a) = css_color_to_srgb_clamped(col)?;
    Some(Color::Rgb { r, g, b, a })
}

pub(super) fn parse_css_color4(s: &str) -> Option<Color> {
    parse_css_color4_with_current(s, false, None)
}
