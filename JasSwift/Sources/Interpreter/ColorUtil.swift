/// Color conversion utilities matching the Rust/Python implementations.

import Foundation

/// The nearest multiple of 51, the channels of a web-safe colour.
func webSafeChannel(_ c: UInt8) -> UInt8 { UInt8((Int(c) + 25) / 51 * 51) }

/// The colour a person's word in a hex box names (`cp_hex`), or nil for a word that names
/// none, and then nothing changes: six hex digits, spaces round them and one `#` before
/// them allowed. Held to `test_fixtures/algorithms/typed_hex.json`; Rust `typed_hex`.
func typedHex(_ text: String, webSafe: Bool) -> (UInt8, UInt8, UInt8)? {
    var h = text.trimmingCharacters(in: .whitespacesAndNewlines)
    if h.hasPrefix("#") { h.removeFirst() }
    guard h.count == 6, isAsciiHex(h) else { return nil }
    let (r, g, b) = parseHex(h)
    return webSafe ? (webSafeChannel(r), webSafeChannel(g), webSafeChannel(b)) : (r, g, b)
}

/// Parse a hex color string to (r, g, b). Returns (0, 0, 0) for invalid input.
public func parseHex(_ c: String) -> (UInt8, UInt8, UInt8) {
    var h = String(c.drop { $0 == "#" })
    if h.count == 3 {
        let chars = Array(h)
        h = "\(chars[0])\(chars[0])\(chars[1])\(chars[1])\(chars[2])\(chars[2])"
    }
    guard h.count == 6, isAsciiHex(h) else { return (0, 0, 0) }
    let chars = Array(h)
    let rStr = String(chars[0...1])
    let gStr = String(chars[2...3])
    let bStr = String(chars[4...5])
    let r = UInt8(rStr, radix: 16) ?? 0
    let g = UInt8(gStr, radix: 16) ?? 0
    let b = UInt8(bStr, radix: 16) ?? 0
    return (r, g, b)
}

/// Convert RGB to 6-digit hex with # prefix.
public func rgbToHex(_ r: UInt8, _ g: UInt8, _ b: UInt8) -> String {
    String(format: "#%02x%02x%02x", r, g, b)
}

/// Convert RGB (0-255) to HSB (h: 0-359, s: 0-100, b: 0-100).
public func rgbToHsb(_ r: UInt8, _ g: UInt8, _ b: UInt8) -> (Int, Int, Int) {
    let r1 = Double(r) / 255.0
    let g1 = Double(g) / 255.0
    let b1 = Double(b) / 255.0
    let mx = max(r1, g1, b1)
    let mn = min(r1, g1, b1)
    let d = mx - mn
    let s = mx == 0.0 ? 0.0 : d / mx
    let v = mx
    var h = 0.0
    if d > 0.0 {
        if mx == r1 {
            h = ((g1 - b1) / d + (g1 < b1 ? 6.0 : 0.0)) / 6.0
        } else if mx == g1 {
            h = ((b1 - r1) / d + 2.0) / 6.0
        } else {
            h = ((r1 - g1) / d + 4.0) / 6.0
        }
    }
    let hue = Int((h * 360.0).rounded()) % 360
    return (hue, Int((s * 100.0).rounded()), Int((v * 100.0).rounded()))
}

/// Clamp one colour channel into `lo...hi`, mapping NaN to `lo`.
///
/// The colour primitives document their channels' ranges (`hsb` 0-360 / 0-100,
/// `cmyk` and `grayscale` 0-100) and this is how they enforce them: clamp the
/// INPUT, before any arithmetic. Clamping the input rather than saturating the
/// output is what makes the ports equal by construction. The formulas are
/// monotonic per channel, so for ONE out-of-range channel the two approaches
/// agree; they diverge when two channels overflow with signs that multiply back
/// positive — unclamped, `cmyk(150, 0, 0, 150)` computes
/// `(1-1.5)*(1-1.5)*255 = +63.75`, a bogus mid-grey that looks like a real
/// colour, where clamping gives black. NaN maps to `lo` for the same reason: it
/// is the one answer both ports can spell identically, where a cast would
/// saturate NaN to 0 in Rust and TRAP here. Rust twin is
/// `color_util::clamp_channel`. Risk R9, transcripts/CORPUS_CENSUS.md §7.
public func clampChannel(_ v: Double, _ lo: Double, _ hi: Double) -> Double {
    if v.isNaN { return lo }
    return min(max(v, lo), hi)
}

/// Convert a Double to 0...255 the way Rust's `v as u8` does: truncate toward
/// zero, saturate at both bounds, NaN to 0.
///
/// Swift's own `UInt8(_:)` and `Int(_:)` are precondition failures outside
/// range, so anywhere Rust writes `as u8` this port must write this instead —
/// otherwise the same arithmetic is a clamped byte there and a crash here.
/// Note `quantise8` above is the sibling for a 0...1 FLOAT component (it
/// multiplies by 255 and rounds); this one takes a value already in 0...255
/// units and truncates, which is what `as u8` does.
public func saturatingUInt8(_ v: Double) -> UInt8 {
    if v.isNaN { return 0 }
    if v <= 0.0 { return 0 }
    if v >= 255.0 { return 255 }
    return UInt8(v)
}

/// The Color panel's colour bar (`cp_color_bar`): the colour it shows at a
/// point normalized to [0, 1]² — `u` left to right, `v` top to bottom, each
/// clamped. Hue is 360 u. The top half ramps saturation 0 → 100 % while
/// brightness goes 100 → 80 %; the bottom half holds saturation at 100 % while
/// brightness goes 80 → 0 % (workspace/panels/color.yaml). ONE mapping: every
/// view of the bar calls it with its own pixel point divided by its own size.
/// Mirrors Rust `color_util::color_bar_rgb`; held to
/// `test_fixtures/algorithms/color_bar.json`.
public func colorBarRgb(_ u: Double, _ v: Double) -> (UInt8, UInt8, UInt8) {
    let u = min(max(u, 0.0), 1.0)
    let v = min(max(v, 0.0), 1.0)
    let sat: Double
    let br: Double
    if v <= 0.5 {
        let t = v / 0.5
        sat = t * 100.0
        br = 100.0 - t * 20.0
    } else {
        let t = (v - 0.5) / 0.5
        sat = 100.0
        br = 80.0 * (1.0 - t)
    }
    return hsbToRgb(360.0 * u, sat, br)
}

/// ``colorBarRgb(_:_:)`` as `#rrggbb` lowercase.
public func colorBarHex(_ u: Double, _ v: Double) -> String {
    let (r, g, b) = colorBarRgb(u, v)
    return rgbToHex(r, g, b)
}

/// The Color Picker's vertical strip (`cp_colorbar`): the value of its channel
/// at `v`, 0 at the top to 1 at the bottom, clamped. TOP IS MAX for every
/// channel (h 359, s and b 100, r g b 255), so the H-mode picture is red,
/// magenta, blue, cyan, green, yellow, red top to bottom and a pick lands on
/// the hue drawn under it. Held to `test_fixtures/algorithms/picker_picks.json`.
public func stripValue(v: Double, max: Double) -> Double {
    (1.0 - Swift.min(Swift.max(v, 0.0), 1.0)) * max
}

/// The Color Picker's field (`cp_gradient`): the saturation and brightness at
/// a point normalized to [0, 1]², each clamped. `u` left to right is
/// saturation 0 → 100; `v` top to bottom is brightness 100 → 0. Held to
/// `test_fixtures/algorithms/picker_picks.json`.
public func gradientSB(u: Double, v: Double) -> (Double, Double) {
    (100.0 * Swift.min(Swift.max(u, 0.0), 1.0), 100.0 * (1.0 - Swift.min(Swift.max(v, 0.0), 1.0)))
}

/// Convert HSB (h: 0-360, s: 0-100, b: 0-100) to RGB (0-255).
///
/// Channels outside those ranges are clamped (see ``clampChannel``). Hue's
/// upper bound is 360, not 359: 360 is the wrap point that the colour corpus
/// pins as identical to 0 (`torgb_hue_360_is_red`).
public func hsbToRgb(_ h: Double, _ s: Double, _ b: Double) -> (UInt8, UInt8, UInt8) {
    let h = clampChannel(h, 0.0, 360.0)
    let s = clampChannel(s, 0.0, 100.0)
    let b = clampChannel(b, 0.0, 100.0)
    let s1 = s / 100.0
    let b1 = b / 100.0
    let c = b1 * s1
    let x = c * (1.0 - abs((h / 60.0).truncatingRemainder(dividingBy: 2.0) - 1.0))
    let m = b1 - c
    let (r1, g1, b1_): (Double, Double, Double)
    if h < 60.0 {
        (r1, g1, b1_) = (c, x, 0.0)
    } else if h < 120.0 {
        (r1, g1, b1_) = (x, c, 0.0)
    } else if h < 180.0 {
        (r1, g1, b1_) = (0.0, c, x)
    } else if h < 240.0 {
        (r1, g1, b1_) = (0.0, x, c)
    } else if h < 300.0 {
        (r1, g1, b1_) = (x, 0.0, c)
    } else {
        (r1, g1, b1_) = (c, 0.0, x)
    }
    return (
        UInt8(((r1 + m) * 255.0).rounded()),
        UInt8(((g1 + m) * 255.0).rounded()),
        UInt8(((b1_ + m) * 255.0).rounded())
    )
}

/// The Color panel's eleven channel values for one colour.
///
/// `bl` is the blue channel's YAML name (`b` is brightness in `color.yaml`), and
/// the fields carry the YAML's units: `r`/`g`/`bl` 0–255, `h` 0–359, everything
/// else 0–100. Swift twin of Rust's `color_util::PanelChannels`.
public struct PanelChannels: Equatable {
    public var r: Int, g: Int, bl: Int
    public var h: Int, s: Int, b: Int
    public var c: Int, m: Int, y: Int, k: Int
    public var hex: String
}

/// Quantise a float colour component in 0...1 to 8 bits.
///
/// Half rounds AWAY from zero and the result SATURATES. Both halves are
/// deliberate: `Double.rounded()` matches Rust's `f64::round`, and the clamp
/// matches what `as u8` does to an out-of-range float in Rust — where
/// `UInt8(_:)` in Swift would instead be a precondition failure, i.e. a crash
/// on a colour the other port renders.
public func quantise8(_ v: Double) -> Int {
    let x = (v * 255.0).rounded()
    if x.isNaN { return 0 }
    return Int(max(0.0, min(255.0, x)))
}

/// Derive every Color-panel channel from a float colour — QUANTISING TO 8 BITS
/// FIRST, then converting those three integers.
///
/// The ORDER is the contract, and it is the whole reason this is one function
/// rather than a line of arithmetic in each caller. A reader that instead asks
/// the float colour for its own hue / saturation / brightness answers up to a
/// whole unit differently, because the 8-bit grid the panel displays on is
/// coarser than the float colour it came from. That used to be a cosmetic
/// display difference; once the panel's WRITE path started recomputing the
/// unedited channels from this same map, it reached the COMMITTED colour — this
/// port committed `664040` where Rust committed `664141` for the same drag
/// (COLORTIERS, 2026-07-26). The hand-rolled float CMYK it replaces was worse
/// than off-by-one: it published 129% and -40% for colours the shared corpus
/// pins at 100 and 0.
///
/// Gated across the ports by `test_fixtures/algorithms/color_convert.json`'s
/// `panel_channels` vectors; Rust twin is `color_util::panel_channels`.
public func panelChannels(rf: Double, gf: Double, bf: Double) -> PanelChannels {
    let r = quantise8(rf), g = quantise8(gf), bl = quantise8(bf)
    let (h, s, br) = rgbToHsb(UInt8(r), UInt8(g), UInt8(bl))
    let (c, m, y, k) = rgbToCmyk(UInt8(r), UInt8(g), UInt8(bl))
    return PanelChannels(
        r: r, g: g, bl: bl, h: h, s: s, b: br, c: c, m: m, y: y, k: k,
        hex: String(format: "%02x%02x%02x", r, g, bl))
}

/// The overlay's entry point: the panel channels for a `Color`.
///
/// It goes through `toRgba()` and NOT `toHsba()`, deliberately. `toHsba()` on a
/// `.hsb` colour short-circuits and hands back the exact triple the colour was
/// constructed with — bypassing the 8-bit grid entirely — and the two reachable
/// `.hsb` producers (a colour-bar click, and Complement, which is `.hsb` in both
/// ports) are precisely where the ports disagreed. Rust has no such
/// short-circuit to take: `build_live_panel_overrides` starts from `to_rgba()`.
public func panelChannels(for color: Color) -> PanelChannels {
    let (rf, gf, bf, _) = color.toRgba()
    return panelChannels(rf: rf, gf: gf, bf: bf)
}

/// Convert RGB (0-255) to CMYK (0-100 each).
public func rgbToCmyk(_ r: UInt8, _ g: UInt8, _ b: UInt8) -> (Int, Int, Int, Int) {
    if r == 0 && g == 0 && b == 0 {
        return (0, 0, 0, 100)
    }
    let c1 = 1.0 - Double(r) / 255.0
    let m1 = 1.0 - Double(g) / 255.0
    let y1 = 1.0 - Double(b) / 255.0
    let k1 = min(c1, m1, y1)
    return (
        Int(((c1 - k1) / (1.0 - k1) * 100.0).rounded()),
        Int(((m1 - k1) / (1.0 - k1) * 100.0).rounded()),
        Int(((y1 - k1) / (1.0 - k1) * 100.0).rounded()),
        Int((k1 * 100.0).rounded())
    )
}
