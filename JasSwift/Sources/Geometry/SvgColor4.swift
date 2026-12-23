import Foundation

/// CSS Color 4 & 5 parser and color-space converter for SVG import (row 744).
///
/// Mirrors Python `jas/geometry/svg_color4.py` and Rust
/// `jas_dioxus/src/geometry/svg/color4.rs`.

private let color4MaxDepth = 16

private let mSrgbToD65: [Double] = [
    0.4123907992659595, 0.357584339383878, 0.1804807884018343,
    0.21263900587151036, 0.715168678767756, 0.07219231536073371,
    0.01933081871559185, 0.11919477979462599, 0.9505321522496607,
]
private let mD65ToSrgb: [Double] = [
    3.2409699419045226, -1.537383177570094, -0.4986107602930034,
    -0.9692436362808796, 1.8759675015077202, 0.04155505740717559,
    0.05563007969699366, -0.20397695888897652, 1.0569715142428786,
]
private let mD65ToD50: [Double] = [
    1.0479298208405488, 0.022946793341019088, -0.05019222954313557,
    0.029627815688159344, 0.990434484573249, -0.01707382502938514,
    -0.009243058152591178, 0.015055144896577895, 0.7518742899580008,
]
private let mD50ToD65: [Double] = [
    0.9554734527042182, -0.023098536874261423, 0.0632593086610217,
    -0.028369706963208136, 1.0099954580058226, 0.021041398966943008,
    0.012314001688319899, -0.020507696433477912, 1.3303659366080753,
]
private let mP3ToD65: [Double] = [
    0.4865709486482162, 0.26566769316909306, 0.1982172852343625,
    0.2289745640697488, 0.6917385218365064, 0.079286914093745,
    0.0, 0.04511338185890264, 1.043944368900976,
]
private let mD65ToP3: [Double] = [
    2.493496911941425, -0.9313836179191239, -0.40271078445071684,
    -0.8294889695615747, 1.9103568273514772, 0.02496426699850164,
    0.03584583024378447, -0.07617238926804182, 0.9568845240076872,
]
private let mA98ToD65: [Double] = [
    0.5766690429101305, 0.1855582379065463, 0.1882286462349947,
    0.29734497525053605, 0.6273635662554661, 0.07529145849399788,
    0.02703136138641234, 0.07068885253582723, 0.9913375368376388,
]
private let mD65ToA98: [Double] = [
    2.0415879038107465, -0.5650069742788596, -0.34473135077832956,
    -0.9692436362808795, 1.8759675015077202, 0.04155505740717557,
    0.013444280632031142, -0.11836239223101838, 1.0151749943912054,
]
private let mProphotoToD50: [Double] = [
    0.7977604896723027, 0.13518583717574031, 0.0313493495815248,
    0.2880711282292934, 0.7118432178101014, 0.00008565396060525902,
    0.0, 0.0, 0.8251046025104601,
]
private let mD50ToProphoto: [Double] = [
    1.3457989731028281, -0.25558010007997534, -0.05110628506753401,
    -0.5446224939028347, 1.5082327413132781, 0.02053603239147973,
    0.0, 0.0, 1.2119675456389454,
]
private let mRec2020ToD65: [Double] = [
    0.6369580483012914, 0.14461690358620832, 0.1688809751641721,
    0.2627002120112671, 0.6779980715188708, 0.05930171646986196,
    0.0, 0.028072693049087428, 1.060985057710791,
]
private let mD65ToRec2020: [Double] = [
    1.7166511879712674, -0.35567078377639233, -0.25336628137365974,
    -0.6666843518324892, 1.6164812366349395, 0.01576854581391113,
    0.017639857445310783, -0.042770613257808524, 0.9421031212354738,
]

private let d50Wx: Double = 0.3457 / 0.3585
private let d50Wy: Double = 1.0
private let d50Wz: Double = (1.0 - 0.3457 - 0.3585) / 0.3585
private let labEps: Double = 216.0 / 24389.0
private let labKappa: Double = 24389.0 / 27.0
private let r2020Alpha: Double = 1.09929682680944
private let r2020Beta: Double = 0.018053968510807

private func lookupSystemColor(_ low: String) -> (Int, Int, Int)? {
    switch low {
    case "accentcolor", "highlight", "selecteditem": return (0, 117, 255)
    case "accentcolortext", "canvas", "field", "highlighttext", "selecteditemtext": return (255, 255, 255)
    case "activetext": return (255, 0, 0)
    case "buttonborder": return (118, 118, 118)
    case "buttonface": return (239, 239, 239)
    case "buttontext", "canvastext", "fieldtext", "marktext": return (0, 0, 0)
    case "graytext": return (128, 128, 128)
    case "linktext": return (0, 0, 238)
    case "mark": return (255, 255, 0)
    case "visitedtext": return (85, 26, 139)
    default: return nil
    }
}

private func c4Clamp01(_ v: Double) -> Double {
    if v.isNaN || v <= 0.0 { return 0.0 }
    if v >= 1.0 { return 1.0 }
    return v
}

private func c4RemEuclid(_ x: Double, _ m: Double) -> Double {
    let r = x.truncatingRemainder(dividingBy: m)
    return r < 0.0 ? r + m : r
}

private func c4Mat3(_ m: [Double], _ x: Double, _ y: Double, _ z: Double) -> (Double, Double, Double) {
    (
        m[0] * x + m[1] * y + m[2] * z,
        m[3] * x + m[4] * y + m[5] * z,
        m[6] * x + m[7] * y + m[8] * z
    )
}

private func c4SrgbToLin(_ c: Double) -> Double {
    let a = abs(c)
    if a > 0.04045 { return copysign(pow((a + 0.055) / 1.055, 2.4), c) }
    return c / 12.92
}

private func c4LinToSrgb(_ c: Double) -> Double {
    let a = abs(c)
    if a > 0.0031308 { return copysign(1.055 * pow(a, 1.0 / 2.4) - 0.055, c) }
    return 12.92 * c
}

private func c4A98ToLin(_ c: Double) -> Double { copysign(pow(abs(c), 563.0 / 256.0), c) }
private func c4LinToA98(_ c: Double) -> Double { copysign(pow(abs(c), 256.0 / 563.0), c) }

private func c4ProphotoToLin(_ c: Double) -> Double {
    let a = abs(c)
    if a <= 16.0 / 512.0 { return c / 16.0 }
    return copysign(pow(a, 1.8), c)
}

private func c4LinToProphoto(_ c: Double) -> Double {
    let a = abs(c)
    if a < 1.0 / 512.0 { return 16.0 * c }
    return copysign(pow(a, 1.0 / 1.8), c)
}

private func c4Rec2020ToLin(_ c: Double) -> Double {
    let a = abs(c)
    if a < r2020Beta * 4.5 { return c / 4.5 }
    return copysign(pow((a + r2020Alpha - 1.0) / r2020Alpha, 1.0 / 0.45), c)
}

private func c4LinToRec2020(_ c: Double) -> Double {
    let a = abs(c)
    if a < r2020Beta { return 4.5 * c }
    return copysign(r2020Alpha * pow(a, 0.45) - (r2020Alpha - 1.0), c)
}

private func c4XyzD65ToSrgbUnclamped(_ x: Double, _ y: Double, _ z: Double) -> (Double, Double, Double) {
    let (lr, lg, lb) = c4Mat3(mD65ToSrgb, x, y, z)
    return (c4LinToSrgb(lr), c4LinToSrgb(lg), c4LinToSrgb(lb))
}

private func c4SrgbToXyzD65(_ r: Double, _ g: Double, _ b: Double) -> (Double, Double, Double) {
    c4Mat3(mSrgbToD65, c4SrgbToLin(r), c4SrgbToLin(g), c4SrgbToLin(b))
}

private func c4LabToSrgb(_ lVal: Double, _ a: Double, _ b: Double) -> (Double, Double, Double) {
    let f1 = (lVal + 16.0) / 116.0
    let f0 = a / 500.0 + f1
    let f2 = f1 - b / 200.0
    let x = f0 * f0 * f0 > labEps ? f0 * f0 * f0 : (116.0 * f0 - 16.0) / labKappa
    let y = lVal > labKappa * labEps ? f1 * f1 * f1 : lVal / labKappa
    let z = f2 * f2 * f2 > labEps ? f2 * f2 * f2 : (116.0 * f2 - 16.0) / labKappa
    let (x65, y65, z65) = c4Mat3(mD50ToD65, x * d50Wx, y * d50Wy, z * d50Wz)
    let (r, g, bl) = c4XyzD65ToSrgbUnclamped(x65, y65, z65)
    return (c4Clamp01(r), c4Clamp01(g), c4Clamp01(bl))
}

private func c4SrgbToLab(_ r: Double, _ g: Double, _ b: Double) -> (Double, Double, Double) {
    let (x65, y65, z65) = c4SrgbToXyzD65(r, g, b)
    let (x50, y50, z50) = c4Mat3(mD65ToD50, x65, y65, z65)
    func f(_ t: Double) -> Double { t > labEps ? cbrt(t) : (labKappa * t + 16.0) / 116.0 }
    let fx = f(x50 / d50Wx)
    let fy = f(y50 / d50Wy)
    let fz = f(z50 / d50Wz)
    return (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
}

private func c4OklabToSrgb(_ lVal: Double, _ a: Double, _ b: Double) -> (Double, Double, Double) {
    let l_ = lVal + 0.3963377773761749 * a + 0.2158037573099136 * b
    let m_ = lVal - 0.1055613458156586 * a - 0.0638541728258133 * b
    let s_ = lVal - 0.0894841775298119 * a - 1.2914855480194092 * b
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_)
    let lr = 4.076741661347994 * l - 3.307711590408193 * m + 0.230969928729428 * s
    let lg = -1.2684380040921763 * l + 2.6097574006633715 * m - 0.3413193963102197 * s
    let lb = -0.004196086541837188 * l - 0.7034186144594493 * m + 1.7076147009309444 * s
    return (c4Clamp01(c4LinToSrgb(lr)), c4Clamp01(c4LinToSrgb(lg)), c4Clamp01(c4LinToSrgb(lb)))
}

private func c4SrgbToOklab(_ r: Double, _ g: Double, _ b: Double) -> (Double, Double, Double) {
    let (lr, lg, lb) = (c4SrgbToLin(r), c4SrgbToLin(g), c4SrgbToLin(b))
    let l = cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb)
    let m = cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb)
    let s = cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb)
    return (
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
    )
}

private func c4HslToSrgb(_ h: Double, _ s: Double, _ l: Double) -> (Double, Double, Double) {
    let hue = c4RemEuclid(h, 360.0)
    let sat = min(max(s / 100.0, 0.0), 1.0)
    let light = min(max(l / 100.0, 0.0), 1.0)
    func at(_ n: Double) -> Double {
        let k = (n + hue / 30.0).truncatingRemainder(dividingBy: 12.0)
        return c4Clamp01(light - sat * min(light, 1.0 - light) * min(max(min(k - 3.0, 9.0 - k), -1.0), 1.0))
    }
    return (at(0.0), at(8.0), at(4.0))
}

private func c4SrgbToHsl(_ r: Double, _ g: Double, _ b: Double) -> (Double, Double, Double, Bool) {
    let mx = max(r, max(g, b))
    let mn = min(r, min(g, b))
    let d = mx - mn
    let l = (mx + mn) * 0.5
    if d <= 1e-12 { return (0.0, 0.0, l * 100.0, true) }
    let s = (l > 0.0 && l < 1.0) ? d / (1.0 - abs(2.0 * l - 1.0)) : 0.0
    let h: Double
    if mx == r {
        h = c4RemEuclid((g - b) / d, 6.0)
    } else if mx == g {
        h = (b - r) / d + 2.0
    } else {
        h = (r - g) / d + 4.0
    }
    return (c4RemEuclid(h * 60.0, 360.0), s * 100.0, l * 100.0, false)
}

private func c4HwbToSrgb(_ h: Double, _ w: Double, _ b: Double) -> (Double, Double, Double) {
    let wf = w / 100.0
    let bf = b / 100.0
    if wf + bf >= 1.0 {
        let gray = (wf + bf) > 0.0 ? c4Clamp01(wf / (wf + bf)) : 0.0
        return (gray, gray, gray)
    }
    let (r, g, bl) = c4HslToSrgb(h, 100.0, 50.0)
    let scale = 1.0 - wf - bf
    return (c4Clamp01(r * scale + wf), c4Clamp01(g * scale + wf), c4Clamp01(bl * scale + wf))
}

private func c4SrgbToHwb(_ r: Double, _ g: Double, _ b: Double) -> (Double, Double, Double, Bool) {
    let (h, _, _, powerless) = c4SrgbToHsl(r, g, b)
    let w = min(r, min(g, b)) * 100.0
    let bl = (1.0 - max(r, max(g, b))) * 100.0
    return (h, w, bl, powerless || (w + bl >= 100.0 - 1e-9))
}

private func c4SpaceToSrgb(_ space: String, _ c0: Double, _ c1: Double, _ c2: Double) -> (Double, Double, Double)? {
    switch space {
    case "srgb": return (c4Clamp01(c0), c4Clamp01(c1), c4Clamp01(c2))
    case "srgb-linear": return (c4Clamp01(c4LinToSrgb(c0)), c4Clamp01(c4LinToSrgb(c1)), c4Clamp01(c4LinToSrgb(c2)))
    case "display-p3":
        let (x, y, z) = c4Mat3(mP3ToD65, c4SrgbToLin(c0), c4SrgbToLin(c1), c4SrgbToLin(c2))
        let (r, g, b) = c4XyzD65ToSrgbUnclamped(x, y, z)
        return (c4Clamp01(r), c4Clamp01(g), c4Clamp01(b))
    case "a98-rgb":
        let (x, y, z) = c4Mat3(mA98ToD65, c4A98ToLin(c0), c4A98ToLin(c1), c4A98ToLin(c2))
        let (r, g, b) = c4XyzD65ToSrgbUnclamped(x, y, z)
        return (c4Clamp01(r), c4Clamp01(g), c4Clamp01(b))
    case "prophoto-rgb":
        let (x50, y50, z50) = c4Mat3(mProphotoToD50, c4ProphotoToLin(c0), c4ProphotoToLin(c1), c4ProphotoToLin(c2))
        let (x65, y65, z65) = c4Mat3(mD50ToD65, x50, y50, z50)
        let (r, g, b) = c4XyzD65ToSrgbUnclamped(x65, y65, z65)
        return (c4Clamp01(r), c4Clamp01(g), c4Clamp01(b))
    case "rec2020":
        let (x, y, z) = c4Mat3(mRec2020ToD65, c4Rec2020ToLin(c0), c4Rec2020ToLin(c1), c4Rec2020ToLin(c2))
        let (r, g, b) = c4XyzD65ToSrgbUnclamped(x, y, z)
        return (c4Clamp01(r), c4Clamp01(g), c4Clamp01(b))
    case "xyz", "xyz-d65":
        let (r, g, b) = c4XyzD65ToSrgbUnclamped(c0, c1, c2)
        return (c4Clamp01(r), c4Clamp01(g), c4Clamp01(b))
    case "xyz-d50":
        let (x65, y65, z65) = c4Mat3(mD50ToD65, c0, c1, c2)
        let (r, g, b) = c4XyzD65ToSrgbUnclamped(x65, y65, z65)
        return (c4Clamp01(r), c4Clamp01(g), c4Clamp01(b))
    case "lab": return c4LabToSrgb(min(max(c0, 0.0), 100.0), c1, c2)
    case "lch":
        let c = max(c1, 0.0)
        let hr = c4RemEuclid(c2, 360.0) * .pi / 180.0
        return c4LabToSrgb(min(max(c0, 0.0), 100.0), c * cos(hr), c * sin(hr))
    case "oklab": return c4OklabToSrgb(min(max(c0, 0.0), 1.0), c1, c2)
    case "oklch":
        let c = max(c1, 0.0)
        let hr = c4RemEuclid(c2, 360.0) * .pi / 180.0
        return c4OklabToSrgb(min(max(c0, 0.0), 1.0), c * cos(hr), c * sin(hr))
    case "hsl": return c4HslToSrgb(c0, c1, c2)
    case "hwb": return c4HwbToSrgb(c0, c1, c2)
    default: return nil
    }
}

private func c4SrgbToSpace(_ space: String, _ r: Double, _ g: Double, _ b: Double) -> (Double, Double, Double, Int, Bool)? {
    switch space {
    case "srgb": return (r, g, b, -1, false)
    case "srgb-linear": return (c4SrgbToLin(r), c4SrgbToLin(g), c4SrgbToLin(b), -1, false)
    case "display-p3":
        let (x, y, z) = c4SrgbToXyzD65(r, g, b)
        let (pr, pg, pb) = c4Mat3(mD65ToP3, x, y, z)
        return (c4LinToSrgb(pr), c4LinToSrgb(pg), c4LinToSrgb(pb), -1, false)
    case "a98-rgb":
        let (x, y, z) = c4SrgbToXyzD65(r, g, b)
        let (ar, ag, ab) = c4Mat3(mD65ToA98, x, y, z)
        return (c4LinToA98(ar), c4LinToA98(ag), c4LinToA98(ab), -1, false)
    case "prophoto-rgb":
        let (x65, y65, z65) = c4SrgbToXyzD65(r, g, b)
        let (x50, y50, z50) = c4Mat3(mD65ToD50, x65, y65, z65)
        let (pr, pg, pb) = c4Mat3(mD50ToProphoto, x50, y50, z50)
        return (c4LinToProphoto(pr), c4LinToProphoto(pg), c4LinToProphoto(pb), -1, false)
    case "rec2020":
        let (x, y, z) = c4SrgbToXyzD65(r, g, b)
        let (rr, rg, rb) = c4Mat3(mD65ToRec2020, x, y, z)
        return (c4LinToRec2020(rr), c4LinToRec2020(rg), c4LinToRec2020(rb), -1, false)
    case "xyz", "xyz-d65":
        let (x, y, z) = c4SrgbToXyzD65(r, g, b)
        return (x, y, z, -1, false)
    case "xyz-d50":
        let (x65, y65, z65) = c4SrgbToXyzD65(r, g, b)
        let (x50, y50, z50) = c4Mat3(mD65ToD50, x65, y65, z65)
        return (x50, y50, z50, -1, false)
    case "lab":
        let (l, a, bl) = c4SrgbToLab(r, g, b)
        return (l, a, bl, -1, false)
    case "lch":
        let (l, a, bl) = c4SrgbToLab(r, g, b)
        let c = hypot(a, bl)
        let h = c4RemEuclid(atan2(bl, a) * 180.0 / .pi, 360.0)
        return (l, c, h, 2, c < 1e-6)
    case "oklab":
        let (l, a, bl) = c4SrgbToOklab(r, g, b)
        return (l, a, bl, -1, false)
    case "oklch":
        let (l, a, bl) = c4SrgbToOklab(r, g, b)
        let c = hypot(a, bl)
        let h = c4RemEuclid(atan2(bl, a) * 180.0 / .pi, 360.0)
        return (l, c, h, 2, c < 1e-6)
    case "hsl":
        let (h, s, l, p) = c4SrgbToHsl(r, g, b)
        return (h, s, l, 0, p)
    case "hwb":
        let (h, w, bl, p) = c4SrgbToHwb(r, g, b)
        return (h, w, bl, 0, p)
    default: return nil
    }
}

private func c4IsWs(_ b: UInt8) -> Bool {
    b == 32 || b == 9 || b == 10 || b == 13 || b == 12
}

private func c4ExtractFnCall(_ s: String) -> (String, String)? {
    let b = Array(s.utf8)
    guard let open = b.firstIndex(of: 40), open > 0 else { return nil }
    for i in 0..<open {
        let c = b[i]
        let ok = (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c == 45
        if !ok { return nil }
    }
    var depth = 1
    var closeIdx: Int? = nil
    for i in (open + 1)..<b.count {
        if b[i] == 40 {
            depth += 1
        } else if b[i] == 41 {
            depth -= 1
            if depth == 0 {
                closeIdx = i
                break
            }
        }
    }
    let name = String(decoding: b[0..<open], as: UTF8.self).lowercased()
    if let cidx = closeIdx {
        guard cidx == b.count - 1 else { return nil }
        return (name, String(decoding: b[(open + 1)..<cidx], as: UTF8.self))
    }
    return (name, String(decoding: b[(open + 1)..<b.count], as: UTF8.self))
}

private func c4SplitTopCommas(_ body: String) -> [String]? {
    let b = Array(body.utf8)
    var out: [String] = []
    var depth = 0
    var start = 0
    for i in 0..<b.count {
        if b[i] == 40 { depth += 1 }
        else if b[i] == 41 {
            if depth == 0 { return nil }
            depth -= 1
        } else if b[i] == 44 && depth == 0 {
            out.append(trimSvgWs(String(decoding: b[start..<i], as: UTF8.self)))
            start = i + 1
        }
    }
    out.append(trimSvgWs(String(decoding: b[start..<b.count], as: UTF8.self)))
    return out
}

private func c4SplitTopSlash(_ body: String) -> (String, String?)? {
    let b = Array(body.utf8)
    var depth = 0
    var slash: Int? = nil
    for i in 0..<b.count {
        if b[i] == 40 { depth += 1 }
        else if b[i] == 41 {
            if depth == 0 { return nil }
            depth -= 1
        } else if b[i] == 47 && depth == 0 {
            if slash != nil { return nil }
            slash = i
        }
    }
    if let idx = slash {
        return (String(decoding: b[0..<idx], as: UTF8.self), String(decoding: b[(idx + 1)..<b.count], as: UTF8.self))
    }
    return (body, nil)
}

private func c4SplitTopTokens(_ body: String) -> [String]? {
    let b = Array(body.utf8)
    var out: [String] = []
    var depth = 0
    var start: Int? = nil
    for i in 0..<b.count {
        if b[i] == 40 {
            if start == nil { start = i }
            depth += 1
        } else if b[i] == 41 {
            if depth == 0 { return nil }
            depth -= 1
        } else if c4IsWs(b[i]) && depth == 0 {
            if let st = start {
                out.append(String(decoding: b[st..<i], as: UTF8.self))
                start = nil
            }
        } else if start == nil {
            start = i
        }
    }
    if let st = start {
        out.append(String(decoding: b[st..<b.count], as: UTF8.self))
    }
    return out
}

private func c4HasTopComma(_ body: String) -> Bool {
    var depth = 0
    for c in body.utf8 {
        if c == 40 { depth += 1 }
        else if c == 41 { if depth > 0 { depth -= 1 } }
        else if c == 44 && depth == 0 { return true }
    }
    return false
}

private enum C4CalcFn { case calc, minFn, maxFn, clamp }
private enum C4Dim { case num, pct, ang }

private func c4MatchCalcPrefix(_ b: [UInt8], _ pos: Int) -> (C4CalcFn, Int)? {
    let rem = b.count - pos
    func eq(_ lit: StaticString) -> Bool {
        let cnt = lit.utf8CodeUnitCount
        guard rem >= cnt else { return false }
        return lit.withUTF8Buffer { buf in
            for i in 0..<cnt {
                var c = b[pos + i]
                if c >= 65 && c <= 90 { c += 32 }
                if c != buf[i] { return false }
            }
            return true
        }
    }
    if eq("-webkit-calc(") { return (.calc, 13) }
    if eq("clamp(") { return (.clamp, 6) }
    if eq("calc(") { return (.calc, 5) }
    if eq("min(") { return (.minFn, 4) }
    if eq("max(") { return (.maxFn, 4) }
    return nil
}

private func c4EvalColorCalc(
    _ raw: String,
    pctScale: Double?,
    allowAngle: Bool,
    requirePct: Bool,
    env: [String: Double]?
) -> Double? {
    let s = trimSvgWs(raw)
    let b = Array(s.utf8)
    guard c4MatchCalcPrefix(b, 0) != nil else { return nil }
    let n = b.count
    var pos = 0

    func isAsciiAlpha(_ c: UInt8) -> Bool { (c >= 65 && c <= 90) || (c >= 97 && c <= 122) }
    func isAsciiAlnum(_ c: UInt8) -> Bool { isAsciiAlpha(c) || (c >= 48 && c <= 57) }
    @discardableResult
    func skipWs() -> Bool {
        let st = pos
        while pos < n && c4IsWs(b[pos]) { pos += 1 }
        return pos > st
    }
    func closeParenOrEof() -> Bool {
        skipWs()
        if pos >= n { return true }
        if b[pos] == 41 { pos += 1; return true }
        return false
    }
    func parseMathFn(_ depth: Int) -> (Double, C4Dim)? {
        guard depth <= 32, let (fk, plen) = c4MatchCalcPrefix(b, pos) else { return nil }
        pos += plen
        if fk == .calc {
            guard let v = parseExpr(depth + 1), closeParenOrEof() else { return nil }
            return v
        }
        var args: [(Double, C4Dim)] = []
        while true {
            guard let v = parseExpr(depth + 1) else { return nil }
            args.append(v)
            skipWs()
            if pos < n && b[pos] == 44 { pos += 1; continue }
            guard closeParenOrEof() else { return nil }
            break
        }
        if fk == .clamp { guard args.count == 3 else { return nil } }
        else { guard !args.isEmpty else { return nil } }
        let d0 = args[0].1
        if args.contains(where: { $0.1 != d0 }) { return nil }
        if args.contains(where: { $0.0.isNaN }) { return (.nan, d0) }
        switch fk {
        case .minFn: return (args.map(\.0).min()!, d0)
        case .maxFn: return (args.map(\.0).max()!, d0)
        case .clamp: return (max(args[0].0, min(args[1].0, args[2].0)), d0)
        case .calc: return nil
        }
    }
    func parseFactor(_ depth: Int) -> (Double, C4Dim)? {
        guard depth <= 32 else { return nil }
        skipWs()
        guard pos < n else { return nil }
        if c4MatchCalcPrefix(b, pos) != nil { return parseMathFn(depth + 1) }
        if b[pos] == 40 {
            pos += 1
            guard let v = parseExpr(depth + 1), closeParenOrEof() else { return nil }
            return v
        }
        let i = pos
        if isAsciiAlpha(b[i]) || (b[i] == 45 && i + 1 < n && isAsciiAlpha(b[i + 1])) {
            var j = i + 1
            while j < n && (isAsciiAlnum(b[j]) || b[j] == 45 || b[j] == 95) { j += 1 }
            if j < n && b[j] == 40 { return nil }
            let kw = String(decoding: b[i..<j], as: UTF8.self).lowercased()
            pos = j
            if let env = env, let ev = env[kw] { return (ev, .num) }
            switch kw {
            case "pi": return (.pi, .num)
            case "e": return (M_E, .num)
            case "infinity": return (.infinity, .num)
            case "-infinity": return (-.infinity, .num)
            case "nan": return (.nan, .num)
            default: return nil
            }
        }
        let numStart = i
        var k = i
        if k < n && (b[k] == 43 || b[k] == 45) { k += 1 }
        let intStart = k
        while k < n && b[k] >= 48 && b[k] <= 57 { k += 1 }
        var hasD = k > intStart
        if k < n && b[k] == 46 {
            k += 1
            let fStart = k
            while k < n && b[k] >= 48 && b[k] <= 57 { k += 1 }
            hasD = hasD || (k > fStart)
        }
        guard hasD else { return nil }
        if k < n && (b[k] == 101 || b[k] == 69) {
            var j = k + 1
            if j < n && (b[j] == 43 || b[j] == 45) { j += 1 }
            let eStart = j
            while j < n && b[j] >= 48 && b[j] <= 57 { j += 1 }
            if j > eStart { k = j }
        }
        guard let v = parseSvgNumberStrict(String(decoding: b[numStart..<k], as: UTF8.self)) else { return nil }
        let uStart = k
        if k < n && b[k] == 37 { k += 1 }
        else { while k < n && isAsciiAlpha(b[k]) { k += 1 } }
        let unit = String(decoding: b[uStart..<k], as: UTF8.self).lowercased()
        pos = k
        if unit.isEmpty { return (v, .num) }
        if unit == "%" {
            guard let ps = pctScale else { return nil }
            return (v * (ps / 100.0), requirePct ? .pct : .num)
        }
        if allowAngle {
            switch unit {
            case "deg": return (v, .ang)
            case "rad": return (v * (180.0 / .pi), .ang)
            case "grad": return (v * 0.9, .ang)
            case "turn": return (v * 360.0, .ang)
            default: return nil
            }
        }
        return nil
    }
    func parseTerm(_ depth: Int) -> (Double, C4Dim)? {
        guard var lhs = parseFactor(depth) else { return nil }
        while true {
            let saved = pos
            skipWs()
            if pos < n && (b[pos] == 42 || b[pos] == 47) {
                let op = b[pos]
                pos += 1
                guard let rhs = parseFactor(depth) else { return nil }
                if op == 42 {
                    if lhs.1 == .num { lhs = (lhs.0 * rhs.0, rhs.1) }
                    else if rhs.1 == .num { lhs = (lhs.0 * rhs.0, lhs.1) }
                    else { return nil }
                } else {
                    let dim: C4Dim
                    if rhs.1 == .num { dim = lhs.1 }
                    else if lhs.1 == rhs.1 { dim = .num }
                    else { return nil }
                    lhs = (lhs.0 / rhs.0, dim)
                }
            } else {
                pos = saved
                break
            }
        }
        return lhs
    }
    func parseExpr(_ depth: Int) -> (Double, C4Dim)? {
        guard var lhs = parseTerm(depth) else { return nil }
        while true {
            let saved = pos
            let wsB = skipWs()
            if pos < n && (b[pos] == 43 || b[pos] == 45) {
                if !wsB { return nil }
                let op = b[pos]
                pos += 1
                if !skipWs() { return nil }
                guard let rhs = parseTerm(depth), lhs.1 == rhs.1 else { return nil }
                lhs = (op == 43 ? lhs.0 + rhs.0 : lhs.0 - rhs.0, lhs.1)
            } else {
                pos = saved
                break
            }
        }
        return lhs
    }
    guard let (val, dim) = parseMathFn(0) else { return nil }
    skipWs()
    guard pos == n else { return nil }
    let ok: Bool
    if requirePct { ok = dim == .pct }
    else if allowAngle { ok = dim == .num || dim == .ang }
    else { ok = dim == .num }
    guard ok else { return nil }
    if val.isNaN { return 0.0 }
    if val.isInfinite {
        if allowAngle { return 0.0 }
        return val > 0.0 ? 1e9 : -1e9
    }
    return val
}

private func c4ParseAngleTok(_ tok: String, allowNone: Bool, env: [String: Double]?) -> Double? {
    let low = tok.lowercased()
    if low == "none" { return allowNone ? 0.0 : nil }
    if let env = env, let v = env[low] { return v }
    if c4MatchCalcPrefix(Array(tok.utf8), 0) != nil {
        return c4EvalColorCalc(tok, pctScale: nil, allowAngle: true, requirePct: false, env: env)
    }
    for (suf, mult) in [("turn", 360.0), ("grad", 0.9), ("deg", 1.0), ("rad", 180.0 / .pi)] {
        if low.hasSuffix(suf) {
            return parseSvgNumberStrict(String(tok.dropLast(suf.count))).map { $0 * mult }
        }
    }
    return parseSvgNumberStrict(tok)
}

private func c4ParseChannelTok(_ tok: String, pctScale: Double, allowNone: Bool, env: [String: Double]?) -> (Double, Bool)? {
    let low = tok.lowercased()
    if low == "none" { return allowNone ? (0.0, false) : nil }
    if let env = env, let v = env[low] { return (v, false) }
    if c4MatchCalcPrefix(Array(tok.utf8), 0) != nil {
        return c4EvalColorCalc(tok, pctScale: pctScale, allowAngle: false, requirePct: false, env: env).map { ($0, false) }
    }
    if tok.hasSuffix("%") {
        return parseSvgNumberStrict(String(tok.dropLast())).map { ($0 * (pctScale / 100.0), true) }
    }
    return parseSvgNumberStrict(tok).map { ($0, false) }
}

private func c4ParseAlphaTok(_ tok: String, allowNone: Bool, env: [String: Double]?) -> Double? {
    c4ParseChannelTok(tok, pctScale: 1.0, allowNone: allowNone, env: env).map { c4Clamp01($0.0) }
}

private func c4InterpHue(_ h1: Double, _ h2: Double, _ w1: Double, _ w2: Double, _ method: String) -> Double {
    var a = c4RemEuclid(h1, 360.0)
    var b = c4RemEuclid(h2, 360.0)
    let diff = b - a
    switch method {
    case "shorter":
        if diff > 180.0 { a += 360.0 } else if diff < -180.0 { b += 360.0 }
    case "longer":
        if diff > 0.0 && diff < 180.0 { a += 360.0 } else if diff > -180.0 && diff <= 0.0 { b += 360.0 }
    case "increasing":
        if b < a { b += 360.0 }
    case "decreasing":
        if a < b { a += 360.0 }
    default: break
    }
    return c4RemEuclid(a * w1 + b * w2, 360.0)
}

private let c4PolarSpaces: Set<String> = ["hsl", "hwb", "lch", "oklch"]
private let c4ColorFnSpaces: Set<String> = [
    "srgb", "srgb-linear", "display-p3", "a98-rgb", "prophoto-rgb", "rec2020",
    "xyz", "xyz-d65", "xyz-d50",
]
private let c4MixSpaces: Set<String> = c4ColorFnSpaces.union(["lab", "lch", "oklab", "oklch", "hsl", "hwb"])

private func c4ParseColorInner(_ raw: String, allowTransparent: Bool, depth: Int) -> (Double, Double, Double, Double)? {
    guard depth <= color4MaxDepth else { return nil }
    let s = trimSvgWs(raw)
    guard !s.isEmpty else { return nil }
    let low = s.lowercased()
    if low == "none" { return nil }
    if low == "transparent" { return allowTransparent ? (0.0, 0.0, 0.0, 0.0) : nil }
    if let (r, g, b) = lookupSvgNamedColor(low) {
        return (Double(r) / 255.0, Double(g) / 255.0, Double(b) / 255.0, 1.0)
    }
    if let (r, g, b) = lookupSystemColor(low) {
        return (Double(r) / 255.0, Double(g) / 255.0, Double(b) / 255.0, 1.0)
    }
    if s.hasPrefix("#") {
        let hex = String(s.dropFirst())
        let isHex = !hex.isEmpty && hex.utf8.allSatisfy {
            ($0 >= 48 && $0 <= 57) || ($0 >= 65 && $0 <= 70) || ($0 >= 97 && $0 <= 102)
        }
        guard isHex else { return nil }
        if hex.count == 3 {
            let ch = Array(hex)
            guard let r = UInt8(String(repeating: ch[0], count: 2), radix: 16),
                  let g = UInt8(String(repeating: ch[1], count: 2), radix: 16),
                  let b = UInt8(String(repeating: ch[2], count: 2), radix: 16) else { return nil }
            return (Double(r) / 255.0, Double(g) / 255.0, Double(b) / 255.0, 1.0)
        }
        if hex.count == 4 {
            let ch = Array(hex)
            guard let r = UInt8(String(repeating: ch[0], count: 2), radix: 16),
                  let g = UInt8(String(repeating: ch[1], count: 2), radix: 16),
                  let b = UInt8(String(repeating: ch[2], count: 2), radix: 16),
                  let a = UInt8(String(repeating: ch[3], count: 2), radix: 16) else { return nil }
            return (Double(r) / 255.0, Double(g) / 255.0, Double(b) / 255.0, Double(a) / 255.0)
        }
        if hex.count == 6 {
            guard let val = UInt32(hex, radix: 16) else { return nil }
            return (Double((val >> 16) & 0xFF) / 255.0, Double((val >> 8) & 0xFF) / 255.0, Double(val & 0xFF) / 255.0, 1.0)
        }
        if hex.count == 8 {
            guard let val = UInt64(hex, radix: 16) else { return nil }
            return (Double((val >> 24) & 0xFF) / 255.0, Double((val >> 16) & 0xFF) / 255.0, Double((val >> 8) & 0xFF) / 255.0, Double(val & 0xFF) / 255.0)
        }
        return nil
    }

    guard let (kind, inner) = c4ExtractFnCall(s) else { return nil }
    let body = trimSvgWs(inner)
    guard !body.isEmpty else { return nil }

    if kind == "light-dark" {
        guard let parts = c4SplitTopCommas(body), parts.count == 2, !parts[0].isEmpty, !parts[1].isEmpty else { return nil }
        guard let c1 = c4ParseColorInner(parts[0], allowTransparent: true, depth: depth + 1),
              c4ParseColorInner(parts[1], allowTransparent: true, depth: depth + 1) != nil else { return nil }
        return c1
    }

    if kind == "color-mix" {
        guard let parts = c4SplitTopCommas(body), parts.count == 3 else { return nil }
        guard let hdr = c4SplitTopTokens(parts[0]), (hdr.count == 2 || hdr.count == 4), hdr[0].lowercased() == "in" else { return nil }
        let space = hdr[1].lowercased()
        guard c4MixSpaces.contains(space) else { return nil }
        var hueMethod = "shorter"
        if hdr.count == 4 {
            guard c4PolarSpaces.contains(space), hdr[3].lowercased() == "hue" else { return nil }
            let hm = hdr[2].lowercased()
            guard hm == "shorter" || hm == "longer" || hm == "increasing" || hm == "decreasing" else { return nil }
            hueMethod = hm
        }
        func tryPct(_ t: String) -> Double? {
            let v: Double?
            if c4MatchCalcPrefix(Array(t.utf8), 0) != nil {
                v = c4EvalColorCalc(t, pctScale: 100.0, allowAngle: false, requirePct: true, env: nil)
            } else if t.hasSuffix("%") {
                v = parseSvgNumberStrict(String(t.dropLast()))
            } else {
                return nil
            }
            guard let val = v, val >= 0.0 && val <= 100.0 else { return nil }
            return val
        }
        func parseStop(_ seg: String) -> ((Double, Double, Double, Double), Double?)? {
            guard let toks = c4SplitTopTokens(seg) else { return nil }
            if toks.count == 1 {
                guard let c = c4ParseColorInner(toks[0], allowTransparent: true, depth: depth + 1) else { return nil }
                return (c, nil)
            }
            guard toks.count == 2 else { return nil }
            if let p0 = tryPct(toks[0]) {
                guard let c = c4ParseColorInner(toks[1], allowTransparent: true, depth: depth + 1) else { return nil }
                return (c, p0)
            }
            if let p1 = tryPct(toks[1]) {
                guard let c = c4ParseColorInner(toks[0], allowTransparent: true, depth: depth + 1) else { return nil }
                return (c, p1)
            }
            return nil
        }
        guard let ((r1, g1, b1, a1), p1Opt) = parseStop(parts[1]),
              let ((r2, g2, b2, a2), p2Opt) = parseStop(parts[2]) else { return nil }
        let p1: Double
        let p2: Double
        switch (p1Opt, p2Opt) {
        case (nil, nil): p1 = 50.0; p2 = 50.0
        case (nil, let q?): p1 = 100.0 - q; p2 = q
        case (let p?, nil): p1 = p; p2 = 100.0 - p
        case (let p?, let q?): p1 = p; p2 = q
        }
        let total = p1 + p2
        let w1: Double
        let w2: Double
        let alphaMult: Double
        if total == 0.0 {
            w1 = 0.5; w2 = 0.5; alphaMult = 0.0
        } else if total < 100.0 {
            w1 = p1 / total; w2 = p2 / total; alphaMult = total / 100.0
        } else {
            w1 = p1 / total; w2 = p2 / total; alphaMult = 1.0
        }
        guard let s1 = c4SrgbToSpace(space, r1, g1, b1),
              let s2 = c4SrgbToSpace(space, r2, g2, b2) else { return nil }
        let v1 = [s1.0, s1.1, s1.2]
        let v2 = [s2.0, s2.1, s2.2]
        let hueIdx = s1.3
        let (h1None, h2None) = (s1.4, s2.4)
        let outA = a1 * w1 + a2 * w2
        var res = [0.0, 0.0, 0.0]
        for idx in 0..<3 {
            if idx == hueIdx {
                if h1None && h2None { res[idx] = 0.0 }
                else if h1None { res[idx] = v2[idx] }
                else if h2None { res[idx] = v1[idx] }
                else { res[idx] = c4InterpHue(v1[idx], v2[idx], w1, w2, hueMethod) }
            } else if outA <= 0.0 {
                res[idx] = v1[idx] * w1 + v2[idx] * w2
            } else {
                res[idx] = (v1[idx] * a1 * w1 + v2[idx] * a2 * w2) / outA
            }
        }
        guard let (r, g, b) = c4SpaceToSrgb(space, res[0], res[1], res[2]) else { return nil }
        return (r, g, b, c4Clamp01(outA * alphaMult))
    }

    guard ["rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch", "color"].contains(kind) else { return nil }

    if c4HasTopComma(body) {
        guard kind == "rgb" || kind == "rgba" || kind == "hsl" || kind == "hsla" else { return nil }
        guard let (_, slRhs) = c4SplitTopSlash(body), slRhs == nil else { return nil }
        guard let parts = c4SplitTopCommas(body), parts.count == 3 || parts.count == 4 else { return nil }
        for p in parts {
            guard let toks = c4SplitTopTokens(p), toks.count == 1 else { return nil }
        }
        let a: Double
        if parts.count == 4 {
            guard let av = c4ParseAlphaTok(parts[3], allowNone: false, env: nil) else { return nil }
            a = av
        } else {
            a = 1.0
        }
        if kind == "rgb" || kind == "rgba" {
            guard let c0 = c4ParseChannelTok(parts[0], pctScale: 255.0, allowNone: false, env: nil),
                  let c1 = c4ParseChannelTok(parts[1], pctScale: 255.0, allowNone: false, env: nil),
                  let c2 = c4ParseChannelTok(parts[2], pctScale: 255.0, allowNone: false, env: nil) else { return nil }
            let anyCalc = (0..<3).contains { c4MatchCalcPrefix(Array(parts[$0].utf8), 0) != nil }
            let anyPct = c0.1 || c1.1 || c2.1
            let allPct = c0.1 && c1.1 && c2.1
            if !anyCalc && anyPct && !allPct { return nil }
            return (c4Clamp01(c0.0 / 255.0), c4Clamp01(c1.0 / 255.0), c4Clamp01(c2.0 / 255.0), a)
        }
        guard let h = c4ParseAngleTok(parts[0], allowNone: false, env: nil),
              let sCh = c4ParseChannelTok(parts[1], pctScale: 100.0, allowNone: false, env: nil),
              let lCh = c4ParseChannelTok(parts[2], pctScale: 100.0, allowNone: false, env: nil) else { return nil }
        if (!sCh.1 && c4MatchCalcPrefix(Array(parts[1].utf8), 0) == nil)
            || (!lCh.1 && c4MatchCalcPrefix(Array(parts[2].utf8), 0) == nil)
        {
            return nil
        }
        let (r, g, b) = c4HslToSrgb(h, sCh.0, lCh.0)
        return (r, g, b, a)
    }

    guard let (lhsS, rhsS) = c4SplitTopSlash(body),
          let lhs = c4SplitTopTokens(lhsS), !lhs.isEmpty else { return nil }
    var rhsTok: String? = nil
    if let rs = rhsS {
        guard let rt = c4SplitTopTokens(rs), rt.count == 1 else { return nil }
        rhsTok = rt[0]
    }

    var originRgba: (Double, Double, Double, Double)? = nil
    var idx = 0
    if lhs[0].lowercased() == "from" {
        guard lhs.count >= 5 else { return nil }
        guard let orig = c4ParseColorInner(lhs[1], allowTransparent: true, depth: depth + 1) else { return nil }
        originRgba = orig
        idx = 2
    }

    if kind == "color" {
        guard lhs.count - idx == 4 else { return nil }
        let space = lhs[idx].lowercased()
        guard c4ColorFnSpaces.contains(space) else { return nil }
        var envOpt: [String: Double]? = nil
        if let (or_, og, ob, oa) = originRgba {
            guard let conv = c4SrgbToSpace(space, or_, og, ob) else { return nil }
            if space.hasPrefix("xyz") {
                envOpt = ["x": conv.0, "y": conv.1, "z": conv.2, "alpha": oa]
            } else {
                envOpt = ["r": conv.0, "g": conv.1, "b": conv.2, "alpha": oa]
            }
        }
        guard let c0 = c4ParseChannelTok(lhs[idx + 1], pctScale: 1.0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(lhs[idx + 2], pctScale: 1.0, allowNone: true, env: envOpt),
              let c2 = c4ParseChannelTok(lhs[idx + 3], pctScale: 1.0, allowNone: true, env: envOpt) else { return nil }
        let a: Double
        if let rt = rhsTok {
            guard let av = c4ParseAlphaTok(rt, allowNone: true, env: envOpt) else { return nil }
            a = av
        } else {
            a = originRgba?.3 ?? 1.0
        }
        guard let (r, g, b) = c4SpaceToSrgb(space, c0.0, c1.0, c2.0) else { return nil }
        return (r, g, b, a)
    }

    guard lhs.count - idx == 3 else { return nil }
    let (t0, t1, t2) = (lhs[idx], lhs[idx + 1], lhs[idx + 2])
    var envOpt: [String: Double]? = nil
    if let (or_, og, ob, oa) = originRgba {
        var env: [String: Double] = ["alpha": oa]
        switch kind {
        case "rgb", "rgba":
            env["r"] = or_ * 255.0; env["g"] = og * 255.0; env["b"] = ob * 255.0
        case "hsl", "hsla":
            let (oh, os_, ol, _) = c4SrgbToHsl(or_, og, ob)
            env["h"] = oh; env["s"] = os_; env["l"] = ol
        case "hwb":
            let (oh, ow, obl, _) = c4SrgbToHwb(or_, og, ob)
            env["h"] = oh; env["w"] = ow; env["b"] = obl
        case "lab":
            let (ol, oa_, ob_) = c4SrgbToLab(or_, og, ob)
            env["l"] = ol; env["a"] = oa_; env["b"] = ob_
        case "lch":
            guard let conv = c4SrgbToSpace("lch", or_, og, ob) else { return nil }
            env["l"] = conv.0; env["c"] = conv.1; env["h"] = conv.2
        case "oklab":
            let (ol, oa_, ob_) = c4SrgbToOklab(or_, og, ob)
            env["l"] = ol; env["a"] = oa_; env["b"] = ob_
        case "oklch":
            guard let conv = c4SrgbToSpace("oklch", or_, og, ob) else { return nil }
            env["l"] = conv.0; env["c"] = conv.1; env["h"] = conv.2
        default: break
        }
        envOpt = env
    }

    let a: Double
    if let rt = rhsTok {
        guard let av = c4ParseAlphaTok(rt, allowNone: true, env: envOpt) else { return nil }
        a = av
    } else {
        a = originRgba?.3 ?? 1.0
    }

    switch kind {
    case "rgb", "rgba":
        guard let c0 = c4ParseChannelTok(t0, pctScale: 255.0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(t1, pctScale: 255.0, allowNone: true, env: envOpt),
              let c2 = c4ParseChannelTok(t2, pctScale: 255.0, allowNone: true, env: envOpt) else { return nil }
        return (c4Clamp01(c0.0 / 255.0), c4Clamp01(c1.0 / 255.0), c4Clamp01(c2.0 / 255.0), a)
    case "hsl", "hsla":
        guard let h = c4ParseAngleTok(t0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(t1, pctScale: 100.0, allowNone: true, env: envOpt),
              let c2 = c4ParseChannelTok(t2, pctScale: 100.0, allowNone: true, env: envOpt) else { return nil }
        let (r, g, b) = c4HslToSrgb(h, c1.0, c2.0)
        return (r, g, b, a)
    case "hwb":
        guard let h = c4ParseAngleTok(t0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(t1, pctScale: 100.0, allowNone: true, env: envOpt),
              let c2 = c4ParseChannelTok(t2, pctScale: 100.0, allowNone: true, env: envOpt) else { return nil }
        let (r, g, b) = c4HwbToSrgb(h, c1.0, c2.0)
        return (r, g, b, a)
    case "lab":
        guard let c0 = c4ParseChannelTok(t0, pctScale: 100.0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(t1, pctScale: 125.0, allowNone: true, env: envOpt),
              let c2 = c4ParseChannelTok(t2, pctScale: 125.0, allowNone: true, env: envOpt) else { return nil }
        let (r, g, b) = c4LabToSrgb(min(max(c0.0, 0.0), 100.0), c1.0, c2.0)
        return (r, g, b, a)
    case "lch":
        guard let c0 = c4ParseChannelTok(t0, pctScale: 100.0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(t1, pctScale: 150.0, allowNone: true, env: envOpt),
              let h = c4ParseAngleTok(t2, allowNone: true, env: envOpt),
              let (r, g, b) = c4SpaceToSrgb("lch", c0.0, c1.0, h) else { return nil }
        return (r, g, b, a)
    case "oklab":
        guard let c0 = c4ParseChannelTok(t0, pctScale: 1.0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(t1, pctScale: 0.4, allowNone: true, env: envOpt),
              let c2 = c4ParseChannelTok(t2, pctScale: 0.4, allowNone: true, env: envOpt) else { return nil }
        let (r, g, b) = c4OklabToSrgb(min(max(c0.0, 0.0), 1.0), c1.0, c2.0)
        return (r, g, b, a)
    case "oklch":
        guard let c0 = c4ParseChannelTok(t0, pctScale: 1.0, allowNone: true, env: envOpt),
              let c1 = c4ParseChannelTok(t1, pctScale: 0.4, allowNone: true, env: envOpt),
              let h = c4ParseAngleTok(t2, allowNone: true, env: envOpt),
              let (r, g, b) = c4SpaceToSrgb("oklch", c0.0, c1.0, h) else { return nil }
        return (r, g, b, a)
    default: return nil
    }
}

func parseCssColor4(_ s: String) -> Color? {
    guard let (r, g, b, a) = c4ParseColorInner(s, allowTransparent: false, depth: 0) else { return nil }
    return Color(r: r, g: g, b: b, a: a)
}
