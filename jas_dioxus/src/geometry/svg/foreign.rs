//! An SVG from another program, settled into the SVG this app writes.
//!
//! The element readers in the parent module read one dialect: a plain number
//! for a length, a shape's paint written on the shape, a text as a flat list
//! of tspans. Other programs write the rest of SVG, and what a reader does not
//! know it drops without a word. So the whole difference is settled HERE, once,
//! on the XML tree, before any element is read, and no reader has to know
//! where a value came from:
//!
//! * a link (`<a>`), a `<switch>` and a drawing inside a drawing are groups;
//! * a `<use>` whose target would look different there is the shapes it draws;
//! * a length with a unit or a percentage is a number of user units, an
//!   opacity by percent a fraction, and one corner radius is both;
//! * a shape wears the paint, and a text the font, that it takes from above;
//! * the letters of a text are a flat list of tspans, those beside a tspan and
//!   those inside a nested one included, with the file's own layout (its
//!   indentation and line ends) folded as any viewer folds it, and each line
//!   where the file places it.
//!
//! A file this app wrote comes out as it went in. Mirrored in JasSwift's
//! `SvgForeign.swift`; the shared vectors are `test_fixtures/svg/foreign_shapes.svg`,
//! `foreign_text.svg`, `foreign_corners.svg` and `inherited_paint.svg`, each
//! against a twin written as this app writes.

use super::{
    fmt, is_valid_color_value, is_valid_paint_value, kept, lines, parse_path_d,
    parse_svg_number_strict, parse_transform_str, strip_ns, transform_aabb, trim_svg_ws, XmlNode,
};
use crate::geometry::element::{path_bounds, PathCommand, Transform};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub(super) const CSS_TRANSFORM_ATTR: &str = "_css_transform";
pub(super) const CSS_TRANSFORM_ORIGIN_ATTR: &str = "_css_transform_origin";
pub(super) const CSS_TRANSFORM_BOX_ATTR: &str = "_css_transform_box";
pub(super) const CSS_TRANSLATE_ATTR: &str = "_css_translate";
pub(super) const CSS_ROTATE_ATTR: &str = "_css_rotate";
pub(super) const CSS_SCALE_ATTR: &str = "_css_scale";
const CSS_TRANSFORM_PENDING_ATTRS: &[&str] = &[
    CSS_TRANSFORM_ATTR,
    CSS_TRANSFORM_ORIGIN_ATTR,
    CSS_TRANSFORM_BOX_ATTR,
    CSS_TRANSLATE_ATTR,
    CSS_ROTATE_ATTR,
    CSS_SCALE_ATTR,
    "transform-origin",
];
pub(super) const TEXTPATH_TRANSFORM_ATTR: &str = "_jas_path_tf";
pub(super) const TEXTPATH_PATH_LENGTH_ATTR: &str = "_jas_path_len";
pub(super) const TEXTPATH_EXTRA_OFFSET_ATTR: &str = "_jas_tp_offset_px";

/// The paint SVG hands down: what a shape does not name is its parent's.
const PAINT: &[&str] = &[
    "fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "paint-order",
];
/// The font and layout a text takes from above it. (A decoration is not
/// inherited, it is drawn across everything inside: the same thing here.)
const FONT: &[&str] = &[
    "font-family", "font-size", "font-weight", "font-style", "font-variant", "text-transform", "text-anchor",
    "text-decoration", "letter-spacing", "line-height", "dominant-baseline", "direction",
];
/// The shapes a reader reads, text aside.
const SHAPES: &[&str] = &["rect", "circle", "ellipse", "line", "polyline", "polygon", "path"];

// ---------------------------------------------------------------------------
// Numbers
// ---------------------------------------------------------------------------

/// The numbers of an SVG list. Commas and spaces between them are optional
/// wherever the next number can only be the next number (`1-2`, `.5.5`), which
/// is how every program that makes files small writes them.
pub(super) struct Numbers<'a> {
    s: &'a str,
}

impl<'a> Numbers<'a> {
    pub(super) fn new(s: &'a str) -> Self {
        Numbers { s }
    }

    /// Past the white space here, with at most one comma in it.
    pub(super) fn one_comma(&mut self) {
        let s = self.s.trim_start_matches(super::SVG_WS);
        self.s = s.strip_prefix(',').unwrap_or(s).trim_start_matches(super::SVG_WS);
    }

    /// Whether nothing is left, not even a separator.
    pub(super) fn is_done(&self) -> bool {
        self.s.is_empty()
    }

    /// The number that starts right here, with no separator before it; `None`,
    /// with nothing taken, when there is none.
    pub(super) fn next_here(&mut self) -> Option<f64> {
        let b = self.s.as_bytes();
        let digits = |mut i: usize| { while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; } i };
        let start = usize::from(matches!(b.first(), Some(b'-' | b'+')));
        let mut end = digits(start);
        let mut any = end > start;
        if b.get(end) == Some(&b'.') {
            let after = digits(end + 1);
            any |= after > end + 1;
            end = after;
        }
        if !any {
            return None;
        }
        if matches!(b.get(end), Some(b'e' | b'E')) {
            let sign = end + 1 + usize::from(matches!(b.get(end + 1), Some(b'-' | b'+')));
            let after = digits(sign);
            if after > sign { end = after; }
        }
        let v = super::parse_svg_number_strict(&self.s[..end])?;
        self.s = &self.s[end..];
        Some(v)
    }

    /// Every number with at most one comma between numbers (no leading or
    /// trailing comma, ASCII SVG whitespace only), or `None` on any fault.
    pub(super) fn all(self) -> Option<Vec<f64>> {
        let mut left = Numbers::new(super::trim_svg_ws(self.s));
        let mut v = Vec::new();
        while !left.is_done() {
            if !v.is_empty() { left.one_comma(); }
            v.push(left.next_here()?);
        }
        Some(v)
    }

    /// Every number of a `points` list: ASCII SVG whitespace only, at most one
    /// comma between numbers, at most one trailing comma after the last number,
    /// and NO leading comma; any fault drops the whole list.
    pub(super) fn points_list(self) -> Vec<f64> {
        let mut left = Numbers::new(super::trim_svg_ws(self.s));
        let mut v = Vec::new();
        while !left.is_done() {
            let Some(n) = left.next_here() else { return Vec::new(); };
            v.push(n);
            left.one_comma();
        }
        v
    }
}

/// What a `calc()` is read for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CalcMode {
    Length,
    Angle,
    Number,
    Color,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CalcDim {
    len: i32,
    ang: i32,
    pct: i32,
}

impl CalcDim {
    const NUM: Self = Self { len: 0, ang: 0, pct: 0 };
    const LEN: Self = Self { len: 1, ang: 0, pct: 0 };
    const ANG: Self = Self { len: 0, ang: 1, pct: 0 };
    const PCT: Self = Self { len: 0, ang: 0, pct: 1 };
    fn is_canonical(self) -> bool {
        self == Self::NUM || self == Self::LEN || self == Self::ANG || self == Self::PCT
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalcFn {
    Calc,
    Min,
    Max,
    Clamp,
    Abs,
    Sign,
    Round,
    Mod,
    Rem,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Pow,
    Sqrt,
    Hypot,
    Log,
    Exp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RoundStrategy {
    Nearest,
    Up,
    Down,
    ToZero,
}

/// Blink's saturated layout max (`kMaxLayoutUnit` = 2^25 - 4); exact in f32/f64 and pt (×0.75).
const CALC_MAX_FINITE: f64 = 33_554_428.0;
const CALC_MAX_DEPTH: usize = 99;

fn calc_is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

/// Skip CSS whitespace and `/* ... */` comments. Returns `(new_pos, had_real_ws)`
/// (comments alone are NOT whitespace).
fn calc_skip_ws_and_comments(b: &[u8], mut pos: usize) -> (usize, bool) {
    let n = b.len();
    let mut had_ws = false;
    while pos < n {
        if calc_is_ws(b[pos]) {
            had_ws = true;
            pos += 1;
        } else if pos + 1 < n && b[pos] == b'/' && b[pos + 1] == b'*' {
            pos += 2;
            while pos + 1 < n && !(b[pos] == b'*' && b[pos + 1] == b'/') {
                pos += 1;
            }
            pos = if pos + 1 < n { pos + 2 } else { n };
        } else {
            break;
        }
    }
    (pos, had_ws)
}

fn calc_is_valid_escape_at(b: &[u8], k: usize) -> bool {
    k < b.len() && b[k] == b'\\' && !matches!(b.get(k + 1), Some(b'\n' | b'\r' | b'\x0c'))
}

fn calc_is_ident_start_plain(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn calc_is_ident_cont_plain(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c >= 0x80
}

/// Read a CSS identifier (with backslash escapes per CSS Syntax Level 3 §4.3.7)
/// starting at `pos`. Returns `(ascii_lowercased_ident, end_pos)` or `None`.
fn calc_read_ident(s: &str, pos: usize, allow_leading_minus: bool) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = pos;
    if i >= n {
        return None;
    }
    let mut out = String::new();
    if b[i] == b'-' {
        if !allow_leading_minus || i + 1 >= n {
            return None;
        }
        let nxt = b[i + 1];
        if nxt == b'-' {
            out.push_str("--");
            i += 2;
        } else if calc_is_ident_start_plain(nxt) || calc_is_valid_escape_at(b, i + 1) {
            out.push('-');
            i += 1;
        } else {
            return None;
        }
    } else if !(calc_is_ident_start_plain(b[i]) || calc_is_valid_escape_at(b, i)) {
        return None;
    }

    while i < n {
        if calc_is_ident_cont_plain(b[i]) {
            if b[i] < 0x80 {
                out.push((b[i] as char).to_ascii_lowercase());
                i += 1;
            } else {
                let ch = s[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        } else if calc_is_valid_escape_at(b, i) {
            i += 1;
            if i >= n {
                out.push('\u{FFFD}');
                break;
            }
            if b[i].is_ascii_hexdigit() {
                let hstart = i;
                let hend = n.min(i + 6);
                while i < hend && b[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let cp = u32::from_str_radix(&s[hstart..i], 16).unwrap_or(0);
                if i < n {
                    if b[i] == b'\r' && i + 1 < n && b[i + 1] == b'\n' {
                        i += 2;
                    } else if calc_is_ws(b[i]) {
                        i += 1;
                    }
                }
                let ch = if cp == 0 {
                    '\u{FFFD}'
                } else {
                    char::from_u32(cp).unwrap_or('\u{FFFD}')
                };
                out.push(if ch.is_ascii() { ch.to_ascii_lowercase() } else { ch });
            } else {
                let ch = s[i..].chars().next()?;
                out.push(if ch.is_ascii() { ch.to_ascii_lowercase() } else { ch });
                i += ch.len_utf8();
            }
        } else {
            break;
        }
    }
    if out.is_empty() {
        return None;
    }
    Some((out, i))
}

fn match_calc_fn_prefix(s: &str, pos: usize) -> Option<(CalcFn, usize)> {
    let (name, end) = calc_read_ident(s, pos, true)?;
    let b = s.as_bytes();
    if b.get(end) != Some(&b'(') {
        return None;
    }
    let kind = match name.as_str() {
        "calc" | "-webkit-calc" => CalcFn::Calc,
        "min" => CalcFn::Min,
        "max" => CalcFn::Max,
        "clamp" => CalcFn::Clamp,
        "abs" => CalcFn::Abs,
        "sign" => CalcFn::Sign,
        "round" => CalcFn::Round,
        "mod" => CalcFn::Mod,
        "rem" => CalcFn::Rem,
        "sin" => CalcFn::Sin,
        "cos" => CalcFn::Cos,
        "tan" => CalcFn::Tan,
        "asin" => CalcFn::Asin,
        "acos" => CalcFn::Acos,
        "atan" => CalcFn::Atan,
        "atan2" => CalcFn::Atan2,
        "pow" => CalcFn::Pow,
        "sqrt" => CalcFn::Sqrt,
        "hypot" => CalcFn::Hypot,
        "log" => CalcFn::Log,
        "exp" => CalcFn::Exp,
        _ => return None,
    };
    Some((kind, end + 1))
}

fn css_calc_round(strategy: RoundStrategy, a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let step = b.abs();
    if step == 0.0 {
        return f64::NAN;
    }
    if a.is_infinite() && step.is_infinite() {
        return f64::NAN;
    }
    if a.is_infinite() {
        return a;
    }
    if step.is_infinite() {
        return match strategy {
            RoundStrategy::Nearest | RoundStrategy::ToZero => 0.0_f64.copysign(a),
            RoundStrategy::Up => {
                if a > 0.0 {
                    f64::INFINITY
                } else if a == 0.0 {
                    a
                } else {
                    -0.0
                }
            }
            RoundStrategy::Down => {
                if a < 0.0 {
                    f64::NEG_INFINITY
                } else if a == 0.0 {
                    a
                } else {
                    0.0
                }
            }
        };
    }
    let q = a / step;
    if !q.is_finite() {
        return a;
    }
    let lo = q.floor() * step;
    let hi = q.ceil() * step;
    let res = match strategy {
        RoundStrategy::Up => hi,
        RoundStrategy::Down => lo,
        RoundStrategy::ToZero => q.trunc() * step,
        RoundStrategy::Nearest => {
            if lo == hi {
                lo
            } else if (hi - a) <= (a - lo) {
                hi
            } else {
                lo
            }
        }
    };
    if res == 0.0 { 0.0_f64.copysign(a) } else { res }
}

fn css_calc_mod(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() || a.is_infinite() || b == 0.0 {
        return f64::NAN;
    }
    if b.is_infinite() {
        if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
            return f64::NAN;
        }
        return a;
    }
    let r = a - (a / b).floor() * b;
    if r == 0.0 { 0.0_f64.copysign(b) } else { r }
}

fn css_calc_rem(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() || a.is_infinite() || b == 0.0 {
        return f64::NAN;
    }
    if b.is_infinite() {
        return a;
    }
    a % b
}

fn css_calc_trig(kind: CalcFn, val: f64, is_angle: bool) -> f64 {
    if val.is_nan() || val.is_infinite() {
        return f64::NAN;
    }
    if is_angle {
        if val == 0.0 {
            return if kind == CalcFn::Cos { 1.0 } else { val };
        }
        let mut d = val % 360.0;
        if d < 0.0 {
            d += 360.0;
        }
        return match kind {
            CalcFn::Sin => {
                if d == 0.0 || d == 180.0 {
                    0.0
                } else if d == 90.0 {
                    1.0
                } else if d == 270.0 {
                    -1.0
                } else {
                    d.to_radians().sin()
                }
            }
            CalcFn::Cos => {
                if d == 0.0 {
                    1.0
                } else if d == 90.0 || d == 270.0 {
                    0.0
                } else if d == 180.0 {
                    -1.0
                } else {
                    d.to_radians().cos()
                }
            }
            _ => {
                if d == 0.0 || d == 180.0 {
                    0.0
                } else if d == 90.0 {
                    f64::INFINITY
                } else if d == 270.0 {
                    f64::NEG_INFINITY
                } else {
                    d.to_radians().tan()
                }
            }
        };
    }
    match kind {
        CalcFn::Sin => val.sin(),
        CalcFn::Cos => val.cos(),
        _ => val.tan(),
    }
}

pub(super) fn is_css_calc(raw: &str) -> bool {
    let s = trim_svg_ws(raw);
    let (pos, _) = calc_skip_ws_and_comments(s.as_bytes(), 0);
    match_calc_fn_prefix(s, pos).is_some()
}

#[allow(clippy::too_many_arguments)]
fn eval_css_calc_raw(
    raw: &str,
    mode: CalcMode,
    whole: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
    allow_pct: bool,
    pct_as_number: bool,
    env: Option<&HashMap<&'static str, f64>>,
) -> Option<(f64, CalcDim)> {
    let s = trim_svg_ws(raw);
    let (start_pos, _) = calc_skip_ws_and_comments(s.as_bytes(), 0);
    if match_calc_fn_prefix(s, start_pos).is_none() {
        return None;
    }
    struct Parser<'a> {
        buf: &'a str,
        b: &'a [u8],
        pos: usize,
        mode: CalcMode,
        whole: f64,
        font: f64,
        root_font: f64,
        root_vw: f64,
        root_vh: f64,
        allow_pct: bool,
        pct_as_number: bool,
        env: Option<&'a HashMap<&'static str, f64>>,
    }
    impl<'a> Parser<'a> {
        fn skip_ws(&mut self) -> bool {
            let (new_pos, had_ws) = calc_skip_ws_and_comments(self.b, self.pos);
            self.pos = new_pos;
            had_ws
        }
        fn close_paren_or_eof(&mut self) -> bool {
            self.skip_ws();
            if self.pos >= self.b.len() {
                return true;
            }
            if self.b[self.pos] == b')' {
                self.pos += 1;
                return true;
            }
            false
        }
        fn try_consume_none(&mut self, expect_comma: bool) -> bool {
            let saved = self.pos;
            self.skip_ws();
            if let Some((ident, end)) = calc_read_ident(self.buf, self.pos, false)
                && ident == "none"
            {
                let (after, _) = calc_skip_ws_and_comments(self.b, end);
                if expect_comma {
                    if self.b.get(after) == Some(&b',') {
                        self.pos = after + 1;
                        return true;
                    }
                } else if after >= self.b.len() {
                    self.pos = after;
                    return true;
                } else if self.b[after] == b')' {
                    self.pos = after + 1;
                    return true;
                }
            }
            self.pos = saved;
            false
        }
        fn resolve_unit(&self, v: f64, unit: &str) -> Option<(f64, CalcDim)> {
            if unit.is_empty() {
                return Some((v, CalcDim::NUM));
            }
            if unit == "%" {
                return match self.mode {
                    CalcMode::Length => {
                        if !self.allow_pct || !self.whole.is_finite() {
                            return None;
                        }
                        let out = v * self.whole / 100.0;
                        out.is_finite().then_some((out, CalcDim::LEN))
                    }
                    CalcMode::Number if self.pct_as_number => {
                        let out = v / 100.0;
                        out.is_finite().then_some((out, CalcDim::NUM))
                    }
                    CalcMode::Color if self.allow_pct => {
                        v.is_finite().then_some((v, CalcDim::PCT))
                    }
                    _ => None,
                };
            }
            let (out, dim) = match unit.to_ascii_lowercase().as_str() {
                "px" => (v, CalcDim::LEN),
                "in" => (v * 96.0, CalcDim::LEN),
                "cm" => (v * (96.0 / 2.54), CalcDim::LEN),
                "mm" => (v * (96.0 / 25.4), CalcDim::LEN),
                "q" => (v * (96.0 / 101.6), CalcDim::LEN),
                "pt" => (v * (96.0 / 72.0), CalcDim::LEN),
                "pc" => (v * 16.0, CalcDim::LEN),
                "em" | "ic" => (v * self.font, CalcDim::LEN),
                "rem" | "ric" => (v * self.root_font, CalcDim::LEN),
                "ex" | "ch" => (v * (self.font * 0.5), CalcDim::LEN),
                "rex" | "rch" => (v * (self.root_font * 0.5), CalcDim::LEN),
                "cap" => (v * (self.font * 0.7), CalcDim::LEN),
                "rcap" => (v * (self.root_font * 0.7), CalcDim::LEN),
                "lh" => (v * (self.font * 1.2), CalcDim::LEN),
                "rlh" => (v * (self.root_font * 1.2), CalcDim::LEN),
                "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" | "cqw" | "cqi" => {
                    (v * self.root_vw / 100.0, CalcDim::LEN)
                }
                "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" | "cqh" | "cqb" => {
                    (v * self.root_vh / 100.0, CalcDim::LEN)
                }
                "vmin" | "svmin" | "lvmin" | "dvmin" | "cqmin" => {
                    if !(self.root_vw.is_finite() && self.root_vh.is_finite()) {
                        return None;
                    }
                    (v * self.root_vw.min(self.root_vh) / 100.0, CalcDim::LEN)
                }
                "vmax" | "svmax" | "lvmax" | "dvmax" | "cqmax" => {
                    if !(self.root_vw.is_finite() && self.root_vh.is_finite()) {
                        return None;
                    }
                    (v * self.root_vw.max(self.root_vh) / 100.0, CalcDim::LEN)
                }
                "deg" => (v, CalcDim::ANG),
                "grad" => (v * 0.9, CalcDim::ANG),
                "rad" => (v.to_degrees(), CalcDim::ANG),
                "turn" => (v * 360.0, CalcDim::ANG),
                _ => return None,
            };
            out.is_finite().then_some((out, dim))
        }
        /// The caller has counted this function: its inside is no level more.
        fn parse_math_fn(&mut self, depth: usize) -> Option<(f64, CalcDim)> {
            if depth > CALC_MAX_DEPTH {
                return None;
            }
            let (kind, after_lparen) = match_calc_fn_prefix(self.buf, self.pos)?;
            self.pos = after_lparen;
            match kind {
                CalcFn::Calc => {
                    let res = self.parse_expr(depth)?;
                    if !self.close_paren_or_eof() {
                        return None;
                    }
                    Some(res)
                }
                CalcFn::Min | CalcFn::Max => {
                    let (mut val, dim) = self.parse_expr(depth)?;
                    if !dim.is_canonical() {
                        return None;
                    }
                    loop {
                        self.skip_ws();
                        if self.b.get(self.pos) == Some(&b',') {
                            self.pos += 1;
                            let (v2, d2) = self.parse_expr(depth)?;
                            if d2 != dim {
                                return None;
                            }
                            if val.is_nan() || v2.is_nan() {
                                val = f64::NAN;
                            } else if kind == CalcFn::Min {
                                if v2 < val {
                                    val = v2;
                                }
                            } else if v2 > val {
                                val = v2;
                            }
                        } else {
                            break;
                        }
                    }
                    if !self.close_paren_or_eof() {
                        return None;
                    }
                    Some((val, dim))
                }
                CalcFn::Clamp => {
                    let lo = if self.try_consume_none(true) {
                        None
                    } else {
                        let lo_v = self.parse_expr(depth)?;
                        self.skip_ws();
                        if self.b.get(self.pos) != Some(&b',') {
                            return None;
                        }
                        self.pos += 1;
                        Some(lo_v)
                    };
                    let (mid, dim) = self.parse_expr(depth)?;
                    if !dim.is_canonical() {
                        return None;
                    }
                    if let Some((_, d_lo)) = lo
                        && d_lo != dim
                    {
                        return None;
                    }
                    self.skip_ws();
                    if self.b.get(self.pos) != Some(&b',') {
                        return None;
                    }
                    self.pos += 1;
                    let hi = if self.try_consume_none(false) {
                        None
                    } else {
                        let (hi_v, d_hi) = self.parse_expr(depth)?;
                        if d_hi != dim || !self.close_paren_or_eof() {
                            return None;
                        }
                        Some(hi_v)
                    };
                    if lo.is_some_and(|(v, _)| v.is_nan())
                        || mid.is_nan()
                        || hi.is_some_and(f64::is_nan)
                    {
                        return Some((f64::NAN, dim));
                    }
                    let mut val = mid;
                    if let Some(h) = hi
                        && h < val
                    {
                        val = h;
                    }
                    if let Some((l, _)) = lo
                        && l > val
                    {
                        val = l;
                    }
                    Some((val, dim))
                }
                CalcFn::Abs => {
                    let (v, dim) = self.parse_expr(depth)?;
                    if !dim.is_canonical() || !self.close_paren_or_eof() {
                        return None;
                    }
                    Some((v.abs(), dim))
                }
                CalcFn::Sign => {
                    let (v, dim) = self.parse_expr(depth)?;
                    if !dim.is_canonical() || !self.close_paren_or_eof() {
                        return None;
                    }
                    let out = if v.is_nan() {
                        f64::NAN
                    } else if v == 0.0 {
                        v
                    } else if v > 0.0 {
                        1.0
                    } else {
                        -1.0
                    };
                    Some((out, CalcDim::NUM))
                }
                CalcFn::Round => {
                    let mut strategy = RoundStrategy::Nearest;
                    let saved = self.pos;
                    self.skip_ws();
                    if let Some((ident, end)) = calc_read_ident(self.buf, self.pos, false) {
                        let strat = match ident.as_str() {
                            "nearest" => Some(RoundStrategy::Nearest),
                            "up" => Some(RoundStrategy::Up),
                            "down" => Some(RoundStrategy::Down),
                            "to-zero" => Some(RoundStrategy::ToZero),
                            _ => None,
                        };
                        if let Some(st) = strat {
                            let (after, _) = calc_skip_ws_and_comments(self.b, end);
                            if self.b.get(after) == Some(&b',') {
                                strategy = st;
                                self.pos = after + 1;
                            } else {
                                self.pos = saved;
                            }
                        } else {
                            self.pos = saved;
                        }
                    } else {
                        self.pos = saved;
                    }
                    let (a, dim) = self.parse_expr(depth)?;
                    if !dim.is_canonical() {
                        return None;
                    }
                    self.skip_ws();
                    let step = if self.b.get(self.pos) == Some(&b',') {
                        self.pos += 1;
                        let (b, d_b) = self.parse_expr(depth)?;
                        if d_b != dim {
                            return None;
                        }
                        b
                    } else if dim == CalcDim::NUM {
                        1.0
                    } else {
                        return None;
                    };
                    if !self.close_paren_or_eof() {
                        return None;
                    }
                    Some((css_calc_round(strategy, a, step), dim))
                }
                CalcFn::Mod | CalcFn::Rem => {
                    let (a, dim) = self.parse_expr(depth)?;
                    if !dim.is_canonical() {
                        return None;
                    }
                    self.skip_ws();
                    if self.b.get(self.pos) != Some(&b',') {
                        return None;
                    }
                    self.pos += 1;
                    let (b, d_b) = self.parse_expr(depth)?;
                    if d_b != dim || !self.close_paren_or_eof() {
                        return None;
                    }
                    let out = if kind == CalcFn::Mod {
                        css_calc_mod(a, b)
                    } else {
                        css_calc_rem(a, b)
                    };
                    Some((out, dim))
                }
                CalcFn::Sin | CalcFn::Cos | CalcFn::Tan => {
                    let (v, dim) = self.parse_expr(depth)?;
                    if (dim != CalcDim::NUM && dim != CalcDim::ANG) || !self.close_paren_or_eof() {
                        return None;
                    }
                    Some((css_calc_trig(kind, v, dim == CalcDim::ANG), CalcDim::NUM))
                }
                CalcFn::Asin | CalcFn::Acos | CalcFn::Atan => {
                    let (v, dim) = self.parse_expr(depth)?;
                    if dim != CalcDim::NUM || !self.close_paren_or_eof() {
                        return None;
                    }
                    let out = if v.is_nan() {
                        f64::NAN
                    } else {
                        match kind {
                            CalcFn::Asin => v.asin().to_degrees(),
                            CalcFn::Acos => v.acos().to_degrees(),
                            _ => v.atan().to_degrees(),
                        }
                    };
                    Some((out, CalcDim::ANG))
                }
                CalcFn::Atan2 => {
                    let (y, d_y) = self.parse_expr(depth)?;
                    self.skip_ws();
                    if self.b.get(self.pos) != Some(&b',') {
                        return None;
                    }
                    self.pos += 1;
                    let (x, d_x) = self.parse_expr(depth)?;
                    if d_x != d_y || !self.close_paren_or_eof() {
                        return None;
                    }
                    let out = if y.is_nan() || x.is_nan() {
                        f64::NAN
                    } else {
                        y.atan2(x).to_degrees()
                    };
                    Some((out, CalcDim::ANG))
                }
                CalcFn::Pow => {
                    let (a, d_a) = self.parse_expr(depth)?;
                    if d_a != CalcDim::NUM {
                        return None;
                    }
                    self.skip_ws();
                    if self.b.get(self.pos) != Some(&b',') {
                        return None;
                    }
                    self.pos += 1;
                    let (b, d_b) = self.parse_expr(depth)?;
                    if d_b != CalcDim::NUM || !self.close_paren_or_eof() {
                        return None;
                    }
                    Some((a.powf(b), CalcDim::NUM))
                }
                CalcFn::Sqrt => {
                    let (v, dim) = self.parse_expr(depth)?;
                    if dim != CalcDim::NUM || !self.close_paren_or_eof() {
                        return None;
                    }
                    Some((v.sqrt(), CalcDim::NUM))
                }
                CalcFn::Hypot => {
                    let (v0, dim) = self.parse_expr(depth)?;
                    if !dim.is_canonical() {
                        return None;
                    }
                    let mut vals = vec![v0];
                    loop {
                        self.skip_ws();
                        if self.b.get(self.pos) == Some(&b',') {
                            self.pos += 1;
                            let (vn, dn) = self.parse_expr(depth)?;
                            if dn != dim {
                                return None;
                            }
                            vals.push(vn);
                        } else {
                            break;
                        }
                    }
                    if !self.close_paren_or_eof() {
                        return None;
                    }
                    if vals.iter().any(|v| v.is_nan()) {
                        return Some((f64::NAN, dim));
                    }
                    if vals.iter().any(|v| v.is_infinite()) {
                        return Some((f64::INFINITY, dim));
                    }
                    if vals.len() == 1 {
                        return Some((vals[0].abs(), dim));
                    }
                    let m = vals.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
                    if m == 0.0 {
                        return Some((0.0, dim));
                    }
                    let sum_sq: f64 = vals.iter().map(|v| { let r = v / m; r * r }).sum();
                    Some((m * sum_sq.sqrt(), dim))
                }
                CalcFn::Log => {
                    let (v, d_v) = self.parse_expr(depth)?;
                    if d_v != CalcDim::NUM {
                        return None;
                    }
                    self.skip_ws();
                    let base = if self.b.get(self.pos) == Some(&b',') {
                        self.pos += 1;
                        let (b, d_b) = self.parse_expr(depth)?;
                        if d_b != CalcDim::NUM {
                            return None;
                        }
                        Some(b)
                    } else {
                        None
                    };
                    if !self.close_paren_or_eof() {
                        return None;
                    }
                    let out = if v.is_nan() || v < 0.0 {
                        f64::NAN
                    } else if let Some(b) = base {
                        if b.is_nan() || b <= 0.0 || b == 1.0 || b.is_infinite() {
                            f64::NAN
                        } else {
                            let lb = b.ln();
                            if v == 0.0 {
                                if lb > 0.0 { f64::NEG_INFINITY } else { f64::INFINITY }
                            } else if v.is_infinite() {
                                if lb > 0.0 { f64::INFINITY } else { f64::NEG_INFINITY }
                            } else {
                                v.ln() / lb
                            }
                        }
                    } else if v == 0.0 {
                        f64::NEG_INFINITY
                    } else if v.is_infinite() {
                        f64::INFINITY
                    } else {
                        v.ln()
                    };
                    Some((out, CalcDim::NUM))
                }
                CalcFn::Exp => {
                    let (v, dim) = self.parse_expr(depth)?;
                    if dim != CalcDim::NUM || !self.close_paren_or_eof() {
                        return None;
                    }
                    Some((v.exp(), CalcDim::NUM))
                }
            }
        }
        fn parse_factor(&mut self, depth: usize) -> Option<(f64, CalcDim)> {
            if depth > CALC_MAX_DEPTH {
                return None;
            }
            self.skip_ws();
            if self.pos >= self.b.len() {
                return None;
            }
            if match_calc_fn_prefix(self.buf, self.pos).is_some() {
                return self.parse_math_fn(depth + 1);
            }
            if self.b[self.pos] == b'(' {
                self.pos += 1;
                let res = self.parse_expr(depth + 1)?;
                if !self.close_paren_or_eof() {
                    return None;
                }
                return Some(res);
            }
            // CSS Values 4 §10.9 `<calc-constant>`: e | pi | infinity | -infinity | NaN (plus relative-color env)
            if let Some((kw, j)) = calc_read_ident(self.buf, self.pos, true) {
                if self.b.get(j) == Some(&b'(') {
                    return None;
                }
                self.pos = j;
                if let Some(env) = self.env
                    && let Some(&ev) = env.get(kw.as_str())
                {
                    return Some((ev, CalcDim::NUM));
                }
                return match kw.as_str() {
                    "pi" => Some((std::f64::consts::PI, CalcDim::NUM)),
                    "e" => Some((std::f64::consts::E, CalcDim::NUM)),
                    "infinity" => Some((f64::INFINITY, CalcDim::NUM)),
                    "-infinity" => Some((f64::NEG_INFINITY, CalcDim::NUM)),
                    "nan" => Some((f64::NAN, CalcDim::NUM)),
                    _ => None,
                };
            }
            let num_start = self.pos;
            let mut i = num_start;
            if matches!(self.b.get(i), Some(b'+' | b'-')) {
                i += 1;
            }
            let int_start = i;
            while self.b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            let mut has_digits = i > int_start;
            if self.b.get(i) == Some(&b'.') {
                i += 1;
                let frac_start = i;
                while self.b.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                has_digits |= i > frac_start;
            }
            if !has_digits {
                return None;
            }
            if matches!(self.b.get(i), Some(b'e' | b'E')) {
                let mut j = i + 1;
                if matches!(self.b.get(j), Some(b'+' | b'-')) {
                    j += 1;
                }
                let exp_start = j;
                while self.b.get(j).is_some_and(u8::is_ascii_digit) {
                    j += 1;
                }
                if j > exp_start {
                    i = j;
                }
            }
            let v = super::parse_svg_number_strict(&self.buf[num_start..i])?;
            let unit_owned: String;
            let unit: &str = if self.b.get(i) == Some(&b'%') {
                i += 1;
                "%"
            } else if let Some((u, end)) = calc_read_ident(self.buf, i, false) {
                i = end;
                unit_owned = u;
                &unit_owned
            } else {
                ""
            };
            self.pos = i;
            self.resolve_unit(v, unit)
        }
        fn parse_term(&mut self, depth: usize) -> Option<(f64, CalcDim)> {
            let mut lhs = self.parse_factor(depth)?;
            loop {
                let saved = self.pos;
                self.skip_ws();
                if let Some(&op @ (b'*' | b'/')) = self.b.get(self.pos) {
                    self.pos += 1;
                    let rhs = self.parse_factor(depth)?;
                    let (val, dim) = if op == b'*' {
                        let dim = CalcDim {
                            len: lhs.1.len.saturating_add(rhs.1.len),
                            ang: lhs.1.ang.saturating_add(rhs.1.ang),
                            pct: lhs.1.pct.saturating_add(rhs.1.pct),
                        };
                        if dim.len.abs() > 1000 || dim.ang.abs() > 1000 || dim.pct.abs() > 1000 {
                            return None;
                        }
                        (lhs.0 * rhs.0, dim)
                    } else {
                        let dim = CalcDim {
                            len: lhs.1.len.saturating_sub(rhs.1.len),
                            ang: lhs.1.ang.saturating_sub(rhs.1.ang),
                            pct: lhs.1.pct.saturating_sub(rhs.1.pct),
                        };
                        if dim.len.abs() > 1000 || dim.ang.abs() > 1000 || dim.pct.abs() > 1000 {
                            return None;
                        }
                        (lhs.0 / rhs.0, dim)
                    };
                    lhs = (val, dim);
                } else {
                    self.pos = saved;
                    break;
                }
            }
            Some(lhs)
        }
        fn parse_expr(&mut self, depth: usize) -> Option<(f64, CalcDim)> {
            let mut lhs = self.parse_term(depth)?;
            loop {
                let saved = self.pos;
                let had_ws_before = self.skip_ws();
                if let Some(&op @ (b'+' | b'-')) = self.b.get(self.pos) {
                    if !had_ws_before {
                        return None;
                    }
                    self.pos += 1;
                    if !self.skip_ws() {
                        return None;
                    }
                    let rhs = self.parse_term(depth)?;
                    if lhs.1 != rhs.1 {
                        return None;
                    }
                    let val = if op == b'+' { lhs.0 + rhs.0 } else { lhs.0 - rhs.0 };
                    lhs = (val, lhs.1);
                } else {
                    self.pos = saved;
                    break;
                }
            }
            Some(lhs)
        }
    }
    let mut p = Parser {
        buf: s,
        b: s.as_bytes(),
        pos: start_pos,
        mode,
        whole,
        font,
        root_font,
        root_vw,
        root_vh,
        allow_pct,
        pct_as_number,
        env,
    };
    let (val, dim) = p.parse_math_fn(0)?;
    p.skip_ws();
    if p.pos != p.b.len() {
        return None;
    }
    Some((val, dim))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_css_calc(
    raw: &str,
    mode: CalcMode,
    whole: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
    allow_unitless: bool,
    allow_pct: bool,
    pct_as_number: bool,
) -> Option<f64> {
    let (val, dim) = eval_css_calc_raw(
        raw,
        mode,
        whole,
        font,
        root_font,
        root_vw,
        root_vh,
        allow_pct,
        pct_as_number,
        None,
    )?;
    let dim_ok = match mode {
        CalcMode::Length => dim == CalcDim::LEN || (dim == CalcDim::NUM && allow_unitless),
        CalcMode::Angle => dim == CalcDim::ANG,
        CalcMode::Number => dim == CalcDim::NUM,
        CalcMode::Color => false,
    };
    if !dim_ok {
        return None;
    }
    let saturated = if val.is_nan() {
        0.0
    } else if mode == CalcMode::Angle {
        if val.is_infinite() { 0.0 } else { val }
    } else if mode == CalcMode::Length {
        if val.is_infinite() {
            if val.is_sign_positive() { CALC_MAX_FINITE } else { -CALC_MAX_FINITE }
        } else {
            val.clamp(-CALC_MAX_FINITE, CALC_MAX_FINITE)
        }
    } else if val.is_infinite() {
        if val.is_sign_positive() { CALC_MAX_FINITE } else { -CALC_MAX_FINITE }
    } else {
        val
    };
    Some(saturated)
}

/// Evaluate a CSS Values 4 math expression inside a CSS Color 4/5 channel, hue angle,
/// or `color-mix()` percentage weight. Returns `(value, was_percent)`.
pub(super) fn eval_css_calc_color(
    raw: &str,
    pct_scale: Option<f64>,
    allow_angle: bool,
    env: Option<&HashMap<&'static str, f64>>,
) -> Option<(f64, bool)> {
    let (mut val, dim) = eval_css_calc_raw(
        raw,
        CalcMode::Color,
        0.0,
        16.0,
        16.0,
        300.0,
        150.0,
        pct_scale.is_some(),
        false,
        env,
    )?;
    let dim_ok = if allow_angle {
        dim == CalcDim::NUM || dim == CalcDim::ANG
    } else {
        dim == CalcDim::NUM || dim == CalcDim::PCT
    };
    if !dim_ok {
        return None;
    }
    let is_pct = dim == CalcDim::PCT;
    if is_pct {
        let ps = pct_scale?;
        val *= ps / 100.0;
    }
    if val.is_nan() {
        return Some((0.0, is_pct));
    }
    if val.is_infinite() {
        return Some((
            if allow_angle {
                0.0
            } else if val.is_sign_positive() {
                1e9
            } else {
                -1e9
            },
            is_pct,
        ));
    }
    Some((val, is_pct))
}

pub(super) fn root_viewport_size(root_attrs: &HashMap<String, String>, root_font: f64) -> (f64, f64) {
    let vb = view_box_attrs(root_attrs);
    let fb_w = vb.map_or(300.0, |v| v[2]);
    let fb_h = vb.map_or(150.0, |v| v[3]);
    let w = root_attrs
        .get("width")
        .and_then(|s| length_vp(s, f64::NAN, root_font, root_font, fb_w, fb_h, false))
        .filter(|&v| v > 0.0)
        .unwrap_or(fb_w);
    let h = root_attrs
        .get("height")
        .and_then(|s| length_vp(s, f64::NAN, root_font, root_font, fb_w, fb_h, false))
        .filter(|&v| v > 0.0)
        .unwrap_or(fb_h);
    (w, h)
}

/// `length_vp` with no page known: a length in `vw` or `vh` cannot be read, so a
/// root that is sized by them says nothing about its paper, as one in percent does.
pub(super) fn length(s: &str, whole: f64, font: f64, root_font: f64) -> Option<f64> {
    length_vp(s, whole, font, root_font, f64::NAN, f64::NAN, false)
}

/// A length in user units: a number, one with a unit, or a percentage of
/// `whole`. `None` for a word (`auto`) and for a unit this cannot read.
pub(super) fn length_vp(
    s: &str,
    whole: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
    clamp_non_neg: bool,
) -> Option<f64> {
    let t = super::trim_svg_ws(s);
    if t.is_empty() {
        return None;
    }
    if is_css_calc(t) {
        let out = eval_css_calc(
            t,
            CalcMode::Length,
            whole,
            font,
            root_font,
            root_vw,
            root_vh,
            true,
            whole.is_finite(),
            false,
        )?;
        return Some(if clamp_non_neg { out.max(0.0) } else { out });
    }
    let b = t.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int_start = i;
    while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
    let mut any = i > int_start;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
        any |= i > frac_start;
    }
    if !any { return None; }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) { j += 1; }
        let exp_start = j;
        while b.get(j).is_some_and(u8::is_ascii_digit) { j += 1; }
        if j > exp_start { i = j; }
    }
    let v = super::parse_svg_number_strict(&t[..i])?;
    let raw_unit = &t[i..];
    if raw_unit == "%" {
        let out = v * whole / 100.0;
        return out.is_finite().then_some(out);
    }
    // Space before any unit (`2 px`, `50 %`) is invalid in CSS/SVG lengths (Row 702).
    if raw_unit.starts_with(super::is_svg_ws_char) {
        return None;
    }
    let unit = raw_unit;
    let out = match unit.to_ascii_lowercase().as_str() {
        "" | "px" => v,
        "in" => v * 96.0,
        "cm" => v * (96.0 / 2.54),
        "mm" => v * (96.0 / 25.4),
        "q" => v * (96.0 / 101.6),
        "pt" => v * (96.0 / 72.0),
        "pc" => v * 16.0,
        "em" | "ic" => v * font,
        "rem" | "ric" => v * root_font,
        "ex" | "ch" => v * (font * 0.5),
        "rex" | "rch" => v * (root_font * 0.5),
        "cap" => v * (font * 0.7),
        "rcap" => v * (root_font * 0.7),
        "lh" => v * (font * 1.2),
        "rlh" => v * (root_font * 1.2),
        "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" | "cqw" | "cqi" => v * root_vw / 100.0,
        "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" | "cqh" | "cqb" => v * root_vh / 100.0,
        "vmin" | "svmin" | "lvmin" | "dvmin" | "cqmin" => {
            if !(root_vw.is_finite() && root_vh.is_finite()) { return None; }
            v * root_vw.min(root_vh) / 100.0
        }
        "vmax" | "svmax" | "lvmax" | "dvmax" | "cqmax" => {
            if !(root_vw.is_finite() && root_vh.is_finite()) { return None; }
            v * root_vw.max(root_vh) / 100.0
        }
        _ => return None,
    };
    out.is_finite().then_some(out)
}

/// A font size, in user units, inside a parent's.
pub(super) fn font_size_vp(s: &str, parent: f64, root_font: f64, root_vw: f64, root_vh: f64) -> Option<f64> {
    let t = super::trim_svg_ws(s);
    match t.to_ascii_lowercase().as_str() {
        "xx-small" => Some(9.0),
        "x-small" => Some(10.0),
        "small" => Some(13.0),
        "medium" | "initial" => Some(16.0),
        "large" => Some(18.0),
        "x-large" => Some(24.0),
        "xx-large" => Some(32.0),
        "xxx-large" => Some(48.0),
        "smaller" => Some(parent / 1.2),
        "larger" => Some(parent * 1.2),
        _ => length_vp(t, parent, parent, root_font, root_vw, root_vh, true).filter(|&v| v >= 0.0),
    }
}

fn font_size(s: &str, parent: f64, root_font: f64) -> Option<f64> {
    font_size_vp(s, parent, root_font, 300.0, 150.0)
}

// ---------------------------------------------------------------------------
// Uses
// ---------------------------------------------------------------------------

/// The most elements the uses of one file may open into.
const USE_ROOM: usize = 100_000;
/// The most uses one inside another that are opened; no deeper one is drawn.
const DEEPEST: usize = 100;
/// The most live copies one inside another that stay live.
const LIVE: u8 = 32;
/// The mark on a use that was opened, until the walk has put it in its place:
/// empty, then `placed`.
pub(super) const OPENED: &str = "data-jas-opened";
pub(super) const CSS_HIDDEN: &str = "data-jas-css-hidden";
pub(super) const CLIP_SKIP: &str = "data-jas-clip-skip";
/// Internal transient attribute carrying a nested `<svg>` (or boxed `<symbol>`)
/// viewport clip rect in post-viewBox local user units (`cx cy cw ch`, or
/// `"empty"` when `width <= 0 || height <= 0`), consumed by
/// `apply_clip_and_mask_attrs` (Row 592a).
pub(super) const VP_CLIP: &str = "data-jas-vp-clip";
/// Internal transient marker for an unsized no-`viewBox` `<symbol>` whose
/// `overflow` clips (Row 627): `finalize_use` opens it as `<g>` (the main road)
/// with this mark; `settle_one` probes a settled clone in the symbol's own
/// coordinate space before the `<use>`'s transform/clip/mask are laid on it and
/// promotes it to `<svg>` (clipped inner drawing) only when its drawing crosses
/// `[0, 0, wide, tall]` (capped at depth 8).
pub(super) const SOFT_VP_CLIP: &str = "data-jas-soft-vp-clip";
pub(super) const USE_WIDTH: &str = "data-jas-use-w";
pub(super) const USE_HEIGHT: &str = "data-jas-use-h";

/// An element a `<use>` can name.
struct Named<'a> {
    node: &'a XmlNode,
    /// Whether the document will hold it, under this id: it is drawn, or it is
    /// in a master (a child of the root's `<defs>`, SYMBOLS.md §5).
    held: bool,
}

/// A `<use>` is this app's live reference when its target will look the same
/// there (SYMBOLS.md, F-svg-use): the document holds the target, and the target
/// says all its own paint. This app's own always do. What it does not say beside
/// that (a stroke's width, a text's weight) it takes from where it stands, and the
/// use stays live where that is the same in both places (row 796). Any other target
/// takes paint from where it stands, or names a `<symbol>`, or something in a `<defs>` the
/// document does not keep; a reference would draw that wrong, or nothing. So it
/// is opened here, before any paint is handed down, as the shapes it draws.
#[cfg(test)]
fn open_uses(root: &mut XmlNode) {
    let default_above = Above {
        named: HashMap::new(),
        wide: 300.0,
        tall: 150.0,
        font: 16.0,
        root_font: 16.0,
        root_vw: 300.0,
        root_vh: 150.0,
        keep_spaces: false,
        drop_ws_only: false,
        in_text: false,
        hidden: false,
        op_zero: false,
        unit: 0.75,
        parent_tf: ParentTransform::default(),
        ls: LetterSpacing::Normal,
        in_clip: false,
        clip_rule_evenodd: false,
        overflow_clips: false,
        isolated: false,
        ab: None,
    };
    open_uses_in(root, &default_above);
    box_opened_symbols(root);
}

/// Hoist `id` from a legacy `<g data-jas-live="transformed">` child onto the
/// wrapper before `open_uses_in`, deepest-first (post-order) so nested legacy
/// wrappers hoist all the way out and both canvas targets and `<defs>` symbol
/// masters stay live. Mirrors Python `_hoist_legacy_transformed_ids` and Swift
/// `hoistLegacyTransformedIds`.
fn hoist_legacy_transformed_ids(root: &mut XmlNode) {
    let mut targets: Vec<Vec<usize>> = Vec::new();
    let mut stack: Vec<(&XmlNode, Vec<usize>)> = vec![(root, Vec::new())];
    while let Some((nd, path)) = stack.pop() {
        if strip_ns(&nd.tag) == "g"
            && nd.attrs.get("data-jas-live").map(String::as_str) == Some("transformed")
            && !nd.attrs.contains_key("id")
        {
            targets.push(path.clone());
        }
        for (i, ch) in nd.children.iter().enumerate() {
            let mut next = path.clone();
            next.push(i);
            stack.push((ch, next));
        }
    }
    if targets.is_empty() {
        return;
    }
    targets.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for path in targets {
        let mut cur: &mut XmlNode = root;
        for idx in path {
            cur = &mut cur.children[idx];
        }
        let src_idx = cur.children.iter().position(|c| {
            strip_ns(&c.tag) == "g"
                && c.attrs.get("data-jas-transformed-source").map(String::as_str) == Some("true")
        });
        let lifted: Option<String> = {
            let container = match src_idx {
                Some(i) => &mut cur.children[i],
                None => cur,
            };
            let non_title: Vec<usize> = container
                .children
                .iter()
                .enumerate()
                .filter(|(_, c)| !matches!(strip_ns(&c.tag), "title" | "desc" | "metadata"))
                .map(|(i, _)| i)
                .collect();
            if non_title.len() == 1 {
                container.children[non_title[0]].attrs.remove("id")
            } else {
                None
            }
        };
        if let Some(cid) = lifted {
            cur.attrs.insert("id".to_string(), cid);
        }
    }
}

fn open_uses_in(root: &mut XmlNode, root_above: &Above) {
    let (has_use, has_tp) = {
        let mut stack: Vec<&XmlNode> = root.children.iter().filter(|c| c.tag != super::UNDRAWN_TAG).collect();
        let (mut u, mut tp) = (false, false);
        while let Some(n) = stack.pop() {
            match strip_ns(&n.tag) {
                "use" => u = true,
                "textPath" => tp = true,
                _ => {}
            }
            if u && tp { break; }
            stack.extend(n.children.iter());
        }
        (u, tp)
    };
    if !(has_use || has_tp) { return; }
    let source = root.clone();
    let mut named = HashMap::new();
    let mut masters: Vec<&XmlNode> = Vec::new();
    let mut parent_of: HashMap<*const XmlNode, &XmlNode> = HashMap::new();
    for child in &source.children {
        parent_of.insert(std::ptr::from_ref(child), &source);
        if strip_ns(&child.tag) == "defs" {
            for m in &child.children {
                parent_of.insert(std::ptr::from_ref(m), child);
                name_all(m, true, &mut named, &mut parent_of);
            }
            masters.extend(child.children.iter().filter(|m| is_read(m)));
        } else {
            name_all(child, true, &mut named, &mut parent_of);
            // A group here becomes a layer, which no live copy can draw. One
            // this app wrote as a layer was never drawn by its copy either, and
            // a paste makes it a group again, so that copy stays live.
            let becomes_layer = !SHAPES.contains(&strip_ns(&child.tag)) && !matches!(strip_ns(&child.tag), "use" | "text")
                && child.attrs.get("inkscape:groupmode").is_none_or(|mode| mode != "layer");
            if let Some(it) = child.attrs.get("id").and_then(|id| named.get_mut(id.as_str())) && becomes_layer && std::ptr::eq(it.node, child) { it.held = false; }
        }
    }
    let mut opening = Opening {
        named,
        painted: HashMap::new(),
        stands: HashMap::new(),
        inside: Vec::new(),
        room: USE_ROOM,
        source_root: &source,
        root_above,
        parent_of,
    };
    // A master every use of which is opened is no master. The document then
    // holds nothing that was in it, and a master that draws that is none
    // either. (Opening them all is right too, and where it ends.)
    for round in 0.. {
        let (kept, gone): (Vec<_>, Vec<_>) = masters.iter().partition(|m| round < LIVE && m.attrs.get("id").is_some_and(|s| !s.is_empty()) && opening.paints_itself(m));
        masters = kept;
        if gone.is_empty() { break; }
        for m in gone { opening.let_go(m); }
        opening.painted.clear();
    }
    let masters: HashSet<*const XmlNode> = masters.into_iter().map(std::ptr::from_ref).collect();
    for (child, from) in root.children.iter_mut().zip(&source.children).filter(|(c, _)| strip_ns(&c.tag) == "defs") {
        let old = std::mem::take(&mut child.children);
        let mut new_defs = Vec::with_capacity(old.len());
        for (m, same) in old.into_iter().zip(&from.children) {
            if !is_read(&m) || masters.contains(&std::ptr::from_ref(same)) {
                new_defs.push(m);
            } else {
                new_defs.extend(salvage_defs_servers(m));
            }
        }
        child.children = new_defs;
    }
    opening.walk(root);
}

/// Server tags inside `<defs>` that must survive when an enclosing container
/// (such as `<g>`) is dropped as a non-master during `open_uses`.
const DEFS_SERVER_TAGS: &[&str] = &[
    "mask", "clipPath", "linearGradient", "radialGradient",
    "pattern", "filter", "marker", "defs", "symbol",
];

/// Keep paint, mask, clip, and defs servers nested inside a dropped `<defs>`
/// master, preserving enclosing `<g>`/`<a>` shells (without `id`) for inherited
/// attributes while dropping shapes and non-server elements.
fn salvage_defs_servers(root: XmlNode) -> Vec<XmlNode> {
    enum Frame {
        Enter(XmlNode),
        Exit { node: XmlNode, base: usize },
    }
    let mut stack = vec![Frame::Enter(root)];
    let mut out: Vec<XmlNode> = Vec::new();
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Enter(mut node) => {
                let tag = strip_ns(&node.tag);
                if DEFS_SERVER_TAGS.contains(&tag) {
                    out.push(node);
                    continue;
                }
                let kids = std::mem::take(&mut node.children);
                let base = out.len();
                stack.push(Frame::Exit { node, base });
                for c in kids.into_iter().rev() {
                    stack.push(Frame::Enter(c));
                }
            }
            Frame::Exit { mut node, base } => {
                let surviving: Vec<XmlNode> = out.drain(base..).collect();
                if surviving.is_empty() {
                    continue;
                }
                let tag = strip_ns(&node.tag);
                if matches!(tag, "g" | "a") {
                    node.attrs.remove("id");
                    node.children = surviving;
                    out.push(node);
                } else {
                    out.extend(surviving);
                }
            }
        }
    }
    out
}

/// Where a path can stand and still be laid out, which is when its own transform counts
/// for a text along it. Not in a `<title>`, a `<foreignObject>` or what no browser knows.
const PATH_STANDS_IN: &[&str] =
    &["path", "g", "a", "switch", "svg", "defs", "symbol", "clipPath", "mask", "pattern", "marker"];

/// Whether a reader makes an element of this one.
fn is_read(n: &XmlNode) -> bool {
    let t = strip_ns(&n.tag);
    SHAPES.contains(&t) || ["g", "a", "switch", "svg", "use", "text"].contains(&t)
}

fn name_all<'a>(
    root: &'a XmlNode,
    root_held: bool,
    out: &mut HashMap<&'a str, Named<'a>>,
    parent_of: &mut HashMap<*const XmlNode, &'a XmlNode>,
) {
    let mut stack: Vec<(&'a XmlNode, bool)> = vec![(root, root_held)];
    while let Some((node, held)) = stack.pop() {
        let held = held && is_read(node);
        if let Some(id) = node.attrs.get("id") { out.entry(id).or_insert(Named { node, held }); }
        // Of a switch, one child is drawn.
        let drawn = (strip_ns(&node.tag) == "switch").then(|| first_drawn(&node.children));
        for (i, c) in node.children.iter().enumerate().rev() {
            parent_of.insert(std::ptr::from_ref(c), node);
            stack.push((c, held && drawn.is_none_or(|d| d == Some(i))));
        }
    }
}

/// The paint and the font a drawing must say to look the same anywhere, each a
/// bit of `above` below.
const FOUR: [&str; 4] = ["fill", "stroke", "font-family", "font-size"];

/// What a drawing takes from where it stands when it does not say it itself (row
/// 796), each a bit above the four, with what it is where nobody says it: the paint
/// of a fill, of a stroke, and the letters of a text.
const FROM_ABOVE: [(&str, &str); 20] = [
    ("fill-opacity", "1"), ("fill-rule", "nonzero"),
    ("stroke-width", "1"), ("stroke-opacity", "1"), ("stroke-linecap", "butt"), ("stroke-linejoin", "miter"),
    ("stroke-miterlimit", "4"), ("stroke-dasharray", "none"), ("stroke-dashoffset", "0"),
    ("font-weight", "normal"), ("font-style", "normal"), ("font-variant", "normal"), ("text-transform", "none"),
    ("text-anchor", "start"), ("text-decoration", "none"), ("letter-spacing", "normal"), ("line-height", "normal"),
    ("dominant-baseline", "auto"), ("direction", "ltr"), ("paint-order", "normal"),
];
const TAKES_FILL: u32 = 1 << 4;
const TAKES_RULE: u32 = 1 << 5;
const TAKES_STROKE: u32 = 0x7f << 6;
const TAKES_LETTERS: u32 = 0x3ff << 13;
const TAKES_PAINT_ORDER: u32 = 1 << 23;
const SAYS_NO_FILL: u32 = 1 << 24;
const SAYS_NO_STROKE: u32 = 1 << 25;
/// Its spaces, the size of the letters round it, and the drawing it is in.
const TAKES_SPACES: u32 = 1 << 26;
const TAKES_SIZE: u32 = 1 << 27;
const TAKES_BOX: u32 = 1 << 28;
/// The attributes that hold a length.
const LENGTHS: [&str; 16] = [
    "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "x1", "y1", "x2", "y2", "stroke-width",
    "stroke-dasharray", "stroke-dashoffset",
];

/// Whether a length goes by the size of the letters round it (`rem` goes by the root's).
fn goes_by_letters(v: &str) -> bool { super::css_has_unit(v, |u| matches!(u, "em" | "ex" | "ch")) }

/// Whether a `font-size` goes by the size above it, and so says none by itself.
fn size_goes_by_above(v: &str) -> bool {
    matches!(v.to_ascii_lowercase().as_str(), "smaller" | "larger") || v.contains('%') || goes_by_letters(v)
}

/// What a shape or a text takes from where it stands, `said` being what it and the
/// groups round it say.
fn leaf_takes(tag: &str, said: u32) -> u32 {
    let mut takes = 0;
    if tag != "line" && said & SAYS_NO_FILL == 0 {
        takes |= TAKES_FILL;
        if matches!(tag, "path" | "polyline" | "polygon") { takes |= TAKES_RULE; }
    }
    if said & SAYS_NO_STROKE == 0 { takes |= TAKES_STROKE; }
    if tag != "line" && said & SAYS_NO_FILL == 0 && said & SAYS_NO_STROKE == 0 { takes |= TAKES_PAINT_ORDER; }
    if tag == "text" { takes |= TAKES_LETTERS | TAKES_SPACES; }
    takes & !said
}

/// Take into `here` what `node` hands down to what stands in it: its named
/// properties, its letters, its transform and its drawing. Not `sized`: how large it
/// is is said elsewhere.
fn stand(node: &XmlNode, here: &mut Above, is_root: bool, sized: bool) {
    let mut node = XmlNode { tag: node.tag.clone(), attrs: node.attrs.clone(), children: Vec::new(), text: String::new() };
    take_named(&mut node, here);
    let parent_tf = node_inherited_transform_value(&node, here.font, &here.parent_tf, is_root);
    if is_root {
        here.parent_tf = parent_tf;
        return;
    }
    match strip_ns(&node.tag) {
        _ if !sized => (here.wide, here.tall) = (f64::NAN, f64::NAN),
        "svg" => {
            let (_, wide, tall, _) = inner_svg_viewport(
                &node.attrs, here.wide, here.tall, here.font, here.root_font, here.root_vw, here.root_vh,
            );
            (here.wide, here.tall) = (wide, tall);
        }
        _ => {}
    }
    here.parent_tf = parent_tf;
    if node.attrs.contains_key("data-jas-live") { here.named.clear(); }
}

/// Whether `node`, a use, says how large the drawing `target` is; a live copy of one can not say it.
fn use_sizes(node: &XmlNode, target: &XmlNode) -> bool {
    strip_ns(&target.tag) == "svg" && (node.attrs.contains_key("width") || node.attrs.contains_key("height"))
}

/// Whether what a drawing takes from above, `takes`, is one thing `here` and another
/// `there`, its own place.
fn parts(takes: u32, here: &Above, there: &Above) -> bool {
    let other_box = (here.wide, here.tall) != (there.wide, there.tall);
    if (there.hidden && !here.hidden)
        || (takes & TAKES_SPACES != 0 && here.keep_spaces != there.keep_spaces)
        || (takes & TAKES_SIZE != 0 && here.font != there.font)
        || (takes & TAKES_BOX != 0 && other_box)
    {
        return true;
    }
    FROM_ABOVE.iter().enumerate().filter(|(i, _)| takes >> (i + FOUR.len()) & 1 == 1).any(|(_, &(p, unsaid))| {
        if p == "letter-spacing" { return here.ls != there.ls; }
        let [a, b] = [here, there].map(|h| h.named.get(p).map_or(unsaid, String::as_str));
        if a == b { return other_box && a.contains('%'); }
        let [a, b] = [a, b].map(super::parse_svg_number_strict);
        a.is_none() || a != b
    })
}

struct Opening<'a> {
    named: HashMap<&'a str, Named<'a>>,
    /// Of a target that says all its paint, `(live_use_hops, container_depth,
    /// what it takes from where it stands all the same)`. Asked once, as uses of
    /// uses ask it again and again.
    painted: HashMap<*const XmlNode, Option<(u8, usize, u32)>>,
    /// What each container of the source hands down, asked once.
    stands: HashMap<*const XmlNode, Rc<Above>>,
    /// The ids being opened, so one that draws itself stops.
    inside: Vec<String>,
    room: usize,
    source_root: &'a XmlNode,
    root_above: &'a Above,
    parent_of: HashMap<*const XmlNode, &'a XmlNode>,
}

impl<'a> Opening<'a> {
    fn target(&self, node: &XmlNode) -> Option<(&'a XmlNode, bool)> {
        let href = super::svg_href_in(&node.attrs)?;
        let tid = super::link_fragment_id(href)?;
        self.named.get(tid.as_str()).map(|n| (n.node, n.held))
    }

    /// The document will not hold `node`, nor what is in it.
    fn let_go(&mut self, root: &XmlNode) {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if let Some(named) = node.attrs.get("id").and_then(|id| self.named.get_mut(id.as_str())) && std::ptr::eq(named.node, node) {
                named.held = false;
            }
            stack.extend(node.children.iter());
        }
    }

    fn walk(&mut self, root: &mut XmlNode) {
        enum WFrame {
            Children {
                elem: Option<XmlNode>,
                remaining: std::vec::IntoIter<XmlNode>,
                done: Vec<XmlNode>,
                groups: usize,
                in_clip: bool,
                above: Option<Rc<Above>>,
            },
            FinalizeUse {
                use_node: XmlNode,
                above: Option<Rc<Above>>,
            },
        }

        impl WFrame {
            /// What the frame's element hands down, `None` until it is asked.
            fn above(&mut self) -> &mut Option<Rc<Above>> {
                match self { WFrame::Children { above, .. } | WFrame::FinalizeUse { above, .. } => above }
            }
        }

        /// What is handed down to what stands in the last frame.
        fn stands_here(stack: &mut [WFrame]) -> Rc<Above> {
            let at = (0..stack.len()).rev().find(|&i| stack[i].above().is_some()).expect("the root's is known");
            let mut here = stack[at].above().clone().expect("found above");
            for i in at + 1..stack.len() {
                let opened = matches!(stack[i - 1], WFrame::FinalizeUse { .. });
                let (WFrame::Children { elem: Some(node), .. } | WFrame::FinalizeUse { use_node: node, .. }) = &stack[i] else {
                    unreachable!("the root is the first frame");
                };
                let tag = strip_ns(&node.tag);
                let mut next = (*here).clone();
                stand(node, &mut next, false, !(tag == "symbol" || tag == "svg" && opened));
                here = Rc::new(next);
                *stack[i].above() = Some(here.clone());
            }
            here
        }

        let finalize_use = |mut use_node: XmlNode, mut copy: XmlNode| -> XmlNode {
            let tag = strip_ns(&copy.tag);
            // A copy that is still a use is a live one.
            if copy.children.is_empty() && !SHAPES.contains(&tag) && tag != "use" {
                return nothing();
            }
            for p in ["href", super::XLINK_HREF_ATTR] { use_node.attrs.remove(p); }
            if tag == "symbol" || tag == "svg" {
                for (p, stash) in [("width", USE_WIDTH), ("height", USE_HEIGHT)] {
                    copy.attrs.remove(stash);
                    if let Some(v) = use_node.attrs.remove(p) {
                        copy.attrs.insert(stash.into(), v);
                    }
                }
            } else {
                for p in ["width", "height"] {
                    use_node.attrs.remove(p);
                }
            }
            use_node.tag = "g".into();
            use_node.text = String::new();
            use_node.children = vec![copy];
            use_node.attrs.insert(OPENED.into(), String::new());
            use_node
        };

        let root_kids = std::mem::take(&mut root.children);
        let mut stack = vec![WFrame::Children {
            elem: None,
            remaining: root_kids.into_iter(),
            done: Vec::new(),
            groups: 0,
            in_clip: false,
            above: Some(self.stands_in(Some(self.source_root))),
        }];

        let finish_node = |mut finished: XmlNode, stack: &mut Vec<WFrame>, inside: &mut Vec<String>| {
            loop {
                match stack.last_mut() {
                    Some(WFrame::Children { done, .. }) => {
                        if finished.tag != "nothing" {
                            done.push(finished);
                        }
                        break;
                    }
                    Some(WFrame::FinalizeUse { .. }) => {
                        let Some(WFrame::FinalizeUse { use_node, .. }) = stack.pop() else { unreachable!() };
                        inside.pop();
                        finished = finalize_use(use_node, finished);
                    }
                    None => break,
                }
            }
        };

        while let Some(top) = stack.last_mut() {
            let WFrame::Children { remaining, groups, in_clip, .. } = top else {
                unreachable!("FinalizeUse is always beneath an active child");
            };
            let parent_groups = *groups;
            let parent_in_clip = *in_clip;
            if let Some(mut child) = remaining.next() {
                let mut cur_groups = parent_groups;
                loop {
                    let tag = strip_ns(&child.tag);
                    match tag {
                        "use" => {
                            let Some((target, held)) = self.target(&child) else {
                                finish_node(child, &mut stack, &mut self.inside);
                                break;
                            };
                            if target.attrs.contains_key(super::UNDRAWN_ATTR) {
                                finish_node(nothing(), &mut stack, &mut self.inside);
                                break;
                            }
                            let t_tag = strip_ns(&target.tag);
                            if parent_in_clip && !SHAPES.contains(&t_tag) && t_tag != "text" {
                                finish_node(nothing(), &mut stack, &mut self.inside);
                                break;
                            }
                            // A use of a hidden element draws nothing; a live copy of one is drawn.
                            if target.attrs.get("display").is_some_and(|d| trim_svg_ws(d) == "none")
                                && target.attrs.get(super::CSS_USE_VARS_ATTR).map(String::as_str) != Some("d")
                            {
                                child.attrs.insert("display".into(), "none".into());
                            }
                            // A clip is made of its shapes' outlines alone, so a use in one is always
                            // opened: a live copy would bring the target's paint (row 868).
                            if !parent_in_clip
                                && held
                                && let Some((_, tg, takes)) = self.target_painted(target, 0)
                                && cur_groups + tg <= super::MAX_GROUP_DEPTH
                                && !use_sizes(&child, target)
                                && self.stays_live(&child, target, takes, &stands_here(&mut stack))
                            {
                                finish_node(child, &mut stack, &mut self.inside);
                                break;
                            }
                            let id = target.attrs.get("id").cloned().unwrap_or_default();
                            if self.inside.len() >= DEEPEST || self.inside.contains(&id) {
                                finish_node(nothing(), &mut stack, &mut self.inside);
                                break;
                            }
                            let Some(copy) = self.copy(target) else {
                                finish_node(nothing(), &mut stack, &mut self.inside);
                                break;
                            };
                            self.inside.push(id);
                            stack.push(WFrame::FinalizeUse { use_node: child, above: None });
                            cur_groups += 1;
                            child = copy;
                            let c_tag = strip_ns(&child.tag);
                            if c_tag == "use" {
                                continue;
                            }
                            let c_is_container = matches!(c_tag, "g" | "a" | "switch" | "svg");
                            let kids = std::mem::take(&mut child.children);
                            stack.push(WFrame::Children {
                                elem: Some(child),
                                remaining: kids.into_iter(),
                                done: Vec::new(),
                                groups: cur_groups + usize::from(c_is_container),
                                in_clip: false,
                                above: None,
                            });
                            break;
                        }
                        "textPath" => {
                            self.bring_path(&mut child);
                            finish_node(child, &mut stack, &mut self.inside);
                            break;
                        }
                        _ => {
                            let c_is_container = matches!(tag, "g" | "a" | "switch" | "svg");
                            let c_in_clip = tag == "clipPath";
                            let kids = std::mem::take(&mut child.children);
                            stack.push(WFrame::Children {
                                elem: Some(child),
                                remaining: kids.into_iter(),
                                done: Vec::new(),
                                groups: cur_groups + usize::from(c_is_container),
                                in_clip: c_in_clip,
                                above: None,
                            });
                            break;
                        }
                    }
                }
            } else {
                let Some(WFrame::Children { elem, mut done, .. }) = stack.pop() else { unreachable!() };
                done.retain(|c| c.tag != "nothing");
                if let Some(mut el) = elem {
                    el.children = done;
                    finish_node(el, &mut stack, &mut self.inside);
                } else {
                    root.children = done;
                }
            }
        }
    }

    fn parent(&self, node: &XmlNode) -> Option<&'a XmlNode> { self.parent_of.get(&std::ptr::from_ref(node)).copied() }

    /// What `node` of the source hands down to what stands in it.
    fn stands_in(&mut self, node: Option<&'a XmlNode>) -> Rc<Above> {
        let mut chain: Vec<&'a XmlNode> = Vec::new();
        let mut cur = node;
        let mut here = loop {
            let Some(node) = cur else { break Rc::new(self.root_above.clone()) };
            if let Some(known) = self.stands.get(&std::ptr::from_ref(node)) { break known.clone(); }
            chain.push(node);
            cur = self.parent(node);
        };
        for node in chain.into_iter().rev() {
            let mut next = (*here).clone();
            stand(node, &mut next, std::ptr::eq(node, self.source_root), true);
            here = Rc::new(next);
            self.stands.insert(std::ptr::from_ref(node), here.clone());
        }
        here
    }

    /// Whether `target` looks where a use stands, in `above`, as it does in its own place.
    fn stays_live(&mut self, use_node: &XmlNode, target: &'a XmlNode, takes: u32, above: &Above) -> bool {
        let mut here = above.clone();
        stand(use_node, &mut here, false, true);
        !parts(takes, &here, &self.stands_in(self.parent(target)))
    }
}

impl<'a> Opening<'a> {

    fn settle_path_transform(&mut self, target: &'a XmlNode) -> Option<String> {
        if target.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none")) {
            return None;
        }
        if !target.attrs.contains_key("transform")
            && !CSS_TRANSFORM_PENDING_ATTRS.iter().any(|k| target.attrs.contains_key(*k))
        {
            return None;
        }
        let mut child = target;
        let mut cur = Some(target);
        while let Some(node) = cur {
            let tag = strip_ns(&node.tag);
            if !PATH_STANDS_IN.contains(&tag) {
                return None;
            }
            if tag == "switch" && !first_drawn(&node.children).is_some_and(|i| std::ptr::eq(&node.children[i], child)) {
                return None;
            }
            child = node;
            cur = self.parent(node);
        }
        let mut here = (*self.stands_in(self.parent(target))).clone();
        let mut p_clone = XmlNode {
            tag: target.tag.clone(),
            attrs: target.attrs.clone(),
            children: Vec::new(),
            text: String::new(),
        };
        take_named(&mut p_clone, &mut here);
        let diagonal = ((here.wide * here.wide + here.tall * here.tall) / 2.0).sqrt();
        write_named(&mut p_clone, &here.named, PAINT, diagonal, here.font, here.root_font, here.root_vw, here.root_vh);
        settle_transform(
            &mut p_clone, here.wide, here.tall, here.font, here.root_font,
            here.unit, &here.parent_tf, here.root_vw, here.root_vh,
        );
        p_clone.attrs.remove("transform")
    }

    /// Text on a path may name the path instead of holding it.
    fn bring_path(&mut self, node: &mut XmlNode) {
        node.attrs.remove(TEXTPATH_TRANSFORM_ATTR);
        node.attrs.remove(TEXTPATH_PATH_LENGTH_ATTR);
        node.attrs.remove(TEXTPATH_EXTRA_OFFSET_ATTR);
        if let Some(raw_p) = node.attrs.get("path") {
            if trim_svg_ws(raw_p).is_empty() || !super::parse_path_d(raw_p).is_empty() {
                return;
            }
        } else if node.attrs.contains_key("d") {
            return;
        }
        if let Some((path, _)) = self.target(node) && let Some(d) = path.attrs.get("d") {
            node.attrs.insert("path".into(), d.clone());
            if let Some(tf) = self.settle_path_transform(path) {
                node.attrs.insert(TEXTPATH_TRANSFORM_ATTR.into(), tf);
            }
            if let Some(raw_pl) = path.attrs.get("pathLength") {
                node.attrs.insert(TEXTPATH_PATH_LENGTH_ATTR.into(), raw_pl.clone());
            }
        }
    }

    /// Whether every shape under `node` says its own paint (and a text its
    /// font), so that nothing it is drawn with comes from where it stands, AND
    /// its effective container depth across live `<use>` hops stays within
    /// `MAX_GROUP_DEPTH` (64).
    fn paints_itself(&mut self, node: &'a XmlNode) -> bool { self.target_painted(node, 0).is_some() }

    fn target_painted(&mut self, node: &'a XmlNode, depth: u8) -> Option<(u8, usize, u32)> {
        let key = std::ptr::from_ref(node);
        if let Some(known) = self.painted.get(&key) { return *known; }
        // One that draws itself never gets to say.
        self.painted.insert(key, None);
        let all = self.all_painted(node, 0, depth);
        self.painted.insert(key, all);
        all
    }

    fn all_painted(&mut self, root: &'a XmlNode, init_above: u32, depth: u8) -> Option<(u8, usize, u32)> {
        if inherits_transform(root) {
            return None;
        }
        let mut stack: Vec<(&'a XmlNode, u32, usize)> = vec![(root, init_above, 0)];
        let mut max_hops: u8 = 0;
        let mut max_groups: usize = 0;
        let mut taken: u32 = 0;
        while let Some((node, above, rel_groups)) = stack.pop() {
            if node.attrs.contains_key(super::CSS_USE_VARS_ATTR) {
                return None;
            }
            let says = |p: &str| node.attrs.get(p).is_some_and(|v| {
                !takes(v)
                    && !paint_uses_current_color(v)
                    && (!matches!(p, "fill" | "stroke") || is_valid_paint_value(v))
                    && (p != "font-size" || !size_goes_by_above(v))
            });
            // One that says itself whether it is seen is opened: a live copy of a
            // hidden thing is drawn.
            if node.attrs.get("visibility").is_some_and(|v| !takes(v)) { return None; }
            let mut said = FOUR.iter().enumerate().filter(|(_, p)| says(p)).fold(above, |said, (i, _)| said | 1 << i);
            for (p, no) in [("fill", SAYS_NO_FILL), ("stroke", SAYS_NO_STROKE)] {
                if says(p) {
                    let none = node.attrs.get(p).is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none"));
                    said = if none { said | no } else { said & !no };
                }
            }
            for (i, (p, _)) in FROM_ABOVE.iter().enumerate() {
                // A text that says a line has those of what stands round it too.
                if *p != LINE && node.attrs.get(*p).is_some_and(|v| !takes_from_above(p, v)) { said |= 1 << (i + FOUR.len()); }
            }
            let tag = strip_ns(&node.tag);
            let lengths = || LENGTHS.iter().chain(CSS_TRANSFORM_PENDING_ATTRS).filter_map(|p| node.attrs.get(*p));
            let origin_takes_box = [CSS_TRANSFORM_ORIGIN_ATTR, "transform-origin"]
                .iter()
                .filter_map(|p| node.attrs.get(*p))
                .any(|v| {
                    let s = trim_svg_ws(v);
                    s.is_ascii() && matches!(s.to_ascii_lowercase().as_str(), "initial" | "unset")
                });
            if origin_takes_box
                || lengths().any(|v| v.contains('%'))
                || (tag == "svg" && !(node.attrs.contains_key("width") && node.attrs.contains_key("height")))
            {
                taken |= TAKES_BOX;
            }
            if said & 0b1000 == 0 && lengths().any(|v| goes_by_letters(v)) { taken |= TAKES_SIZE; }
            let is_container = matches!(tag, "g" | "a" | "switch" | "svg");
            let g = rel_groups + usize::from(is_container);
            if g > super::MAX_GROUP_DEPTH {
                return None;
            }
            match tag {
                "line" => {
                    if said & 0b10 == 0 { return None; }
                    taken |= leaf_takes(tag, said);
                    max_groups = max_groups.max(g);
                }
                "text" => {
                    if said & 0b1111 != 0b1111 { return None; }
                    taken |= leaf_takes(tag, said);
                    max_groups = max_groups.max(g);
                }
                t if SHAPES.contains(&t) => {
                    if said & 0b11 != 0b11 { return None; }
                    taken |= leaf_takes(tag, said);
                    max_groups = max_groups.max(g);
                }
                // A live copy takes nothing from where it stands, so it is one only
                // where that is all the same.
                "use" => match self.target(node) {
                    None => { max_groups = max_groups.max(g); }
                    Some((t, _)) if t.attrs.contains_key(super::UNDRAWN_ATTR) => { max_groups = max_groups.max(g); }
                    Some((t, held)) if held && depth < LIVE => {
                        let (sub_hops, sub_g, takes) = self.target_painted(t, depth + 1)?;
                        let (here, there) = (self.stands_in(Some(node)), self.stands_in(self.parent(t)));
                        if use_sizes(node, t) || parts(takes, &here, &there) { return None; }
                        taken |= takes & !(said | if said & 0b1000 != 0 { TAKES_SIZE } else { 0 });
                        let total_hops = sub_hops + 1;
                        let total_g = g + sub_g;
                        if total_hops > LIVE || total_g > super::MAX_GROUP_DEPTH {
                            return None;
                        }
                        max_hops = max_hops.max(total_hops);
                        max_groups = max_groups.max(total_g);
                    }
                    _ => return None,
                },
                _ => {
                    max_groups = max_groups.max(g);
                    for c in node.children.iter().rev() {
                        stack.push((c, said, g));
                    }
                }
            }
        }
        Some((max_hops, max_groups, taken))
    }

    /// A copy with no ids: the target keeps its own. `None` past the room.
    fn copy(&mut self, root: &XmlNode) -> Option<XmlNode> {
        struct CFrame<'b> {
            tag: String,
            attrs: HashMap<String, String>,
            text: String,
            remaining: std::slice::Iter<'b, XmlNode>,
            children: Vec<XmlNode>,
        }
        self.room = self.room.checked_sub(1)?;
        let mut root_attrs = root.attrs.clone();
        root_attrs.remove("id");
        root_attrs.remove(super::CSS_USE_ENV_ATTR);
        let mut stack = vec![CFrame {
            tag: root.tag.clone(),
            attrs: root_attrs,
            text: root.text.clone(),
            remaining: root.children.iter(),
            children: Vec::with_capacity(root.children.len()),
        }];
        while let Some(top) = stack.last_mut() {
            if let Some(c) = top.remaining.next() {
                self.room = self.room.checked_sub(1)?;
                let mut attrs = c.attrs.clone();
                attrs.remove("id");
                attrs.remove(super::CSS_USE_ENV_ATTR);
                stack.push(CFrame {
                    tag: c.tag.clone(),
                    attrs,
                    text: c.text.clone(),
                    remaining: c.children.iter(),
                    children: Vec::with_capacity(c.children.len()),
                });
            } else {
                let done = stack.pop().unwrap();
                let built = XmlNode { tag: done.tag, attrs: done.attrs, children: done.children, text: done.text };
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(built);
                } else {
                    return Some(built);
                }
            }
        }
        None
    }
}

/// A use's `x` and `y` are one more step of its transform, the innermost.
fn move_to_place(node: &mut XmlNode, here: &Above) {
    move_to_place_in(node, here.wide, here.tall, here.font, here.root_font, here.root_vw, here.root_vh);
}

fn move_to_place_in(
    node: &mut XmlNode,
    wide: f64,
    tall: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
) {
    let mut place = |p: &str, whole: f64| {
        node.attrs
            .remove(p)
            .and_then(|v| length_vp(&v, whole, font, root_font, root_vw, root_vh, false))
            .unwrap_or(0.0)
    };
    let (x, y) = (place("x", wide), place("y", tall));
    if (x, y) != (0.0, 0.0) {
        let outer = node.attrs.get("transform").map(|t| format!("{t} ")).unwrap_or_default();
        node.attrs.insert("transform".into(), format!("{outer}translate({x},{y})"));
    }
}

/// An element that draws nothing and is not read.
fn nothing() -> XmlNode {
    XmlNode { tag: "nothing".into(), attrs: HashMap::new(), children: Vec::new(), text: String::new() }
}

/// A value that is no more than the one above it.
fn takes(v: &str) -> bool { matches!(trim_svg_ws(v), "inherit" | "unset" | "revert") }

/// Whether an inherited attribute says nothing of its own: a word that hands down,
/// the colour above by its name, or a value outside the grammar.
fn takes_from_above(prop: &str, raw: &str) -> bool {
    let s = trim_svg_ws(raw);
    let low = s.to_ascii_lowercase();
    low != "initial"
        && (takes(&low)
            || (prop == "color" && low == "currentcolor")
            || super::normalize_css_presentation_value(prop, s, false, false).is_none())
}

/// Whether `node` declares `inherit` on any CSS transform property.
fn inherits_transform(node: &XmlNode) -> bool {
    CSS_TRANSFORM_PENDING_ATTRS.iter().any(|k| {
        node.attrs.get(*k).is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("inherit"))
    })
}

/// Non-inherited presentation attributes that do not apply to a `<g>` wrapper
/// and must not copy onto its sole child on fold unless the child explicitly
/// asks for `inherit`.
const NON_INHERITED_FOLD_DROP: &[&str] = &[
    "alignment-baseline",
    "baseline-shift",
    "overflow",
    "unicode-bidi",
    "vector-effect",
    "clip",
    "stop-color",
    "stop-opacity",
    "flood-color",
    "flood-opacity",
    "lighting-color",
];

/// Extra inherited and wrapper attributes (beyond `PAINT`, `FONT`, and
/// `SPLIT_GROUPS_OWN`) that an opened `<use>` wrapper may pass onto its sole
/// child on fold (item 195 / orders 378, 390). `mask-mode` moves only
/// alongside `mask` or `jas:mask`; everything else (shape geometry, text
/// placement/length, `viewBox`, `overflow`, `preserveAspectRatio`,
/// `white-space`, etc.) stays behind.
const USE_FOLD_KEEP_EXTRA: &[&str] = &[
    "color",
    "visibility",
    "clip-rule",
    "xml:space",
    "xml:lang",
    "lang",
    "jas:mask",
    "urn:jas:1:mask",
    "jas:visibility",
    "jas:isolated-blending",
    "urn:jas:1:isolated-blending",
    "jas:knockout-group",
    "inkscape:groupmode",
    "jas:layer-color",
    OPENED,
];

fn is_use_fold_keep(attr: &str) -> bool {
    PAINT.contains(&attr)
        || FONT.contains(&attr)
        || SPLIT_GROUPS_OWN.contains(&attr)
        || USE_FOLD_KEEP_EXTRA.contains(&attr)
}

fn has_fold_mask(attrs: &HashMap<String, String>) -> bool {
    attrs.contains_key("mask")
        || attrs.contains_key("jas:mask")
        || attrs.contains_key("urn:jas:1:mask")
}

fn has_fold_iso(attrs: &HashMap<String, String>) -> bool {
    attrs.contains_key("isolation")
        || attrs.contains_key("jas:isolated-blending")
        || attrs.contains_key("urn:jas:1:isolated-blending")
}

/// A group round one element is that element, wearing what the group wore: a
/// letter of a chart is a shape, not a shape in two groups. Says whether it was.
/// `here` is what the group has taken.
fn fold_into_only_child(node: &mut XmlNode, here: &Above) -> bool {
    if strip_ns(&node.tag) != "g" || node.children.len() != 1 { return false; }
    let only = &node.children[0];
    // A clip and a mask are in the group's own place. A shape that is turned or moved
    // in it would take them along (row 641); an inner drawing has a place of its own.
    let has_a_place = only.attrs.contains_key("transform") || strip_ns(&only.tag) == "svg"
        || (strip_ns(&only.tag) == "use" || only.attrs.contains_key(OPENED)) && ["x", "y"].iter().any(|p| only.attrs.contains_key(*p));
    let node_has_mask = has_fold_mask(&node.attrs);
    let node_has_iso = has_fold_iso(&node.attrs);
    let node_has_ko = node.attrs.contains_key("jas:knockout-group");
    let node_has_gm = node.attrs.contains_key("inkscape:groupmode");
    let node_has_lc = node.attrs.contains_key("jas:layer-color");
    // Two opacities multiply, two blend modes are two steps, a faded group shuts
    // what blends in it off from the page, and a live shape's attributes are its
    // own.
    if !is_read(only) || only.attrs.contains_key("data-jas-live")
        || CSS_TRANSFORM_PENDING_ATTRS
            .iter()
            .any(|k| node.attrs.contains_key(*k) || only.attrs.contains_key(*k))
        // A child that inherits takes the group's own transform; one further down, its
        // parent's, which a fold leaves alone.
        || (node.attrs.contains_key("transform") && only.children.iter().any(inherits_transform))
        || ((node.attrs.contains_key("opacity")
            || node_has_iso
            || node.attrs.contains_key("clip-path")
            || node_has_mask)
            && only.attrs.contains_key("mix-blend-mode"))
        || ((node_has_iso || node_has_ko || node_has_gm || node_has_lc)
            && !matches!(strip_ns(&only.tag), "g" | "svg" | "a" | "switch"))
        || ["opacity", "mix-blend-mode", "display", "clip-path"]
            .iter()
            .any(|p| node.attrs.contains_key(*p) && only.attrs.contains_key(*p))
        || (node_has_mask && has_fold_mask(&only.attrs))
        || (node_has_iso && has_fold_iso(&only.attrs))
        || (node_has_ko && only.attrs.contains_key("jas:knockout-group"))
        || (node_has_gm && only.attrs.contains_key("inkscape:groupmode"))
        || (node_has_lc && only.attrs.contains_key("jas:layer-color"))
        || (node.attrs.contains_key("color")
            && only.attrs.get("color").is_some_and(|v| {
                let t = trim_svg_ws(v);
                !t.eq_ignore_ascii_case("currentcolor") && super::color4::color_uses_current_color(t)
            }))
        || has_a_place && (node.attrs.contains_key("clip-path") || node_has_mask)
    { return false; }
    let mut only = node.children.remove(0);
    // What it takes from above, and a size in the size above, are the group's.
    only.attrs.retain(|p, v| {
        !PAINT.iter().chain(FONT).chain(&["color", "visibility", "clip-rule"]).any(|q| q == p) || !takes_from_above(p, v)
    });
    for &p in NON_INHERITED_FOLD_DROP {
        if let Some(parent_v) = node.attrs.remove(p) {
            if only.attrs.get(p).is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("inherit")) {
                only.attrs.insert(p.into(), parent_v);
            }
        }
    }
    if let (Some(a), Some(b)) = (node.attrs.get(LINE), only.attrs.get(LINE)) {
        let both = add_lines(Some(&lines_said(Some(a))), lines_said(Some(b)));
        only.attrs.insert(LINE.into(), both);
    }
    plain_size(&mut only, here.font, here.root_font, here.root_vw, here.root_vh);
    let moved = match (node.attrs.remove("transform"), only.attrs.remove("transform")) {
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.or(b),
    };
    only.attrs.extend(moved.map(|m| ("transform".to_string(), m)));
    if node_has_mask {
        only.attrs.remove("mask-mode");
        if let Some(mm) = node.attrs.remove("mask-mode") {
            only.attrs.insert("mask-mode".into(), mm);
        }
    }
    for (p, v) in node.attrs.drain() {
        if is_use_fold_keep(&p) {
            only.attrs.entry(p).or_insert(v);
        }
    }
    *node = only;
    true
}

// ---------------------------------------------------------------------------
// The walk
// ---------------------------------------------------------------------------

/// Parent element's un-origined transform value handed down for CSS `transform: inherit`.
#[derive(Clone)]
enum InheritedTransform {
    Matrix(Transform),
    Css { val: String, font: f64 },
}

/// Parent element's computed `transform-origin` handed down for `transform-origin: inherit`.
#[derive(Clone)]
enum InheritedOrigin {
    Zero,
    Initial,
    Css { val: String, font: f64, allow_unitless: bool },
}

/// Parent element's computed transform properties handed down for `inherit` (row 806).
#[derive(Clone)]
struct ParentTransform {
    transform: Option<InheritedTransform>,
    origin: InheritedOrigin,
    tbox: TransformBox,
    translate: Option<(String, f64)>,
    rotate: Option<String>,
    scale: Option<String>,
}

impl Default for ParentTransform {
    fn default() -> Self {
        Self {
            transform: None,
            origin: InheritedOrigin::Initial,
            tbox: TransformBox::ViewBox,
            translate: None,
            rotate: None,
            scale: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum LetterSpacing {
    Normal,
    Px(f64),
    Pct(f64),
}

fn ls_to_em(ls: LetterSpacing, font: f64) -> String {
    if font <= 0.0 {
        return String::new();
    }
    match ls {
        LetterSpacing::Normal => String::new(),
        LetterSpacing::Px(px) => format!("{}em", fmt(px / font)),
        LetterSpacing::Pct(pct) => format!("{}em", fmt(pct / 100.0)),
    }
}

/// What a node takes from the ones above it.
#[derive(Clone)]
struct Above {
    named: HashMap<&'static str, String>,
    /// The nearest drawing's own size, which a percentage is a part of.
    wide: f64,
    tall: f64,
    font: f64,
    /// Document root `<svg>`'s settled font-size (what `rem` refers to).
    root_font: f64,
    /// Document root `<svg>`'s CSS viewport (what `vw`/`vh`/`vmin`/`vmax` refer to).
    root_vw: f64,
    root_vh: f64,
    /// `xml:space="preserve"`, or a style that says the same.
    keep_spaces: bool,
    /// `white-space: pre-wrap` or `break-spaces`: drop pure-whitespace text runs.
    drop_ws_only: bool,
    /// Inside a `<text>` subtree (so `<a>` takes CSS `white-space`).
    in_text: bool,
    /// `visibility: hidden`, which something inside may take back.
    hidden: bool,
    /// `opacity <= 0` on a text-part ancestor (never lifted by descendant `visibility: visible`).
    op_zero: bool,
    /// Points in a user unit.
    unit: f64,
    /// Parent element's computed transform properties (for CSS `inherit`).
    parent_tf: ParentTransform,
    /// Computed CSS `letter-spacing` handed down by ancestors (px for lengths, % for percentages).
    ls: LetterSpacing,
    /// Inside a `<clipPath>` subtree (geometry only; never split paint-order).
    in_clip: bool,
    /// Inherited CSS `clip-rule` (`true` for `evenodd`, `false` for `nonzero`).
    clip_rule_evenodd: bool,
    /// Computed `overflow` clipping state for CSS `overflow: inherit`.
    overflow_clips: bool,
    /// Computed `isolation` state for CSS `isolation: inherit`.
    isolated: bool,
    /// Computed non-inherited `alignment-baseline` on this element (`None` for `auto`/`baseline`).
    ab: Option<String>,
}

/// Settle a whole file, its style sheet already applied.
pub(super) fn settle(root: &mut XmlNode, unit: f64, use_css_ctx: Option<&super::CssUseContext>) {
    let (init_vw, init_vh) = root_viewport_size(&root.attrs, 16.0);
    let root_font = plain_size(root, 16.0, 16.0, init_vw, init_vh).unwrap_or(16.0);
    let (root_vw, root_vh) = root_viewport_size(&root.attrs, root_font);
    let (wide, tall) = match view_box(root) {
        Some([_, _, w, h]) => (w, h),
        None => {
            let side = |p, or| {
                root.attrs
                    .get(p)
                    .and_then(|v| length_vp(v, or, root_font, root_font, root_vw, root_vh, false))
                    .unwrap_or(or)
            };
            (side("width", 300.0), side("height", 150.0))
        }
    };
    let root_above = Above {
        named: HashMap::new(),
        wide,
        tall,
        font: root_font,
        root_font,
        root_vw,
        root_vh,
        keep_spaces: false,
        drop_ws_only: false,
        in_text: false,
        hidden: false,
        op_zero: false,
        unit,
        parent_tf: ParentTransform::default(),
        ls: LetterSpacing::Normal,
        in_clip: false,
        clip_rule_evenodd: false,
        overflow_clips: false,
        isolated: false,
        ab: None,
    };
    hoist_legacy_transformed_ids(root);
    open_uses_in(root, &root_above);
    if let Some(ctx) = use_css_ctx {
        super::reapply_css_vars_in_opened_uses(root, ctx);
    }
    box_opened_symbols(root);
    root.children.retain(|c| c.tag != super::UNDRAWN_TAG);
    if use_css_ctx.is_some_and(|c| c.has_ctx_rules) {
        super::flatten_deep_groups(root);
    }
    settle_gradient_hrefs(root);
    settle_node(root, &root_above, true, 0);
}

pub(super) fn view_box(node: &XmlNode) -> Option<[f64; 4]> {
    view_box_attrs(&node.attrs)
}

pub(super) fn view_box_attrs(attrs: &HashMap<String, String>) -> Option<[f64; 4]> {
    super::parse_view_box(attrs.get("viewBox")?)
}

pub(super) fn split_css_number_and_unit(raw: &str) -> Option<(f64, &str)> {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return None; }
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int_start = i;
    while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
    let mut has_digits = i > int_start;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
        has_digits |= i > frac_start;
    }
    if !has_digits { return None; }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) { j += 1; }
        let exp_start = j;
        while b.get(j).is_some_and(u8::is_ascii_digit) { j += 1; }
        if j > exp_start { i = j; }
    }
    let v = parse_svg_number_strict(&s[..i])?;
    let unit = &s[i..];
    if !unit.is_ascii() { return None; }
    Some((v, unit))
}

#[allow(clippy::too_many_arguments)]
fn parse_css_length_or_pct(
    raw: &str,
    whole: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
    allow_unitless: bool,
) -> Option<f64> {
    if is_css_calc(raw) {
        return eval_css_calc(raw, CalcMode::Length, whole, font, root_font, root_vw, root_vh, allow_unitless, true, false);
    }
    let (v, unit) = split_css_number_and_unit(raw)?;
    if unit.is_empty() {
        return (allow_unitless || v == 0.0).then_some(v);
    }
    if unit == "%" {
        let out = v * whole / 100.0;
        return out.is_finite().then_some(out);
    }
    let out = match unit.to_ascii_lowercase().as_str() {
        "px" => v,
        "in" => v * 96.0,
        "cm" => v * (96.0 / 2.54),
        "mm" => v * (96.0 / 25.4),
        "q" => v * (96.0 / 101.6),
        "pt" => v * (96.0 / 72.0),
        "pc" => v * 16.0,
        "em" | "ic" => v * font,
        "rem" | "ric" => v * root_font,
        "ex" | "ch" => v * (font * 0.5),
        "rex" | "rch" => v * (root_font * 0.5),
        "cap" => v * (font * 0.7),
        "rcap" => v * (root_font * 0.7),
        "lh" => v * (font * 1.2),
        "rlh" => v * (root_font * 1.2),
        "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" | "cqw" | "cqi" => v * root_vw / 100.0,
        "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" | "cqh" | "cqb" => v * root_vh / 100.0,
        "vmin" | "svmin" | "lvmin" | "dvmin" | "cqmin" => {
            if !(root_vw.is_finite() && root_vh.is_finite()) { return None; }
            v * root_vw.min(root_vh) / 100.0
        }
        "vmax" | "svmax" | "lvmax" | "dvmax" | "cqmax" => {
            if !(root_vw.is_finite() && root_vh.is_finite()) { return None; }
            v * root_vw.max(root_vh) / 100.0
        }
        _ => return None,
    };
    out.is_finite().then_some(out)
}

fn parse_css_length_only(
    raw: &str,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
    allow_unitless: bool,
) -> Option<f64> {
    if is_css_calc(raw) {
        return eval_css_calc(raw, CalcMode::Length, 0.0, font, root_font, root_vw, root_vh, allow_unitless, false, false);
    }
    let (_, unit) = split_css_number_and_unit(raw)?;
    if unit == "%" { return None; }
    parse_css_length_or_pct(raw, 0.0, font, root_font, root_vw, root_vh, allow_unitless)
}

pub(super) fn parse_css_angle_deg(raw: &str) -> Option<f64> {
    if is_css_calc(raw) {
        return eval_css_calc(raw, CalcMode::Angle, 0.0, 16.0, 16.0, 300.0, 150.0, false, false, false);
    }
    let (v, unit) = split_css_number_and_unit(raw)?;
    if unit.is_empty() {
        return (v == 0.0).then_some(0.0);
    }
    let out = match unit.to_ascii_lowercase().as_str() {
        "deg" => v,
        "grad" => v * 0.9,
        "rad" => v.to_degrees(),
        "turn" => v * 360.0,
        _ => return None,
    };
    out.is_finite().then_some(out)
}

pub(super) fn parse_css_scale_arg(raw: &str) -> Option<f64> {
    if is_css_calc(raw) {
        return eval_css_calc(raw, CalcMode::Number, 0.0, 16.0, 16.0, 300.0, 150.0, false, false, true);
    }
    let (v, unit) = split_css_number_and_unit(raw)?;
    if unit.is_empty() {
        return Some(v);
    }
    if unit == "%" {
        let out = v / 100.0;
        return out.is_finite().then_some(out);
    }
    None
}

fn parse_css_number_arg(raw: &str) -> Option<f64> {
    if is_css_calc(raw) {
        return eval_css_calc(raw, CalcMode::Number, 0.0, 16.0, 16.0, 300.0, 150.0, false, false, false);
    }
    parse_svg_number_strict(raw)
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(trim_svg_ws(&s[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(trim_svg_ws(&s[start..]));
    parts
}

fn split_top_level_ws(s: &str) -> Option<Vec<&str>> {
    let mut tokens = Vec::new();
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        while i < n && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c') {
            i += 1;
        }
        if i >= n {
            break;
        }
        let start = i;
        let mut depth = 0usize;
        while i < n && (depth > 0 || !matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')) {
            if b[i] == b'(' {
                depth += 1;
            } else if b[i] == b')' {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            i += 1;
        }
        tokens.push(&s[start..i]);
    }
    Some(tokens)
}

fn m4_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut out = [0.0f64; 16];
    for col in 0..4 {
        let c4 = col * 4;
        let (b0, b1, b2, b3) = (b[c4], b[c4 + 1], b[c4 + 2], b[c4 + 3]);
        for row in 0..4 {
            out[c4 + row] = a[row] * b0 + a[4 + row] * b1 + a[8 + row] * b2 + a[12 + row] * b3;
        }
    }
    out
}

fn m4_rotate3d(rx_v: f64, ry_v: f64, rz_v: f64, deg: f64) -> [f64; 16] {
    let scale = rx_v.abs().max(ry_v.abs()).max(rz_v.abs());
    if scale == 0.0 || !scale.is_finite() {
        return [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    }
    let (nx, ny, nz) = (rx_v / scale, ry_v / scale, rz_v / scale);
    let norm = (nx * nx + ny * ny + nz * nz).sqrt();
    let (ux, uy, uz) = (nx / norm, ny / norm, nz / norm);
    let (s_v, c_v) = deg.to_radians().sin_cos();
    let t = 1.0 - c_v;
    [
        t * ux * ux + c_v,
        t * ux * uy + uz * s_v,
        t * ux * uz - uy * s_v,
        0.0,
        t * ux * uy - uz * s_v,
        t * uy * uy + c_v,
        t * uy * uz + ux * s_v,
        0.0,
        t * ux * uz + uy * s_v,
        t * uy * uz - ux * s_v,
        t * uz * uz + c_v,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

/// Parse a CSS `transform` value in user units, composing a single 4x4 matrix
/// and flattening to 2D once at the end (CSS Transforms 2).
/// `None` = invalid syntax; `Some(None)` = `none`/`initial`/`unset`/`revert`/`inherit`;
/// `Some(Some(t))` = valid composed transform.
fn parse_css_transform_list(
    val: &str,
    ref_w: f64,
    ref_h: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
) -> Option<Option<Transform>> {
    let mut rest = trim_svg_ws(val);
    if rest.is_empty() { return None; }
    if rest.is_ascii()
        && matches!(
            rest.to_ascii_lowercase().as_str(),
            "none" | "initial" | "unset" | "revert" | "inherit"
        )
    {
        return Some(None);
    }
    let mut acc: Option<[f64; 16]> = None;
    while !rest.is_empty() {
        let open = rest.find('(')?;
        if open == 0 { return None; }
        let name_raw = &rest[..open];
        if !name_raw.is_ascii()
            || !name_raw.as_bytes()[0].is_ascii_alphabetic()
            || !name_raw.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return None;
        }
        let mut depth = 1usize;
        let mut close_opt = None;
        for (rel, ch) in rest[open + 1..].char_indices() {
            if ch == '(' {
                depth += 1;
            } else if ch == ')' {
                depth -= 1;
                if depth == 0 {
                    close_opt = Some(open + 1 + rel);
                    break;
                }
            }
        }
        let owned_inner: String;
        let (inner, next_rest) = match close_opt {
            Some(close) => (&rest[open + 1..close], trim_svg_ws(&rest[close + 1..])),
            None => {
                // CSS Syntax 3 §5.4.8: EOF closes unclosed functions at the end.
                owned_inner = format!("{}{}", &rest[open + 1..], ")".repeat(depth.saturating_sub(1)));
                (owned_inner.as_str(), "")
            }
        };
        let parts = split_top_level_commas(inner);
        if parts.is_empty() || parts.iter().any(|p| p.is_empty()) {
            return None;
        }
        let name = name_raw.to_ascii_lowercase();
        let m: [f64; 16] = match (name.as_str(), parts.as_slice()) {
            ("matrix", [a, b, c, d, e, f]) => [
                parse_css_number_arg(a)?, parse_css_number_arg(b)?, 0.0, 0.0,
                parse_css_number_arg(c)?, parse_css_number_arg(d)?, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                parse_css_number_arg(e)?, parse_css_number_arg(f)?, 0.0, 1.0,
            ],
            ("matrix3d", elems) if elems.len() == 16 => {
                let mut nums = [0.0f64; 16];
                for (dst, s) in nums.iter_mut().zip(elems.iter()) {
                    *dst = parse_css_number_arg(s)?;
                }
                nums
            }
            ("translate", [p0]) => {
                let tx = parse_css_length_or_pct(p0, ref_w, font, root_font, root_vw, root_vh, false)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, 0.0, 0.0, 1.0]
            }
            ("translate", [p0, p1]) => {
                let tx = parse_css_length_or_pct(p0, ref_w, font, root_font, root_vw, root_vh, false)?;
                let ty = parse_css_length_or_pct(p1, ref_h, font, root_font, root_vw, root_vh, false)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, 0.0, 1.0]
            }
            ("translate3d", [p0, p1, p2]) => {
                let tx = parse_css_length_or_pct(p0, ref_w, font, root_font, root_vw, root_vh, false)?;
                let ty = parse_css_length_or_pct(p1, ref_h, font, root_font, root_vw, root_vh, false)?;
                let tz = parse_css_length_only(p2, font, root_font, root_vw, root_vh, false)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0]
            }
            ("translatex", [p0]) => {
                let tx = parse_css_length_or_pct(p0, ref_w, font, root_font, root_vw, root_vh, false)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, 0.0, 0.0, 1.0]
            }
            ("translatey", [p0]) => {
                let ty = parse_css_length_or_pct(p0, ref_h, font, root_font, root_vw, root_vh, false)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, ty, 0.0, 1.0]
            }
            ("translatez", [p0]) => {
                let tz = parse_css_length_only(p0, font, root_font, root_vw, root_vh, false)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, tz, 1.0]
            }
            ("scale", [p0]) => {
                let s = parse_css_scale_arg(p0)?;
                [s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("scale", [p0, p1]) => {
                let sx = parse_css_scale_arg(p0)?;
                let sy = parse_css_scale_arg(p1)?;
                [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("scale3d", [p0, p1, p2]) => {
                let sx = parse_css_scale_arg(p0)?;
                let sy = parse_css_scale_arg(p1)?;
                let sz = parse_css_scale_arg(p2)?;
                [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("scalex", [p0]) => {
                let sx = parse_css_scale_arg(p0)?;
                [sx, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("scaley", [p0]) => {
                let sy = parse_css_scale_arg(p0)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("scalez", [p0]) => {
                let sz = parse_css_scale_arg(p0)?;
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("rotate" | "rotatez", [p0]) => {
                let (s_v, c_v) = parse_css_angle_deg(p0)?.to_radians().sin_cos();
                [c_v, s_v, 0.0, 0.0, -s_v, c_v, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("rotatex", [p0]) => m4_rotate3d(1.0, 0.0, 0.0, parse_css_angle_deg(p0)?),
            ("rotatey", [p0]) => m4_rotate3d(0.0, 1.0, 0.0, parse_css_angle_deg(p0)?),
            ("rotate3d", [p0, p1, p2, p3]) => m4_rotate3d(
                parse_css_number_arg(p0)?,
                parse_css_number_arg(p1)?,
                parse_css_number_arg(p2)?,
                parse_css_angle_deg(p3)?,
            ),
            ("skew", [p0]) => {
                let kx = parse_css_angle_deg(p0)?.to_radians().tan();
                if !kx.is_finite() { return None; }
                [1.0, 0.0, 0.0, 0.0, kx, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("skew", [p0, p1]) => {
                let kx = parse_css_angle_deg(p0)?.to_radians().tan();
                let ky = parse_css_angle_deg(p1)?.to_radians().tan();
                if !(kx.is_finite() && ky.is_finite()) { return None; }
                [1.0, ky, 0.0, 0.0, kx, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("skewx", [p0]) => {
                let kx = parse_css_angle_deg(p0)?.to_radians().tan();
                if !kx.is_finite() { return None; }
                [1.0, 0.0, 0.0, 0.0, kx, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            ("skewy", [p0]) => {
                let ky = parse_css_angle_deg(p0)?.to_radians().tan();
                if !ky.is_finite() { return None; }
                [1.0, ky, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
            _ => return None,
        };
        if !m.iter().all(|x| x.is_finite()) {
            return None;
        }
        let next_acc = match acc {
            None => m,
            Some(a) => m4_mul(&a, &m),
        };
        if !next_acc.iter().all(|x| x.is_finite()) {
            return None;
        }
        acc = Some(next_acc);
        rest = next_rest;
    }
    Some(acc.map(|m| Transform { a: m[0], b: m[1], c: m[4], d: m[5], e: m[12], f: m[13] }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransformBox {
    ViewBox,
    FillBox,
    StrokeBox,
}

fn parse_css_transform_box(val: &str) -> Option<TransformBox> {
    let s = trim_svg_ws(val);
    if !s.is_ascii() { return None; }
    match s.to_ascii_lowercase().as_str() {
        "view-box" | "initial" | "unset" | "revert" => Some(TransformBox::ViewBox),
        "fill-box" | "content-box" => Some(TransformBox::FillBox),
        "stroke-box" | "border-box" => Some(TransformBox::StrokeBox),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_css_transform_origin(
    val: &str,
    ref_x: f64,
    ref_y: f64,
    ref_w: f64,
    ref_h: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
    allow_unitless: bool,
) -> Option<(f64, f64)> {
    let s = trim_svg_ws(val);
    if s.is_empty() { return None; }
    let tokens = split_top_level_ws(s)?;
    if tokens.is_empty() || tokens.len() > 3 { return None; }
    if tokens.len() == 1 && tokens[0].is_ascii() {
        match tokens[0].to_ascii_lowercase().as_str() {
            "initial" | "unset" => return Some((ref_x + 0.5 * ref_w, ref_y + 0.5 * ref_h)),
            "revert" => return Some((ref_x, ref_y)),
            _ => {}
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind { H, V, C, L }
    let kind_of = |tok: &str| -> Kind {
        if !tok.is_ascii() { return Kind::L; }
        match tok.to_ascii_lowercase().as_str() {
            "left" | "right" => Kind::H,
            "top" | "bottom" => Kind::V,
            "center" => Kind::C,
            _ => Kind::L,
        }
    };
    let eval_x = |tok: &str| -> Option<f64> {
        if tok.is_ascii() {
            match tok.to_ascii_lowercase().as_str() {
                "left" => return Some(0.0),
                "center" => return Some(0.5 * ref_w),
                "right" => return Some(ref_w),
                _ => {}
            }
        }
        parse_css_length_or_pct(tok, ref_w, font, root_font, root_vw, root_vh, allow_unitless)
    };
    let eval_y = |tok: &str| -> Option<f64> {
        if tok.is_ascii() {
            match tok.to_ascii_lowercase().as_str() {
                "top" => return Some(0.0),
                "center" => return Some(0.5 * ref_h),
                "bottom" => return Some(ref_h),
                _ => {}
            }
        }
        parse_css_length_or_pct(tok, ref_h, font, root_font, root_vw, root_vh, allow_unitless)
    };

    if tokens.len() == 1 {
        if kind_of(tokens[0]) == Kind::V {
            return Some((ref_x + 0.5 * ref_w, ref_y + eval_y(tokens[0])?));
        }
        return Some((ref_x + eval_x(tokens[0])?, ref_y + 0.5 * ref_h));
    }
    if tokens.len() == 3 {
        if allow_unitless && is_css_calc(tokens[2]) {
            return None;
        }
        parse_css_length_only(tokens[2], font, root_font, root_vw, root_vh, allow_unitless)?;
    }
    let (k0, k1) = (kind_of(tokens[0]), kind_of(tokens[1]));
    let (dx, dy) = if matches!(k0, Kind::H | Kind::C | Kind::L) && matches!(k1, Kind::V | Kind::C | Kind::L) {
        (eval_x(tokens[0])?, eval_y(tokens[1])?)
    } else if (k0 == Kind::V && matches!(k1, Kind::H | Kind::C)) || (k0 == Kind::C && k1 == Kind::H) {
        (eval_x(tokens[1])?, eval_y(tokens[0])?)
    } else {
        return None;
    };
    Some((ref_x + dx, ref_y + dy))
}

pub(super) fn is_valid_css_transform(val: &str) -> bool {
    parse_css_transform_list(val, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0).is_some()
}

pub(super) fn is_valid_css_transform_origin(val: &str) -> bool {
    parse_css_transform_origin(val, 0.0, 0.0, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0, false).is_some()
}

pub(super) fn is_valid_css_transform_box(val: &str) -> bool {
    parse_css_transform_box(val).is_some()
}

fn parse_css_translate_prop(
    val: &str,
    ref_w: f64,
    ref_h: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
) -> Option<Option<[f64; 16]>> {
    let s = trim_svg_ws(val);
    if s.is_empty() { return None; }
    if s.is_ascii() && matches!(s.to_ascii_lowercase().as_str(), "none" | "initial" | "unset" | "revert" | "inherit") {
        return Some(None);
    }
    let toks = split_top_level_ws(s)?;
    if toks.is_empty() || toks.len() > 3 { return None; }
    let tx = parse_css_length_or_pct(toks[0], ref_w, font, root_font, root_vw, root_vh, false)?;
    let ty = if toks.len() >= 2 {
        parse_css_length_or_pct(toks[1], ref_h, font, root_font, root_vw, root_vh, false)?
    } else {
        0.0
    };
    let tz = if toks.len() == 3 {
        parse_css_length_only(toks[2], font, root_font, root_vw, root_vh, false)?
    } else {
        0.0
    };
    if !(tx.is_finite() && ty.is_finite() && tz.is_finite()) { return None; }
    Some(Some([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0]))
}

/// The angle of the `rotate` property, which takes no bare 0, unlike `rotate()`.
fn parse_css_turn(raw: &str) -> Option<f64> {
    if parse_svg_number_strict(raw).is_some() { None } else { parse_css_angle_deg(raw) }
}

fn parse_css_rotate_prop(val: &str) -> Option<Option<[f64; 16]>> {
    let s = trim_svg_ws(val);
    if s.is_empty() { return None; }
    if s.is_ascii() && matches!(s.to_ascii_lowercase().as_str(), "none" | "initial" | "unset" | "revert" | "inherit") {
        return Some(None);
    }
    let toks = split_top_level_ws(s)?;
    match toks.len() {
        1 => {
            let deg = parse_css_turn(toks[0])?;
            Some(Some(m4_rotate3d(0.0, 0.0, 1.0, deg)))
        }
        2 => {
            let axis = |t: &str| -> Option<(f64, f64, f64)> {
                if !t.is_ascii() { return None; }
                match t.to_ascii_lowercase().as_str() {
                    "x" => Some((1.0, 0.0, 0.0)),
                    "y" => Some((0.0, 1.0, 0.0)),
                    "z" => Some((0.0, 0.0, 1.0)),
                    _ => None,
                }
            };
            if let Some((ax, ay, az)) = axis(toks[0]) {
                let deg = parse_css_turn(toks[1])?;
                return Some(Some(m4_rotate3d(ax, ay, az, deg)));
            }
            if let Some((ax, ay, az)) = axis(toks[1]) {
                let deg = parse_css_turn(toks[0])?;
                return Some(Some(m4_rotate3d(ax, ay, az, deg)));
            }
            None
        }
        4 => {
            if let Some(deg) = parse_css_turn(toks[3]) {
                if let (Some(rx), Some(ry), Some(rz)) = (
                    parse_css_number_arg(toks[0]),
                    parse_css_number_arg(toks[1]),
                    parse_css_number_arg(toks[2]),
                ) {
                    return Some(Some(m4_rotate3d(rx, ry, rz, deg)));
                }
            }
            if let Some(deg) = parse_css_turn(toks[0]) {
                if let (Some(rx), Some(ry), Some(rz)) = (
                    parse_css_number_arg(toks[1]),
                    parse_css_number_arg(toks[2]),
                    parse_css_number_arg(toks[3]),
                ) {
                    return Some(Some(m4_rotate3d(rx, ry, rz, deg)));
                }
            }
            None
        }
        _ => None,
    }
}

fn parse_css_scale_prop(val: &str) -> Option<Option<[f64; 16]>> {
    let s = trim_svg_ws(val);
    if s.is_empty() { return None; }
    if s.is_ascii() && matches!(s.to_ascii_lowercase().as_str(), "none" | "initial" | "unset" | "revert" | "inherit") {
        return Some(None);
    }
    let toks = split_top_level_ws(s)?;
    if toks.is_empty() || toks.len() > 3 { return None; }
    let sx = parse_css_scale_arg(toks[0])?;
    let sy = if toks.len() >= 2 { parse_css_scale_arg(toks[1])? } else { sx };
    let sz = if toks.len() == 3 { parse_css_scale_arg(toks[2])? } else { 1.0 };
    if !(sx.is_finite() && sy.is_finite() && sz.is_finite()) { return None; }
    Some(Some([sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0]))
}

pub(super) fn is_valid_css_translate(val: &str) -> bool {
    parse_css_translate_prop(val, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0).is_some()
}

pub(super) fn is_valid_css_rotate(val: &str) -> bool {
    parse_css_rotate_prop(val).is_some()
}

pub(super) fn is_valid_css_scale(val: &str) -> bool {
    parse_css_scale_prop(val).is_some()
}

fn resolve_transform_box_val(raw_box: Option<&str>, parent_tbox: TransformBox) -> TransformBox {
    let Some(raw) = raw_box else { return TransformBox::ViewBox; };
    let s = trim_svg_ws(raw);
    if s.eq_ignore_ascii_case("inherit") {
        return parent_tbox;
    }
    parse_css_transform_box(s).unwrap_or(TransformBox::ViewBox)
}

fn resolve_origin_token(
    raw: &str,
    font: f64,
    allow_unitless: bool,
    parent_origin: &InheritedOrigin,
    is_root: bool,
) -> Option<InheritedOrigin> {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return None; }
    if s.is_ascii() {
        match s.to_ascii_lowercase().as_str() {
            "initial" | "unset" => return Some(InheritedOrigin::Initial),
            "revert" => return Some(if is_root { InheritedOrigin::Initial } else { InheritedOrigin::Zero }),
            "inherit" => return Some(parent_origin.clone()),
            _ => {}
        }
    }
    parse_css_transform_origin(s, 0.0, 0.0, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0, allow_unitless)
        .map(|_| InheritedOrigin::Css { val: s.to_string(), font, allow_unitless })
}

fn resolve_node_origin(
    css_origin: Option<&str>,
    attr_origin: Option<&str>,
    font: f64,
    parent_origin: &InheritedOrigin,
    is_root: bool,
) -> InheritedOrigin {
    let default_origin = if is_root { InheritedOrigin::Initial } else { InheritedOrigin::Zero };
    if let Some(co) = css_origin {
        if let Some(got) = resolve_origin_token(co, font, false, parent_origin, is_root) {
            return got;
        }
    }
    if let Some(ao) = attr_origin {
        if let Some(got) = resolve_origin_token(ao, font, true, parent_origin, is_root) {
            return got;
        }
    }
    default_origin
}

fn resolve_translate_val(
    css_tr: Option<&str>,
    font: f64,
    parent_tr: &Option<(String, f64)>,
) -> Option<(String, f64)> {
    let s = trim_svg_ws(css_tr?);
    if s.is_ascii() {
        let low = s.to_ascii_lowercase();
        if low == "inherit" { return parent_tr.clone(); }
        if matches!(low.as_str(), "none" | "initial" | "unset" | "revert") { return None; }
    }
    is_valid_css_translate(s).then(|| (s.to_string(), font))
}

fn resolve_rotate_val(css_rot: Option<&str>, parent_rot: &Option<String>) -> Option<String> {
    let s = trim_svg_ws(css_rot?);
    if s.is_ascii() {
        let low = s.to_ascii_lowercase();
        if low == "inherit" { return parent_rot.clone(); }
        if matches!(low.as_str(), "none" | "initial" | "unset" | "revert") { return None; }
    }
    is_valid_css_rotate(s).then(|| s.to_string())
}

fn resolve_scale_val(css_sc: Option<&str>, parent_sc: &Option<String>) -> Option<String> {
    let s = trim_svg_ws(css_sc?);
    if s.is_ascii() {
        let low = s.to_ascii_lowercase();
        if low == "inherit" { return parent_sc.clone(); }
        if matches!(low.as_str(), "none" | "initial" | "unset" | "revert") { return None; }
    }
    is_valid_css_scale(s).then(|| s.to_string())
}

fn node_needs_bbox_transform(node: &XmlNode, parent_tf: &ParentTransform) -> bool {
    matches!(
        resolve_transform_box_val(node.attrs.get(CSS_TRANSFORM_BOX_ATTR).map(String::as_str), parent_tf.tbox),
        TransformBox::FillBox | TransformBox::StrokeBox
    )
}

#[derive(Clone, Copy)]
enum StrokeSeg {
    Line((f64, f64), (f64, f64)),
    Cubic((f64, f64), (f64, f64), (f64, f64), (f64, f64)),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StrokeCap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StrokeJoin {
    Miter,
    Round,
    Bevel,
}

fn stroke_unit_vec(dx: f64, dy: f64) -> Option<(f64, f64)> {
    let len = dx.hypot(dy);
    if len <= 1e-12 { None } else { Some((dx / len, dy / len)) }
}

fn stroke_cubic_eval(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let mt = 1.0 - t;
    mt * mt * mt * p0 + 3.0 * mt * mt * t * p1 + 3.0 * mt * t * t * p2 + t * t * t * p3
}

fn stroke_cubic_extrema(p0: f64, p1: f64, p2: f64, p3: f64) -> [Option<f64>; 2] {
    let a = 3.0 * (-p0 + 3.0 * p1 - 3.0 * p2 + p3);
    let b = 6.0 * (p0 - 2.0 * p1 + p2);
    let c = 3.0 * (p1 - p0);
    if a.abs() < 1e-12 {
        if b.abs() > 1e-12 {
            let t = -c / b;
            if t > 0.0 && t < 1.0 {
                return [Some(t), None];
            }
        }
        return [None, None];
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return [None, None];
    }
    let s = disc.sqrt();
    let t0 = (-b - s) / (2.0 * a);
    let t1 = (-b + s) / (2.0 * a);
    [
        (t0 > 0.0 && t0 < 1.0).then_some(t0),
        (t1 > 0.0 && t1 < 1.0).then_some(t1),
    ]
}

fn stroke_subpaths_bbox(
    subpaths: &[(Vec<StrokeSeg>, bool, (f64, f64), bool)],
    sw: f64,
    cap: StrokeCap,
    join: StrokeJoin,
    ml: f64,
) -> Option<(f64, f64, f64, f64)> {
    let h = sw * 0.5;
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any_pt = false;

    let mut add_pt = |x: f64, y: f64| {
        if x < min_x { min_x = x; }
        if x > max_x { max_x = x; }
        if y < min_y { min_y = y; }
        if y > max_y { max_y = y; }
        any_pt = true;
    };

    let add_semicircle = |add_pt: &mut dyn FnMut(f64, f64), px: f64, py: f64, dx: f64, dy: f64| {
        let (nx, ny) = (-dy, dx);
        add_pt(px + h * nx, py + h * ny);
        add_pt(px - h * nx, py - h * ny);
        if dx > 0.0 { add_pt(px + h, py); }
        if dx < 0.0 { add_pt(px - h, py); }
        if dy > 0.0 { add_pt(px, py + h); }
        if dy < 0.0 { add_pt(px, py - h); }
    };

    let add_cap = |add_pt: &mut dyn FnMut(f64, f64), px: f64, py: f64, dx: f64, dy: f64| {
        let (nx, ny) = (-dy, dx);
        match cap {
            StrokeCap::Square => {
                let (cx, cy) = (px + h * dx, py + h * dy);
                add_pt(cx + h * nx, cy + h * ny);
                add_pt(cx - h * nx, cy - h * ny);
            }
            StrokeCap::Round => add_semicircle(add_pt, px, py, dx, dy),
            StrokeCap::Butt => {
                add_pt(px + h * nx, py + h * ny);
                add_pt(px - h * nx, py - h * ny);
            }
        }
    };

    let add_join = |add_pt: &mut dyn FnMut(f64, f64), px: f64, py: f64, t1: (f64, f64), t2: (f64, f64)| {
        let cross = t1.0 * t2.1 - t1.1 * t2.0;
        let dot = t1.0 * t2.0 + t1.1 * t2.1;
        if cross.abs() <= 1e-12 {
            if dot < 0.0 && join == StrokeJoin::Round {
                add_semicircle(add_pt, px, py, t1.0, t1.1);
            }
            return;
        }
        let side = if cross > 0.0 { -1.0 } else { 1.0 };
        let (u1x, u1y) = (side * (-t1.1), side * t1.0);
        let (u2x, u2y) = (side * (-t2.1), side * t2.0);
        match join {
            StrokeJoin::Miter => {
                let one_plus_dot = 1.0 + dot;
                if one_plus_dot > 1e-12 && ml >= 1.0 && (2.0 / one_plus_dot).sqrt() <= ml + 1e-12 {
                    add_pt(px + h * (u1x + u2x) / one_plus_dot, py + h * (u1y + u2y) / one_plus_dot);
                }
            }
            StrokeJoin::Round => {
                for (cx, cy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    let c1 = u1x * cy - u1y * cx;
                    let c2 = cx * u2y - cy * u2x;
                    if (cross > 0.0 && c1 >= -1e-12 && c2 >= -1e-12)
                        || (cross < 0.0 && c1 <= 1e-12 && c2 <= 1e-12)
                    {
                        add_pt(px + h * cx, py + h * cy);
                    }
                }
            }
            StrokeJoin::Bevel => {}
        }
    };

    let add_cubic_sample = |add_pt: &mut dyn FnMut(f64, f64),
                            p0: (f64, f64),
                            p1: (f64, f64),
                            p2: (f64, f64),
                            p3: (f64, f64),
                            t: f64| {
        let mt = 1.0 - t;
        let dx = 3.0 * mt * mt * (p1.0 - p0.0)
            + 6.0 * mt * t * (p2.0 - p1.0)
            + 3.0 * t * t * (p3.0 - p2.0);
        let dy = 3.0 * mt * mt * (p1.1 - p0.1)
            + 6.0 * mt * t * (p2.1 - p1.1)
            + 3.0 * t * t * (p3.1 - p2.1);
        let Some(u) = stroke_unit_vec(dx, dy) else { return };
        let px = stroke_cubic_eval(p0.0, p1.0, p2.0, p3.0, t);
        let py = stroke_cubic_eval(p0.1, p1.1, p2.1, p3.1, t);
        let (nx, ny) = (-u.1, u.0);
        add_pt(px + h * nx, py + h * ny);
        add_pt(px - h * nx, py - h * ny);
    };

    for (segs, closed, anchor, has_draw) in subpaths {
        let mut nz: Vec<(StrokeSeg, (f64, f64), (f64, f64))> = Vec::with_capacity(segs.len());
        for &seg in segs {
            match seg {
                StrokeSeg::Line(p0, p1) => {
                    if let Some(t) = stroke_unit_vec(p1.0 - p0.0, p1.1 - p0.1) {
                        nz.push((seg, t, t));
                    }
                }
                StrokeSeg::Cubic(p0, p1, p2, p3) => {
                    let ts = [p1, p2, p3].into_iter().find_map(|q| stroke_unit_vec(q.0 - p0.0, q.1 - p0.1));
                    let te = [p2, p1, p0].into_iter().find_map(|q| stroke_unit_vec(p3.0 - q.0, p3.1 - q.1));
                    if let (Some(ts), Some(te)) = (ts, te) {
                        nz.push((seg, ts, te));
                    }
                }
            }
        }

        if nz.is_empty() {
            if (*closed || *has_draw) && matches!(cap, StrokeCap::Round | StrokeCap::Square) {
                add_pt(anchor.0 - h, anchor.1 - h);
                add_pt(anchor.0 + h, anchor.1 + h);
            }
            continue;
        }

        for &(seg, ts, te) in &nz {
            match seg {
                StrokeSeg::Line(p0, p1) => {
                    let (nx, ny) = (-ts.1, ts.0);
                    add_pt(p0.0 + h * nx, p0.1 + h * ny);
                    add_pt(p0.0 - h * nx, p0.1 - h * ny);
                    add_pt(p1.0 + h * nx, p1.1 + h * ny);
                    add_pt(p1.0 - h * nx, p1.1 - h * ny);
                }
                StrokeSeg::Cubic(p0, p1, p2, p3) => {
                    let (n0x, n0y) = (-ts.1, ts.0);
                    let (n1x, n1y) = (-te.1, te.0);
                    add_pt(p0.0 + h * n0x, p0.1 + h * n0y);
                    add_pt(p0.0 - h * n0x, p0.1 - h * n0y);
                    add_pt(p3.0 + h * n1x, p3.1 + h * n1y);
                    add_pt(p3.0 - h * n1x, p3.1 - h * n1y);
                    for t in stroke_cubic_extrema(p0.0, p1.0, p2.0, p3.0).into_iter().flatten() {
                        add_cubic_sample(&mut add_pt, p0, p1, p2, p3, t);
                    }
                    for t in stroke_cubic_extrema(p0.1, p1.1, p2.1, p3.1).into_iter().flatten() {
                        add_cubic_sample(&mut add_pt, p0, p1, p2, p3, t);
                    }
                    for k in 1..32 {
                        add_cubic_sample(&mut add_pt, p0, p1, p2, p3, (k as f64) / 32.0);
                    }
                }
            }
        }

        let seg_start = |seg: StrokeSeg| match seg {
            StrokeSeg::Line(p0, _) | StrokeSeg::Cubic(p0, _, _, _) => p0,
        };
        let seg_end = |seg: StrokeSeg| match seg {
            StrokeSeg::Line(_, p1) | StrokeSeg::Cubic(_, _, _, p1) => p1,
        };

        for i in 0..nz.len().saturating_sub(1) {
            let p_join = seg_end(nz[i].0);
            add_join(&mut add_pt, p_join.0, p_join.1, nz[i].2, nz[i + 1].1);
        }

        if *closed {
            let p_join = seg_start(nz[0].0);
            add_join(&mut add_pt, p_join.0, p_join.1, nz[nz.len() - 1].2, nz[0].1);
        } else {
            let p_start = seg_start(nz[0].0);
            let p_end = seg_end(nz[nz.len() - 1].0);
            let t_start = nz[0].1;
            let t_end = nz[nz.len() - 1].2;
            add_cap(&mut add_pt, p_start.0, p_start.1, -t_start.0, -t_start.1);
            add_cap(&mut add_pt, p_end.0, p_end.1, t_end.0, t_end.1);
        }
    }

    any_pt.then_some((min_x, min_y, max_x - min_x, max_y - min_y))
}

fn union_bbox(a: Option<(f64, f64, f64, f64)>, b: Option<(f64, f64, f64, f64)>) -> Option<(f64, f64, f64, f64)> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(a), Some(b)) => {
            let x0 = a.0.min(b.0);
            let y0 = a.1.min(b.1);
            let x1 = (a.0 + a.2).max(b.0 + b.2);
            let y1 = (a.1 + a.3).max(b.1 + b.3);
            Some((x0, y0, x1 - x0, y1 - y0))
        }
    }
}

type StrokeSubpath = (Vec<StrokeSeg>, bool, (f64, f64), bool);

fn path_fill_and_subpaths(cmds: &[PathCommand], inv: f64) -> (Option<(f64, f64, f64, f64)>, Vec<StrokeSubpath>) {
    let mut clean: Vec<&PathCommand> = Vec::with_capacity(cmds.len());
    for c in cmds {
        if matches!(c, PathCommand::MoveTo { .. })
            && clean.last().is_some_and(|p| matches!(p, PathCommand::MoveTo { .. }))
        {
            *clean.last_mut().unwrap() = c;
        } else {
            clean.push(c);
        }
    }

    let mut subpaths: Vec<StrokeSubpath> = Vec::new();
    let mut segs: Vec<StrokeSeg> = Vec::new();
    let mut anchor: Option<(f64, f64)> = None;
    let mut cur = (0.0, 0.0);
    let mut has_draw = false;
    let mut has_line = false;
    let mut has_curve = false;

    for cmd in clean {
        match *cmd {
            PathCommand::MoveTo { x, y } => {
                if let Some(a) = anchor {
                    subpaths.push((std::mem::take(&mut segs), false, a, has_draw));
                }
                let p = (x * inv, y * inv);
                anchor = Some(p);
                cur = p;
                has_draw = false;
            }
            PathCommand::LineTo { x, y } => {
                if anchor.is_none() { anchor = Some(cur); }
                let p = (x * inv, y * inv);
                segs.push(StrokeSeg::Line(cur, p));
                cur = p;
                has_draw = true;
                has_line = true;
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                if anchor.is_none() { anchor = Some(cur); }
                let p1 = (x1 * inv, y1 * inv);
                let p2 = (x2 * inv, y2 * inv);
                let p3 = (x * inv, y * inv);
                segs.push(StrokeSeg::Cubic(cur, p1, p2, p3));
                cur = p3;
                has_draw = true;
                has_curve = true;
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                if anchor.is_none() { anchor = Some(cur); }
                let q1 = (x1 * inv, y1 * inv);
                let p3 = (x * inv, y * inv);
                let p1 = (cur.0 + (2.0 / 3.0) * (q1.0 - cur.0), cur.1 + (2.0 / 3.0) * (q1.1 - cur.1));
                let p2 = (p3.0 + (2.0 / 3.0) * (q1.0 - p3.0), p3.1 + (2.0 / 3.0) * (q1.1 - p3.1));
                segs.push(StrokeSeg::Cubic(cur, p1, p2, p3));
                cur = p3;
                has_draw = true;
                has_curve = true;
            }
            PathCommand::ClosePath => {
                if let Some(a) = anchor.take() {
                    if cur != a {
                        segs.push(StrokeSeg::Line(cur, a));
                    }
                    subpaths.push((std::mem::take(&mut segs), true, a, has_draw));
                    cur = a;
                    has_draw = false;
                }
            }
            _ => {}
        }
    }
    if let Some(a) = anchor {
        subpaths.push((segs, false, a, has_draw));
    }

    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any_f = false;
    let mut add_f = |x: f64, y: f64| {
        if x < min_x { min_x = x; }
        if x > max_x { max_x = x; }
        if y < min_y { min_y = y; }
        if y > max_y { max_y = y; }
        any_f = true;
    };

    for (sgs, closed, anc, hd) in &subpaths {
        // Two MoveTo in a row are one, so only the last can stand alone.
        let is_lone_m = !*closed && !*hd;
        if is_lone_m && has_line && !has_curve {
            continue;
        }
        add_f(anc.0, anc.1);
        for &seg in sgs {
            match seg {
                StrokeSeg::Line(p0, p1) => {
                    add_f(p0.0, p0.1);
                    add_f(p1.0, p1.1);
                }
                StrokeSeg::Cubic(p0, p1, p2, p3) => {
                    add_f(p0.0, p0.1);
                    add_f(p3.0, p3.1);
                    for t in stroke_cubic_extrema(p0.0, p1.0, p2.0, p3.0).into_iter().flatten() {
                        add_f(stroke_cubic_eval(p0.0, p1.0, p2.0, p3.0, t),
                              stroke_cubic_eval(p0.1, p1.1, p2.1, p3.1, t));
                    }
                    for t in stroke_cubic_extrema(p0.1, p1.1, p2.1, p3.1).into_iter().flatten() {
                        add_f(stroke_cubic_eval(p0.0, p1.0, p2.0, p3.0, t),
                              stroke_cubic_eval(p0.1, p1.1, p2.1, p3.1, t));
                    }
                }
            }
        }
    }

    let fill_box = any_f.then_some((min_x, min_y, max_x - min_x, max_y - min_y));
    (fill_box, subpaths)
}

fn leaf_ref_bbox(node: &XmlNode, include_stroke: bool, unit: f64) -> Option<(f64, f64, f64, f64)> {
    let get = |k: &str| node.attrs.get(k).and_then(|s| parse_svg_number_strict(s)).unwrap_or(0.0);
    let mut sw = 0.0;
    let mut cap = StrokeCap::Butt;
    let mut join = StrokeJoin::Miter;
    let mut ml = 4.0;
    let mut active_stroke = false;
    if include_stroke {
        if let Some(st) = node.attrs.get("stroke").map(|s| trim_svg_ws(s)) {
            if !st.is_empty() && !st.eq_ignore_ascii_case("none") {
                sw = node.attrs.get("stroke-width").and_then(|s| parse_svg_number_strict(s)).unwrap_or(1.0);
                if sw > 0.0 {
                    active_stroke = true;
                    if let Some(raw_cap) = node.attrs.get("stroke-linecap").map(|s| trim_svg_ws(s)) {
                        if raw_cap.eq_ignore_ascii_case("round") {
                            cap = StrokeCap::Round;
                        } else if raw_cap.eq_ignore_ascii_case("square") {
                            cap = StrokeCap::Square;
                        }
                    }
                    if let Some(raw_join) = node.attrs.get("stroke-linejoin").map(|s| trim_svg_ws(s)) {
                        if raw_join.eq_ignore_ascii_case("round") {
                            join = StrokeJoin::Round;
                        } else if raw_join.eq_ignore_ascii_case("bevel") {
                            join = StrokeJoin::Bevel;
                        }
                    }
                    if let Some(ml_v) = node.attrs.get("stroke-miterlimit").and_then(|s| parse_svg_number_strict(s)) {
                        ml = ml_v;
                    }
                }
            }
        }
    }

    match strip_ns(&node.tag) {
        "rect" => {
            let (x, y, w, h) = (get("x"), get("y"), get("width").max(0.0), get("height").max(0.0));
            if active_stroke && w > 0.0 && h > 0.0 {
                let half = sw * 0.5;
                Some((x - half, y - half, w + sw, h + sw))
            } else {
                Some((x, y, w, h))
            }
        }
        "circle" => {
            let (cx, cy, r) = (get("cx"), get("cy"), get("r").max(0.0));
            if active_stroke && r > 0.0 {
                let half = sw * 0.5;
                Some((cx - r - half, cy - r - half, 2.0 * r + sw, 2.0 * r + sw))
            } else {
                Some((cx - r, cy - r, 2.0 * r, 2.0 * r))
            }
        }
        "ellipse" => {
            let (cx, cy, rx, ry) = (get("cx"), get("cy"), get("rx").max(0.0), get("ry").max(0.0));
            if active_stroke && rx > 0.0 && ry > 0.0 {
                let half = sw * 0.5;
                Some((cx - rx - half, cy - ry - half, 2.0 * rx + sw, 2.0 * ry + sw))
            } else {
                Some((cx - rx, cy - ry, 2.0 * rx, 2.0 * ry))
            }
        }
        "line" => {
            let (x1, y1, x2, y2) = (get("x1"), get("y1"), get("x2"), get("y2"));
            if active_stroke {
                let sp = vec![(vec![StrokeSeg::Line((x1, y1), (x2, y2))], false, (x1, y1), true)];
                stroke_subpaths_bbox(&sp, sw, cap, join, ml).or(NOTHING)
            } else {
                Some((x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs()))
            }
        }
        "polyline" | "polygon" => {
            let nums = Numbers::new(node.attrs.get("points").map(String::as_str).unwrap_or("")).points_list();
            let n_pts = nums.len() / 2;
            if n_pts < 1 { return None; }
            if !active_stroke {
                let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
                let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
                for pair in nums.chunks_exact(2) {
                    min_x = min_x.min(pair[0]);
                    max_x = max_x.max(pair[0]);
                    min_y = min_y.min(pair[1]);
                    max_y = max_y.max(pair[1]);
                }
                return Some((min_x, min_y, max_x - min_x, max_y - min_y));
            }
            let closed = strip_ns(&node.tag) == "polygon";
            if !closed && n_pts < 2 { return NOTHING; }
            let pts: Vec<(f64, f64)> = nums.chunks_exact(2).map(|p| (p[0], p[1])).collect();
            let mut segs: Vec<StrokeSeg> = pts.windows(2).map(|w| StrokeSeg::Line(w[0], w[1])).collect();
            if closed && n_pts >= 2 && pts[pts.len() - 1] != pts[0] {
                segs.push(StrokeSeg::Line(pts[pts.len() - 1], pts[0]));
            }
            let sp = vec![(segs, closed, pts[0], true)];
            stroke_subpaths_bbox(&sp, sw, cap, join, ml).or(NOTHING)
        }
        "path" => {
            let cmds = parse_path_d(node.attrs.get("d").map(String::as_str).unwrap_or(""));
            if cmds.is_empty() { return None; }
            let inv = if unit > 0.0 { 1.0 / unit } else { 1.0 };
            let (fill_box, subpaths) = path_fill_and_subpaths(&cmds, inv);
            if !active_stroke {
                return fill_box;
            }
            if let Some(sb) = stroke_subpaths_bbox(&subpaths, sw, cap, join, ml) {
                return union_bbox(Some(sb), fill_box);
            }
            fill_box.filter(|b| b.2 > 0.0 || b.3 > 0.0).or(NOTHING)
        }
        _ => None,
    }
}

/// The outline of a stroke that draws nothing: at 0,0 and of no size.
const NOTHING: Option<(f64, f64, f64, f64)> = Some((0.0, 0.0, 0.0, 0.0));

fn use_href_id(node: &XmlNode) -> Option<String> {
    let href = super::svg_href_in(&node.attrs)?;
    super::link_fragment_id(href)
}

fn node_at<'a>(mut node: &'a XmlNode, path: &[usize]) -> &'a XmlNode {
    for &i in path { node = &node.children[i]; }
    node
}

fn node_at_mut<'a>(mut node: &'a mut XmlNode, path: &[usize]) -> &'a mut XmlNode {
    for &i in path { node = &mut node.children[i]; }
    node
}

fn collect_id_paths(root: &XmlNode) -> HashMap<String, Vec<usize>> {
    let mut out = HashMap::new();
    let mut stack: Vec<(&XmlNode, Vec<usize>)> = vec![(root, Vec::new())];
    while let Some((node, path)) = stack.pop() {
        if let Some(id) = node.attrs.get("id") {
            out.entry(id.clone()).or_insert_with(|| path.clone());
        }
        for (i, c) in node.children.iter().enumerate().rev() {
            let mut cp = path.clone();
            cp.push(i);
            stack.push((c, cp));
        }
    }
    out
}

enum BBoxIter<'a> {
    Slice(std::slice::Iter<'a, XmlNode>),
    One(std::option::IntoIter<&'a XmlNode>),
}

impl<'a> BBoxIter<'a> {
    fn next(&mut self) -> Option<&'a XmlNode> {
        match self {
            BBoxIter::Slice(it) => it.next(),
            BBoxIter::One(it) => it.next(),
        }
    }
}

/// The box of a node; a group's is that of its children, each level's boxed in turn, as Chrome has it.
/// Follows live `<use>` targets via `by_id` (Row 866).
fn node_ref_bbox(
    root_doc: &XmlNode,
    root: &XmlNode,
    include_stroke: bool,
    unit: f64,
    by_id: Option<&HashMap<String, Vec<usize>>>,
) -> Option<(f64, f64, f64, f64)> {
    let root_tag = strip_ns(&root.tag);
    if SHAPES.contains(&root_tag) {
        return leaf_ref_bbox(root, include_stroke, unit);
    }
    let flat = |b: &(f64, f64, f64, f64)| b.2 <= 0.0 || b.3 <= 0.0;
    let mut active_uses: Vec<String> = Vec::new();
    // One frame a group or live `<use>`: its children still to come, its transform,
    // its box so far, and the `<use>` target id entered (if any).
    let mut frames: Vec<(BBoxIter<'_>, Option<Transform>, Option<(f64, f64, f64, f64)>, Option<String>)> =
        if root_tag == "use" {
            let tid = use_href_id(root)?;
            let target = node_at(root_doc, by_id?.get(&tid)?);
            active_uses.push(tid.clone());
            vec![(BBoxIter::One(Some(target).into_iter()), None, None, Some(tid))]
        } else {
            vec![(BBoxIter::Slice(root.children.iter()), None, None, None)]
        };
    loop {
        let (tf, found) = match frames.last_mut()?.0.next() {
            None => {
                let (_, tf, found, uid) = frames.pop()?;
                if uid.is_some() { active_uses.pop(); }
                if frames.is_empty() { return found; }
                (tf, found)
            }
            Some(nd) => {
                let tag = strip_ns(&nd.tag);
                if super::is_non_visual_tag(tag) || tag == "symbol"
                    || nd.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none"))
                {
                    continue;
                }
                let tf = nd.attrs.get("transform").and_then(|v| parse_transform_str(v, false));
                if tag == "use" {
                    if let Some(map) = by_id
                        && let Some(tid) = use_href_id(nd)
                        && let Some(tpath) = map.get(&tid)
                        && !active_uses.contains(&tid)
                        && active_uses.len() < 16
                    {
                        active_uses.push(tid.clone());
                        frames.push((BBoxIter::One(Some(node_at(root_doc, tpath)).into_iter()), tf, None, Some(tid)));
                    }
                    continue;
                }
                if !SHAPES.contains(&tag) {
                    frames.push((BBoxIter::Slice(nd.children.iter()), tf, None, None));
                    continue;
                }
                let area = matches!(tag, "rect" | "circle" | "ellipse");
                (tf, leaf_ref_bbox(nd, include_stroke, unit).filter(|b| !(area && flat(b))))
            }
        };
        let Some(found) = found else { continue };
        let found = transform_aabb(found, tf.as_ref());
        let so_far = &mut frames.last_mut()?.2;
        // A stroke box with no area gives way to the next one, whatever that is.
        match so_far {
            Some(b) if !(include_stroke && flat(b)) => {
                if !(include_stroke && flat(&found)) { *so_far = union_bbox(Some(*b), Some(found)); }
            }
            _ => *so_far = Some(found),
        }
    }
}

fn node_inherited_transform_value(
    node: &XmlNode,
    font: f64,
    parent_tf: &ParentTransform,
    is_root: bool,
) -> ParentTransform {
    let transform = if let Some(css) = node.attrs.get(CSS_TRANSFORM_ATTR) {
        let s = trim_svg_ws(css);
        if s.is_ascii() && s.eq_ignore_ascii_case("inherit") {
            parent_tf.transform.clone()
        } else if s.is_ascii() && matches!(s.to_ascii_lowercase().as_str(), "none" | "initial" | "unset" | "revert") {
            None
        } else if is_valid_css_transform(css) {
            Some(InheritedTransform::Css { val: css.clone(), font })
        } else {
            node.attrs.get("transform").and_then(|v| parse_transform_str(v, false)).map(InheritedTransform::Matrix)
        }
    } else {
        node.attrs.get("transform").and_then(|v| parse_transform_str(v, false)).map(InheritedTransform::Matrix)
    };
    let origin = resolve_node_origin(
        node.attrs.get(CSS_TRANSFORM_ORIGIN_ATTR).map(String::as_str),
        node.attrs.get("transform-origin").map(String::as_str),
        font,
        &parent_tf.origin,
        is_root,
    );
    let tbox = resolve_transform_box_val(node.attrs.get(CSS_TRANSFORM_BOX_ATTR).map(String::as_str), parent_tf.tbox);
    let translate = resolve_translate_val(node.attrs.get(CSS_TRANSLATE_ATTR).map(String::as_str), font, &parent_tf.translate);
    let rotate = resolve_rotate_val(node.attrs.get(CSS_ROTATE_ATTR).map(String::as_str), &parent_tf.rotate);
    let scale = resolve_scale_val(node.attrs.get(CSS_SCALE_ATTR).map(String::as_str), &parent_tf.scale);
    ParentTransform { transform, origin, tbox, translate, rotate, scale }
}

fn settle_transform(
    node: &mut XmlNode,
    ref_w: f64,
    ref_h: f64,
    font: f64,
    root_font: f64,
    unit: f64,
    parent_tf: &ParentTransform,
    root_vw: f64,
    root_vh: f64,
) {
    settle_transform_with_bbox(node, None, ref_w, ref_h, font, root_font, unit, parent_tf, root_vw, root_vh);
}

#[allow(clippy::too_many_arguments)]
fn settle_transform_with_bbox(
    node: &mut XmlNode,
    precomputed_bbox: Option<(f64, f64, f64, f64)>,
    ref_w: f64,
    ref_h: f64,
    font: f64,
    root_font: f64,
    unit: f64,
    parent_tf: &ParentTransform,
    root_vw: f64,
    root_vh: f64,
) {
    if !CSS_TRANSFORM_PENDING_ATTRS.iter().any(|k| node.attrs.contains_key(*k)) {
        return;
    }
    let css_tf = node.attrs.remove(CSS_TRANSFORM_ATTR);
    let css_origin = node.attrs.remove(CSS_TRANSFORM_ORIGIN_ATTR);
    let css_box = node.attrs.remove(CSS_TRANSFORM_BOX_ATTR);
    let css_tr = node.attrs.remove(CSS_TRANSLATE_ATTR);
    let css_rot = node.attrs.remove(CSS_ROTATE_ATTR);
    let css_sc = node.attrs.remove(CSS_SCALE_ATTR);
    let attr_origin = node.attrs.remove("transform-origin");

    let tbox = resolve_transform_box_val(css_box.as_deref(), parent_tf.tbox);
    let (rx, ry, rw, rh) = match tbox {
        TransformBox::ViewBox => (0.0, 0.0, ref_w, ref_h),
        TransformBox::FillBox => precomputed_bbox.unwrap_or_else(|| node_ref_bbox(node, node, false, unit, None).unwrap_or((0.0, 0.0, 0.0, 0.0))),
        TransformBox::StrokeBox => precomputed_bbox.unwrap_or_else(|| node_ref_bbox(node, node, true, unit, None).unwrap_or((0.0, 0.0, 0.0, 0.0))),
    };

    let tf = if let Some(css) = css_tf {
        if trim_svg_ws(&css).eq_ignore_ascii_case("inherit") {
            match &parent_tf.transform {
                None => None,
                Some(InheritedTransform::Matrix(m)) => Some(*m),
                Some(InheritedTransform::Css { val, font: pfont }) => {
                    parse_css_transform_list(val, rw, rh, *pfont, root_font, root_vw, root_vh).flatten()
                }
            }
        } else {
            match parse_css_transform_list(&css, rw, rh, font, root_font, root_vw, root_vh) {
                Some(parsed) => parsed,
                None => node.attrs.get("transform").and_then(|v| parse_transform_str(v, false)),
            }
        }
    } else {
        node.attrs.get("transform").and_then(|v| parse_transform_str(v, false))
    };

    // CSS Transforms 2 §4: compose translate * rotate * scale * transform in 4x4.
    let mut acc: Option<[f64; 16]> = None;
    let mut mul_into = |m: [f64; 16]| {
        acc = Some(match acc {
            None => m,
            Some(prev) => m4_mul(&prev, &m),
        });
    };
    if let Some((s, tfont)) = resolve_translate_val(css_tr.as_deref(), font, &parent_tf.translate) {
        if let Some(Some(m)) = parse_css_translate_prop(&s, rw, rh, tfont, root_font, root_vw, root_vh) {
            mul_into(m);
        }
    }
    if let Some(s) = resolve_rotate_val(css_rot.as_deref(), &parent_tf.rotate) {
        if let Some(Some(m)) = parse_css_rotate_prop(&s) {
            mul_into(m);
        }
    }
    if let Some(s) = resolve_scale_val(css_sc.as_deref(), &parent_tf.scale) {
        if let Some(Some(m)) = parse_css_scale_prop(&s) {
            mul_into(m);
        }
    }
    if let Some(t) = tf {
        mul_into([t.a, t.b, 0.0, 0.0, t.c, t.d, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, t.e, t.f, 0.0, 1.0]);
    }

    let Some(acc) = acc else {
        node.attrs.remove("transform");
        return;
    };
    let mut tf = Transform { a: acc[0], b: acc[1], c: acc[4], d: acc[5], e: acc[12], f: acc[13] };
    if ![tf.a, tf.b, tf.c, tf.d, tf.e, tf.f].iter().all(|v| v.is_finite()) {
        node.attrs.remove("transform");
        return;
    }

    let (ox, oy) = match resolve_node_origin(css_origin.as_deref(), attr_origin.as_deref(), font, &parent_tf.origin, false) {
        InheritedOrigin::Zero => (rx, ry),
        InheritedOrigin::Initial => (rx + 0.5 * rw, ry + 0.5 * rh),
        InheritedOrigin::Css { val, font: ofont, allow_unitless } => {
            parse_css_transform_origin(&val, rx, ry, rw, rh, ofont, root_font, root_vw, root_vh, allow_unitless).unwrap_or((rx, ry))
        }
    };

    if ox != 0.0 || oy != 0.0 {
        tf = tf.around_point(ox, oy);
    }
    node.attrs.insert(
        "transform".into(),
        format!("matrix({},{},{},{},{},{})", tf.a, tf.b, tf.c, tf.d, tf.e, tf.f),
    );
}

fn settle_node(root: &mut XmlNode, root_above: &Above, is_root: bool, soft_depth: usize) {
    type OuterRef = (f64, f64, f64, f64, f64, ParentTransform, bool);
    struct SFrame {
        elem: Option<XmlNode>,
        path: Vec<usize>,
        here: Above,
        outer_ref: Option<OuterRef>,
        remaining: std::vec::IntoIter<XmlNode>,
        done: Vec<XmlNode>,
    }
    struct PendingBBox {
        path: Vec<usize>,
        ow: f64,
        oh: f64,
        of: f64,
        orf: f64,
        ou: f64,
        opt: ParentTransform,
        move_after: bool,
    }

    // Settle a single node's own attributes/tag. Returns `Some((here, outer_ref))`
    // when its children should be settled iteratively, or `None` when settled as a leaf.
    fn settle_one(node: &mut XmlNode, above: &Above, is_root: bool, soft_depth: usize) -> Option<(Above, Option<OuterRef>)> {
        loop {
            let mut here = above.clone();
            if node.attrs.contains_key(CLIP_SKIP) { here.in_clip = false; }
            if here.in_clip {
                node.attrs.remove("mask");
                node.attrs.remove("mask-mode");
                node.attrs.remove("jas:mask");
            }
            take_named(node, &mut here);
            let tag = strip_ns(&node.tag).to_string();
            let ov_raw = node.attrs.get("overflow").map(String::as_str);
            let ov_low = ov_raw.map(|s| trim_svg_ws(s).to_ascii_lowercase()).unwrap_or_default();
            if ov_low != "inherit" {
                here.overflow_clips = super::overflow_clips_from_raw(ov_raw).unwrap_or(tag == "svg" && !is_root);
            }
            let iso_raw = node.attrs.get("isolation").map(String::as_str);
            let iso_low = iso_raw.map(|s| trim_svg_ws(s).to_ascii_lowercase()).unwrap_or_default();
            if iso_low == "inherit" {
                if above.isolated {
                    node.attrs.insert("isolation".into(), "isolate".into());
                } else {
                    node.attrs.remove("isolation");
                }
                here.isolated = above.isolated;
            } else if iso_low == "isolate" {
                here.isolated = true;
            } else {
                here.isolated = false;
                if matches!(iso_low.as_str(), "auto" | "initial" | "unset" | "revert") {
                    node.attrs.remove("isolation");
                }
            }
            // Here it is known what a use's place is a part of, and what the shapes it
            // opened into take.
            let opened = node.attrs.remove(OPENED);
            let next_parent_tf = node_inherited_transform_value(node, here.font, &here.parent_tf, is_root);
            if opened.as_deref() == Some("")
                && node.children.len() == 1
                && node.children[0].attrs.remove(SOFT_VP_CLIP).is_some()
            {
                if soft_depth < 8 && here.wide > 0.0 && here.tall > 0.0 {
                    let mut probe = node.children[0].clone();
                    let inside = Above { parent_tf: next_parent_tf.clone(), ..here.clone() };
                    settle_node(&mut probe, &inside, false, soft_depth + 1);
                    if super::soft_symbol_crosses_viewport(&probe, here.wide, here.tall) {
                        node.children[0].tag = "svg".into();
                    }
                }
            }
            let needs_bbox = !is_root && node_needs_bbox_transform(node, &here.parent_tf);
            let is_use_place = tag == "use" || opened.as_deref() == Some("");
            if !is_root && !SHAPES.contains(&tag.as_str()) && tag != "text" && tag != "image" && !needs_bbox {
                settle_transform(node, here.wide, here.tall, here.font, here.root_font, here.unit, &here.parent_tf, here.root_vw, here.root_vh);
            }
            if is_use_place && !needs_bbox { move_to_place(node, &here); }
            if opened.is_some() {
                if node.children.len() == 1 {
                    let only_ch = &mut node.children[0];
                    let is_inh = only_ch
                        .attrs
                        .get("overflow")
                        .is_some_and(|s| trim_svg_ws(s).eq_ignore_ascii_case("inherit"));
                    if is_inh {
                        only_ch.attrs.insert(
                            "overflow".into(),
                            if here.overflow_clips { "hidden" } else { "visible" }.into(),
                        );
                    }
                    let iso_inh = only_ch
                        .attrs
                        .get("isolation")
                        .is_some_and(|s| trim_svg_ws(s).eq_ignore_ascii_case("inherit"));
                    if iso_inh {
                        only_ch.attrs.insert(
                            "isolation".into(),
                            if here.isolated { "isolate" } else { "auto" }.into(),
                        );
                    }
                }
                node.attrs.insert(OPENED.into(), "placed".into());
                if fold_into_only_child(node, &here) {
                    continue;
                }
                node.attrs.remove(OPENED);
            }
            // A group's `visibility` is for what is in it: here, each shape is hidden
            // or it is not.
            if here.hidden && (SHAPES.contains(&tag.as_str()) || tag == "use") {
                if !is_display_none(node) {
                    node.attrs.insert(CSS_HIDDEN.into(), "1".into());
                }
                node.attrs.insert("display".into(), "none".into());
            }
            let outer_wide = here.wide;
            let outer_tall = here.tall;
            let outer_parent_tf = here.parent_tf.clone();
            match tag.as_str() {
                "a" => node.tag = "g".into(),
                "switch" => {
                    node.tag = "g".into();
                    let chosen = first_drawn(&node.children).map(|i| node.children.swap_remove(i));
                    node.children = chosen.into_iter().collect();
                }
                "svg" if !is_root => open_inner_drawing(node, &mut here),
                "linearGradient" | "radialGradient" | "mask" => settle_place(node, &tag, &here),
                "text" => {
                    let (rw, rh, rf, rrf, ru, rpt, rvw, rvh, in_clip) = (here.wide, here.tall, here.font, here.root_font, here.unit, here.parent_tf.clone(), here.root_vw, here.root_vh, here.in_clip);
                    settle_text(node, here);
                    settle_transform(node, rw, rh, rf, rrf, ru, &rpt, rvw, rvh);
                    apply_paint_order_text(node, in_clip);
                    return None;
                }
                "image" => {
                    plain_lengths(node, &here);
                    settle_transform(node, here.wide, here.tall, here.font, here.root_font, here.unit, &here.parent_tf, here.root_vw, here.root_vh);
                    return None;
                }
                t if SHAPES.contains(&t) => {
                    plain_lengths(node, &here);
                    if matches!(t, "rect" | "ellipse") { both_corners(node); }
                    if t != "line" { here.named.entry("fill").or_insert_with(|| BLACK.into()); }
                    here.named.entry("stroke").or_insert_with(|| "none".into());
                    let diagonal = ((here.wide * here.wide + here.tall * here.tall) / 2.0).sqrt();
                    write_named(node, &here.named, PAINT, diagonal, here.font, here.root_font, here.root_vw, here.root_vh);
                    settle_path_length(node, t, here.unit);
                    settle_transform(node, here.wide, here.tall, here.font, here.root_font, here.unit, &here.parent_tf, here.root_vw, here.root_vh);
                    if here.in_clip {
                        node.attrs.insert("clip-rule".into(), if here.clip_rule_evenodd { "evenodd" } else { "nonzero" }.into());
                    }
                    apply_paint_order_shape(node, t, here.in_clip);
                    return None;
                }
                _ => {}
            }
            if tag == "clipPath" {
                here.in_clip = true;
                for ch in &mut node.children {
                    let ctag = strip_ns(&ch.tag);
                    if SHAPES.contains(&ctag) || matches!(ctag, "text" | "use") || (ctag == "g" && ch.attrs.contains_key(OPENED)) {
                        ch.attrs.remove(CLIP_SKIP);
                    } else {
                        ch.attrs.insert(CLIP_SKIP.into(), String::new());
                    }
                }
            }
            // A live shape's paint is its wrapper's and goes no further.
            if node.attrs.contains_key("data-jas-live") { here.named.clear(); }
            here.parent_tf = next_parent_tf;
            let outer_ref = needs_bbox
                .then_some((outer_wide, outer_tall, here.font, here.root_font, here.unit, outer_parent_tf, is_use_place));
            return Some((here, outer_ref));
        }
    }

    let Some((root_here, root_outer_ref)) = settle_one(root, root_above, is_root, soft_depth) else { return };
    let root_kids = std::mem::take(&mut root.children);
    let mut pending_bbox: Vec<PendingBBox> = Vec::new();
    let mut stack = vec![SFrame {
        elem: None,
        path: Vec::new(),
        here: root_here,
        outer_ref: root_outer_ref,
        remaining: root_kids.into_iter(),
        done: Vec::new(),
    }];
    while let Some(top) = stack.last_mut() {
        if let Some(mut child) = top.remaining.next() {
            let parent_here = top.here.clone();
            if let Some((child_here, outer_ref)) = settle_one(&mut child, &parent_here, false, soft_depth) {
                let mut child_path = top.path.clone();
                child_path.push(top.done.len());
                if child.children.is_empty() {
                    if let Some((ow, oh, of, orf, ou, opt, move_after)) = outer_ref {
                        pending_bbox.push(PendingBBox { path: child_path, ow, oh, of, orf, ou, opt, move_after });
                    }
                    top.done.push(child);
                } else {
                    let kids = std::mem::take(&mut child.children);
                    stack.push(SFrame {
                        elem: Some(child),
                        path: child_path,
                        here: child_here,
                        outer_ref,
                        remaining: kids.into_iter(),
                        done: Vec::new(),
                    });
                }
            } else {
                top.done.push(child);
            }
        } else {
            let done = stack.pop().unwrap();
            if let Some(parent) = stack.last_mut() {
                if let Some(mut el) = done.elem {
                    el.children = done.done;
                    if let Some((ow, oh, of, orf, ou, opt, move_after)) = done.outer_ref {
                        pending_bbox.push(PendingBBox { path: done.path, ow, oh, of, orf, ou, opt, move_after });
                    }
                    parent.done.push(el);
                }
            } else {
                root.children = done.done;
                if let Some((ow, oh, of, orf, ou, opt, move_after)) = done.outer_ref {
                    pending_bbox.push(PendingBBox { path: Vec::new(), ow, oh, of, orf, ou, opt, move_after });
                }
            }
        }
    }

    if !pending_bbox.is_empty() {
        let id_paths = collect_id_paths(root);
        let pending_idx: HashMap<Vec<usize>, usize> = pending_bbox
            .iter()
            .enumerate()
            .map(|(i, p)| (p.path.clone(), i))
            .collect();
        let mut state = vec![0u8; pending_bbox.len()];
        for start in 0..pending_bbox.len() {
            if state[start] == 2 { continue; }
            let mut rstack = vec![(start, false)];
            while let Some((idx, ready)) = rstack.pop() {
                if state[idx] == 2 { continue; }
                if ready {
                    let p = &pending_bbox[idx];
                    let bbox = {
                        let nd = node_at(root, &p.path);
                        let tbox = resolve_transform_box_val(
                            nd.attrs.get(CSS_TRANSFORM_BOX_ATTR).map(String::as_str),
                            p.opt.tbox,
                        );
                        match tbox {
                            TransformBox::ViewBox => (0.0, 0.0, p.ow, p.oh),
                            TransformBox::FillBox => node_ref_bbox(root, nd, false, p.ou, Some(&id_paths)).unwrap_or((0.0, 0.0, 0.0, 0.0)),
                            TransformBox::StrokeBox => node_ref_bbox(root, nd, true, p.ou, Some(&id_paths)).unwrap_or((0.0, 0.0, 0.0, 0.0)),
                        }
                    };
                    let nd_mut = node_at_mut(root, &p.path);
                    settle_transform_with_bbox(
                        nd_mut,
                        Some(bbox),
                        p.ow,
                        p.oh,
                        p.of,
                        p.orf,
                        p.ou,
                        &p.opt,
                        root_above.root_vw,
                        root_above.root_vh,
                    );
                    if p.move_after {
                        move_to_place_in(nd_mut, p.ow, p.oh, p.of, p.orf, root_above.root_vw, root_above.root_vh);
                    }
                    state[idx] = 2;
                    continue;
                }
                state[idx] = 1;
                rstack.push((idx, true));
                let root_path = &pending_bbox[idx].path;
                let mut seen: HashSet<Vec<usize>> = HashSet::new();
                seen.insert(root_path.clone());
                let mut scan: Vec<Vec<usize>> = Vec::new();
                let nd = node_at(root, root_path);
                if strip_ns(&nd.tag) == "use" {
                    if let Some(tid) = use_href_id(nd)
                        && let Some(tp) = id_paths.get(&tid)
                    {
                        scan.push(tp.clone());
                    }
                } else {
                    for i in (0..nd.children.len()).rev() {
                        let mut cp = root_path.clone();
                        cp.push(i);
                        scan.push(cp);
                    }
                }
                while let Some(cpath) = scan.pop() {
                    if !seen.insert(cpath.clone()) { continue; }
                    let cur = node_at(root, &cpath);
                    let ctag = strip_ns(&cur.tag);
                    if super::is_non_visual_tag(ctag) || ctag == "symbol"
                        || cur.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none"))
                    {
                        continue;
                    }
                    if let Some(&dep) = pending_idx.get(&cpath) && state[dep] == 0 {
                        rstack.push((dep, false));
                    }
                    if ctag == "use" {
                        if let Some(tid) = use_href_id(cur)
                            && let Some(tp) = id_paths.get(&tid)
                        {
                            scan.push(tp.clone());
                        }
                    } else if !SHAPES.contains(&ctag) {
                        for i in (0..cur.children.len()).rev() {
                            let mut cp = cpath.clone();
                            cp.push(i);
                            scan.push(cp);
                        }
                    }
                }
            }
        }
    }
}

const BLACK: &str = "rgb(0,0,0)";

const LINE: &str = "text-decoration";

/// The line words of `own` drawn over those of `above`: a line that an element says
/// stays under every letter inside it, whatever is said there (CSS Text Decoration 3,
/// 2.1: "propagated"), so `none` takes nothing away.
fn add_lines(above: Option<&String>, own: String) -> String {
    let words = |s: &str| s.split_ascii_whitespace().filter(|w| *w != "none").map(str::to_string).collect::<Vec<_>>();
    let (mut all, says) = (above.map(|a| words(a)).unwrap_or_default(), words(&own));
    if all.is_empty() { return own; }
    if says.iter().any(|w| !all.contains(w)) {
        all.extend(says);
        all.sort_unstable();
        all.dedup();
    }
    all.join(" ")
}

/// The lines these attributes say, `none` where they say none or nothing readable.
fn lines_said(raw: Option<&String>) -> String {
    raw.and_then(|v| super::normalize_css_presentation_value(LINE, super::trim_svg_ws(v), false, false)).unwrap_or_else(|| "none".into())
}

/// What a range of another program's text says of a line, as a range says it here, in
/// place of the text's: its own with all of those round it, or nothing.
fn say_lines(says: &mut HashMap<String, String>, here: &Above) {
    if let Some(own) = says.remove(LINE) && lines_said(Some(&own)) != "none" {
        says.extend(here.named.get(LINE).map(|all| (LINE.to_string(), all.clone())));
    }
}

/// Take what this node says over what is above it, each value made plain.
fn take_named(node: &mut XmlNode, here: &mut Above) {
    if let Some(v) = plain_size(node, here.font, here.root_font, here.root_vw, here.root_vh) { here.font = v; }
    let parent_keep = here.keep_spaces;
    let parent_drop_ws = here.drop_ws_only;
    let tag_ws = strip_ns(&node.tag);
    if matches!(tag_ws, "text" | "tspan" | "textPath") {
        here.in_text = true;
    }
    match node.attrs.get("xml:space").map(String::as_str) {
        Some("preserve") => {
            here.keep_spaces = true;
            here.drop_ws_only = false;
        }
        Some("default") => {
            here.keep_spaces = false;
            here.drop_ws_only = false;
        }
        _ => {}
    }
    let allow_css_ws = matches!(tag_ws, "text" | "tspan" | "textPath") || (tag_ws == "a" && here.in_text);
    if allow_css_ws {
        if let Some(ws) = node.attrs.get("white-space") {
            match super::trim_svg_ws(ws).to_ascii_lowercase().as_str() {
                "pre" => {
                    here.keep_spaces = true;
                    here.drop_ws_only = false;
                }
                "pre-wrap" | "break-spaces" => {
                    here.keep_spaces = true;
                    here.drop_ws_only = true;
                }
                "normal" | "nowrap" | "pre-line" | "initial" => {
                    here.keep_spaces = false;
                    here.drop_ws_only = false;
                }
                "inherit" | "unset" | "revert" => {
                    here.keep_spaces = parent_keep;
                    here.drop_ws_only = parent_drop_ws;
                }
                _ => {}
            }
        }
    }
    if let Some(vis) = node.attrs.get("visibility") {
        match super::trim_svg_ws(vis).to_ascii_lowercase().as_str() {
            "hidden" | "collapse" => here.hidden = true,
            "visible" | "initial" => here.hidden = false,
            _ => {}
        }
    }
    if let Some(cr) = node.attrs.get("clip-rule") {
        let s = super::trim_svg_ws(cr);
        if s.eq_ignore_ascii_case("evenodd") {
            here.clip_rule_evenodd = true;
        } else if s.eq_ignore_ascii_case("nonzero") || s.eq_ignore_ascii_case("initial") {
            here.clip_rule_evenodd = false;
        }
    }
    // The CSS step has said it as an attribute; a style is asked only where that step did not run.
    if allow_css_ws
        && !node.attrs.contains_key("white-space")
        && let Some(style) = node.attrs.get("style")
    {
        for decl in style.split(';') {
            let Some((raw_prop, raw_val)) = decl.split_once(':') else { continue };
            if !super::trim_svg_ws(raw_prop).eq_ignore_ascii_case("white-space") {
                continue;
            }
            match super::trim_svg_ws(raw_val).to_ascii_lowercase().as_str() {
                "pre" => {
                    here.keep_spaces = true;
                    here.drop_ws_only = false;
                }
                "pre-wrap" | "break-spaces" => {
                    here.keep_spaces = true;
                    here.drop_ws_only = true;
                }
                "normal" | "nowrap" | "pre-line" | "initial" => {
                    here.keep_spaces = false;
                    here.drop_ws_only = false;
                }
                "inherit" | "unset" | "revert" => {
                    here.keep_spaces = parent_keep;
                    here.drop_ws_only = parent_drop_ws;
                }
                _ => {}
            }
        }
    }
    let font = here.font;
    let root_font = here.root_font;
    let root_vw = here.root_vw;
    let root_vh = here.root_vh;
    for p in ["opacity", "fill-opacity", "stroke-opacity"] {
        if let Some(raw_op) = node.attrs.get(p).cloned() {
            let op_s = super::trim_svg_ws(&raw_op);
            if !matches!(op_s.to_ascii_lowercase().as_str(), "inherit" | "unset" | "revert" | "initial") {
                match super::parse_css_alpha(op_s) {
                    Some(v) => {
                        let clamped = v.clamp(0.0, 1.0);
                        if clamped != v || super::parse_svg_number_strict(op_s).is_none() {
                            node.attrs.insert(p.to_string(), clamped.to_string());
                        }
                    }
                    None => { node.attrs.remove(p); }
                }
            }
        }
    }
    remake_keep_pct(node, "stroke-width", font, root_font, root_vw, root_vh, true);
    remake_non_negative(node, "stroke-miterlimit", |s| {
        if is_css_calc(s) {
            super::parse_css_number(s).map(|v| v.max(1.0))
        } else {
            super::parse_svg_number_strict(s)
        }
    });
    remake_keep_pct(node, "stroke-dashoffset", font, root_font, root_vw, root_vh, false);
    if let Some(raw_da) = node.attrs.get("stroke-dasharray").cloned() {
        let da_s = super::trim_svg_ws(&raw_da);
        let da_low = da_s.to_ascii_lowercase();
        if !matches!(da_low.as_str(), "inherit" | "unset" | "revert" | "initial" | "none") {
            let mut changed = false;
            let parsed = super::split_comma_wsp(da_s)
                .filter(|toks| !toks.is_empty())
                .and_then(|toks| {
                    toks.into_iter()
                        .map(|t| {
                            if let Some(num) = t.strip_suffix('%') {
                                super::parse_svg_number_strict(num)
                                    .filter(|&v| v >= 0.0)
                                    .map(|_| t.to_string())
                            } else if is_css_calc(t) && t.contains('%') {
                                eval_css_calc(t, CalcMode::Length, 100.0, font, root_font, root_vw, root_vh, true, true, false)
                                    .map(|_| t.to_string())
                            } else {
                                if t.contains(|c: char| c.is_ascii_alphabetic()) {
                                    changed = true;
                                }
                                length_vp(t, f64::NAN, font, root_font, root_vw, root_vh, true)
                                    .filter(|&v| v >= 0.0)
                                    .map(|v| v.to_string())
                            }
                        })
                        .collect::<Option<Vec<String>>>()
                });
            match parsed {
                Some(each) => {
                    if changed {
                        node.attrs.insert("stroke-dasharray".into(), each.join(" "));
                    }
                }
                None => {
                    node.attrs.remove("stroke-dasharray");
                }
            }
        }
    }
    if let Some(raw_bs) = node.attrs.get("baseline-shift").cloned() {
        match super::normalize_css_presentation_value("baseline-shift", &raw_bs, false, false) {
            Some(norm) => { node.attrs.insert("baseline-shift".into(), norm); }
            None => { node.attrs.remove("baseline-shift"); }
        }
    }
    match node.attrs.get("alignment-baseline") {
        None => { here.ab = None; }
        Some(raw_ab) => {
            let ab_low = super::trim_svg_ws(raw_ab).to_ascii_lowercase();
            if ab_low == "inherit" {
                // Keep parent's computed alignment-baseline.
            } else if matches!(ab_low.as_str(), "auto" | "baseline" | "initial" | "unset" | "revert") {
                here.ab = None;
            } else {
                here.ab = super::normalize_css_presentation_value("alignment-baseline", raw_ab, false, false)
                    .filter(|n| !matches!(n.as_str(), "auto" | "baseline"));
            }
        }
    }
    if let Some(raw_fw) = node.attrs.get("font-weight").cloned() {
        let fw_s = super::trim_svg_ws(&raw_fw);
        let fw_low = fw_s.to_ascii_lowercase();
        if is_css_calc(fw_s) {
            match super::parse_css_font_weight_num(fw_s) {
                Some(norm) => { node.attrs.insert("font-weight".into(), norm); }
                None => { node.attrs.remove("font-weight"); }
            }
        } else if fw_low == "bolder" || fw_low == "lighter" {
            let parent_fw = here.named.get("font-weight").map(|s| super::trim_svg_ws(s)).unwrap_or("normal");
            let p_low = parent_fw.to_ascii_lowercase();
            let pw = if p_low == "bold" {
                700.0
            } else if p_low == "normal" || p_low.is_empty() {
                400.0
            } else {
                super::parse_svg_number_strict(parent_fw).filter(|v| v.is_finite()).unwrap_or(400.0)
            };
            let res_fw = if fw_low == "bolder" {
                if pw < 350.0 {
                    "400".to_string()
                } else if pw < 550.0 {
                    "700".to_string()
                } else if pw < 900.0 {
                    "900".to_string()
                } else {
                    parent_fw.to_string()
                }
            } else if pw < 100.0 {
                parent_fw.to_string()
            } else if pw < 550.0 {
                "100".to_string()
            } else if pw < 750.0 {
                "400".to_string()
            } else {
                "700".to_string()
            };
            node.attrs.insert("font-weight".into(), res_fw);
        }
    }
    for p in PAINT.iter().chain(FONT).copied().chain(["color"]) {
        let Some(v) = node.attrs.get(p).map(|v| super::trim_svg_ws(v)) else { continue };
        let low = v.to_ascii_lowercase();
        match low.as_str() {
            "inherit" | "unset" | "revert" => {}
            "initial" => { if p != LINE { here.named.remove(p); } }
            _ if p == "color" => {
                if low != "currentcolor" && is_valid_color_value(v) {
                    let resolved = if super::color4::color_uses_current_color(v) {
                        let parent_c = here.named.get("color").map(String::as_str).unwrap_or(BLACK);
                        resolve_color_current_color(v, parent_c)
                    } else {
                        v.to_string()
                    };
                    here.named.insert(p, resolved);
                }
            }
            _ => {
                let Some(norm) = super::normalize_css_presentation_value(p, v, false, false) else { continue };
                let norm = if p == LINE { add_lines(here.named.get(p), norm) } else { norm };
                here.named.insert(p, norm);
            }
        }
    }
    if let Some(raw_ls) = node.attrs.get("letter-spacing") {
        let t = super::trim_svg_ws(raw_ls);
        let low = t.to_ascii_lowercase();
        match low.as_str() {
            "inherit" | "unset" | "revert" => {}
            "normal" | "initial" => { here.ls = LetterSpacing::Normal; }
            _ => {
                if let Some(num) = t.strip_suffix('%') {
                    if let Some(pct) = super::parse_svg_number_strict(num) {
                        here.ls = if pct != 0.0 { LetterSpacing::Pct(pct) } else { LetterSpacing::Normal };
                    }
                } else if let Some(px) = length_vp(t, here.font, here.font, here.root_font, here.root_vw, here.root_vh, false) {
                    here.ls = if px != 0.0 { LetterSpacing::Px(px) } else { LetterSpacing::Normal };
                }
            }
        }
    }
}

/// The size of a node's letters inside `parent`'s, whose own size may not be known (NaN).
pub(super) fn own_size(attrs: &HashMap<String, String>, parent: f64, root_font: f64, root_vw: f64, root_vh: f64) -> f64 {
    attrs.get("font-size").and_then(|s| font_size_vp(s, parent, root_font, root_vw, root_vh)).unwrap_or(parent)
}

/// Resolve non-% length units on `prop` at this node while leaving valid `%`
/// tokens intact so inherited percentages resolve against each painted
/// element's own viewport diagonal (Row 724).
fn remake_keep_pct(node: &mut XmlNode, prop: &str, font: f64, root_font: f64, root_vw: f64, root_vh: f64, non_negative: bool) {
    if let Some(raw) = node.attrs.get(prop) {
        let s = super::trim_svg_ws(raw);
        if matches!(s.to_ascii_lowercase().as_str(), "inherit" | "unset" | "revert" | "initial") {
            return;
        }
        if let Some(num) = s.strip_suffix('%') {
            if super::parse_svg_number_strict(num).is_none_or(|v| non_negative && v < 0.0) {
                node.attrs.remove(prop);
            }
            return;
        }
        if is_css_calc(s) && s.contains('%') {
            if eval_css_calc(s, CalcMode::Length, 100.0, font, root_font, root_vw, root_vh, true, true, false).is_none() {
                node.attrs.remove(prop);
            }
            return;
        }
    }
    if non_negative {
        remake_non_negative(node, prop, |s| length_vp(s, f64::NAN, font, root_font, root_vw, root_vh, true));
    } else {
        remake(node, prop, |s| length_vp(s, f64::NAN, font, root_font, root_vw, root_vh, false));
    }
}

/// Resolve viewport-% tokens on stroke-width / stroke-dashoffset /
/// stroke-dasharray against the painted element's own viewport `diagonal`
/// (Row 724). Non-% values pass through unchanged.
fn resolve_stroke_pct(prop: &str, val: &str, diagonal: f64, font: f64, root_font: f64, root_vw: f64, root_vh: f64) -> String {
    if !diagonal.is_finite() || !val.contains('%') || !matches!(prop, "stroke-width" | "stroke-dashoffset" | "stroke-dasharray") {
        return val.to_string();
    }
    let non_neg = prop != "stroke-dashoffset";
    if prop == "stroke-dasharray" {
        let Some(toks) = super::split_comma_wsp(val).filter(|t| !t.is_empty()) else {
            return val.to_string();
        };
        let mut out = Vec::with_capacity(toks.len());
        for t in toks {
            if t.contains('%') {
                let Some(v) = length_vp(t, diagonal, font, root_font, root_vw, root_vh, true) else { return val.to_string(); };
                out.push(v.to_string());
            } else {
                out.push(t.to_string());
            }
        }
        return out.join(" ");
    }
    length_vp(val, diagonal, font, root_font, root_vw, root_vh, non_neg).map_or_else(|| val.to_string(), |v| v.to_string())
}

/// What a container of deep groups hands down when it is opened: a length that goes
/// by the size of its letters, `font`, is a number, for the child may have letters of
/// another size. Where `font` is not known (NaN) the words stay. Viewport-% tokens
/// in `stroke-dasharray` stay as `%` while sibling length tokens (`1em 20%`) still
/// settle against `font` (Row 724).
pub(super) fn carried(attr: &str, raw: &str, font: f64, root_font: f64, root_vw: f64, root_vh: f64) -> String {
    let words = super::split_comma_wsp(raw).unwrap_or_default();
    if attr == "stroke-dasharray" {
        if words.is_empty() || words.iter().all(|w| super::parse_svg_number_strict(w).is_some() || w.ends_with('%')) {
            return raw.to_string();
        }
        let mut out = Vec::with_capacity(words.len());
        for w in words {
            if let Some(num) = w.strip_suffix('%') {
                if super::parse_svg_number_strict(num).is_none_or(|v| v < 0.0) {
                    return raw.to_string();
                }
                out.push(w.to_string());
            } else if is_css_calc(w) && w.contains('%') {
                out.push(w.to_string());
            } else {
                let Some(v) = length_vp(w, f64::NAN, font, root_font, root_vw, root_vh, true) else { return raw.to_string(); };
                out.push(v.to_string());
            }
        }
        return out.join(" ");
    }
    if words.iter().all(|w| super::parse_svg_number_strict(w).is_some()) { return raw.to_string(); }
    let sizes: Option<Vec<f64>> = match attr {
        "font-size" => font.is_finite().then(|| vec![font]),
        "stroke-width" | "stroke-dashoffset" | "letter-spacing" => {
            if is_css_calc(raw) && raw.contains('%') {
                return raw.to_string();
            }
            length_vp(raw, f64::NAN, font, root_font, root_vw, root_vh, attr == "stroke-width").map(|v| vec![v])
        }
        _ => None,
    };
    sizes.map_or_else(|| raw.to_string(), |v| v.iter().map(f64::to_string).collect::<Vec<_>>().join(" "))
}

/// Make the size of a node's letters a number, inside `parent`'s.
fn plain_size(node: &mut XmlNode, parent: f64, root_font: f64, root_vw: f64, root_vh: f64) -> Option<f64> {
    let s = node.attrs.remove("font-size")?;
    let t = super::trim_svg_ws(&s);
    let v = font_size_vp(t, parent, root_font, root_vw, root_vh)?;
    node.attrs.insert("font-size".into(), plain(t, v));
    Some(v)
}

/// The spelling of a value: the file's own when it was a number already.
fn plain(said: &str, v: f64) -> String {
    if super::parse_svg_number_strict(said).is_some() { said.to_string() } else { v.to_string() }
}

/// Where a gradient or a mask stands, all of it, as numbers: parts of the box, or lengths
/// on the page it is written in, where a percentage is a part of that page. A unit is a
/// unit on the box too (`.5px` is half of it). What can not be read is as if it were not
/// said.
fn settle_place(node: &mut XmlNode, tag: &str, here: &Above) {
    let units = node.attrs.get(if tag == "mask" { "maskUnits" } else { "gradientUnits" });
    let by_page = units.is_some_and(|v| v == "userSpaceOnUse");
    let (wide, tall) = if by_page { (here.wide, here.tall) } else { (1.0, 1.0) };
    let round = ((wide * wide + tall * tall) / 2.0).sqrt();
    let places: &[(&str, f64, &str)] = match tag {
        "mask" => &[("x", wide, "-10%"), ("y", tall, "-10%"), ("width", wide, "120%"), ("height", tall, "120%")],
        "linearGradient" => &[("x1", wide, "0%"), ("y1", tall, "0%"), ("x2", wide, "100%"), ("y2", tall, "0%")],
        _ => &[("cx", wide, "50%"), ("cy", tall, "50%"), ("r", round, "50%"),
            ("fx", wide, "50%"), ("fy", tall, "50%"), ("fr", round, "0%")],
    };
    for &(p, whole, unsaid) in places {
        let said = node.attrs.get(p);
        // The focus is at the middle of the circle unless it is said.
        if said.is_none() && p.starts_with('f') { continue; }
        let read = |s: &str| length_vp(s, whole, here.font, here.root_font, here.root_vw, here.root_vh, false);
        let v = said.and_then(|s| read(s)).or_else(|| read(unsaid)).unwrap_or(0.0);
        node.attrs.insert(p.into(), v.to_string());
    }
}

/// How far along its path a text begins: a length as a number, and a sum with a percentage
/// in it as a percentage, for here both its path and its units are known. With a
/// `pathLength` a length is a part of that. Where no length can be told (a `pathLength` of
/// 0, or none that can be read) the sum is a percentage only if it has no length in it.
fn settle_start_offset(tp: &mut XmlNode, here: &Above) {
    let Some(raw) = tp.attrs.get("startOffset") else { return };
    let read = |whole: f64| length_vp(raw, whole, here.font, here.root_font, here.root_vw, here.root_vh, false);
    let settled = if !raw.contains('%') {
        read(0.0).map(|v| v.to_string())
    } else if is_css_calc(raw) {
        let mut whole = tp.attrs.get(TEXTPATH_PATH_LENGTH_ATTR)
            .map_or(-1.0, |s| super::parse_svg_number_strict(trim_svg_ws(s)).unwrap_or(0.0));
        if whole < 0.0 {
            whole = crate::geometry::measure::path_length(&super::text_path_commands(tp)) / here.unit;
        }
        let told = whole > 0.0 && whole.is_finite();
        if !told { whole = 1.0; }
        match read(0.0) {
            Some(v) if !told && v != 0.0 => Some(v.to_string()),
            _ => read(whole).map(|v| {
                let share = v / whole * 100.0;
                if share.is_finite() { format!("{share}%") } else { v.to_string() }
            }),
        }
    } else {
        None
    };
    if let Some(s) = settled { tp.attrs.insert("startOffset".into(), s); }
}

/// Give each gradient what its `href` hands down while an `em` is still an `em`: it goes by
/// the letters of the gradient that paints, not of the one that said it.
fn settle_gradient_hrefs(root: &mut XmlNode) {
    let mut found = HashMap::new();
    super::collect_std_gradients(root, None, &mut found);
    if found.is_empty() { return; }
    super::resolve_std_gradient_hrefs(&mut found);
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(strip_ns(&node.tag), "linearGradient" | "radialGradient")
            && let Some(def) = node.attrs.get("id").and_then(|id| found.get(id))
        {
            for k in super::STD_GRADIENT_INHERITED {
                if let Some(v) = def.attrs.get(*k) {
                    node.attrs.entry((*k).to_string()).or_insert_with(|| v.clone());
                }
            }
        }
        stack.extend(node.children.iter_mut());
    }
}

fn remake(node: &mut XmlNode, p: &str, read: impl Fn(&str) -> Option<f64>) {
    remake_checked(node, p, read, false);
}

fn remake_non_negative(node: &mut XmlNode, p: &str, read: impl Fn(&str) -> Option<f64>) {
    remake_checked(node, p, read, true);
}

fn remake_checked(node: &mut XmlNode, p: &str, read: impl Fn(&str) -> Option<f64>, non_negative: bool) {
    let Some(s) = node.attrs.get(p).map(|s| super::trim_svg_ws(s).to_string()) else { return };
    if matches!(s.to_ascii_lowercase().as_str(), "inherit" | "unset" | "revert" | "initial") {
        return;
    }
    if let Some(plain) = super::parse_svg_number_strict(&s) {
        if non_negative && plain < 0.0 {
            node.attrs.remove(p);
        }
        return;
    }
    match read(&s).filter(|&v| !non_negative || v >= 0.0) {
        Some(v) => { node.attrs.insert(p.to_string(), v.to_string()); }
        None => { node.attrs.remove(p); }
    }
}

/// Every length a shape is placed by, in user units.
fn plain_lengths(node: &mut XmlNode, here: &Above) {
    let diagonal = ((here.wide * here.wide + here.tall * here.tall) / 2.0).sqrt();
    for p in ["x", "cx", "x1", "x2"] {
        remake(node, p, |s| length_vp(s, here.wide, here.font, here.root_font, here.root_vw, here.root_vh, false));
    }
    for p in ["width", "rx"] {
        remake(node, p, |s| length_vp(s, here.wide, here.font, here.root_font, here.root_vw, here.root_vh, true));
    }
    for p in ["y", "cy", "y1", "y2"] {
        remake(node, p, |s| length_vp(s, here.tall, here.font, here.root_font, here.root_vw, here.root_vh, false));
    }
    for p in ["height", "ry"] {
        remake(node, p, |s| length_vp(s, here.tall, here.font, here.root_font, here.root_vw, here.root_vh, true));
    }
    remake(node, "r", |s| length_vp(s, diagonal, here.font, here.root_font, here.root_vw, here.root_vh, true));
}

/// A rectangle or ellipse that names one radius (or `auto` or a negative
/// value for the other) has both (SVG 2 §10.3/§10.5, Row 591b).
fn both_corners(node: &mut XmlNode) {
    for p in ["rx", "ry"] {
        if node.attrs.get(p).and_then(|s| super::parse_svg_number(s)).is_some_and(|v| v < 0.0) {
            node.attrs.remove(p);
        }
    }
    match (node.attrs.get("rx").cloned(), node.attrs.get("ry").cloned()) {
        (Some(v), None) => { node.attrs.insert("ry".into(), v); }
        (None, Some(v)) => { node.attrs.insert("rx".into(), v); }
        _ => {}
    }
}

fn resolve_color_current_color(val: &str, current: &str) -> String {
    let t = trim_svg_ws(val);
    if t.eq_ignore_ascii_case("currentcolor") {
        return current.to_string();
    }
    if !super::color4::color_uses_current_color(t) {
        return val.to_string();
    }
    let cur_css = super::color4::parse_css_color4_raw(current, None).unwrap_or(super::color4::BLACK_CSS);
    if let Some(res) = super::color4::parse_css_color4_raw(t, Some(cur_css)) {
        if let Some(formatted) = super::color4::format_css_color4(res) {
            return formatted;
        }
    }
    val.to_string()
}

fn paint_uses_current_color(val: &str) -> bool {
    let t = trim_svg_ws(val);
    if let Some((_, _, rest)) = super::split_paint_url(t) {
        return super::color4::color_uses_current_color(rest);
    }
    super::color4::color_uses_current_color(t)
}

fn resolve_paint_current_color(val: &str, current: &str) -> String {
    let t = trim_svg_ws(val);
    if let Some((head, _, rest)) = super::split_paint_url(t) {
        if super::color4::color_uses_current_color(rest) {
            return format!("{head} {}", resolve_color_current_color(rest, current));
        }
        return val.to_string();
    }
    if super::color4::color_uses_current_color(t) {
        return resolve_color_current_color(t, current);
    }
    val.to_string()
}

/// Write on a node what it takes from above, for the properties it reads.
fn write_named(
    node: &mut XmlNode,
    named: &HashMap<&'static str, String>,
    which: &[&str],
    diagonal: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
) {
    let current = named.get("color").map(String::as_str).unwrap_or(BLACK);
    for p in which {
        match named.get(p) {
            Some(v) if paint_uses_current_color(v) => { node.attrs.insert(p.to_string(), resolve_paint_current_color(v, current)); }
            Some(v) => { node.attrs.insert(p.to_string(), resolve_stroke_pct(p, v, diagonal, font, root_font, root_vw, root_vh)); }
            None => { node.attrs.remove(*p); }
        }
    }
}

fn ellipse_perimeter(rx: f64, ry: f64) -> f64 {
    if rx <= 0.0 || ry <= 0.0 {
        return 0.0;
    }
    if (rx - ry).abs() <= 1e-12 {
        return 2.0 * std::f64::consts::PI * rx;
    }
    let n = 64;
    let dt = (std::f64::consts::PI * 0.5) / (n as f64);
    let mut total = 0.0;
    for i in 0..n {
        let t = (i as f64 + 0.5) * dt;
        total += (rx * t.sin()).hypot(ry * t.cos());
    }
    4.0 * total * dt
}

fn cubic_arc_length(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64)) -> f64 {
    let n = 32;
    let dt = 1.0 / (n as f64);
    let mut total = 0.0;
    for i in 0..n {
        let t = (i as f64 + 0.5) * dt;
        let mt = 1.0 - t;
        let dx = 3.0 * mt * mt * (p1.0 - p0.0) + 6.0 * mt * t * (p2.0 - p1.0) + 3.0 * t * t * (p3.0 - p2.0);
        let dy = 3.0 * mt * mt * (p1.1 - p0.1) + 6.0 * mt * t * (p2.1 - p1.1) + 3.0 * t * t * (p3.1 - p2.1);
        total += dx.hypot(dy);
    }
    total * dt
}

fn shape_path_length_user_units(node: &XmlNode, tag: &str, unit: f64) -> Option<f64> {
    let get = |k: &str| node.attrs.get(k).and_then(|s| Numbers::new(s).next_here()).unwrap_or(0.0);
    match tag {
        "line" => {
            let (x1, y1, x2, y2) = (get("x1"), get("y1"), get("x2"), get("y2"));
            Some((x2 - x1).hypot(y2 - y1))
        }
        "rect" => {
            let (w, h) = (get("width").max(0.0), get("height").max(0.0));
            if w <= 0.0 || h <= 0.0 {
                return Some(0.0);
            }
            let rx = get("rx").max(0.0).min(w * 0.5);
            let ry = get("ry").max(0.0).min(h * 0.5);
            if rx <= 0.0 || ry <= 0.0 {
                Some(2.0 * (w + h))
            } else {
                Some(2.0 * (w - 2.0 * rx) + 2.0 * (h - 2.0 * ry) + ellipse_perimeter(rx, ry))
            }
        }
        "circle" => Some(2.0 * std::f64::consts::PI * get("r").max(0.0)),
        "ellipse" => Some(ellipse_perimeter(get("rx").max(0.0), get("ry").max(0.0))),
        "polyline" | "polygon" => {
            let nums = Numbers::new(node.attrs.get("points").map(String::as_str).unwrap_or("")).points_list();
            let n_pts = nums.len() / 2;
            if n_pts < 2 {
                return Some(0.0);
            }
            let mut total = 0.0;
            for i in 0..(n_pts - 1) {
                total += (nums[2 * (i + 1)] - nums[2 * i]).hypot(nums[2 * (i + 1) + 1] - nums[2 * i + 1]);
            }
            if tag == "polygon" {
                total += (nums[0] - nums[2 * (n_pts - 1)]).hypot(nums[1] - nums[2 * (n_pts - 1) + 1]);
            }
            Some(total)
        }
        "path" => {
            let cmds = parse_path_d(node.attrs.get("d").map(String::as_str).unwrap_or(""));
            if cmds.is_empty() {
                return Some(0.0);
            }
            let inv = if unit > 0.0 { 1.0 / unit } else { 1.0 };
            let (_, subpaths) = path_fill_and_subpaths(&cmds, inv);
            let mut total = 0.0;
            for (segs, _, _, _) in &subpaths {
                for seg in segs {
                    match *seg {
                        StrokeSeg::Line(a, b) => total += (b.0 - a.0).hypot(b.1 - a.1),
                        StrokeSeg::Cubic(p0, p1, p2, p3) => total += cubic_arc_length(p0, p1, p2, p3),
                    }
                }
            }
            Some(total)
        }
        _ => None,
    }
}

/// Scale the dashes by `actual_length / pathLength`. A length of nothing, which is also
/// what one that is no number says, makes the first dash endless: the line is solid.
/// One below nothing counts as not said.
fn settle_path_length(node: &mut XmlNode, tag: &str, unit: f64) {
    let Some(raw_pl) = node.attrs.get("pathLength").cloned() else { return };
    let Some(raw_da) = node.attrs.get("stroke-dasharray").cloned() else { return };
    let da_trim = trim_svg_ws(&raw_da);
    if da_trim.is_empty() || da_trim.eq_ignore_ascii_case("none") {
        return;
    }
    let mut s_pl = trim_svg_ws(&raw_pl);
    if let Some(pre) = s_pl.strip_suffix(',') {
        s_pl = trim_svg_ws(pre);
    }
    let pl = parse_svg_number_strict(s_pl).unwrap_or(0.0);
    if pl == 0.0 {
        node.attrs.insert("stroke-dasharray".into(), "none".into());
        return;
    }
    if pl < 0.0 {
        return;
    }
    let Some(actual) = shape_path_length_user_units(node, tag, unit).filter(|v| v.is_finite() && *v > 0.0) else {
        return;
    };
    let scale = actual / pl;
    if !scale.is_finite() || scale <= 0.0 {
        return;
    }
    if let Some(toks) = super::split_comma_wsp(&raw_da).filter(|t| !t.is_empty()) {
        let mut scaled = Vec::with_capacity(toks.len());
        let mut ok = true;
        for t in toks {
            if let Some(v) = parse_svg_number_strict(t) {
                scaled.push((v * scale).to_string());
            } else {
                ok = false;
                break;
            }
        }
        if ok && !scaled.is_empty() {
            node.attrs.insert("stroke-dasharray".into(), scaled.join(" "));
        }
    }
    if let Some(raw_do) = node.attrs.get("stroke-dashoffset").cloned() {
        if let Some(v) = parse_svg_number_strict(trim_svg_ws(&raw_do)) {
            node.attrs.insert("stroke-dashoffset".into(), (v * scale).to_string());
        }
    }
}

/// SVG `systemLanguage` conditional processing attribute (matches English locale `en` / `en-*`).
fn system_language_ok(node: &XmlNode) -> bool {
    let Some(raw) = node.attrs.get("systemLanguage") else {
        return true;
    };
    raw.split(',').any(|part| {
        let tag = trim_svg_ws(part).to_ascii_lowercase();
        tag == "en" || tag.starts_with("en-")
    })
}

/// What a browser asks of an element before it draws it: a language it reads and an
/// extension it knows. Asked of what is drawn alone: a clip, a mask, a gradient, a
/// marker, a pattern and `<defs>` work whatever they say.
pub(super) fn conditions_met(node: &XmlNode) -> bool {
    let t = strip_ns(&node.tag);
    let drawn = SHAPES.contains(&t)
        || ["image", "g", "a", "switch", "svg", "symbol", "use", "foreignObject", "text", "tspan", "textPath"].contains(&t);
    if !drawn {
        return true;
    }
    if let Some(raw) = node.attrs.get("requiredExtensions") {
        let mut names = raw.split(super::is_svg_ws_char).filter(|n| !n.is_empty()).peekable();
        if names.peek().is_none()
            || names.any(|n| n != super::XHTML_NS && n != "http://www.w3.org/1998/Math/MathML")
        {
            return false;
        }
    }
    system_language_ok(node)
}

/// The child a `<switch>` draws: the first this app can read. What asks for a language
/// or an extension that is not here has been set aside (`set_aside_undrawn`).
pub(super) fn first_drawn(children: &[XmlNode]) -> Option<usize> {
    children.iter().position(|c| {
        let t = strip_ns(&c.tag);
        SHAPES.contains(&t) || ["g", "a", "switch", "svg", "use", "text"].contains(&t)
    })
}

/// Turn opened `<use>` `<symbol>` copies into `<svg>` or `<g>` after CSS
/// shadow-tree re-resolution, post-order so inner symbols settle before outer
/// ones call `asks_its_box`.
fn box_opened_symbols(root: &mut XmlNode) {
    enum Step {
        Enter(XmlNode),
        Exit,
    }
    let owned = std::mem::replace(
        root,
        XmlNode { tag: String::new(), attrs: HashMap::new(), children: Vec::new(), text: String::new() },
    );
    let mut out_stack: Vec<XmlNode> = Vec::new();
    let mut work: Vec<Step> = vec![Step::Enter(owned)];
    while let Some(step) = work.pop() {
        match step {
            Step::Enter(mut node) => {
                let children = std::mem::take(&mut node.children);
                out_stack.push(node);
                work.push(Step::Exit);
                for child in children.into_iter().rev() {
                    work.push(Step::Enter(child));
                }
            }
            Step::Exit => {
                let mut finished = out_stack.pop().unwrap();
                if finished.attrs.contains_key(OPENED)
                    && finished.children.len() == 1
                    && strip_ns(&finished.children[0].tag) == "symbol"
                {
                    let copy = &mut finished.children[0];
                    let sized = copy.attrs.contains_key(USE_WIDTH)
                        || copy.attrs.contains_key(USE_HEIGHT)
                        || copy.attrs.contains_key("width")
                        || copy.attrs.contains_key("height");
                    let has_box_attr = copy.attrs.contains_key("viewBox")
                        || copy.attrs.contains_key("x")
                        || copy.attrs.contains_key("y");
                    let cuts = super::nested_svg_clips(&copy.attrs);
                    let soft_cut = !has_box_attr && !sized && cuts;
                    // A symbol with a box is a drawing in a drawing, as large as the use
                    // says (Row 592a): a `viewBox`, which scales it, or a size that cuts
                    // it. A size that does neither is no box: many programs write each
                    // letter `width="100%" height="100%"` of a symbol that is `visible`,
                    // and that letter is one shape, not a shape in a group.
                    let boxed = has_box_attr || (sized && (cuts || asks_its_box(copy)));
                    copy.tag = if boxed { "svg" } else { "g" }.into();
                    if soft_cut {
                        copy.attrs.insert(SOFT_VP_CLIP.into(), String::new());
                    }
                    if !boxed {
                        copy.attrs.remove(USE_WIDTH);
                        copy.attrs.remove(USE_HEIGHT);
                    }
                }
                if let Some(parent) = out_stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    *root = finished;
                    return;
                }
            }
        }
    }
}

/// Whether something in a symbol is measured by the symbol's own box: a
/// soft-clipped inner symbol, a viewport-dependent percentage, or a nested
/// `<svg>` whose `width` or `height` is missing or not a length.
fn asks_its_box(root: &XmlNode) -> bool {
    const NON_VP_PCT_ATTRS: [&str; 12] = [
        "fill", "stroke", "opacity", "fill-opacity", "stroke-opacity",
        "stop-color", "stop-opacity", "color", "flood-color", "flood-opacity",
        "lighting-color", "style",
    ];
    let mut stack: Vec<&XmlNode> = root.children.iter().collect();
    while let Some(n) = stack.pop() {
        if n.attrs.contains_key(SOFT_VP_CLIP) {
            return true;
        }
        if n.attrs.iter().any(|(k, v)| !NON_VP_PCT_ATTRS.contains(&k.as_str()) && v.contains('%')) {
            return true;
        }
        if strip_ns(&n.tag) == "svg"
            && [("width", USE_WIDTH), ("height", USE_HEIGHT)].iter().any(|&(p, up)| {
                ![up, p].iter().any(|&attr| {
                    n.attrs
                        .get(attr)
                        .and_then(|v| length_vp(v, 1.0, 16.0, 16.0, 300.0, 150.0, true))
                        .is_some_and(|v| v >= 0.0)
                })
            })
        {
            return true;
        }
        stack.extend(n.children.iter());
    }
    false
}

/// `(align, slices)` for `preserveAspectRatio`; values outside SVG's grammar
/// fall back to `("xMidYMid", false)`.
fn aspect_words(said: Option<&str>) -> (&'static str, bool) {
    const ALIGNS: [&str; 10] = [
        "none",
        "xMinYMin", "xMidYMin", "xMaxYMin",
        "xMinYMid", "xMidYMid", "xMaxYMid",
        "xMinYMax", "xMidYMax", "xMaxYMax",
    ];
    let is_ws = |c: char| matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0c');
    let Some(s) = said else { return ("xMidYMid", false) };
    let s = s.trim_matches(is_ws);
    let Some((align, rest)) = ALIGNS.iter().find_map(|&a| s.strip_prefix(a).map(|r| (a, r))) else {
        return ("xMidYMid", false);
    };
    let rest = rest.trim_start_matches(is_ws);
    match rest {
        "" | "meet" => (align, false),
        "slice" => (align, true),
        _ => ("xMidYMid", false),
    }
}

pub(super) fn inner_svg_viewport(
    attrs: &HashMap<String, String>,
    parent_w: f64,
    parent_h: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
) -> (Option<String>, f64, f64, Option<[f64; 4]>) {
    let side = |p: &str, use_p: Option<&str>, whole: f64, or: f64| {
        let clamp = matches!(p, "width" | "height");
        let parse_one = |attr: &str| {
            attrs
                .get(attr)
                .and_then(|v| length_vp(v, whole, font, root_font, root_vw, root_vh, clamp))
                .filter(|&v| !clamp || v >= 0.0)
        };
        use_p.and_then(|u| parse_one(u)).or_else(|| parse_one(p)).unwrap_or(or)
    };
    let (x, y) = (side("x", None, parent_w, 0.0), side("y", None, parent_h, 0.0));
    let (w, h) = (
        side("width", Some(USE_WIDTH), parent_w, parent_w),
        side("height", Some(USE_HEIGHT), parent_h, parent_h),
    );
    let (mut sx, mut sy, mut tx, mut ty) = (1.0, 1.0, x, y);
    let (mut cw, mut ch) = (w, h);
    if let Some([bx, by, bw, bh]) = view_box_attrs(attrs) {
        (sx, sy) = (w / bw, h / bh);
        let (fit, slices) = aspect_words(attrs.get("preserveAspectRatio").map(String::as_str));
        if fit != "none" {
            let s = if slices { sx.max(sy) } else { sx.min(sy) };
            (sx, sy) = (s, s);
        }
        let share = |min: &str, max: &str| if fit.contains(min) { 0.0 } else if fit.contains(max) { 1.0 } else { 0.5 };
        tx = x - bx * sx + (w - bw * sx) * share("xMin", "xMax");
        ty = y - by * sy + (h - bh * sy) * share("YMin", "YMax");
        (cw, ch) = (bw, bh);
    }
    let tf = ((sx, sy, tx, ty) != (1.0, 1.0, 0.0, 0.0))
        .then(|| format!("matrix({sx},0,0,{sy},{tx},{ty})"));
    let clip = (w > 0.0 && h > 0.0 && sx > 0.0 && sy > 0.0)
        .then(|| [(x - tx) / sx, (y - ty) / sy, w / sx, h / sy]);
    (tf, cw, ch, clip)
}

/// A drawing in a drawing is a group, moved to its place, scaled so its
/// `viewBox` fits (SVG 1.1 §7.8), and clipped to its viewport edges unless
/// `overflow="visible"` (SVG 1.1 §14.3.3, Row 592a).
fn open_inner_drawing(node: &mut XmlNode, here: &mut Above) {
    let (tf, cw, ch, clip) = inner_svg_viewport(&node.attrs, here.wide, here.tall, here.font, here.root_font, here.root_vw, here.root_vh);
    node.attrs.remove(USE_WIDTH);
    node.attrs.remove(USE_HEIGHT);
    let clips = here.overflow_clips;
    node.tag = "g".into();
    (here.wide, here.tall) = (cw, ch);
    if let Some(m) = tf {
        let outer = node.attrs.get("transform").map(|t| format!("{t} ")).unwrap_or_default();
        node.attrs.insert("transform".into(), format!("{outer}{m}"));
    }
    if clips {
        match clip {
            Some([cx, cy, rw, rh]) => {
                node.attrs.insert(VP_CLIP.into(), format!("{cx} {cy} {rw} {rh}"));
            }
            None => {
                node.attrs.insert(VP_CLIP.into(), "empty".into());
            }
        }
    } else {
        node.attrs.remove(VP_CLIP);
    }
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

/// Letters in a row that say the same things. `bare` letters stand beside the
/// tspans, in none.
#[derive(Clone)]
struct Run {
    attrs: HashMap<String, String>,
    named: HashMap<&'static str, String>,
    text: String,
    bare: bool,
    keep_spaces: bool,
    drop_ws_only: bool,
    at: Place,
    font: f64,
    hidden: bool,
    ab: Option<String>,
    rot_ancestors: Vec<usize>,
}

/// Where a file puts the first letter after it: at a place, or a step from
/// where the letters before it end.
#[derive(Clone, Copy, Default)]
struct Place {
    x: Option<f64>,
    y: Option<f64>,
    dx: f64,
    dy: f64,
    /// Dominant-baseline shift applied to every absolute `y` in the text.
    dom: f64,
}

impl Place {
    fn take_pending(&mut self) -> Place {
        Place {
            x: self.x.take(),
            y: self.y.take(),
            dx: std::mem::take(&mut self.dx),
            dy: std::mem::take(&mut self.dy),
            dom: 0.0,
        }
    }
}

/// Letters from one place on.
struct Line {
    x: f64,
    y: f64,
    runs: Vec<Run>,
}

/// Whether a text is spelled as this app spells one, letters and all. Its
/// words are then taken as they are: the flat text of an old file does not say
/// that its double spaces and its line ends are meant.
fn is_ours(node: &XmlNode, here: &Above) -> bool {
    !here.hidden
        && here.ab.is_none()
        && !here.named.contains_key("dominant-baseline")
        && !here.named.contains_key("direction")
        && here.named.get("paint-order").map(String::as_str) != Some("stroke")
        && is_our_text(node)
}

/// What [`is_ours`] asks of the text itself. The open notice asks it too, with
/// what stands above the text as it knows it.
pub(super) fn is_our_text(node: &XmlNode) -> bool {
    if node.attrs.contains_key("visibility") || node.attrs.contains_key("alignment-baseline") {
        return false;
    }
    if !(FOUR.iter().all(|p| node.attrs.contains_key(*p))
        && paints_as_we_do(node)
        && !node.attrs.contains_key("class")
        && node.attrs.get("style").is_none_or(|s| kept::is_our_text_style(s)))
    {
        return false;
    }
    let mut has_tp = false;
    let mut stack: Vec<&XmlNode> = node.children.iter().collect();
    while let Some(c) = stack.pop() {
        match strip_ns(&c.tag) {
            "textPath" => {
                has_tp = true;
                if c.attrs.contains_key("visibility")
                    || c.attrs.contains_key("dominant-baseline")
                    || c.attrs.contains_key("alignment-baseline")
                    || c.attrs.contains_key("baseline-shift")
                    || c.attrs.contains_key("direction")
                    || c.attrs.contains_key("text-anchor")
                {
                    return false;
                }
                stack.extend(c.children.iter());
            }
            "tspan" | "a" => {
                if c.attrs.contains_key("visibility")
                    || c.attrs.contains_key("alignment-baseline")
                    || c.attrs.contains_key("direction")
                    || c.attrs.contains_key("text-anchor")
                    || c.attrs.contains_key("dominant-baseline")
                    || (strip_ns(&c.tag) == "a" && c.attrs.contains_key("baseline-shift"))
                {
                    return false;
                }
                stack.extend(c.children.iter());
            }
            _ => {}
        }
    }
    if has_tp && (node.attrs.contains_key("x") || node.attrs.contains_key("y")) {
        return false;
    }
    is_number(node, "x", "") && is_number(node, "y", "") && !node.attrs.contains_key("dx") && !node.attrs.contains_key("dy")
        && is_number(node, "letter-spacing", "em") && is_number(node, "line-height", "pt")
        && our_tspans(node)
}

/// Whether a text or a tspan says its paint in the form our own writer gives
/// it: no `currentColor`, no word of CSS, no unit.
fn paints_as_we_do(node: &XmlNode) -> bool {
    let our_paint = |v: &str| {
        v == "none"
            || (v.starts_with("url(#") && !paint_uses_current_color(v))
            || (v.starts_with("rgb") && !v.contains([' ', '%']))
    };
    let one_of = |p: &str, words: &[&str]| node.attrs.get(p).is_none_or(|v| words.contains(&v.as_str()));
    ["fill", "stroke"].iter().all(|p| node.attrs.get(*p).is_none_or(|v| our_paint(v)))
        && ["fill-opacity", "stroke-width", "stroke-opacity", "stroke-miterlimit", "stroke-dashoffset"].iter().all(|p| is_number(node, p, ""))
        && node.attrs.get("stroke-dasharray").is_none_or(|v| v == "none" || v.split(',').all(|n| super::parse_svg_number_strict(n).is_some()))
        && one_of("stroke-linecap", &["butt", "round", "square"])
        && one_of("stroke-linejoin", &["miter", "round", "bevel"])
}

/// Whether the tspans, a text's own or those along its path, say what they say
/// as this app does (TSPAN.md): one beside the other and none in another, with
/// no `style` but our own `text-transform`, and a stroke's properties only
/// beside a stroke.
fn our_tspans(root: &XmlNode) -> bool {
    let held = root.children.iter().filter(|t| strip_ns(&t.tag) == "textPath").flat_map(|t| t.children.iter());
    root.children.iter().chain(held).filter(|c| strip_ns(&c.tag) == "tspan").all(|c| {
        is_number(c, "letter-spacing", "em")
            && is_number(c, "line-height", "")
            && (is_number(c, "baseline-shift", "pt") || is_number(c, "baseline-shift", ""))
            && paints_as_we_do(c)
            && c.attrs.get("style").is_none_or(|s| kept::is_our_tspan_style(s))
            && !c.attrs.contains_key("class")
            && (c.attrs.contains_key("stroke") || !STROKE_PROPS.iter().any(|p| c.attrs.contains_key(*p)))
            && !c.children.iter().any(|k| matches!(strip_ns(&k.tag), "tspan" | "a"))
    })
}

/// Whether a node says nothing for `p`, or a number and then `unit`.
fn is_number(node: &XmlNode, p: &str, unit: &str) -> bool {
    node.attrs.get(p).is_none_or(|v| v.strip_suffix(unit).is_some_and(|v| super::parse_svg_number_strict(v).is_some()))
}

const SPAN_LOOKS: &[&str] = &[
    "font-family", "font-size", "font-weight", "font-style",
    "font-variant", "letter-spacing", "line-height",
    "baseline-shift", "text-decoration", "text-transform",
    "text-rendering",
];

fn is_display_none(node: &XmlNode) -> bool {
    node.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none"))
}

/// Iterative check for any non-display:none `<textPath>` directly inside
/// `<text>` or inside `<a>` descendants (never inside `<tspan>`).
fn text_has_visible_textpath(node: &XmlNode) -> bool {
    let mut stack: Vec<&XmlNode> = node.children.iter().collect();
    while let Some(ch) = stack.pop() {
        if strip_ns(&ch.tag) == TEXT || is_display_none(ch) {
            continue;
        }
        match strip_ns(&ch.tag) {
            "textPath" => return true,
            "a" => stack.extend(ch.children.iter()),
            _ => {}
        }
    }
    false
}

/// Half the font height of Helvetica, Times, and Courier in Chrome 159 (40->23, 80->46, 120->69).
const BS_SUPER_SUB_RATIO: f64 = 0.575;

fn settle_bs_px(raw: Option<&str>, here: &Above) -> f64 {
    let Some(raw) = raw else { return 0.0 };
    let s = trim_svg_ws(raw).to_ascii_lowercase();
    match s.as_str() {
        "" | "baseline" | "initial" | "inherit" | "unset" | "revert" => 0.0,
        "super" => here.font * BS_SUPER_SUB_RATIO,
        "sub" => -here.font * BS_SUPER_SUB_RATIO,
        _ => length_vp(&s, here.font, here.font, here.root_font, here.root_vw, here.root_vh, false)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0),
    }
}

/// Whether a `<text>` holding a `<textPath>` has only one direct visible
/// `<textPath>` and no sibling text, `<tspan>`, or `<a>`.
fn text_is_single_plain_textpath(node: &XmlNode) -> bool {
    let mut tp_count = 0usize;
    for ch in &node.children {
        let tag = strip_ns(&ch.tag);
        if tag == TEXT {
            if !ch.text.is_empty() {
                return false;
            }
            continue;
        }
        if is_display_none(ch) {
            return false;
        }
        match tag {
            "textPath" => {
                tp_count += 1;
                if tp_count > 1 {
                    return false;
                }
            }
            "tspan" | "a" => return false,
            _ => {}
        }
    }
    tp_count == 1
}

fn resolve_line_height_px(raw: &str, font: f64, root_font: f64, root_vw: f64, root_vh: f64) -> Option<f64> {
    let s = super::trim_svg_ws(raw);
    if s.is_empty() || s.eq_ignore_ascii_case("normal") {
        return None;
    }
    if is_css_calc(s) {
        if let Some(num) = eval_css_calc(s, CalcMode::Number, 0.0, font, root_font, root_vw, root_vh, false, false, false) {
            return Some(num.max(0.0) * font);
        }
        return eval_css_calc(s, CalcMode::Length, font, font, root_font, root_vw, root_vh, false, true, false)
            .map(|px| px.max(0.0));
    }
    if let Some(num) = super::parse_svg_number_strict(s) {
        return (num >= 0.0).then_some(num * font);
    }
    length_vp(s, font, font, root_font, root_vw, root_vh, false).filter(|v| *v >= 0.0)
}

/// What a `<tspan>` or a link says for its letters. A word that takes the value
/// from above says nothing; `initial` says the first value of the property, or
/// nothing where a span of ours has no word for it. A link says its looks alone.
fn span_says(span: &XmlNode, link: bool, ours: bool) -> HashMap<String, String> {
    let mut says = HashMap::new();
    for (k, v) in &span.attrs {
        let low = super::trim_svg_ws(v).to_ascii_lowercase();
        let said = if SPAN_LOOKS.contains(&k.as_str()) {
            match (low.as_str(), k.as_str()) {
                ("initial", "font-family") => Some("sans-serif".to_string()),
                ("initial", "letter-spacing" | "line-height") => None,
                ("initial", _) => FROM_ABOVE.iter().find(|(p, _)| p == k).map(|(_, unsaid)| unsaid.to_string()),
                _ => (!takes(&low)).then(|| v.clone()),
            }
        } else if link {
            (k == "xml:lang" && !takes(&low)).then(|| v.clone())
        } else {
            (ours || !matches!(k.as_str(), "direction" | "text-anchor" | "alignment-baseline")).then(|| v.clone())
        };
        if let Some(said) = said {
            says.insert(k.clone(), said);
        }
    }
    says
}

fn merge_outer_says(says: &mut HashMap<String, String>, parent_outer: Option<&HashMap<String, String>>, ours: bool) {
    let Some(parent_outer) = parent_outer else { return };
    if ours {
        for (p, v) in parent_outer {
            says.entry(p.clone()).or_insert_with(|| v.clone());
        }
        return;
    }
    let p_bs = parent_outer.get("baseline-shift").cloned();
    let c_bs = says.get("baseline-shift").cloned();
    for (p, v) in parent_outer {
        if p != "baseline-shift" {
            says.entry(p.clone()).or_insert_with(|| v.clone());
        }
    }
    match (p_bs, c_bs) {
        (Some(p_raw), Some(c_raw)) => {
            if let (Some(pv), Some(cv)) = (super::parse_svg_number_strict(&p_raw), super::parse_svg_number_strict(&c_raw)) {
                let comb = pv + cv;
                if comb.abs() > 1e-6 {
                    says.insert("baseline-shift".into(), comb.to_string());
                } else {
                    says.remove("baseline-shift");
                }
            }
        }
        (Some(p_raw), None) => {
            says.insert("baseline-shift".into(), p_raw);
        }
        (None, _) => {}
    }
}

fn add_run_bs(r: &mut Run, delta_up: f64) {
    if delta_up.abs() <= 1e-6 || r.text.is_empty() {
        return;
    }
    if let Some(existing) = r.attrs.get("baseline-shift").cloned() {
        if let Some(cur) = super::parse_svg_number_strict(&existing) {
            let comb = cur + delta_up;
            if comb.abs() > 1e-6 {
                r.attrs.insert("baseline-shift".into(), comb.to_string());
            } else {
                r.attrs.remove("baseline-shift");
            }
        }
    } else {
        r.attrs.insert("baseline-shift".into(), delta_up.to_string());
        r.bare = false;
    }
}

fn apply_run_dom_baseline(runs: &mut [Run], base_dom_b: Option<&str>, base_dom_dy: f64) {
    for r in runs.iter_mut() {
        if r.text.is_empty() {
            continue;
        }
        let run_dom_dy = if let Some(ref ab) = r.ab {
            below_baseline(ab) * r.font
        } else {
            let own_dom = r.named.get("dominant-baseline").map(String::as_str);
            let run_dom_b = own_dom.filter(|b| *b != "auto").or(base_dom_b);
            run_dom_b.map_or(0.0, |b| below_baseline(b) * r.font)
        };
        add_run_bs(r, base_dom_dy - run_dom_dy);
    }
}

fn take_part_opacity(node: &mut XmlNode, here: &mut Above) {
    if let Some(raw_op) = node.attrs.get("opacity") {
        if let Some(v) = parse_svg_number_strict(trim_svg_ws(raw_op)) {
            if v <= 0.0 {
                here.op_zero = true;
                node.attrs.remove("opacity");
            }
        }
    }
}

fn apply_textpath_here(tp: &mut XmlNode, here: &mut Above, ours: bool, text_dom_b: Option<&str>) -> (f64, Option<String>, f64) {
    tp.attrs.remove(TEXTPATH_EXTRA_OFFSET_ATTR);
    let tp_prev_font = here.font;
    let tp_own_ls = tp.attrs.get("letter-spacing").is_some_and(|v| !takes(v));
    let tp_own_lh = tp.attrs.get("line-height").is_some_and(|v| !takes(v));
    take_named(tp, here);
    if !ours {
        take_part_opacity(tp, here);
    }
    let dom_b = here.named.remove("dominant-baseline"); // its own, or a link's round it
    if (!ours || tp_own_ls || here.font != tp_prev_font)
        && (here.ls != LetterSpacing::Normal || here.named.contains_key("letter-spacing"))
    {
        here.named.insert("letter-spacing", ls_to_em(here.ls, here.font));
    }
    if tp_own_lh {
        if let Some(v) = here.named.get("line-height") {
            let px = resolve_line_height_px(v, here.font, here.root_font, here.root_vw, here.root_vh);
            here.named.insert("line-height", px.map(|v| points(v, here)).unwrap_or_default());
        }
    }
    settle_start_offset(tp, here);
    if ours {
        return (0.0, None, 0.0);
    }
    tp.attrs.remove("alignment-baseline");
    // `auto` is the outer `<text>`'s baseline, whatever a link between them says.
    let resolved_dom_b = dom_b.filter(|b| b != "auto").or_else(|| text_dom_b.map(str::to_string));
    let dom_b_dy = resolved_dom_b.as_deref().map_or(0.0, |b| below_baseline(b) * here.font);
    let tp_bs_raw = tp.attrs.remove("baseline-shift");
    let tp_bs_px = settle_bs_px(tp_bs_raw.as_deref(), here);
    (-dom_b_dy + tp_bs_px, resolved_dom_b, dom_b_dy)
}

fn apply_textpath_baseline_shift(text_node: &mut XmlNode, tp_shift_up: f64, tp_here: &Above) {
    if tp_shift_up.abs() > 1e-6 {
        let total_up = settle_bs_px(text_node.attrs.get("baseline-shift").map(String::as_str), tp_here) + tp_shift_up;
        if total_up.abs() > 1e-6 {
            text_node.attrs.insert("baseline-shift".into(), points(total_up, tp_here));
        } else {
            text_node.attrs.remove("baseline-shift");
        }
    }
}

fn apply_textpath_runs_offsets(tp_node: &mut XmlNode, tp_runs: &mut Vec<Run>, tp_x: Option<f64>) {
    let mut now_dy = 0.0;
    for r in tp_runs.iter_mut() {
        now_dy += r.at.dy;
        add_run_bs(r, -now_dy);
    }
    if let Some(first_letter) = tp_runs.iter().position(|r| !trim_svg_ws(&r.text).is_empty()) {
        if first_letter > 0 {
            if let Some(cut) = (1..=first_letter)
                .rev()
                .find(|&i| !tp_runs[i].text.is_empty() && tp_runs[i].at.x.is_some())
            {
                tp_runs.drain(..cut);
            }
        }
    }
    if let Some(first) = tp_runs.iter().find(|r| !r.text.is_empty()) {
        let extra_px = first.at.x.or(tp_x).unwrap_or(0.0) + first.at.dx;
        if extra_px.abs() > 1e-9 {
            tp_node.attrs.insert(TEXTPATH_EXTRA_OFFSET_ATTR.into(), extra_px.to_string());
        }
    }
}

/// End point of a `<textPath>`'s path (after its own transform and `side`) in
/// SVG user units: where SVG places words that follow `</textPath>` without
/// `x`/`y`.
fn textpath_end_user_units(tp: &XmlNode, unit: f64) -> Option<(f64, f64)> {
    let mut cmds = super::text_path_commands(tp);
    if cmds.is_empty() {
        return None;
    }
    if tp.attrs.get("side").map(String::as_str) == Some("right") {
        cmds = super::reverse_path_commands(&cmds);
    }
    let mut cur: Option<(f64, f64)> = None;
    let mut sub_start: Option<(f64, f64)> = None;
    for cmd in &cmds {
        match *cmd {
            PathCommand::MoveTo { x, y } => {
                cur = Some((x, y));
                sub_start = cur;
            }
            PathCommand::LineTo { x, y }
            | PathCommand::CurveTo { x, y, .. }
            | PathCommand::SmoothCurveTo { x, y, .. }
            | PathCommand::QuadTo { x, y, .. }
            | PathCommand::SmoothQuadTo { x, y }
            | PathCommand::ArcTo { x, y, .. } => {
                cur = Some((x, y));
            }
            PathCommand::ClosePath => {
                if let Some(s) = sub_start {
                    cur = Some(s);
                }
            }
        }
    }
    let (ex, ey) = cur?;
    let inv = if unit > 0.0 { 1.0 / unit } else { 1.0 };
    Some((ex * inv, ey * inv))
}

/// Single O(N) iterative pass recording, for every visible `<a>` descendant
/// visited in pre-order DFS (never entering `<tspan>` or `<textPath>`),
/// whether it contains a non-display:none `<textPath>` and the exclusive end
/// index of its descendant `<a>` range in the pre-order table.
fn plan_textpath_links(node: &XmlNode) -> (Vec<bool>, Vec<usize>) {
    let mut a_has_tp: Vec<bool> = Vec::new();
    let mut a_end: Vec<usize> = Vec::new();
    let mut parent_of: Vec<Option<usize>> = Vec::new();
    let mut stack: Vec<(&[XmlNode], usize, Option<usize>)> = vec![(&node.children, 0, None)];
    while let Some(top) = stack.last_mut() {
        if top.1 < top.0.len() {
            let ch = &top.0[top.1];
            let cur_a = top.2;
            top.1 += 1;
            let tag = strip_ns(&ch.tag);
            if tag == TEXT || is_display_none(ch) {
                continue;
            }
            if tag == "textPath" {
                let mut p = cur_a;
                while let Some(id) = p {
                    if a_has_tp[id] {
                        break;
                    }
                    a_has_tp[id] = true;
                    p = parent_of[id];
                }
            } else if tag == "a" {
                let id = a_has_tp.len();
                a_has_tp.push(false);
                a_end.push(0);
                parent_of.push(cur_a);
                stack.push((&ch.children, 0, Some(id)));
            }
        } else {
            let (_, _, done_a) = stack.pop().unwrap();
            if let Some(id) = done_a {
                a_end[id] = a_has_tp.len();
            }
        }
    }
    (a_has_tp, a_end)
}

enum TextSeg {
    Text(Vec<Run>),
    TextPath {
        tp_node: XmlNode,
        tp_here: Above,
        runs: Vec<Run>,
        end_pt: Option<(f64, f64)>,
        tp_x: Option<f64>,
        tp_shift_up: f64,
        tp_dom_b: Option<String>,
        tp_dom_dy: f64,
    },
}

/// The line of a whole text that the writer said round the ranges with none of
/// their own (`join_ranges`) is the text's again, and those ranges stand beside the
/// others. Anything else is left as it is: a letter outside the ranges, a range that
/// says nothing of a line, two different lines, or a line from outside.
fn take_line_up(node: &mut XmlNode, here: &mut Above) {
    let on_a_path = node.children.len() == 1 && strip_ns(&node.children[0].tag) == "textPath";
    let holder = if on_a_path { &mut node.children[0] } else { node };
    if here.named.get(LINE).is_some_and(|l| trim_svg_ws(l) != "none") {
        return;
    }
    let is_round = |c: &XmlNode| c.attrs.len() == 1 && !c.children.is_empty() && c.children.iter().all(|k| k.tag != TEXT);
    let mut line: Option<String> = None;
    for c in &holder.children {
        let Some(said) = c.attrs.get(LINE).filter(|_| strip_ns(&c.tag) == "tspan") else { return };
        if c.attrs.len() > 1 || c.children.iter().all(|k| k.tag == TEXT) {
            continue;
        }
        if !is_round(c) || line.as_ref().is_some_and(|l| l != said)
            || c.children.iter().any(|k| strip_ns(&k.tag) != "tspan" || k.attrs.contains_key(LINE)) {
            return;
        }
        line = Some(said.clone());
    }
    let Some(line) = line else { return };
    holder.children = std::mem::take(&mut holder.children).into_iter()
        .flat_map(|mut c| if is_round(&c) { std::mem::take(&mut c.children) } else { vec![c] }).collect();
    here.named.insert(LINE, line);
}

fn settle_text(node: &mut XmlNode, mut here: Above) {
    // Under this app's mark the places are its own and the words the model's,
    // whatever an editor made of the rest of the text.
    let placed = node.attrs.remove(lines::MARK).is_some();
    if placed { lines::take_away(node); }
    take_line_up(node, &mut here);
    let has_tp = text_has_visible_textpath(node);
    // It gives letters a place only there.
    let ours = is_ours(node, &here)
        && !lines::has_places(node)
        && (!has_tp || text_is_single_plain_textpath(node));
    if !ours {
        node.attrs.remove("alignment-baseline");
    }
    here.keep_spaces |= ours || placed;
    let mut start = Place::default();
    let mut dom_dy = 0.0;
    let mut text_dom_b: Option<String> = None;
    if !ours {
        start = take_place(node, &here, start);
        if here.ls != LetterSpacing::Normal || here.named.contains_key("letter-spacing") {
            here.named.insert("letter-spacing", ls_to_em(here.ls, here.font));
        }
        if let Some(v) = here.named.get("line-height") {
            let px = resolve_line_height_px(v, here.font, here.root_font, here.root_vw, here.root_vh);
            here.named.insert("line-height", px.map(|v| points(v, &here)).unwrap_or_default());
        }
        text_dom_b = here.named.remove("dominant-baseline");
    }
    let raw_start_x = start.x;
    let raw_start_dx = start.dx;
    let raw_start_dy = start.dy;
    if let Some(ref b) = text_dom_b {
        dom_dy = below_baseline(b) * here.font;
        start.dom = dom_dy;
    }
    let (x, y) = (start.x.take().unwrap_or(0.0), start.y.take().unwrap_or(0.0) + dom_dy);
    let orig_start_dy = start.dy;
    let mut rot_lists: Vec<Vec<String>> = Vec::new();
    let text_rot = if ours { None } else { node.attrs.get("rotate").and_then(|s| parse_rotate_tokens(s)) };
    let has_multi_text_rot = text_rot.as_ref().is_some_and(|v| v.len() > 1);
    if has_tp && ours {
        let i = node.children.iter().position(|c| strip_ns(&c.tag) == "textPath").unwrap();
        let _ = apply_textpath_here(&mut node.children[i], &mut here, true, None);
        let mut runs = Vec::new();
        gather(&mut node.children[i], None, &here, true, &mut start, &mut runs, &mut rot_lists);
        fold_spaces(&mut runs, placed, true);
        runs.retain(|r| !(r.bare && r.text.is_empty()));
        return write_text(node, Some(i), &here, runs, true, false);
    }
    let mut runs = Vec::new();
    if has_tp {
        struct SFrame {
            outer: Option<HashMap<String, String>>,
            here: Above,
            remaining: std::vec::IntoIter<XmlNode>,
            is_root: bool,
        }
        let run_has_letters = |r: &Run| !trim_svg_ws(&r.text).is_empty() || (r.keep_spaces && !r.text.contains('\n'));
        let (a_has_tp, a_end) = plan_textpath_links(node);
        let mut a_cursor: usize = 0;
        let text_font = here.font;
        let root_kids = std::mem::take(&mut node.children);
        let mut kept_non_text: Vec<XmlNode> = Vec::new();
        let mut segments: Vec<TextSeg> = Vec::new();
        let mut cur_runs: Vec<Run> = Vec::new();
        let mut nxt = start;
        let mut seen_letters = false;
        let mut stack = vec![SFrame {
            outer: None,
            here: here.clone(),
            remaining: root_kids.into_iter(),
            is_root: true,
        }];
        while let Some(top) = stack.last_mut() {
            if let Some(mut child) = top.remaining.next() {
                let tag = strip_ns(&child.tag);
                if tag != TEXT && is_display_none(&child) {
                    continue;
                }
                match tag {
                    TEXT => {
                        let text = std::mem::take(&mut child.text);
                        let letters = !trim_svg_ws(&text).is_empty() || (top.here.keep_spaces && !text.contains('\n'));
                        if letters {
                            seen_letters = true;
                        }
                        cur_runs.push(Run {
                            attrs: top.outer.clone().unwrap_or_default(),
                            named: top.here.named.clone(),
                            bare: top.outer.is_none() || text.is_empty(),
                            text,
                            keep_spaces: top.here.keep_spaces,
                            drop_ws_only: top.here.drop_ws_only,
                            at: if letters { nxt.take_pending() } else { Place::default() },
                            font: top.here.font,
                            hidden: top.here.hidden || top.here.op_zero,
                            ab: top.here.ab.clone(),
                            rot_ancestors: Vec::new(),
                        });
                    }
                    "textPath" => {
                        if !cur_runs.is_empty() {
                            segments.push(TextSeg::Text(std::mem::take(&mut cur_runs)));
                        }
                        let mut tp_here = top.here.clone();
                        let (mut tp_shift_up, tp_dom_b, tp_dom_dy) = apply_textpath_here(&mut child, &mut tp_here, false, text_dom_b.as_deref());
                        if let Some(outer_bs) = top
                            .outer
                            .as_ref()
                            .and_then(|o| o.get("baseline-shift"))
                            .and_then(|s| super::parse_svg_number_strict(s))
                        {
                            tp_shift_up += outer_bs;
                        }
                        let mut tp_runs = Vec::new();
                        let (tp_x, mut tp_place) = if seen_letters {
                            (None, Place::default())
                        } else {
                            (raw_start_x, Place { x: None, y: None, dx: raw_start_dx, dy: raw_start_dy, dom: 0.0 })
                        };
                        gather_with_font(&mut child, None, &tp_here, tp_here.font, false, &mut tp_place, &mut tp_runs, last_run(&segments), &mut rot_lists);
                        // A last blank with an `x` of its own begins a new place: it is
                        // no part of the line on the path, which would move by it.
                        while tp_runs.len() > 1
                            && tp_runs.last().is_some_and(|r| !r.keep_spaces && r.at.x.is_some() && trim_svg_ws(&r.text).is_empty())
                        {
                            tp_runs.pop();
                        }
                        let end_pt = textpath_end_user_units(&child, here.unit);
                        if tp_runs.iter().any(&run_has_letters) { // drawn or not
                            seen_letters = true;
                        }
                        segments.push(TextSeg::TextPath {
                            tp_node: child,
                            tp_here,
                            runs: tp_runs,
                            end_pt,
                            tp_x,
                            tp_shift_up,
                            tp_dom_b,
                            tp_dom_dy,
                        });
                        if end_pt.is_some() {
                            nxt = Place { dom: dom_dy, ..Place::default() };
                        }
                    }
                    "a" => {
                        let aid = a_cursor;
                        a_cursor += 1;
                        if a_has_tp[aid] {
                            let mut inner = top.here.clone();
                            take_named(&mut child, &mut inner);
                            take_part_opacity(&mut child, &mut inner);
                            tspan_spacing(
                                &mut child,
                                &inner,
                                top.here.font,
                                text_font,
                                top.here.ls,
                            );
                            let mut says = span_says(&child, true, false);
                            say_lines(&mut says, &inner);
                            let link_has_looks = !says.is_empty();
                            merge_outer_says(&mut says, top.outer.as_ref(), false);
                            let next_outer = (link_has_looks || top.outer.is_some()).then_some(says);
                            let kids = std::mem::take(&mut child.children);
                            stack.push(SFrame {
                                outer: next_outer,
                                here: inner,
                                remaining: kids.into_iter(),
                                is_root: false,
                            });
                        } else {
                            a_cursor = a_end[aid];
                            let prev_len = cur_runs.len();
                            let mut tmp = XmlNode {
                                tag: "text".into(),
                                attrs: HashMap::new(),
                                children: vec![child],
                                text: String::new(),
                            };
                            gather_with_font(&mut tmp, top.outer.as_ref(), &top.here, text_font, false, &mut nxt, &mut cur_runs, last_run(&segments), &mut rot_lists);
                            if !seen_letters && cur_runs[prev_len..].iter().any(&run_has_letters) {
                                seen_letters = true;
                            }
                        }
                    }
                    "tspan" => {
                        let prev_len = cur_runs.len();
                        let mut tmp = XmlNode {
                            tag: "text".into(),
                            attrs: HashMap::new(),
                            children: vec![child],
                            text: String::new(),
                        };
                        gather_with_font(&mut tmp, top.outer.as_ref(), &top.here, text_font, false, &mut nxt, &mut cur_runs, last_run(&segments), &mut rot_lists);
                        if !seen_letters && cur_runs[prev_len..].iter().any(&run_has_letters) {
                            seen_letters = true;
                        }
                    }
                    _ => {
                        if top.is_root {
                            kept_non_text.push(child);
                        }
                    }
                }
            } else {
                stack.pop();
            }
        }
        if !cur_runs.is_empty() {
            segments.push(TextSeg::Text(cur_runs));
        }

        // Drop missing/empty-path <textPath> before folding when other live
        // content sits beside it, so surrounding spaces fold as if absent.
        let has_live_other = segments.iter().any(|s| match s {
            TextSeg::Text(rs) => rs.iter().any(|r| !trim_svg_ws(&r.text).is_empty()),
            TextSeg::TextPath { runs: rs, end_pt, .. } => {
                end_pt.is_some() && rs.iter().any(|r| !r.text.is_empty())
            }
        });
        if has_live_other {
            segments.retain(|s| !matches!(s, TextSeg::TextPath { end_pt: None, .. }));
        }

        fold_spaces_segments(&mut segments, placed);
        for s in &mut segments {
            match s {
                TextSeg::Text(rs) | TextSeg::TextPath { runs: rs, .. } => {
                    rs.retain(|r| !(r.bare && r.text.is_empty()));
                }
            }
        }

        let has_nonempty_other = segments.iter().any(|s| match s {
            TextSeg::Text(rs) => rs.iter().any(|r| !trim_svg_ws(&r.text).is_empty()),
            TextSeg::TextPath { runs: rs, end_pt, .. } => {
                end_pt.is_some() && rs.iter().any(|r| !r.text.is_empty())
            }
        });
        if has_nonempty_other {
            let mut filtered: Vec<TextSeg> = Vec::with_capacity(segments.len());
            for s in segments {
                match s {
                    TextSeg::TextPath { ref runs, end_pt, .. }
                        if end_pt.is_none() || !runs.iter().any(|r| !r.text.is_empty()) => continue,
                    TextSeg::Text(mut rs) => {
                        if let Some(TextSeg::Text(prev)) = filtered.last_mut() {
                            prev.append(&mut rs);
                        } else {
                            filtered.push(TextSeg::Text(rs));
                        }
                    }
                    other => filtered.push(other),
                }
            }
            segments = filtered;
        }

        let has_remaining_tp = segments.iter().any(|s| matches!(s, TextSeg::TextPath { .. }));
        segments.retain(|s| match s {
            TextSeg::TextPath { .. } => true,
            TextSeg::Text(rs) => {
                !rs.is_empty()
                    && (!has_remaining_tp || rs.iter().any(|r| !trim_svg_ws(&r.text).is_empty()))
            }
        });

        node.children = kept_non_text;
        if segments.is_empty() {
            return write_text(node, None, &here, Vec::new(), false, false);
        }
        if segments.len() == 1 {
            match segments.pop().unwrap() {
                TextSeg::TextPath { mut tp_node, tp_here, runs: mut tp_runs, tp_x, tp_shift_up, tp_dom_b, tp_dom_dy, .. } => {
                    let mut rot_consumed = vec![0usize; rot_lists.len()];
                    resolve_run_rotates(&mut tp_runs, &rot_lists, &mut rot_consumed);
                    apply_run_dom_baseline(&mut tp_runs, tp_dom_b.as_deref(), tp_dom_dy);
                    apply_textpath_runs_offsets(&mut tp_node, &mut tp_runs, tp_x);
                    apply_textpath_baseline_shift(node, tp_shift_up, &tp_here);
                    node.text.clear();
                    let tp_idx = node.children.len();
                    node.children.push(tp_node);
                    return write_text(node, Some(tp_idx), &tp_here, tp_runs, false, false);
                }
                TextSeg::Text(rs) => {
                    runs = rs;
                }
            }
        } else {
            let rest = std::mem::take(&mut node.children);
            let mut each = node.attrs.clone();
            for p in GROUPS_OWN.iter().chain(CSS_TRANSFORM_PENDING_ATTRS) { each.remove(*p); }
            node.tag = "g".into();
            node.attrs.retain(|p, _| GROUPS_OWN.contains(&p.as_str()) || CSS_TRANSFORM_PENDING_ATTRS.contains(&p.as_str()));
            node.text.clear();
            let mut cur_x = x;
            let mut cur_y = y;
            let mut own_y = y;
            let mut applied_start_dy = false;
            let mut after_tp = false;
            let mut rot_consumed = vec![0usize; rot_lists.len()];
            let mut text_rot_consumed = 0usize;
            let seg_count = segments.len();
            for (si, s) in segments.into_iter().enumerate() {
                match s {
                    TextSeg::Text(mut seg_runs) => {
                        let keep_last_space = si + 1 < seg_count;
                        // Words right behind the path with no `x` of their own go on with its line.
                        let mut goes_on = false;
                        if !after_tp {
                            applied_start_dy = true;
                            for r in &seg_runs {
                                own_y = r.at.y.unwrap_or(own_y) + r.at.dy;
                            }
                        } else {
                            let mut first_idx = seg_runs.iter().position(|r| !r.text.is_empty()).unwrap_or(0);
                            let lettered = seg_runs.iter().position(&run_has_letters).unwrap_or(first_idx);
                            let placed_at = [lettered, first_idx].into_iter().find(|&i| seg_runs[i].at.x.is_some());
                            goes_on = placed_at.is_none();
                            if let Some(at) = placed_at {
                                seg_runs.drain(0..at);
                                first_idx = 0;
                            }
                            let first_anchored = goes_on && seg_runs[first_idx].at.y.is_none();
                            let mut first_dy = 0.0;
                            if first_anchored {
                                first_dy = seg_runs[first_idx].at.dy;
                                seg_runs[first_idx].at.dx = 0.0;
                                seg_runs[first_idx].at.dy = 0.0;
                            }
                            let mut own_now = own_y;
                            let mut on_path_chunk = goes_on;
                            for (ri, r) in seg_runs.iter_mut().enumerate() {
                                let r_dy = if first_anchored && ri == first_idx {
                                    first_dy
                                } else {
                                    r.at.dy
                                };
                                own_now = r.at.y.unwrap_or(own_now) + r_dy;
                                if r.at.x.is_some() {
                                    if (on_path_chunk || ri == first_idx) && r.at.y.is_none() {
                                        r.at.y = Some(own_now - r.at.dy);
                                    }
                                    on_path_chunk = false;
                                }
                            }
                            own_y = own_now;
                        }
                        apply_run_dom_baseline(&mut seg_runs, text_dom_b.as_deref(), dom_dy);
                        let mut lines = lines_of_with_tail(
                            seg_runs, cur_x, cur_y, &here.named, keep_last_space, goes_on,
                        );
                        for line in &mut lines {
                            resolve_run_rotates(&mut line.runs, &rot_lists, &mut rot_consumed);
                        }
                        let mut seg_here = here.clone();
                        if !has_multi_text_rot {
                            if let Some(pitch) = join_lines(&mut lines, seg_here.font, &seg_here.named) {
                                seg_here.named.insert("line-height", points(pitch, &seg_here));
                            }
                        }
                        for (li, line) in lines.into_iter().enumerate() {
                            let mut t = XmlNode { tag: "text".into(), attrs: each.clone(), children: Vec::new(), text: String::new() };
                            t.attrs.insert("x".into(), line.x.to_string());
                            t.attrs.insert("y".into(), line.y.to_string());
                            if let Some(ref tr) = text_rot {
                                if has_multi_text_rot {
                                    let n_ch: usize = line.runs.iter().map(|r| r.text.chars().count()).sum();
                                    t.attrs.insert("rotate".into(), slice_rotate_tokens(tr, text_rot_consumed, n_ch));
                                    text_rot_consumed += n_ch;
                                }
                            }
                            write_text(&mut t, None, &seg_here, line.runs, false, goes_on && li == 0);
                            node.children.push(t);
                        }
                    }
                    TextSeg::TextPath { mut tp_node, tp_here, runs: mut tp_runs, end_pt, tp_x, tp_shift_up, tp_dom_b, tp_dom_dy } => {
                        if !applied_start_dy {
                            own_y += orig_start_dy;
                            applied_start_dy = true;
                        }
                        resolve_run_rotates(&mut tp_runs, &rot_lists, &mut rot_consumed);
                        apply_run_dom_baseline(&mut tp_runs, tp_dom_b.as_deref(), tp_dom_dy);
                        apply_textpath_runs_offsets(&mut tp_node, &mut tp_runs, tp_x);
                        let mut t = XmlNode { tag: "text".into(), attrs: each.clone(), children: vec![tp_node], text: String::new() };
                        if let Some(ref tr) = text_rot {
                            if has_multi_text_rot {
                                let n_ch: usize = tp_runs.iter().map(|r| r.text.chars().count()).sum();
                                t.attrs.insert("rotate".into(), slice_rotate_tokens(tr, text_rot_consumed, n_ch));
                                text_rot_consumed += n_ch;
                            }
                        }
                        apply_textpath_baseline_shift(&mut t, tp_shift_up, &tp_here);
                        write_text(&mut t, Some(0), &tp_here, tp_runs, false, false);
                        node.children.push(t);
                        if let Some((ex, ey)) = end_pt {
                            cur_x = ex;
                            cur_y = ey + dom_dy;
                            after_tp = true;
                        }
                    }
                }
            }
            node.children.extend(rest);
            return;
        }
    } else {
        gather(node, None, &here, ours, &mut start, &mut runs, &mut rot_lists);
        fold_spaces(&mut runs, placed, ours);
        runs.retain(|r| !(r.bare && r.text.is_empty()));
        if ours {
            return write_text(node, None, &here, runs, true, false);
        }
    }
    apply_run_dom_baseline(&mut runs, text_dom_b.as_deref(), dom_dy);
    let mut lines = lines_of(runs, x, y, &here.named);
    let mut rot_consumed = vec![0usize; rot_lists.len()];
    for line in &mut lines {
        resolve_run_rotates(&mut line.runs, &rot_lists, &mut rot_consumed);
    }
    if !has_multi_text_rot {
        if let Some(pitch) = join_lines(&mut lines, here.font, &here.named) {
            here.named.insert("line-height", points(pitch, &here));
        }
    }
    if lines.len() <= 1 {
        let line = lines.pop().unwrap_or(Line { x, y, runs: Vec::new() });
        node.attrs.insert("x".into(), line.x.to_string());
        node.attrs.insert("y".into(), line.y.to_string());
        return write_text(node, None, &here, line.runs, false, false);
    }
    // Letters in places no one text has are a text for each place.
    let rest = std::mem::take(&mut node.children);
    let mut each = node.attrs.clone();
    for p in GROUPS_OWN.iter().chain(CSS_TRANSFORM_PENDING_ATTRS) { each.remove(*p); }
    node.tag = "g".into();
    node.attrs.retain(|p, _| GROUPS_OWN.contains(&p.as_str()) || CSS_TRANSFORM_PENDING_ATTRS.contains(&p.as_str()));
    let mut text_rot_consumed = 0usize;
    node.children = lines.into_iter().map(|line| {
        let mut t = XmlNode { tag: "text".into(), attrs: each.clone(), children: Vec::new(), text: String::new() };
        t.attrs.insert("x".into(), line.x.to_string());
        t.attrs.insert("y".into(), line.y.to_string());
        if let Some(ref tr) = text_rot {
            if has_multi_text_rot {
                let n_ch: usize = line.runs.iter().map(|r| r.text.chars().count()).sum();
                t.attrs.insert("rotate".into(), slice_rotate_tokens(tr, text_rot_consumed, n_ch));
                text_rot_consumed += n_ch;
            }
        }
        write_text(&mut t, None, &here, line.runs, false, false);
        t
    }).collect();
    node.children.extend(rest);
}

/// What a text says as an element, and not of its letters.
const GROUPS_OWN: &[&str] = &["id", "transform", "opacity", "mix-blend-mode", "isolation", "display", "inkscape:label", "jas:locked"];
/// Wrapper attributes carried onto the `<g>` when splitting stroke-before-fill (row 812).
const SPLIT_GROUPS_OWN: &[&str] = &["id", "transform", "opacity", "mix-blend-mode", "isolation", "display", "clip-path", "mask", "inkscape:label", "jas:locked"];

fn has_active_stroke_attrs(attrs: &HashMap<String, String>) -> bool {
    let Some(st) = attrs.get("stroke") else { return false };
    let low = trim_svg_ws(st).to_ascii_lowercase();
    if low.is_empty() || low == "none" { return false; }
    if let Some(sw) = attrs.get("stroke-width")
        && let Some(v) = super::parse_svg_number_strict(trim_svg_ws(sw))
        && v <= 0.0
    {
        return false;
    }
    true
}

fn has_active_fill_attrs(attrs: &HashMap<String, String>) -> bool {
    let Some(f) = attrs.get("fill") else { return false };
    let low = trim_svg_ws(f).to_ascii_lowercase();
    !low.is_empty() && low != "none"
}

fn apply_paint_order_shape(node: &mut XmlNode, local: &str, in_clip: bool) {
    let po = node.attrs.remove("paint-order");
    if in_clip || po.as_deref() != Some("stroke") || local == "line" { return; }
    if !has_active_fill_attrs(&node.attrs) || !has_active_stroke_attrs(&node.attrs) { return; }
    let orig_tag = node.tag.clone();
    let mut each = node.attrs.clone();
    for p in SPLIT_GROUPS_OWN { each.remove(*p); }
    let mut stroke_attrs = each.clone();
    stroke_attrs.remove("fill-opacity");
    stroke_attrs.remove("fill-rule");
    stroke_attrs.insert("fill".into(), "none".into());
    let mut fill_attrs = each;
    for p in STROKE_PROPS { fill_attrs.remove(*p); }
    fill_attrs.insert("stroke".into(), "none".into());
    node.tag = "g".into();
    node.attrs.retain(|p, _| SPLIT_GROUPS_OWN.contains(&p.as_str()));
    node.children = vec![
        XmlNode { tag: orig_tag.clone(), attrs: stroke_attrs, children: Vec::new(), text: String::new() },
        XmlNode { tag: orig_tag, attrs: fill_attrs, children: Vec::new(), text: String::new() },
    ];
}

fn split_one_paint_order_text(t_node: &mut XmlNode, in_clip: bool) {
    let po = t_node.attrs.remove("paint-order");
    let mut has_fill = has_active_fill_attrs(&t_node.attrs);
    let mut has_stroke = has_active_stroke_attrs(&t_node.attrs);
    let mut stack: Vec<&mut XmlNode> = t_node.children.iter_mut().collect();
    while let Some(d) = stack.pop() {
        d.attrs.remove("paint-order");
        if has_active_fill_attrs(&d.attrs) { has_fill = true; }
        if has_active_stroke_attrs(&d.attrs) { has_stroke = true; }
        stack.extend(d.children.iter_mut());
    }
    if in_clip || po.as_deref() != Some("stroke") || !has_fill || !has_stroke { return; }
    let mut stroke_t = t_node.clone();
    let mut fill_t = t_node.clone();
    for p in SPLIT_GROUPS_OWN {
        stroke_t.attrs.remove(*p);
        fill_t.attrs.remove(*p);
    }
    stroke_t.attrs.insert("fill".into(), "none".into());
    stroke_t.attrs.remove("fill-opacity");
    stroke_t.attrs.remove("fill-rule");
    let mut s_stack: Vec<&mut XmlNode> = stroke_t.children.iter_mut().collect();
    while let Some(d) = s_stack.pop() {
        d.attrs.remove("fill");
        d.attrs.remove("fill-opacity");
        d.attrs.remove("fill-rule");
        s_stack.extend(d.children.iter_mut());
    }
    for p in STROKE_PROPS { fill_t.attrs.remove(*p); }
    fill_t.attrs.insert("stroke".into(), "none".into());
    let mut f_stack: Vec<&mut XmlNode> = fill_t.children.iter_mut().collect();
    while let Some(d) = f_stack.pop() {
        for p in STROKE_PROPS { d.attrs.remove(*p); }
        f_stack.extend(d.children.iter_mut());
    }
    t_node.tag = "g".into();
    t_node.attrs.retain(|p, _| SPLIT_GROUPS_OWN.contains(&p.as_str()));
    t_node.text.clear();
    t_node.children = vec![stroke_t, fill_t];
}

fn apply_paint_order_text(node: &mut XmlNode, in_clip: bool) {
    if strip_ns(&node.tag) == "text" {
        split_one_paint_order_text(node, in_clip);
    } else {
        node.attrs.remove("paint-order");
        for ch in &mut node.children {
            if strip_ns(&ch.tag) == "text" {
                split_one_paint_order_text(ch, in_clip);
            }
        }
    }
}

/// A length as this app writes a line height.
fn points(v: f64, here: &Above) -> String { format!("{}pt", fmt(v * here.unit)) }

/// How far under a text's `y` its baseline is, in its own size. Fonts differ;
/// these are the common ones'.
fn below_baseline(name: &str) -> f64 {
    match name {
        "middle" => 0.27,
        "central" => 0.35,
        "mathematical" => 0.5,
        "hanging" => 0.75,
        "before-edge" | "text-before-edge" | "text-top" => 0.9,
        "after-edge" | "text-after-edge" | "text-bottom" | "ideographic" => -0.2,
        _ => 0.0,
    }
}

/// Take the place a text or a tspan names off it, over the one `before` it.
fn take_place(node: &mut XmlNode, here: &Above, before: Place) -> Place {
    let mut read = |p: &str, whole: f64| {
        let s = node.attrs.remove(p)?;
        // One for each letter: the first letter's is the run's.
        let first = super::split_comma_wsp(&s)
            .and_then(|toks| toks.into_iter().next())
            .or_else(|| s.split(|c: char| c == ',' || c.is_ascii_whitespace()).find(|t| !t.is_empty()))?;
        length_vp(first, whole, here.font, here.root_font, here.root_vw, here.root_vh, false)
    };
    let rdx = read("dx", here.wide);
    let rdy = read("dy", here.tall);
    Place {
        x: read("x", here.wide).or(before.x),
        y: read("y", here.tall).map(|v| v + before.dom).or(before.y),
        dx: rdx.unwrap_or(before.dx),
        dy: rdy.unwrap_or(before.dy),
        dom: before.dom,
    }
}

/// Part the runs wherever the file names a new `x`. A step up or down with no
/// new `x` raises or lowers the letters, as a superscript written that way. A
/// step to the side inside a line is not read: the Windows painter refuses a
/// page that holds one.
fn lines_of(runs: Vec<Run>, x: f64, y: f64, fallback_named: &HashMap<&'static str, String>) -> Vec<Line> {
    lines_of_with_tail(runs, x, y, fallback_named, false, false)
}

fn lines_of_with_tail(
    runs: Vec<Run>,
    x: f64,
    y: f64,
    fallback_named: &HashMap<&'static str, String>,
    keep_last_space: bool,
    drop_first_anchor: bool,
) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut now = y;
    for mut r in runs {
        now = r.at.y.unwrap_or(now) + r.at.dy;
        match lines.last_mut() {
            Some(line) if r.at.x.is_none() => {
                if line.runs.iter().all(|rr| rr.text.is_empty()) {
                    line.x += r.at.dx;
                    line.y = now;
                } else {
                    let up = line.y - now;
                    add_run_bs(&mut r, up);
                }
                line.runs.push(r);
            }
            _ => lines.push(Line { x: r.at.x.unwrap_or(x) + r.at.dx, y: now, runs: vec![r] }),
        }
    }
    // Drop lines that hold only collapsible whitespace (e.g. a blank span with
    // its own `x` followed by another placed span, row 824 / row 867).
    lines.retain(|l| {
        l.runs.iter().all(|r| r.text.is_empty())
            || l.runs.iter().any(|r| !r.text.is_empty() && (r.keep_spaces || !trim_svg_ws(&r.text).is_empty()))
    });
    // The space between one line and the next is neither's — except the last
    // line immediately before a `<textPath>`, a line followed by another line
    // whose anchor keeps it (row 824), and RTL lines where edge spaces swap
    // sides once `direction="rtl"` is settled to LTR (row 867).
    let last_idx = lines.len().saturating_sub(1);
    // The side of an edge space goes by the direction of the TEXT; a span's own
    // direction moves the line's anchor alone (`visual_text_anchor`).
    let is_rtl = fallback_named.get("direction").map(String::as_str) == Some("rtl");
    for (i, line) in lines.iter_mut().enumerate() {
        while line.runs.len() > 1
            && line.runs.last().is_some_and(|r| r.text.is_empty() && !(r.keep_spaces && !is_rtl))
        {
            line.runs.pop();
        }
        while line.runs.len() > 1 && is_rtl && line.runs.first().is_some_and(|r| r.text.is_empty()) {
            line.runs.remove(0);
        }
        // Trailing blanks from a run with its own `y` on are a chunk of their own
        // that draws nothing: they go, so that they never stick to the chunk
        // before them (row 824 / row 867).
        while let Some(own) = line.runs.iter().rposition(|r| r.at.y.is_some()) {
            if own == 0 || line.runs[own..].iter().any(|r| !trim_svg_ws(&r.text).is_empty()) {
                break;
            }
            line.runs.truncate(own);
        }
        let va = visual_text_anchor(&line.runs, fallback_named).to_string();
        // Words right behind a `<textPath>` with no place of their own go on with
        // its line: there is no edge before them, so no space changes sides.
        let goes_on = drop_first_anchor && i == 0;
        if !is_rtl || goes_on {
            let keep = if i == last_idx { keep_last_space } else { !goes_on && matches!(va.as_str(), "middle" | "end") };
            if keep {
                continue;
            }
            while let Some(last) = line.runs.last_mut().filter(|r| !r.keep_spaces) {
                last.text.truncate(last.text.trim_end_matches(' ').len());
                if !last.text.is_empty() || line.runs.len() == 1 { break; }
                line.runs.pop();
            }
        } else if line.runs.iter().any(|r| !trim_svg_ws(&r.text).is_empty()) {
            // The letter that the line has ends both loops.
            let (mut trail, mut lead) = (0, 0);
            while let Some(last) = line.runs.last_mut() {
                let stripped = last.text.trim_end_matches(' ').len();
                if i == last_idx || matches!(va.as_str(), "" | "middle") || last.keep_spaces {
                    trail += last.text.len() - stripped;
                }
                last.text.truncate(stripped);
                if stripped > 0 {
                    break;
                }
                line.runs.pop();
            }
            while let Some(first) = line.runs.first_mut() {
                let stripped = first.text.trim_start_matches(' ').to_string();
                if matches!(va.as_str(), "middle" | "end") || first.keep_spaces {
                    lead += first.text.len() - stripped.len();
                }
                first.text = stripped;
                if !first.text.is_empty() {
                    break;
                }
                line.runs.remove(0);
            }
            if let Some(first) = line.runs.first_mut() {
                first.text.insert_str(0, &" ".repeat(trail));
            }
            if let Some(last) = line.runs.last_mut() {
                last.text.push_str(&" ".repeat(lead));
            }
        }
    }
    lines
}

/// Lines closer together than this part of their letters' size are letters over
/// letters, and one further on than this many lines is a text of its own. (A
/// file may put two lines a hair apart and the next far down: that many line
/// ends would fill the memory.)
const CLOSEST: f64 = 0.25;
const FARTHEST: f64 = 10.0;

/// Effective visual `text-anchor` (`""`, `"middle"`, or `"end"`) for a text
/// chunk (SVG 2 §11.5): determined by the first non-empty run (or `fallback`),
/// with `direction: rtl` swapping `start` and `end`.
fn visual_text_anchor<'a>(runs: &'a [Run], fallback: &'a HashMap<&'static str, String>) -> &'a str {
    let src = runs.iter().find(|r| !r.text.is_empty()).map(|r| &r.named).unwrap_or(fallback);
    let anchor = src.get("text-anchor").map(String::as_str).unwrap_or("");
    if src.get("direction").map(String::as_str) == Some("rtl") {
        if anchor == "end" {
            return "";
        }
        if anchor != "middle" {
            return "end";
        }
    }
    if anchor == "middle" || anchor == "end" { anchor } else { "" }
}

/// Lines under one another, evenly apart and in one paint, are one text with
/// line ends in it. Answers the distance from one to the next.
fn join_lines(lines: &mut Vec<Line>, font: f64, fallback_named: &HashMap<&'static str, String>) -> Option<f64> {
    if lines.len() < 2 { return None; }
    let first_anchor = visual_text_anchor(&lines[0].runs, fallback_named);
    if lines[1..].iter().any(|l| visual_text_anchor(&l.runs, fallback_named) != first_anchor) {
        return None;
    }
    let steps: Vec<f64> = lines.windows(2).map(|w| w[1].y - w[0].y).collect();
    let pitch = steps.iter().copied().fold(f64::INFINITY, f64::min);
    let even = |s: &f64| { let n = (s / pitch).round(); n <= FARTHEST && (s - n * pitch).abs() <= 0.02 * pitch + 0.01 };
    let mut paints = lines.iter().flat_map(|l| &l.runs).filter(|r| !trim_svg_ws(&r.text).is_empty()).map(|r| (r.hidden, paint_of(&r.named, f64::NAN, font, 16.0, 300.0, 150.0)));
    let first = paints.next();
    if steps.is_empty() || pitch <= 0.0 || pitch < CLOSEST * font || !steps.iter().all(even) || lines.windows(2).any(|w| (w[1].x - w[0].x).abs() > 0.5)
        || paints.any(|p| Some(&p) != first.as_ref()) { return None; }
    let mut all = lines.remove(0);
    for (next, step) in lines.drain(..).zip(steps) {
        if let Some(last) = all.runs.last_mut() {
            let ends = (step / pitch).round() as usize;
            let has = last.text.chars().rev().take_while(|c| *c == '\n').count();
            last.text.extend(std::iter::repeat_n('\n', ends.saturating_sub(has)));
        }
        all.runs.extend(next.runs);
    }
    lines.push(all);
    Some(pitch)
}

const STROKE_PROPS: &[&str] = &[
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
];

fn stroke_initial(prop: &str) -> Option<&'static str> {
    match prop {
        "stroke-width" => Some("1"),
        "stroke-opacity" => Some("1"),
        "stroke-linecap" => Some("butt"),
        "stroke-linejoin" => Some("miter"),
        "stroke-miterlimit" => Some("4"),
        "stroke-dasharray" => Some("none"),
        "stroke-dashoffset" => Some("0"),
        _ => None,
    }
}

fn fill_key<'a>(paint: &'a HashMap<&'static str, String>) -> Option<(Option<&'a str>, Option<&'a str>)> {
    let f = paint.get("fill").map(String::as_str);
    if f.is_some_and(|s| super::trim_svg_ws(s).eq_ignore_ascii_case("none")) {
        return None;
    }
    Some((f, paint.get("fill-opacity").map(String::as_str)))
}

fn stroke_key(paint: &HashMap<&'static str, String>) -> Option<[Option<String>; 8]> {
    let st = paint.get("stroke")?;
    if super::trim_svg_ws(st).eq_ignore_ascii_case("none") {
        return None;
    }
    Some([
        paint.get("stroke").cloned(),
        paint.get("stroke-width").cloned(),
        paint.get("stroke-opacity").cloned(),
        paint.get("stroke-linecap").cloned(),
        paint.get("stroke-linejoin").cloned(),
        paint.get("stroke-miterlimit").cloned(),
        paint.get("stroke-dasharray").cloned(),
        paint.get("stroke-dashoffset").cloned(),
    ])
}

/// Write the runs and everything they take from above as this app writes a text.
fn write_text(node: &mut XmlNode, path: Option<usize>, here: &Above, mut runs: Vec<Run>, ours: bool, drop_anchor: bool) {
    let diagonal = ((here.wide * here.wide + here.tall * here.tall) / 2.0).sqrt();
    let mut named = here.named.clone();
    // For foreign files: where every letter wears the same paint, lift it to
    // the text element; where runs differ in fill or stroke, keep each
    // differing run's fill/stroke on its tspan. For our own saved files (`ours`),
    // keep the authored text and tspan paints verbatim so round-tripping never
    // drops or moves a tspan's explicit override.
    if !ours && !node.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none")) {
        let has_non_empty = runs.iter().any(|r| !r.text.is_empty());
        let all_hidden = if !has_non_empty {
            here.hidden || here.op_zero
        } else {
            runs.iter().filter(|r| !r.text.is_empty()).all(|r| r.hidden)
        };
        if all_hidden {
            node.attrs.insert(CSS_HIDDEN.into(), "1".into());
            node.attrs.insert("display".into(), "none".into());
        } else if runs.iter().any(|r| r.hidden) {
            let td = named.get("text-decoration").cloned();
            let push_td = td.as_deref().is_some_and(|s| {
                let low = trim_svg_ws(s).to_ascii_lowercase();
                !low.is_empty() && low != "none"
            });
            if push_td {
                named.remove("text-decoration");
                node.attrs.remove("text-decoration");
            }
            for r in &mut runs {
                if r.hidden {
                    r.named.insert("fill", "none".into());
                    r.named.remove("fill-opacity");
                    for p in STROKE_PROPS {
                        r.named.remove(*p);
                    }
                    r.named.insert("stroke", "none".into());
                    r.attrs.remove("text-decoration");
                } else if push_td && !r.attrs.contains_key("text-decoration") {
                    if let Some(ref td_val) = td {
                        r.attrs.insert("text-decoration".into(), td_val.clone());
                        r.bare = false;
                    }
                }
            }
        }
    }
    let lined = named.get("text-decoration").is_some_and(|td| {
        td.split(|c: char| c.is_ascii_whitespace() || c == ',')
            .any(|w| {
                w.eq_ignore_ascii_case("underline")
                    || w.eq_ignore_ascii_case("overline")
                    || w.eq_ignore_ascii_case("line-through")
            })
    });
    if !ours && !lined {
        let non_blank: Vec<HashMap<&'static str, String>> = runs
            .iter()
            .filter(|r| !trim_svg_ws(&r.text).is_empty())
            .map(|r| paint_of(&r.named, diagonal, r.font, here.root_font, here.root_vw, here.root_vh))
            .collect();
        if let Some(first) = non_blank.first() {
            if non_blank[1..].iter().all(|p| p == first) {
                for p in PAINT.iter().copied().chain(["color"]) {
                    match first.get(p) { Some(v) => named.insert(p, v.clone()), None => named.remove(p) };
                }
            } else {
                let fk0 = fill_key(first);
                if non_blank[1..].iter().all(|p| fill_key(p) == fk0) {
                    for p in ["fill", "fill-opacity", "fill-rule"] {
                        match first.get(p) { Some(v) => named.insert(p, v.clone()), None => named.remove(p) };
                    }
                }
                let sk0 = stroke_key(first);
                if non_blank[1..].iter().all(|p| stroke_key(p) == sk0) {
                    if sk0.is_none() {
                        for p in STROKE_PROPS {
                            named.remove(*p);
                        }
                    } else {
                        for p in STROKE_PROPS {
                            match first.get(*p) { Some(v) => named.insert(*p, v.clone()), None => named.remove(*p) };
                        }
                    }
                }
            }
        }
    }
    if !ours {
        let non_blank_po: Vec<&str> = runs
            .iter()
            .filter(|r| !r.hidden && !trim_svg_ws(&r.text).is_empty())
            .map(|r| r.named.get("paint-order").map(String::as_str).unwrap_or("normal"))
            .collect();
        if let Some(&first_po) = non_blank_po.first() {
            if non_blank_po[1..].iter().all(|&po| po == first_po) {
                if first_po == "stroke" {
                    named.insert("paint-order", "stroke".into());
                } else if named.get("paint-order").map(String::as_str) == Some("stroke") {
                    named.insert("paint-order", "normal".into());
                }
            }
        }
    }
    named.entry("fill").or_insert_with(|| BLACK.into());
    named.entry("stroke").or_insert_with(|| "none".into());
    if !ours {
        let text_paint = paint_of(&named, diagonal, here.font, here.root_font, here.root_vw, here.root_vh);
        let text_fk = fill_key(&text_paint);
        let text_sk = stroke_key(&text_paint);
        for r in &mut runs {
            let rp = paint_of(&r.named, diagonal, r.font, here.root_font, here.root_vw, here.root_vh);
            let r_fk = fill_key(&rp);
            if r_fk == text_fk {
                r.attrs.remove("fill");
                r.attrs.remove("fill-opacity");
            } else {
                if let Some(f) = rp.get("fill") {
                    r.attrs.insert("fill".into(), f.clone());
                }
                match rp.get("fill-opacity") {
                    Some(op) if r_fk.is_some() => {
                        r.attrs.insert("fill-opacity".into(), op.clone());
                    }
                    _ => {
                        r.attrs.remove("fill-opacity");
                    }
                }
                r.bare = false;
            }
            let r_sk = stroke_key(&rp);
            if r_sk == text_sk {
                for p in STROKE_PROPS {
                    r.attrs.remove(*p);
                }
            } else if r_sk.is_none() {
                for p in STROKE_PROPS {
                    r.attrs.remove(*p);
                }
                r.attrs.insert("stroke".into(), "none".into());
                r.bare = false;
            } else {
                for p in STROKE_PROPS {
                    if let Some(v) = rp.get(*p) {
                        r.attrs.insert((*p).into(), v.clone());
                    } else if text_paint.contains_key(*p)
                        && let Some(init) = stroke_initial(*p)
                    {
                        r.attrs.insert((*p).into(), init.into());
                    } else {
                        r.attrs.remove(*p);
                    }
                }
                r.bare = false;
            }
        }
    }
    if !ours {
        named.remove("direction");
        let va = if drop_anchor { "" } else { visual_text_anchor(&runs, &here.named) }.to_string();
        if !va.is_empty() {
            named.insert("text-anchor", va);
        } else {
            named.remove("text-anchor");
        }
    }
    let has_tspans = runs.iter().any(|r| !r.bare);
    let holder = match path { Some(i) => &mut node.children[i], None => &mut *node };
    holder.children.retain(|c| !matches!(strip_ns(&c.tag), TEXT | "tspan" | "a"));
    if has_tspans {
        holder.text = String::new();
        holder.children.extend(runs.into_iter().map(|r| XmlNode { tag: "tspan".into(), attrs: r.attrs, children: Vec::new(), text: r.text }));
    } else {
        holder.text = runs.into_iter().map(|r| r.text).collect();
    }
    write_named(node, &named, PAINT, diagonal, here.font, here.root_font, here.root_vw, here.root_vh);
    write_named(node, &named, FONT, f64::NAN, here.font, here.root_font, here.root_vw, here.root_vh);
}

/// The tag of a piece of text between elements, in the order the file has it.
pub(super) const TEXT: &str = "#text";

/// The paint a run of letters is drawn with, `currentColor` settled.
fn paint_of(
    named: &HashMap<&'static str, String>,
    diagonal: f64,
    font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
) -> HashMap<&'static str, String> {
    let color = named.get("color").cloned().unwrap_or_else(|| BLACK.into());
    let mut paint: HashMap<_, _> = PAINT.iter().copied().filter_map(|p| named.get(p).map(|v| {
        let resolved = if paint_uses_current_color(v) {
            resolve_paint_current_color(v, &color)
        } else {
            resolve_stroke_pct(p, v, diagonal, font, root_font, root_vw, root_vh)
        };
        (p, resolved)
    })).collect();
    paint.entry("fill").or_insert_with(|| BLACK.into());
    paint
}

/// Whether a space that collapses vanishes right behind `text`. Behind a
/// space, a tab or a line end that is kept as it is, it stays (CSS Text 3, 4.1.1).
fn ends_in_space(text: &str, keep_spaces: bool) -> bool {
    !keep_spaces && text.ends_with([' ', '\t', '\n', '\r'])
}

/// The last run with a letter or a space in it.
fn last_run(segments: &[TextSeg]) -> Option<&Run> {
    segments
        .iter()
        .rev()
        .flat_map(|g| match g {
            TextSeg::Text(rs) | TextSeg::TextPath { runs: rs, .. } => rs.iter().rev(),
        })
        .find(|r| !r.text.is_empty())
}

/// Every run of letters under `node`, in order. `outer` is what the tspan they
fn parse_rotate_tokens(raw: &str) -> Option<Vec<String>> {
    let vals = super::parse_svg_number_list(raw)?;
    if vals.is_empty() {
        return None;
    }
    Some(vals.into_iter().map(fmt).collect())
}

fn slice_rotate_tokens(tokens: &[String], start: usize, count: usize) -> String {
    if start >= tokens.len() - 1 {
        return tokens[tokens.len() - 1].clone();
    }
    if count == 0 {
        return tokens[start].clone();
    }
    let end = tokens.len().min(start + count);
    tokens[start..end].join(" ")
}

fn resolve_run_rotates(runs: &mut [Run], rot_lists: &[Vec<String>], consumed: &mut [usize]) {
    if rot_lists.is_empty() {
        return;
    }
    for r in runs.iter_mut() {
        if r.rot_ancestors.is_empty() {
            continue;
        }
        let n = r.text.chars().count();
        if n > 0 {
            let active = *r.rot_ancestors.last().unwrap();
            r.attrs.insert(
                "rotate".into(),
                slice_rotate_tokens(&rot_lists[active], consumed[active], n),
            );
            r.bare = false;
            for &aid in &r.rot_ancestors {
                consumed[aid] += n;
            }
        }
    }
}

/// are in says; `None` for the text itself. `next` is the place waiting for the
/// next letters.
fn gather(node: &mut XmlNode, outer: Option<&HashMap<String, String>>, here: &Above, ours: bool, next: &mut Place, out: &mut Vec<Run>, rot_lists: &mut Vec<Vec<String>>) {
    gather_with_font(node, outer, here, here.font, ours, next, out, None, rot_lists);
}

fn gather_with_font(node: &mut XmlNode, outer: Option<&HashMap<String, String>>, here: &Above, text_font: f64, ours: bool, next: &mut Place, out: &mut Vec<Run>, before_out: Option<&Run>, rot_lists: &mut Vec<Vec<String>>) {
    struct GFrame {
        outer: Option<HashMap<String, String>>,
        here: Above,
        remaining: std::vec::IntoIter<XmlNode>,
        // Only the root frame keeps non-tspan/non-text children back on `node`.
        is_root: bool,
        before_len: usize,
        /// The place that waited for a letter when this span began.
        place_before: Place,
        emit_empty_if_unchanged: bool,
        says_if_empty: Option<HashMap<String, String>>,
        rot_ancestors: Vec<usize>,
    }
    let root_kids = std::mem::take(&mut node.children);
    let mut after_space = out
        .iter()
        .rev()
        .find(|r| !r.text.is_empty())
        .or(before_out)
        .is_none_or(|r| ends_in_space(&r.text, r.keep_spaces));
    let mut stack = vec![GFrame {
        outer: outer.cloned(),
        here: here.clone(),
        remaining: root_kids.into_iter(),
        is_root: true,
        before_len: out.len(),
        place_before: *next,
        emit_empty_if_unchanged: false,
        says_if_empty: None,
        rot_ancestors: Vec::new(),
    }];
    while let Some(top) = stack.last_mut() {
        if let Some(mut child) = top.remaining.next() {
            if strip_ns(&child.tag) != TEXT
                && child.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none"))
            {
                // Preserve jas's own `<tspan display="none">&#10;</tspan>` line-end marker
                // (lines.rs) when an external editor stripped `jas:lines="placed"`.
                let is_line_end_mark = strip_ns(&child.tag) == "tspan"
                    && child.attrs.len() == 1
                    && !child.text.is_empty()
                    && child.text.bytes().all(|b| b == b'\n')
                    && child.children.iter().all(|c| c.tag == TEXT);
                if !is_line_end_mark {
                    continue;
                }
            }
            match strip_ns(&child.tag) {
                TEXT => {
                    let text = std::mem::take(&mut child.text);
                    if !ours && !top.here.keep_spaces && after_space && trim_svg_ws(&text).is_empty() {
                        // A collapsible blank after a space (or at start) vanishes:
                        // it takes no place and emits no empty tspan at any enclosing
                        // span frame (row 867).
                        for fr in &mut stack {
                            fr.emit_empty_if_unchanged = false;
                        }
                        continue;
                    }
                    // What stays takes the place that waits, a blank too.
                    let at = if text.is_empty() { Place::default() } else {
                        after_space = ends_in_space(&text, top.here.keep_spaces);
                        next.take_pending()
                    };
                    out.push(Run {
                        attrs: top.outer.clone().unwrap_or_default(),
                        named: top.here.named.clone(),
                        bare: top.outer.is_none() || text.is_empty(),
                        text,
                        keep_spaces: top.here.keep_spaces,
                        drop_ws_only: top.here.drop_ws_only,
                        at,
                        font: top.here.font,
                        hidden: top.here.hidden || top.here.op_zero,
                        ab: if ours { None } else { top.here.ab.clone() },
                        rot_ancestors: top.rot_ancestors.clone(),
                    });
                }
                "tspan" | "a" => {
                    let link = strip_ns(&child.tag) == "a";
                    let place_before = *next;
                    let mut inner = top.here.clone();
                    take_named(&mut child, &mut inner);
                    if !ours {
                        take_part_opacity(&mut child, &mut inner);
                        tspan_spacing(
                            &mut child,
                            &inner,
                            top.here.font,
                            text_font,
                            top.here.ls,
                        );
                        if !link {
                            *next = take_place(&mut child, &inner, *next);
                        }
                    }
                    let mut says = span_says(&child, link, ours);
                    if !ours { say_lines(&mut says, &inner); }
                    let mut child_rot = top.rot_ancestors.clone();
                    if !ours && !link {
                        if let Some(own_rot) = says.get("rotate").and_then(|s| parse_rotate_tokens(s)) {
                            let rid = rot_lists.len();
                            rot_lists.push(own_rot);
                            child_rot.push(rid);
                        }
                    }
                    let link_has_looks = link && !says.is_empty();
                    merge_outer_says(&mut says, top.outer.as_ref(), ours);
                    let parent_outer_none = top.outer.is_none();
                    let next_outer = (!link || link_has_looks || !parent_outer_none).then(|| says.clone());
                    let emit_empty = parent_outer_none && !link;
                    let kids = std::mem::take(&mut child.children);
                    stack.push(GFrame {
                        outer: next_outer,
                        here: inner,
                        remaining: kids.into_iter(),
                        is_root: false,
                        before_len: out.len(),
                        place_before,
                        emit_empty_if_unchanged: emit_empty,
                        says_if_empty: emit_empty.then_some(says),
                        rot_ancestors: child_rot,
                    });
                }
                _ => {
                    if top.is_root {
                        node.children.push(child);
                    }
                }
            }
        } else {
            let done = stack.pop().unwrap();
            // A span with no letter names no place for the next one.
            if !done.is_root && out.len() == done.before_len { *next = done.place_before; }
            // An empty tspan of the text's own: a paragraph mark.
            if done.emit_empty_if_unchanged && out.len() == done.before_len {
                out.push(Run {
                    attrs: done.says_if_empty.unwrap_or_default(),
                    named: done.here.named,
                    text: String::new(),
                    bare: false,
                    keep_spaces: done.here.keep_spaces,
                    drop_ws_only: done.here.drop_ws_only,
                    at: Place::default(),
                    font: done.here.font,
                    hidden: done.here.hidden || done.here.op_zero,
                    ab: None,
                    rot_ancestors: Vec::new(),
                });
            }
        }
    }
}

/// A tspan's letter spacing is in em here, its line height a multiple of its
/// size and its shift a number (TSPAN.md); a file may say each in any unit, and
/// a shift in a word.
fn tspan_spacing(node: &mut XmlNode, here: &Above, around: f64, text_font: f64, around_ls: LetterSpacing) {
    if let Some(v) = node.attrs.remove("letter-spacing") {
        let low = super::trim_svg_ws(&v).to_ascii_lowercase();
        if matches!(low.as_str(), "normal" | "initial") {
            if around_ls != LetterSpacing::Normal {
                node.attrs.insert("letter-spacing".into(), "0em".into());
            }
        } else if let Some(v) = length_vp(&v, here.font, here.font, here.root_font, here.root_vw, here.root_vh, false).filter(|_| here.font > 0.0) {
            node.attrs.insert("letter-spacing".into(), format!("{}em", fmt(v / here.font)));
        }
    }
    if !node.attrs.contains_key("letter-spacing") && here.font > 0.0 {
        match here.ls {
            LetterSpacing::Px(px) if here.font != text_font || here.font != around => {
                node.attrs.insert("letter-spacing".into(), format!("{}em", fmt(px / here.font)));
            }
            LetterSpacing::Pct(pct) if here.font != text_font => {
                node.attrs.insert("letter-spacing".into(), format!("{}em", fmt(pct / 100.0)));
            }
            _ => {}
        }
    }
    remake(node, "line-height", |s| {
        (here.font > 0.0)
            .then(|| resolve_line_height_px(s, here.font, here.root_font, here.root_vw, here.root_vh))
            .flatten()
            .map(|v| v / here.font)
    });
    remake(node, "baseline-shift", |s| match s {
        "super" => Some(here.font * BS_SUPER_SUB_RATIO),
        "sub" => Some(-here.font * BS_SUPER_SUB_RATIO),
        s => length_vp(s, here.font, here.font, here.root_font, here.root_vw, here.root_vh, false).filter(|v| *v != 0.0),
    });
}

/// Fold the file's own layout: a run of spaces, tabs and line ends is one
/// space, and none at either end of the text. A run that was all layout is left
/// empty and `bare`, which is to say gone. Where the file says to keep its
/// spaces they are kept, but for the indentation between two tspans; that of a
/// `placed` text is gone already.
fn run_has_decor(r: &Run) -> bool {
    r.named.get("text-decoration").is_some_and(|td| {
        td.split(|c: char| c.is_ascii_whitespace() || c == ',')
            .any(|w| {
                w.eq_ignore_ascii_case("underline")
                    || w.eq_ignore_ascii_case("overline")
                    || w.eq_ignore_ascii_case("line-through")
            })
    })
}

fn fold_spaces_run(
    r: &mut Run,
    alone: bool,
    placed: bool,
    ours: bool,
    has_placed: bool,
    is_trailing_bare_ws: bool,
    after_space: &mut bool,
) {
    if r.keep_spaces {
        if !ours && r.drop_ws_only && !r.text.is_empty() && trim_svg_ws(&r.text).is_empty() {
            r.text.clear();
        } else if r.bare && !alone && !placed && r.text.contains('\n') && trim_svg_ws(&r.text).is_empty() {
            if ours || has_placed || (is_trailing_bare_ws && !run_has_decor(r)) {
                r.text.clear();
            } else {
                r.text = r.text.chars().map(|c| if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c }).collect();
            }
        }
        if !r.text.is_empty() { *after_space = false; }
        return;
    }
    let mut folded = String::with_capacity(r.text.len());
    for c in r.text.chars() {
        let space = matches!(c, ' ' | '\t' | '\n' | '\r');
        if !(space && *after_space) { folded.push(if space { ' ' } else { c }); }
        *after_space = space;
    }
    r.bare |= folded.is_empty() && !r.text.is_empty();
    r.text = folded;
}

fn fold_spaces_segments(segments: &mut [TextSeg], placed: bool) {
    let mut after_space = true;
    let total: usize = segments.iter().map(|s| match s {
        TextSeg::Text(rs) | TextSeg::TextPath { runs: rs, .. } => rs.len(),
    }).sum();
    let alone = total == 1;
    let mut has_placed = false;
    let mut last_non_bare_ws: Option<usize> = None;
    let mut flat_idx = 0usize;
    for s in segments.iter() {
        let rs = match s {
            TextSeg::Text(rs) | TextSeg::TextPath { runs: rs, .. } => rs,
        };
        for r in rs {
            if r.at.x.is_some() || r.at.y.is_some() || r.at.dy != 0.0 {
                has_placed = true;
            }
            if !(r.bare && r.text.contains('\n') && trim_svg_ws(&r.text).is_empty()) {
                last_non_bare_ws = Some(flat_idx);
            }
            flat_idx += 1;
        }
    }
    let mut idx = 0usize;
    for s in segments.iter_mut() {
        let rs = match s {
            TextSeg::Text(rs) | TextSeg::TextPath { runs: rs, .. } => rs,
        };
        for r in rs.iter_mut() {
            let is_trailing = last_non_bare_ws.map_or(true, |last| idx > last);
            fold_spaces_run(r, alone, placed, false, has_placed, is_trailing, &mut after_space);
            idx += 1;
        }
    }
    for s in segments.iter_mut().rev() {
        let rs = match s {
            TextSeg::Text(rs) | TextSeg::TextPath { runs: rs, .. } => rs,
        };
        if let Some(last) = rs.iter_mut().rev().find(|r| !r.text.is_empty()) {
            if !last.keep_spaces && last.text.ends_with(' ') {
                last.text.pop();
                last.bare |= last.text.is_empty();
            }
            return;
        }
    }
}

fn fold_spaces(runs: &mut [Run], placed: bool, ours: bool) {
    let mut after_space = true;
    let alone = runs.len() == 1;
    let has_placed = runs.iter().any(|r| r.at.x.is_some() || r.at.y.is_some() || r.at.dy != 0.0);
    let last_non_bare_ws = runs
        .iter()
        .enumerate()
        .rev()
        .find(|(_, r)| !(r.bare && r.text.contains('\n') && trim_svg_ws(&r.text).is_empty()))
        .map(|(i, _)| i);
    for (idx, r) in runs.iter_mut().enumerate() {
        let is_trailing = last_non_bare_ws.map_or(true, |last| idx > last);
        fold_spaces_run(r, alone, placed, ours, has_placed, is_trailing, &mut after_space);
    }
    if let Some(last) = runs.iter_mut().rev().find(|r| !r.text.is_empty())
        && !last.keep_spaces && last.text.ends_with(' ') {
            last.text.pop();
            last.bare |= last.text.is_empty();
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{document_to_svg, parse_xml, svg_to_document, try_svg_to_document};
    use crate::document::document::Document;
    use crate::geometry::element::{Element, PathCommand, TextElem};

    fn one(body: &str) -> Element {
        let doc = svg_to_document(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">{body}</svg>"#));
        (*doc.layers[0].children().unwrap()[0]).clone()
    }
    fn text(body: &str) -> TextElem {
        let Element::Text(t) = one(body) else { panic!("expected a text") };
        t
    }

    /// Every letter under a node, in order.
    fn words(n: &XmlNode) -> String {
        let inner: String = n.children.iter().map(words).collect();
        // The pieces of a node's own text are that text a second time.
        if n.children.iter().any(|c| c.tag == TEXT) { inner } else { n.text.clone() + &inner }
    }

    /// A tree as a list of nodes, each with its words; where a text's lines are
    /// placed is said by tspans that are no part of it (`svg/lines.rs`).
    fn nodes(n: &XmlNode, out: &mut Vec<String>) {
        let mut attrs: Vec<_> = n.attrs.iter().filter(|(k, _)| *k != super::lines::MARK).collect();
        attrs.sort();
        out.push(format!("{} {attrs:?} {:?}", n.tag, words(n)));
        for c in n.children.iter().filter(|c| c.tag != TEXT && !(c.tag == "tspan" && ["x", "display"].iter().any(|p| c.attrs.contains_key(*p)))) {
            nodes(c, out);
        }
    }

    /// What a program writes before the root does not hide it, and a web page
    /// that holds a drawing is a page.
    #[test]
    fn a_drawing_is_known_by_its_first_element() {
        for (text, is) in [
            ("<svg/>", true), ("  <svg>", true), ("<svg:svg xmlns:svg='x'/>", true),
            ("<!-- made by <svg> --><svg/>", true), ("<!DOCTYPE svg [<!ENTITY a '<b>'>]>\n<svg/>", true),
            ("<!DOCTYPE html><html><svg/></html>", false), ("<!-- <svg/> -->", false), ("<svgs/>", false), ("<b>a</b><svg/>", false), ("svg", false), ("", false),
        ] { assert_eq!(super::super::begins_an_svg(text), is, "{text}"); }
    }

    /// A file this app wrote passes through unchanged, node by node: every
    /// fixture, as Save writes it.
    #[test]
    fn a_file_this_app_wrote_is_not_touched() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/svg");
        let mut seen = 0;
        for f in std::fs::read_dir(dir).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_none_or(|e| e != "svg") { continue; }
            let saved = document_to_svg(&svg_to_document(&std::fs::read_to_string(&f).unwrap()));
            let (mut before, mut after) = (Vec::new(), Vec::new());
            let mut tree = parse_xml(&saved).unwrap();
            nodes(&tree, &mut before);
            settle(&mut tree, 0.75, None);
            nodes(&tree, &mut after);
            assert_eq!(after, before, "{}", f.display());
            seen += before.len();
        }
        assert!(seen > 500, "the saved fixtures hold {seen} nodes");
        // The control: a file from another program is changed.
        let mut tree = parse_xml(&std::fs::read_to_string(format!("{dir}/foreign_text.svg")).unwrap()).unwrap();
        let (mut before, mut after) = (Vec::new(), Vec::new());
        nodes(&tree, &mut before);
        settle(&mut tree, 0.75, None);
        nodes(&tree, &mut after);
        assert_ne!(after, before);
    }

    #[test]
    fn a_number_ends_where_the_next_can_only_begin() {
        let all = |s| Numbers::new(s).all();
        assert_eq!(all("1-2.5.5,+3e1 4e-1"), Some(vec![1.0, -2.5, 0.5, 30.0, 0.4]));
        assert_eq!(all(" 5.0 .5 "), Some(vec![5.0, 0.5]));
        // A point wants a digit after it: a list with `5.` in it is no list.
        assert_eq!(all(" 5. .5 "), None);
        assert_eq!(all(""), Some(vec![]));
        assert_eq!(all("1 2px"), None);
        // A `points` list may end with one comma, and a fault drops all of it.
        let points = |s| Numbers::new(s).points_list();
        assert_eq!(points(" 1,2 3-4 , "), [1.0, 2.0, 3.0, -4.0]);
        for fault in ["1 2 x 3", "1 2 3.", "1,,2", ",1 2", "1 2,,"] {
            assert_eq!(points(fault), [0.0; 0], "{fault}");
            assert_eq!(all(fault), None, "{fault}");
        }
        assert_eq!(all("1 2,"), None);
        // An `e` with no number after it is a unit's.
        assert_eq!(length("2em", 0.0, 10.0, 16.0), Some(20.0));
        assert_eq!(length("2rem", 0.0, 10.0, 24.0), Some(48.0));
        assert_eq!(length("auto", 0.0, 10.0, 16.0), None);
    }

    /// Numbers after a close belong to no command: the file is malformed, and
    /// the reader stops at the fault (matching Chrome; it once looped for ever).
    #[test]
    fn numbers_after_a_close_stop_the_path() {
        let Element::Path(p) = one(r#"<path d="M0 0L9 9z5 6L3 3"/>"#) else { panic!("expected a path") };
        assert_eq!(p.d.len(), 3);
        assert_eq!(p.d[2], PathCommand::ClosePath);
    }

    /// A few lines of entities can ask for gigabytes; such a file is refused.
    #[test]
    fn entities_that_would_fill_the_memory_are_refused() {
        let mut dtd = String::from("<!ENTITY a0 \"aaaaaaaaaaaaaaaa\">");
        for i in 1..12 { dtd += &format!("<!ENTITY a{i} \"{}\">", format!("&a{};", i - 1).repeat(16)); }
        let file = |name: &str| format!(r#"<!DOCTYPE svg [{dtd}]><svg xmlns="x"><text>&{name};</text></svg>"#);
        assert!(try_svg_to_document(&file("a11")).is_none());
        let small = file("a1").replace(&dtd, "<!ENTITY a0 \"ab\"><!ENTITY a1 \"&a0;&a0;\">");
        assert!(document_to_svg(&try_svg_to_document(&small).unwrap()).contains(">abab<"));
    }

    /// A shape beside a group is in no group: it wears none of what the group
    /// before it wears, and it stands above it.
    #[test]
    fn a_shape_after_a_group_is_not_in_it() {
        let doc = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><rect id="a" width="1" height="1"/><rect id="b" width="1" height="1"/><g transform="rotate(90)" opacity="0.5"><rect id="c" width="1" height="1"/></g><rect id="d" width="1" height="1"/><rect id="e" width="1" height="1"/></svg>"##);
        let layers: Vec<(bool, Vec<&str>)> = doc.layers.iter().map(|l| {
            (l.common().transform.is_some() || l.common().opacity != 1.0, l.children().unwrap().iter().filter_map(|c| c.common().id.as_deref()).collect())
        }).collect();
        assert_eq!(layers, [(false, vec!["a", "b"]), (true, vec!["c"]), (false, vec!["d", "e"])]);
    }

    /// What another program keeps in `<defs>` with no name, nothing can draw: it
    /// is no master, in a file with uses or without.
    #[test]
    fn a_definition_with_no_name_is_no_master() {
        let doc = svg_to_document(r#"<svg xmlns="x"><defs><g><symbol id="s"><path d="M0 0L9 9"/></symbol></g><rect id="m" width="1" height="1" fill="none" stroke="none"/></defs><rect width="1" height="1"/></svg>"#);
        assert_eq!(doc.symbols.iter().map(|m| m.common().id.as_deref()).collect::<Vec<_>>(), [Some("m")]);
    }

    /// The same file with another system's line ends is the same drawing.
    #[test]
    fn line_ends_are_one_line_end() {
        let svg = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/svg/foreign_text.svg")).unwrap();
        let svg = svg.replace("\r\n", "\n").replace("a  b <tspan", "a\nb <tspan");
        let read = |s: &str| crate::geometry::test_json::document_to_test_json(&svg_to_document(s));
        assert_eq!(read(&svg.replace('\n', "\r\n")), read(&svg));
        assert_eq!(read(&svg.replace('\n', "\r")), read(&svg));
    }

    /// A corner round one way and square the other is saved as it is: one
    /// radius alone in a file stands for both.
    #[test]
    fn one_corner_radius_is_saved_with_the_other() {
        let Element::Rect(mut r) = one(r#"<rect width="9" height="9" rx="4" ry="0" fill="none" stroke="none"/>"#) else { panic!("expected a rect") };
        assert_eq!((r.rx, r.ry), (3.0, 0.0));
        (r.rx, r.ry) = (0.0, 3.0);
        let mut doc = svg_to_document("<svg xmlns=\"x\"><rect/></svg>");
        doc.layers[0].children_mut().unwrap()[0] = std::rc::Rc::new(Element::Rect(r));
        let Element::Rect(back) = &*svg_to_document(&document_to_svg(&doc)).layers[0].children().unwrap()[0].clone() else { panic!("expected a rect") };
        assert_eq!((back.rx, back.ry), (0.0, 3.0));
    }

    /// Ten uses of ten uses, ten deep, are ten thousand million shapes. The
    /// file opens with those there is room for.
    #[test]
    fn uses_of_uses_stop_at_the_room() {
        let mut defs = String::from(r#"<rect id="u0" width="1" height="1"/>"#);
        for i in 1..11 { defs += &format!(r##"<g id="u{i}">{}</g>"##, format!(r##"<use href="#u{}"/>"##, i - 1).repeat(10)); }
        let mut tree = parse_xml(&format!(r##"<svg xmlns="x"><defs>{defs}</defs><use href="#u10"/></svg>"##)).unwrap();
        open_uses(&mut tree);
        fn count(n: &XmlNode) -> usize { 1 + n.children.iter().map(count).sum::<usize>() }
        let n = count(&tree);
        assert!((1000..2 * USE_ROOM).contains(&n), "{n} elements");
    }

    const PAINTED: &str = r#"<rect id="u0" width="1" height="1" fill="none" stroke="none"/>"#;
    fn file(defs: &str, body: &str) -> Document { svg_to_document(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><defs>{defs}</defs>{body}</svg>"#)) }
    fn drawn(doc: &Document) -> Vec<&Element> { doc.layers.iter().flat_map(|l| l.children().into_iter().flatten()).map(|c| &**c).collect() }

    /// Live copies of live copies are asked about once each, not once for every
    /// way to them: a file of one kilobyte could take for ever to open.
    #[test]
    fn uses_of_painted_uses_open_at_once() {
        let mut defs = PAINTED.to_string();
        for i in 1..7 { defs += &format!(r##"<g id="u{i}">{}</g>"##, format!(r##"<use href="#u{}"/>"##, i - 1).repeat(10)); }
        let from = std::time::Instant::now();
        assert_eq!(file(&defs, r##"<use href="#u6"/>"##).symbols.len(), 7);
        // It takes a millisecond; asked again and again, seven seconds.
        assert!(from.elapsed().as_secs() < 3, "{:?}", from.elapsed());
    }

    /// A use of a use of a use, as many as a file likes: the first copies of a
    /// shape that is kept are live, the deeper ones are opened, and past the
    /// deepest nothing is drawn. (It once ended the program.)
    #[test]
    fn a_long_chain_of_uses_ends() {
        let chain = |leaf: &str, n: usize| {
            let uses: String = (1..=n).map(|i| format!(r##"<use id="u{i}" href="#u{}"/>"##, i - 1)).collect();
            file(&format!("{leaf}{uses}"), &format!(r##"<use href="#u{n}"/>"##))
        };
        // Asked from its far end, it is as long.
        let back = |n: usize| {
            let uses: String = (1..=n).rev().map(|i| format!(r##"<use id="u{i}" href="#u{}"/>"##, i - 1)).collect();
            file(&format!("{uses}{PAINTED}"), &format!(r##"<use href="#u{n}"/>"##))
        };
        let doc = chain(PAINTED, 60);
        assert_eq!(doc.symbols.len(), 33);
        assert!(matches!(drawn(&doc)[..], [Element::Live(_)]));
        let doc = chain(r#"<rect id="u0" width="1" height="1"/>"#, 60);
        assert_eq!(doc.symbols.len(), 0);
        assert!(matches!(drawn(&doc)[..], [Element::Rect(_)]));
        assert!(drawn(&chain(r#"<rect id="u0" width="1" height="1"/>"#, 20_000)).is_empty());
        assert!(matches!(drawn(&back(60))[..], [Element::Live(_)]));
        assert!(drawn(&back(20_000)).is_empty());
    }

    #[test]
    fn svg_text_decoration_hoist_corpus() {
        let raw = include_str!(concat!("../../../../test_fixtures/", "svg_css/text_decoration_hoist.json"));
        let root: serde_json::Value = serde_json::from_str(raw).expect("valid json");
        for case in root["cases"].as_array().expect("cases array") {
            let name = case["name"].as_str().expect("name");
            let svg = case["svg"].as_str().expect("svg");
            let twin_svg = case["twin_svg"].as_str().expect("twin_svg");
            let got = crate::geometry::test_json::document_to_test_json(&super::super::svg_to_document(svg));
            let want = crate::geometry::test_json::document_to_test_json(&super::super::svg_to_document(twin_svg));
            assert_eq!(got, want, "case {name} diverged from twin");
        }
    }

    /// A name said twice is the first one's: a master that goes takes no other
    /// with it.
    #[test]
    fn a_name_said_twice_is_the_first_ones() {
        let doc = file(&format!(r#"{PAINTED}<g><rect id="u0" width="9" height="9"/></g>"#), r##"<use href="#u0"/>"##);
        assert_eq!(doc.symbols.len(), 1);
        assert!(matches!(drawn(&doc)[..], [Element::Live(_)]));
    }

    /// Masters that each draw from inside the one before, the first of which is
    /// none: none is, one after another, and the shape is drawn.
    #[test]
    fn masters_that_draw_from_one_that_is_none_are_none() {
        for n in [2, 20, 200] {
            let mut defs = r#"<g id="m0"><rect width="1" height="1"/><rect id="r0" width="1" height="1" fill="none" stroke="none"/></g>"#.to_string();
            for i in 1..n { defs += &format!(r##"<g id="m{i}"><use href="#r{}"/><rect id="r{i}" width="1" height="1" fill="none" stroke="none"/></g>"##, i - 1); }
            let doc = file(&defs, &format!(r##"<use href="#r{}"/>"##, n - 1));
            assert!(doc.symbols.is_empty(), "{n}");
            assert!(matches!(drawn(&doc)[..], [Element::Rect(_)]), "{n}");
        }
    }

    /// The spaces of a flat text this app wrote are its own, however many.
    #[test]
    fn a_saved_texts_spaces_and_lines_are_kept() {
        let flat = r#"<text x="1" y="2" font-family="Arial" font-size="12" fill="none" stroke="none">"#;
        assert_eq!(text(&format!("{flat} a  b\n\nc </text>")).content(), " a  b\n\nc ");
        assert_eq!(text(&format!("{flat} </text>")).content(), " ");
        // The same words in a file that is not ours are laid out by the file.
        assert_eq!(text("<text x=\"1\" y=\"2\"> a  b\n\nc </text>").content(), "a b c");
    }

    /// A word that is only a space between two styled words is kept by Save and
    /// by Copy.
    /// A size without an end is no size: it is as if the file did not say it.
    #[test]
    fn a_number_without_an_end_is_not_said() {
        for n in ["inf", "-inf", "infinity", "nan", "1e999"] {
            let doc = svg_to_document(&format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="i" xmlns:sodipodi="s" viewBox="0 0 96 96"><sodipodi:namedview><inkscape:page id="p" x="{n}" y="8" width="{n}" height="80"/></sodipodi:namedview><rect x="{n}" y="8" width="16" height="{n}" opacity="{n}"/></svg>"#));
            let p = &doc.artboards[0];
            assert_eq!((p.x, p.y, p.width, p.height), (0.0, 6.0, 0.0, 60.0), "{n}");
            let Element::Rect(r) = &*doc.layers[0].children().unwrap()[0] else { panic!("expected a rect") };
            assert_eq!((r.x, r.y, r.width, r.height, r.common.opacity), (0.0, 6.0, 12.0, 0.0, 1.0), "{n}");
        }
    }

    /// A text at the top of the page is no layer: a copy of it stays live, as a
    /// shape's does.
    #[test]
    fn a_copy_of_a_text_at_the_top_stays_live() {
        for original in [r#"<text id="t" x="5" y="20" font-family="Arial" font-size="12" fill="rgb(0,0,0)" stroke="none">one</text>"#,
                         r#"<rect id="t" width="5" height="20" fill="rgb(0,0,0)" stroke="none"/>"#] {
            let doc = svg_to_document(&format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96">{original}<use href="#t" x="10" y="20"/></svg>"##));
            let last = doc.layers[0].children().unwrap().last().unwrap().clone();
            assert!(matches!(&*last, Element::Live(crate::geometry::live::LiveVariant::Reference(_))), "{original}: {last:?}");
        }
    }

    #[test]
    fn a_lone_space_in_a_tspan_survives() {
        use super::super::{tspans_from_svg_fragment, tspans_to_svg_fragment};
        let svg = r#"<text font-family="Arial" font-size="12" fill="none" stroke="none" xml:space="preserve"><tspan font-weight="bold">one</tspan><tspan> </tspan><tspan font-style="italic">two</tspan></text>"#;
        let words = |t: &[crate::geometry::tspan::Tspan]| t.iter().map(|t| t.content.clone()).collect::<Vec<_>>();
        let t = text(svg);
        assert_eq!(words(&t.tspans), ["one", " ", "two"]);
        assert_eq!(words(&tspans_from_svg_fragment(&tspans_to_svg_fragment(&t.tspans)).unwrap()), ["one", " ", "two"]);
        // However the file writes the space.
        for space in [" ", "&#32;", "&#x20;", "&#010;", "&#xA;"] {
            assert_eq!(text(&format!("<text><tspan font-weight=\"bold\">one</tspan><tspan>{space}</tspan><tspan>two</tspan></text>")).content(), "one two", "{space}");
        }
    }

    #[test]
    fn svg_split_text_transform_corpus() {
        let raw = include_str!(concat!("../../../../test_fixtures/", "svg_css/split_text_transform.json"));
        let root: serde_json::Value = serde_json::from_str(raw).expect("valid json");
        for case in root["cases"].as_array().expect("cases array") {
            let name = case["name"].as_str().expect("name");
            let svg = case["svg"].as_str().expect("svg");
            let twin_svg = case["twin_svg"].as_str().expect("twin_svg");
            let got = crate::geometry::test_json::document_to_test_json(&super::super::svg_to_document(svg));
            let want = crate::geometry::test_json::document_to_test_json(&super::super::svg_to_document(twin_svg));
            assert_eq!(got, want, "case {name} diverged from twin");
        }
    }

    /// A style may say to keep the spaces, or a group above.
    #[test]
    fn a_style_may_keep_the_spaces() {
        assert_eq!(text(r#"<text style="white-space: pre">a  b</text>"#).content(), "a  b");
        assert_eq!(text(r#"<text style="white-space:normal">a  b</text>"#).content(), "a b");
        let Element::Group(g) = one(r#"<g><g xml:space="preserve"><text>a  b</text></g></g>"#) else { panic!("expected a group") };
        let Element::Text(t) = &*g.children[0] else { panic!("expected a text") };
        assert_eq!(t.content(), "a  b", "said on the group above");
    }

    /// Item 278: nested `<svg>`/`<symbol>`/`<use>` — non-inherited `overflow` on fold,
    /// full-grammar `preserveAspectRatio`, and visible `<symbol>` viewport sizing when needed.
    #[test]
    fn svg_nested_drawing_corpus() {
        let raw = include_str!(concat!("../../../../test_fixtures/", "svg_css/nested_drawing.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid nested_drawing.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 18);
        let mut wrong = Vec::new();
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            if got != want {
                wrong.push(format!("{name}:\n  got:  {got}\n  want: {want}"));
            }
        }
        assert!(wrong.is_empty(), "Item 278 {} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// A font in one word resets what it does not say; a word that is no font
    /// changes nothing.
    #[test]
    fn a_font_in_one_word() {
        let t = text(r#"<text style="font: 300 italic 20px/1.5 'A B', serif" font-weight="bold">a</text>"#);
        assert_eq!((t.font_size, t.font_family.as_str(), t.font_style.as_str(), t.font_weight.as_str(), t.line_height.as_str()), (15.0, "'A B', serif", "italic", "300", "22.5pt"));
        assert_eq!(text(r#"<text style="font: inherit">a</text>"#).font_size, 12.0);
        assert_eq!(text(r#"<text style="font: bold">a</text>"#).font_weight, "normal");
    }

    /// Item 292: an inner `dx`/`dy` on a tspan replaces an outer `dx`/`dy` on the
    /// text or enclosing tspan, while preserving the text's `dominant-baseline` offset.
    #[test]
    fn svg_text_first_shift_corpus() {
        let raw = include_str!(concat!("../../../../test_fixtures/", "svg_css/text_first_shift.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid text_first_shift.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 20);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            assert_eq!(got, want, "{name}");
        }
    }

    /// Item 295: per-run `dominant-baseline` at each run's own `font-size`, and
    /// additive nested `baseline-shift` across `<tspan>`, `<a>`, and `<textPath>`.
    #[test]
    fn svg_text_baselines_add_corpus() {
        let raw = include_str!(concat!("../../../../test_fixtures/", "svg_css/text_baselines_add.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid text_baselines_add.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 18);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            assert_eq!(got, want, "{name}");
        }
    }
}
