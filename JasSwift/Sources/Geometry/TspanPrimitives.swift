/// Pure-function primitives over tspan lists.
///
/// Mirrors `jas_dioxus/src/geometry/tspan.rs`. See TSPAN.md Primitives
/// for the language-agnostic design. Shared fixtures in
/// `test_fixtures/algorithms/tspan_*.json` verify parity with Rust.
///
/// Every primitive is a pure function: it takes a tspan list and
/// returns a new list; inputs are never mutated. Matches the value-
/// type representation of Tspan.

import Foundation

// MARK: - resolve_id

/// Return the current index of the tspan with `id`, or `nil` when no
/// such tspan exists (e.g. dropped by `mergeTspans`). O(n).
public func resolveTspanId(_ tspans: [Tspan], id: UInt32) -> Int? {
    tspans.firstIndex { $0.id == id }
}

// MARK: - rich-clipboard serializers

/// Serialize `tspans` as the `application/x-jas-tspans` JSON payload
/// described in TSPAN.md: `{"tspans": [...]}` with each tspan's
/// override fields in snake_case. Ids are stripped; nil overrides
/// are omitted.
public func tspansToJsonClipboard(_ tspans: [Tspan]) -> String {
    var arr: [[String: Any]] = []
    for t in tspans {
        var obj: [String: Any] = ["content": t.content]
        if let v = t.baselineShift { obj["baseline_shift"] = v }
        if let v = t.dx { obj["dx"] = v }
        if let f = t.fill {
            switch f {
            case .noFill:
                obj["fill"] = "none"
            case .paint(let p):
                let cDict: [String: Any]
                switch p.color {
                case .rgb(let r, let g, let b, let a):
                    cDict = ["Rgb": ["r": r, "g": g, "b": b, "a": a]]
                case .hsb(let h, let s, let b, let a):
                    cDict = ["Hsb": ["h": h, "s": s, "b": b, "a": a]]
                case .cmyk(let c, let m, let y, let k, let a):
                    cDict = ["Cmyk": ["c": c, "m": m, "y": y, "k": k, "a": a]]
                }
                obj["fill"] = ["color": cDict, "opacity": p.opacity] as [String: Any]
            }
        }
        if let st = t.stroke {
            switch st {
            case .noStroke:
                obj["stroke"] = "none"
            case .paint(let s):
                let cDict: [String: Any]
                switch s.color {
                case .rgb(let r, let g, let b, let a):
                    cDict = ["Rgb": ["r": r, "g": g, "b": b, "a": a]]
                case .hsb(let h, let s, let b, let a):
                    cDict = ["Hsb": ["h": h, "s": s, "b": b, "a": a]]
                case .cmyk(let c, let m, let y, let k, let a):
                    cDict = ["Cmyk": ["c": c, "m": m, "y": y, "k": k, "a": a]]
                }
                let lc: String = switch s.linecap { case .butt: "butt"; case .round: "round"; case .square: "square" }
                let lj: String = switch s.linejoin { case .miter: "miter"; case .round: "round"; case .bevel: "bevel" }
                let al: String = switch s.align { case .center: "center"; case .inside: "inside"; case .outside: "outside" }
                obj["stroke"] = [
                    "color": cDict,
                    "width": s.width,
                    "linecap": lc,
                    "linejoin": lj,
                    "miter_limit": s.miterLimit,
                    "align": al,
                    "dash_pattern": s.dashPattern,
                    "dash_offset": s.dashOffset,
                    "dash_align_anchors": s.dashAlignAnchors,
                    "opacity": s.opacity,
                ] as [String: Any]
            }
        }
        if let v = t.fontFamily { obj["font_family"] = v }
        if let v = t.fontSize { obj["font_size"] = v }
        if let v = t.fontStyle { obj["font_style"] = v }
        if let v = t.fontVariant { obj["font_variant"] = v }
        if let v = t.fontWeight { obj["font_weight"] = v }
        if let v = t.jasAaMode { obj["jas_aa_mode"] = v }
        if let v = t.jasFractionalWidths { obj["jas_fractional_widths"] = v }
        if let v = t.jasKerningMode { obj["jas_kerning_mode"] = v }
        if let v = t.jasNoBreak { obj["jas_no_break"] = v }
        if let v = t.jasScript { obj["jas_script"] = v }
        if let v = t.horizontalScale { obj["horizontal_scale"] = v }
        if let v = t.verticalScale { obj["vertical_scale"] = v }
        if let v = t.jasRole { obj["jas_role"] = v }
        if let v = t.jasLeftIndent { obj["jas_left_indent"] = v }
        if let v = t.jasRightIndent { obj["jas_right_indent"] = v }
        if let v = t.jasHyphenate { obj["jas_hyphenate"] = v }
        if let v = t.jasHangingPunctuation { obj["jas_hanging_punctuation"] = v }
        if let v = t.jasListStyle { obj["jas_list_style"] = v }
        if let v = t.textAlign { obj["text_align"] = v }
        if let v = t.textAlignLast { obj["text_align_last"] = v }
        if let v = t.textIndent { obj["text_indent"] = v }
        if let v = t.jasSpaceBefore { obj["jas_space_before"] = v }
        if let v = t.jasSpaceAfter { obj["jas_space_after"] = v }
        if let v = t.jasWordSpacingMin { obj["jas_word_spacing_min"] = v }
        if let v = t.jasWordSpacingDesired { obj["jas_word_spacing_desired"] = v }
        if let v = t.jasWordSpacingMax { obj["jas_word_spacing_max"] = v }
        if let v = t.jasLetterSpacingMin { obj["jas_letter_spacing_min"] = v }
        if let v = t.jasLetterSpacingDesired { obj["jas_letter_spacing_desired"] = v }
        if let v = t.jasLetterSpacingMax { obj["jas_letter_spacing_max"] = v }
        if let v = t.jasGlyphScalingMin { obj["jas_glyph_scaling_min"] = v }
        if let v = t.jasGlyphScalingDesired { obj["jas_glyph_scaling_desired"] = v }
        if let v = t.jasGlyphScalingMax { obj["jas_glyph_scaling_max"] = v }
        if let v = t.jasAutoLeading { obj["jas_auto_leading"] = v }
        if let v = t.jasSingleWordJustify { obj["jas_single_word_justify"] = v }
        if let v = t.jasHyphenateMinWord { obj["jas_hyphenate_min_word"] = v }
        if let v = t.jasHyphenateMinBefore { obj["jas_hyphenate_min_before"] = v }
        if let v = t.jasHyphenateMinAfter { obj["jas_hyphenate_min_after"] = v }
        if let v = t.jasHyphenateLimit { obj["jas_hyphenate_limit"] = v }
        if let v = t.jasHyphenateZone { obj["jas_hyphenate_zone"] = v }
        if let v = t.jasHyphenateBias { obj["jas_hyphenate_bias"] = v }
        if let v = t.jasHyphenateCapitalized { obj["jas_hyphenate_capitalized"] = v }
        if let v = t.letterSpacing { obj["letter_spacing"] = v }
        if let v = t.lineHeight { obj["line_height"] = v }
        if let v = t.rotate { obj["rotate"] = v }
        if let v = t.styleName { obj["style_name"] = v }
        if let v = t.textDecoration { obj["text_decoration"] = v }
        if let v = t.textRendering { obj["text_rendering"] = v }
        if let v = t.textTransform { obj["text_transform"] = v }
        // A range's scale, in Rust's serde shape for `Transform`.
        if let m = t.transform {
            obj["transform"] = ["a": m.a, "b": m.b, "c": m.c, "d": m.d, "e": m.e, "f": m.f]
        }
        if let v = t.xmlLang { obj["xml_lang"] = v }
        arr.append(obj)
    }
    let root: [String: Any] = ["tspans": arr]
    let data = (try? JSONSerialization.data(withJSONObject: root,
                                             options: [.sortedKeys])) ?? Data()
    return String(data: data, encoding: .utf8) ?? ""
}

/// Replace soft returns and non-LF line ends (U+000B, U+000C, U+0085, U+2028,
/// U+2029, CRLF, CR) with U+000A so pasted or typed text breaks lines and
/// survives XML 1.0 serialization. Iterates Unicode scalars so `\r\n` is
/// handled identically to Python `normalize_text_line_breaks` and Rust
/// `normalize_text_line_breaks`.
public func normalizeTextLineBreaks(_ text: String) -> String {
    let needs = text.unicodeScalars.contains { s in
        let v = s.value
        return v == 0x0D || v == 0x0B || v == 0x0C || v == 0x85 || v == 0x2028 || v == 0x2029
    }
    if !needs { return text }
    var out = String.UnicodeScalarView()
    out.reserveCapacity(text.unicodeScalars.count)
    let scalars = Array(text.unicodeScalars)
    var i = 0
    while i < scalars.count {
        let v = scalars[i].value
        if v == 0x0D {
            out.append("\n")
            if i + 1 < scalars.count && scalars[i + 1].value == 0x0A {
                i += 2
            } else {
                i += 1
            }
        } else if v == 0x0B || v == 0x0C || v == 0x85 || v == 0x2028 || v == 0x2029 {
            out.append("\n")
            i += 1
        } else {
            out.append(scalars[i])
            i += 1
        }
    }
    return String(out)
}

/// Normalize line breaks across a pasted tspan list, collapsing CRLF even when
/// `\r` and `\n` sit on adjacent tspans.
public func normalizeTspanLineBreaks(_ tspans: [Tspan]) -> [Tspan] {
    var out = tspans
    var prevEndedCR = false
    for i in out.indices {
        let content = out[i].content
        if content.isEmpty { continue }
        var scalars = content.unicodeScalars
        let stripLeadingLF = prevEndedCR && scalars.first?.value == 0x0A
        if stripLeadingLF {
            scalars.removeFirst()
        }
        let endedCR = scalars.last?.value == 0x0D
        let slice = stripLeadingLF ? String(scalars) : content
        out[i].content = normalizeTextLineBreaks(slice)
        prevEndedCR = endedCR
    }
    return out
}

/// Parse a rich-clipboard JSON payload back into a tspan list with
/// fresh ids (0, 1, 2, …). Returns `nil` if the payload is malformed.
public func tspansFromJsonClipboard(_ jsonStr: String) -> [Tspan]? {
    guard let data = jsonStr.data(using: .utf8),
          let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let arr = root["tspans"] as? [[String: Any]]
    else { return nil }
    var out: [Tspan] = []
    for (i, obj) in arr.enumerated() {
        let parsedFill: TspanFill? = {
            guard let raw = obj["fill"] else { return nil }
            if let s = raw as? String, s == "none" { return .noFill }
            guard let d = raw as? [String: Any] else { return nil }
            let op = jsonNumber(d["opacity"]) ?? 1.0
            guard let cd = d["color"] as? [String: Any] else { return nil }
            if let rgb = cd["Rgb"] as? [String: Any] {
                return .paint(Fill(color: .rgb(
                    r: jsonNumber(rgb["r"]) ?? 0,
                    g: jsonNumber(rgb["g"]) ?? 0,
                    b: jsonNumber(rgb["b"]) ?? 0,
                    a: jsonNumber(rgb["a"]) ?? 1
                ), opacity: op))
            } else if let hsb = cd["Hsb"] as? [String: Any] {
                return .paint(Fill(color: .hsb(
                    h: jsonNumber(hsb["h"]) ?? 0,
                    s: jsonNumber(hsb["s"]) ?? 0,
                    b: jsonNumber(hsb["b"]) ?? 0,
                    a: jsonNumber(hsb["a"]) ?? 1
                ), opacity: op))
            } else if let cmyk = cd["Cmyk"] as? [String: Any] {
                return .paint(Fill(color: .cmyk(
                    c: jsonNumber(cmyk["c"]) ?? 0,
                    m: jsonNumber(cmyk["m"]) ?? 0,
                    y: jsonNumber(cmyk["y"]) ?? 0,
                    k: jsonNumber(cmyk["k"]) ?? 0,
                    a: jsonNumber(cmyk["a"]) ?? 1
                ), opacity: op))
            } else if let space = cd["space"] as? String {
                switch space {
                case "hsb":
                    return .paint(Fill(color: .hsb(
                        h: jsonNumber(cd["h"]) ?? 0,
                        s: jsonNumber(cd["s"]) ?? 0,
                        b: jsonNumber(cd["b"]) ?? 0,
                        a: jsonNumber(cd["a"]) ?? 1
                    ), opacity: op))
                case "cmyk":
                    return .paint(Fill(color: .cmyk(
                        c: jsonNumber(cd["c"]) ?? 0,
                        m: jsonNumber(cd["m"]) ?? 0,
                        y: jsonNumber(cd["y"]) ?? 0,
                        k: jsonNumber(cd["k"]) ?? 0,
                        a: jsonNumber(cd["a"]) ?? 1
                    ), opacity: op))
                default:
                    return .paint(Fill(color: .rgb(
                        r: jsonNumber(cd["r"]) ?? 0,
                        g: jsonNumber(cd["g"]) ?? 0,
                        b: jsonNumber(cd["b"]) ?? 0,
                        a: jsonNumber(cd["a"]) ?? 1
                    ), opacity: op))
                }
            }
            return nil
        }()
        let parsedStroke: TspanStroke? = {
            guard let raw = obj["stroke"] else { return nil }
            if let s = raw as? String, s == "none" { return .noStroke }
            guard let d = raw as? [String: Any], let cd = d["color"] as? [String: Any] else { return nil }
            let sc: Color
            if let rgb = cd["Rgb"] as? [String: Any] {
                sc = .rgb(r: jsonNumber(rgb["r"]) ?? 0, g: jsonNumber(rgb["g"]) ?? 0, b: jsonNumber(rgb["b"]) ?? 0, a: jsonNumber(rgb["a"]) ?? 1)
            } else if let hsb = cd["Hsb"] as? [String: Any] {
                sc = .hsb(h: jsonNumber(hsb["h"]) ?? 0, s: jsonNumber(hsb["s"]) ?? 0, b: jsonNumber(hsb["b"]) ?? 0, a: jsonNumber(hsb["a"]) ?? 1)
            } else if let cmyk = cd["Cmyk"] as? [String: Any] {
                sc = .cmyk(c: jsonNumber(cmyk["c"]) ?? 0, m: jsonNumber(cmyk["m"]) ?? 0, y: jsonNumber(cmyk["y"]) ?? 0, k: jsonNumber(cmyk["k"]) ?? 0, a: jsonNumber(cmyk["a"]) ?? 1)
            } else if let space = cd["space"] as? String {
                switch space {
                case "hsb": sc = .hsb(h: jsonNumber(cd["h"]) ?? 0, s: jsonNumber(cd["s"]) ?? 0, b: jsonNumber(cd["b"]) ?? 0, a: jsonNumber(cd["a"]) ?? 1)
                case "cmyk": sc = .cmyk(c: jsonNumber(cd["c"]) ?? 0, m: jsonNumber(cd["m"]) ?? 0, y: jsonNumber(cd["y"]) ?? 0, k: jsonNumber(cd["k"]) ?? 0, a: jsonNumber(cd["a"]) ?? 1)
                default: sc = .rgb(r: jsonNumber(cd["r"]) ?? 0, g: jsonNumber(cd["g"]) ?? 0, b: jsonNumber(cd["b"]) ?? 0, a: jsonNumber(cd["a"]) ?? 1)
                }
            } else {
                return nil
            }
            let lc: LineCap = switch (d["linecap"] as? String)?.lowercased() {
                case "round": .round; case "square": .square; default: .butt
            }
            let lj: LineJoin = switch (d["linejoin"] as? String)?.lowercased() {
                case "round": .round; case "bevel": .bevel; default: .miter
            }
            let al: StrokeAlign = switch (d["align"] as? String)?.lowercased() {
                case "inside": .inside; case "outside": .outside; default: .center
            }
            let rawDashes = (d["dash_pattern"] as? [Any])?.compactMap(jsonNumber) ?? []
            let dp: [Double]
            if let dlen = jsonNumber(d["dash_len"]) {
                dp = Array(rawDashes.prefix(max(0, min(6, Int(dlen)))))
            } else {
                dp = Array(rawDashes.prefix(6))
            }
            return .paint(Stroke(
                color: sc,
                width: jsonNumber(d["width"]) ?? 1.0,
                linecap: lc,
                linejoin: lj,
                miterLimit: jsonNumber(d["miter_limit"]) ?? 10.0,
                align: al,
                dashPattern: dp,
                dashOffset: jsonNumber(d["dash_offset"]) ?? 0.0,
                dashAlignAnchors: jsonBool(d["dash_align_anchors"]) ?? false,
                opacity: jsonNumber(d["opacity"]) ?? 1.0
            ))
        }()
        let t = Tspan(
            id: UInt32(i),
            content: obj["content"] as? String ?? "",
            baselineShift: jsonNumber(obj["baseline_shift"]),
            dx: jsonNumber(obj["dx"]),
            fill: parsedFill,
            stroke: parsedStroke,
            fontFamily: obj["font_family"] as? String,
            fontSize: jsonNumber(obj["font_size"]),
            fontStyle: obj["font_style"] as? String,
            fontVariant: obj["font_variant"] as? String,
            fontWeight: obj["font_weight"] as? String,
            jasAaMode: obj["jas_aa_mode"] as? String,
            jasFractionalWidths: jsonBool(obj["jas_fractional_widths"]),
            jasKerningMode: obj["jas_kerning_mode"] as? String,
            jasNoBreak: jsonBool(obj["jas_no_break"]),
            jasScript: obj["jas_script"] as? String,
            horizontalScale: jsonNumber(obj["horizontal_scale"]),
            verticalScale: jsonNumber(obj["vertical_scale"]),
            jasRole: obj["jas_role"] as? String,
            jasLeftIndent: jsonNumber(obj["jas_left_indent"]),
            jasRightIndent: jsonNumber(obj["jas_right_indent"]),
            jasHyphenate: jsonBool(obj["jas_hyphenate"]),
            jasHangingPunctuation: jsonBool(obj["jas_hanging_punctuation"]),
            jasListStyle: obj["jas_list_style"] as? String,
            textAlign: obj["text_align"] as? String,
            textAlignLast: obj["text_align_last"] as? String,
            textIndent: jsonNumber(obj["text_indent"]),
            jasSpaceBefore: jsonNumber(obj["jas_space_before"]),
            jasSpaceAfter: jsonNumber(obj["jas_space_after"]),
            jasWordSpacingMin: jsonNumber(obj["jas_word_spacing_min"]),
            jasWordSpacingDesired: jsonNumber(obj["jas_word_spacing_desired"]),
            jasWordSpacingMax: jsonNumber(obj["jas_word_spacing_max"]),
            jasLetterSpacingMin: jsonNumber(obj["jas_letter_spacing_min"]),
            jasLetterSpacingDesired: jsonNumber(obj["jas_letter_spacing_desired"]),
            jasLetterSpacingMax: jsonNumber(obj["jas_letter_spacing_max"]),
            jasGlyphScalingMin: jsonNumber(obj["jas_glyph_scaling_min"]),
            jasGlyphScalingDesired: jsonNumber(obj["jas_glyph_scaling_desired"]),
            jasGlyphScalingMax: jsonNumber(obj["jas_glyph_scaling_max"]),
            jasAutoLeading: jsonNumber(obj["jas_auto_leading"]),
            jasSingleWordJustify: obj["jas_single_word_justify"] as? String,
            jasHyphenateMinWord: jsonNumber(obj["jas_hyphenate_min_word"]),
            jasHyphenateMinBefore: jsonNumber(obj["jas_hyphenate_min_before"]),
            jasHyphenateMinAfter: jsonNumber(obj["jas_hyphenate_min_after"]),
            jasHyphenateLimit: jsonNumber(obj["jas_hyphenate_limit"]),
            jasHyphenateZone: jsonNumber(obj["jas_hyphenate_zone"]),
            jasHyphenateBias: jsonNumber(obj["jas_hyphenate_bias"]),
            jasHyphenateCapitalized: jsonBool(obj["jas_hyphenate_capitalized"]),
            letterSpacing: jsonNumber(obj["letter_spacing"]),
            lineHeight: jsonNumber(obj["line_height"]),
            rotate: jsonNumber(obj["rotate"]),
            styleName: obj["style_name"] as? String,
            textDecoration: obj["text_decoration"] as? [String],
            textRendering: obj["text_rendering"] as? String,
            textTransform: obj["text_transform"] as? String,
            transform: (obj["transform"] as? [String: Any]).flatMap { m -> Transform? in
                let k = ["a", "b", "c", "d", "e", "f"].compactMap { jsonNumber(m[$0]) }
                return k.count == 6 ? Transform(a: k[0], b: k[1], c: k[2], d: k[3], e: k[4], f: k[5]) : nil
            },
            xmlLang: obj["xml_lang"] as? String)
        out.append(t)
    }
    return out
}


/// Return a new Tspan derived from `t` with the supplied fields
/// replacing the existing values. Fields default to the current
/// value, so only the one(s) you name change. Internal, not private:
/// the document reader (`Svg.swift` `parseTspan`) overlays a tspan's
/// character attributes with it too.
func mergeFields(_ t: Tspan,
                         baselineShift: Double?? = .some(nil),
                         dx: Double?? = .some(nil),
                         fill: TspanFill?? = .some(nil),
                         stroke: TspanStroke?? = .some(nil),
                         fontFamily: String?? = .some(nil),
                         fontSize: Double?? = .some(nil),
                         fontStyle: String?? = .some(nil),
                         fontVariant: String?? = .some(nil),
                         fontWeight: String?? = .some(nil),
                         jasAaMode: String?? = .some(nil),
                         jasFractionalWidths: Bool?? = .some(nil),
                         jasKerningMode: String?? = .some(nil),
                         jasNoBreak: Bool?? = .some(nil),
                         jasScript: String?? = .some(nil),
                         horizontalScale: Double?? = .some(nil),
                         verticalScale: Double?? = .some(nil),
                         jasRole: String?? = .some(nil),
                         jasLeftIndent: Double?? = .some(nil),
                         jasRightIndent: Double?? = .some(nil),
                         jasHyphenate: Bool?? = .some(nil),
                         jasHangingPunctuation: Bool?? = .some(nil),
                         jasListStyle: String?? = .some(nil),
                         textAlign: String?? = .some(nil),
                         textAlignLast: String?? = .some(nil),
                         textIndent: Double?? = .some(nil),
                         jasSpaceBefore: Double?? = .some(nil),
                         jasSpaceAfter: Double?? = .some(nil),
                         jasWordSpacingMin: Double?? = .some(nil),
                         jasWordSpacingDesired: Double?? = .some(nil),
                         jasWordSpacingMax: Double?? = .some(nil),
                         jasLetterSpacingMin: Double?? = .some(nil),
                         jasLetterSpacingDesired: Double?? = .some(nil),
                         jasLetterSpacingMax: Double?? = .some(nil),
                         jasGlyphScalingMin: Double?? = .some(nil),
                         jasGlyphScalingDesired: Double?? = .some(nil),
                         jasGlyphScalingMax: Double?? = .some(nil),
                         jasAutoLeading: Double?? = .some(nil),
                         jasSingleWordJustify: String?? = .some(nil),
                         jasHyphenateMinWord: Double?? = .some(nil),
                         jasHyphenateMinBefore: Double?? = .some(nil),
                         jasHyphenateMinAfter: Double?? = .some(nil),
                         jasHyphenateLimit: Double?? = .some(nil),
                         jasHyphenateZone: Double?? = .some(nil),
                         jasHyphenateBias: Double?? = .some(nil),
                         jasHyphenateCapitalized: Bool?? = .some(nil),
                         letterSpacing: Double?? = .some(nil),
                         lineHeight: Double?? = .some(nil),
                         rotate: Double?? = .some(nil),
                         styleName: String?? = .some(nil),
                         textDecoration: [String]?? = .some(nil),
                         textRendering: String?? = .some(nil),
                         textTransform: String?? = .some(nil),
                         transform: Transform?? = .some(nil),
                         xmlLang: String?? = .some(nil)) -> Tspan {
    // Each double-optional parameter has three possible states:
    //   .some(.some(v)) — explicit new value
    //   .some(.none)    — caller omitted the argument (default)
    //   .none           — caller passed nil to clear (unused here)
    func pick<T>(_ new: T??, _ old: T?) -> T? {
        switch new {
        case .some(.some(let v)): return v
        case .some(.none): return old
        case .none: return nil
        }
    }
    return Tspan(
        id: t.id, content: t.content,
        baselineShift: pick(baselineShift, t.baselineShift),
        dx: pick(dx, t.dx),
        fill: pick(fill, t.fill),
        stroke: pick(stroke, t.stroke),
        fontFamily: pick(fontFamily, t.fontFamily),
        fontSize: pick(fontSize, t.fontSize),
        fontStyle: pick(fontStyle, t.fontStyle),
        fontVariant: pick(fontVariant, t.fontVariant),
        fontWeight: pick(fontWeight, t.fontWeight),
        jasAaMode: pick(jasAaMode, t.jasAaMode),
        jasFractionalWidths: pick(jasFractionalWidths, t.jasFractionalWidths),
        jasKerningMode: pick(jasKerningMode, t.jasKerningMode),
        jasNoBreak: pick(jasNoBreak, t.jasNoBreak),
        jasScript: pick(jasScript, t.jasScript),
        horizontalScale: pick(horizontalScale, t.horizontalScale),
        verticalScale: pick(verticalScale, t.verticalScale),
        jasRole: pick(jasRole, t.jasRole),
        jasLeftIndent: pick(jasLeftIndent, t.jasLeftIndent),
        jasRightIndent: pick(jasRightIndent, t.jasRightIndent),
        jasHyphenate: pick(jasHyphenate, t.jasHyphenate),
        jasHangingPunctuation: pick(jasHangingPunctuation, t.jasHangingPunctuation),
        jasListStyle: pick(jasListStyle, t.jasListStyle),
        textAlign: pick(textAlign, t.textAlign),
        textAlignLast: pick(textAlignLast, t.textAlignLast),
        textIndent: pick(textIndent, t.textIndent),
        jasSpaceBefore: pick(jasSpaceBefore, t.jasSpaceBefore),
        jasSpaceAfter: pick(jasSpaceAfter, t.jasSpaceAfter),
        jasWordSpacingMin: pick(jasWordSpacingMin, t.jasWordSpacingMin),
        jasWordSpacingDesired: pick(jasWordSpacingDesired, t.jasWordSpacingDesired),
        jasWordSpacingMax: pick(jasWordSpacingMax, t.jasWordSpacingMax),
        jasLetterSpacingMin: pick(jasLetterSpacingMin, t.jasLetterSpacingMin),
        jasLetterSpacingDesired: pick(jasLetterSpacingDesired, t.jasLetterSpacingDesired),
        jasLetterSpacingMax: pick(jasLetterSpacingMax, t.jasLetterSpacingMax),
        jasGlyphScalingMin: pick(jasGlyphScalingMin, t.jasGlyphScalingMin),
        jasGlyphScalingDesired: pick(jasGlyphScalingDesired, t.jasGlyphScalingDesired),
        jasGlyphScalingMax: pick(jasGlyphScalingMax, t.jasGlyphScalingMax),
        jasAutoLeading: pick(jasAutoLeading, t.jasAutoLeading),
        jasSingleWordJustify: pick(jasSingleWordJustify, t.jasSingleWordJustify),
        jasHyphenateMinWord: pick(jasHyphenateMinWord, t.jasHyphenateMinWord),
        jasHyphenateMinBefore: pick(jasHyphenateMinBefore, t.jasHyphenateMinBefore),
        jasHyphenateMinAfter: pick(jasHyphenateMinAfter, t.jasHyphenateMinAfter),
        jasHyphenateLimit: pick(jasHyphenateLimit, t.jasHyphenateLimit),
        jasHyphenateZone: pick(jasHyphenateZone, t.jasHyphenateZone),
        jasHyphenateBias: pick(jasHyphenateBias, t.jasHyphenateBias),
        jasHyphenateCapitalized: pick(jasHyphenateCapitalized, t.jasHyphenateCapitalized),
        letterSpacing: pick(letterSpacing, t.letterSpacing),
        lineHeight: pick(lineHeight, t.lineHeight),
        rotate: pick(rotate, t.rotate),
        styleName: pick(styleName, t.styleName),
        textDecoration: pick(textDecoration, t.textDecoration),
        textRendering: pick(textRendering, t.textRendering),
        textTransform: pick(textTransform, t.textTransform),
        transform: pick(transform, t.transform),
        xmlLang: pick(xmlLang, t.xmlLang))
}

// MARK: - single-attribute character writes

/// Set ONE snake_case character attribute override (`font_family` /
/// `font_size` / `font_weight` / `font_style`) on a tspan, preserving every
/// other field. `font_size` parses its value as a number and leaves the
/// tspan unchanged when unparsable; unsupported attribute names are
/// silently ignored. Mirrors Rust `apply_attr_to_tspan` (controller.rs),
/// the `set_character_attribute` op's per-tspan write.
public func tspanSettingCharacterAttribute(
    _ t: Tspan, _ attribute: String, _ value: String
) -> Tspan {
    switch attribute {
    case "font_family": return mergeFields(t, fontFamily: value)
    case "font_size":
        guard let v = Double(value) else { return t }
        return mergeFields(t, fontSize: v)
    case "font_weight": return mergeFields(t, fontWeight: value)
    case "font_style": return mergeFields(t, fontStyle: value)
    case "fill":
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.lowercased() == "none" {
            let tf: TspanFill = .noFill
            return mergeFields(t, fill: tf)
        }
        guard let c = Color.fromHex(trimmed) else { return t }
        let tf: TspanFill = .paint(Fill(color: c))
        return mergeFields(t, fill: tf)
    default: return t
    }
}

/// Clear ONE snake_case character attribute override on a tspan (back to
/// inherit), preserving every other field. The identity-omission half of
/// the `set_character_attribute` write (TSPAN.md step 3): an override that
/// equals the parent's effective value is dropped so merge can collapse
/// neighbours. Unsupported attribute names are silently ignored. Mirrors
/// Rust `omit_text_identity` / `omit_textpath_identity`'s clearing writes.
public func tspanClearingCharacterAttribute(
    _ t: Tspan, _ attribute: String
) -> Tspan {
    switch attribute {
    case "font_family": return mergeFields(t, fontFamily: nil)
    case "font_size": return mergeFields(t, fontSize: nil)
    case "font_weight": return mergeFields(t, fontWeight: nil)
    case "font_style": return mergeFields(t, fontStyle: nil)
    case "fill": return mergeFields(t, fill: nil)
    default: return t
    }
}

// MARK: - merge overrides

/// Copy every non-`nil` override field from `source` into `target`.
/// Does not touch `id` or `content`. Used by the next-typed-character
/// state (the "pending override" template) when applying captured
/// overrides to newly-typed tspans.
public func mergeTspanOverrides(_ target: Tspan, _ source: Tspan) -> Tspan {
    Tspan(
        id: target.id,
        content: target.content,
        baselineShift: source.baselineShift ?? target.baselineShift,
        dx: source.dx ?? target.dx,
        fill: source.fill ?? target.fill,
        stroke: source.stroke ?? target.stroke,
        fontFamily: source.fontFamily ?? target.fontFamily,
        fontSize: source.fontSize ?? target.fontSize,
        fontStyle: source.fontStyle ?? target.fontStyle,
        fontVariant: source.fontVariant ?? target.fontVariant,
        fontWeight: source.fontWeight ?? target.fontWeight,
        jasAaMode: source.jasAaMode ?? target.jasAaMode,
        jasFractionalWidths: source.jasFractionalWidths ?? target.jasFractionalWidths,
        jasKerningMode: source.jasKerningMode ?? target.jasKerningMode,
        jasNoBreak: source.jasNoBreak ?? target.jasNoBreak,
        jasScript: source.jasScript ?? target.jasScript,
        horizontalScale: source.horizontalScale ?? target.horizontalScale,
        verticalScale: source.verticalScale ?? target.verticalScale,
        jasRole: source.jasRole ?? target.jasRole,
        jasLeftIndent: source.jasLeftIndent ?? target.jasLeftIndent,
        jasRightIndent: source.jasRightIndent ?? target.jasRightIndent,
        jasHyphenate: source.jasHyphenate ?? target.jasHyphenate,
        jasHangingPunctuation: source.jasHangingPunctuation ?? target.jasHangingPunctuation,
        jasListStyle: source.jasListStyle ?? target.jasListStyle,
        textAlign: source.textAlign ?? target.textAlign,
        textAlignLast: source.textAlignLast ?? target.textAlignLast,
        textIndent: source.textIndent ?? target.textIndent,
        jasSpaceBefore: source.jasSpaceBefore ?? target.jasSpaceBefore,
        jasSpaceAfter: source.jasSpaceAfter ?? target.jasSpaceAfter,
        jasWordSpacingMin: source.jasWordSpacingMin ?? target.jasWordSpacingMin,
        jasWordSpacingDesired: source.jasWordSpacingDesired ?? target.jasWordSpacingDesired,
        jasWordSpacingMax: source.jasWordSpacingMax ?? target.jasWordSpacingMax,
        jasLetterSpacingMin: source.jasLetterSpacingMin ?? target.jasLetterSpacingMin,
        jasLetterSpacingDesired: source.jasLetterSpacingDesired ?? target.jasLetterSpacingDesired,
        jasLetterSpacingMax: source.jasLetterSpacingMax ?? target.jasLetterSpacingMax,
        jasGlyphScalingMin: source.jasGlyphScalingMin ?? target.jasGlyphScalingMin,
        jasGlyphScalingDesired: source.jasGlyphScalingDesired ?? target.jasGlyphScalingDesired,
        jasGlyphScalingMax: source.jasGlyphScalingMax ?? target.jasGlyphScalingMax,
        jasAutoLeading: source.jasAutoLeading ?? target.jasAutoLeading,
        jasSingleWordJustify: source.jasSingleWordJustify ?? target.jasSingleWordJustify,
        jasHyphenateMinWord: source.jasHyphenateMinWord ?? target.jasHyphenateMinWord,
        jasHyphenateMinBefore: source.jasHyphenateMinBefore ?? target.jasHyphenateMinBefore,
        jasHyphenateMinAfter: source.jasHyphenateMinAfter ?? target.jasHyphenateMinAfter,
        jasHyphenateLimit: source.jasHyphenateLimit ?? target.jasHyphenateLimit,
        jasHyphenateZone: source.jasHyphenateZone ?? target.jasHyphenateZone,
        jasHyphenateBias: source.jasHyphenateBias ?? target.jasHyphenateBias,
        jasHyphenateCapitalized: source.jasHyphenateCapitalized ?? target.jasHyphenateCapitalized,
        letterSpacing: source.letterSpacing ?? target.letterSpacing,
        lineHeight: source.lineHeight ?? target.lineHeight,
        rotate: source.rotate ?? target.rotate,
        styleName: source.styleName ?? target.styleName,
        textDecoration: source.textDecoration ?? target.textDecoration,
        textRendering: source.textRendering ?? target.textRendering,
        textTransform: source.textTransform ?? target.textTransform,
        transform: source.transform ?? target.transform,
        xmlLang: source.xmlLang ?? target.xmlLang
    )
}

// MARK: - caret affinity

/// Caret side at a tspan boundary. See TSPAN.md Text-edit session
/// integration — when a character index lands exactly on the join
/// between two tspans, the affinity decides which side "wins".
///
/// `.left` corresponds to the spec's default: "new text inherits the
/// attributes of the previous character". `.right` is used by callers
/// that explicitly want the caret on the leading edge of the next
/// tspan.
public enum Affinity: Sendable {
    case left
    case right
}

/// Resolve a flat character index to a concrete `(tspanIdx, offset)`
/// position given the tspan list and a caret affinity.
///
/// - Mid-tspan: returns `(i, charIdx - prefixChars)`.
/// - Boundary between tspans `i` and `i+1`: `.left` returns the end
///   of tspan `i`; `.right` returns the start of tspan `i+1`. The
///   very last boundary (end of the final tspan) always returns the
///   end of that tspan regardless of affinity.
/// - Beyond the last tspan: clamps to the end.
/// - Empty tspan list: returns `(0, 0)`.
public func charToTspanPos(
    _ tspans: [Tspan], _ charIdx: Int, _ affinity: Affinity
) -> (tspanIdx: Int, offset: Int) {
    if tspans.isEmpty { return (0, 0) }
    var acc = 0
    for (i, t) in tspans.enumerated() {
        let n = t.content.count
        if charIdx < acc + n {
            return (i, charIdx - acc)
        }
        if charIdx == acc + n {
            if i + 1 == tspans.count {
                return (i, n)
            }
            switch affinity {
            case .left:  return (i, n)
            case .right: return (i + 1, 0)
            }
        }
        acc += n
    }
    let last = tspans.count - 1
    return (last, tspans[last].content.count)
}

// MARK: - split

/// Split `tspans[tspanIdx]` at character `offset`.
///
/// Returns `(tspans, leftIdx, rightIdx)`. `leftIdx` / `rightIdx` are
/// `nil` when the side of the split falls outside the list:
///
/// - `offset == 0`: no split; `leftIdx = tspanIdx - 1` (or nil at 0),
///   `rightIdx = tspanIdx`.
/// - `offset == content.count`: no split; `leftIdx = tspanIdx`,
///   `rightIdx = tspanIdx + 1` (or nil at end).
/// - Otherwise: the tspan is replaced by two fragments sharing the
///   original's attribute overrides. The left fragment keeps the
///   original's id; the right gets `maxExistingId + 1`.
///
/// Fails a precondition if `tspanIdx >= tspans.count` or
/// `offset > content.unicodeScalars.count` (mirrors Rust `split`).
public func splitTspans(_ tspans: [Tspan],
                        tspanIdx: Int,
                        offset: Int) -> (tspans: [Tspan], leftIdx: Int?, rightIdx: Int?) {
    precondition(tspanIdx < tspans.count,
                 "splitTspans: tspanIdx \(tspanIdx) out of range (\(tspans.count) tspans)")
    let t = tspans[tspanIdx]
    let scalars = Array(t.content.unicodeScalars)
    precondition(offset <= scalars.count,
                 "splitTspans: offset \(offset) exceeds tspan content length \(scalars.count)")

    if offset == 0 {
        let left = tspanIdx > 0 ? tspanIdx - 1 : nil
        return (tspans, left, tspanIdx)
    }
    if offset == scalars.count {
        let right = tspanIdx + 1 < tspans.count ? tspanIdx + 1 : nil
        return (tspans, tspanIdx, right)
    }

    let maxId = tspans.map(\.id).max() ?? 0
    let rightId = maxId + 1

    let leftContent = String(String.UnicodeScalarView(scalars[..<offset]))
    let rightContent = String(String.UnicodeScalarView(scalars[offset...]))
    let left = withContent(t, content: leftContent)
    let right = withContent(t, content: rightContent, idOverride: rightId)

    var result = Array(tspans[..<tspanIdx])
    result.append(left)
    result.append(right)
    result.append(contentsOf: tspans[(tspanIdx + 1)...])
    return (result, tspanIdx, tspanIdx + 1)
}

// MARK: - split_range

/// Split tspans so the character range `[charStart, charEnd)` of the
/// concatenated content is covered exactly by a contiguous run of
/// tspans. Returns `(tspans, firstIdx, lastIdx)` with inclusive
/// bounds; both `nil` when the range is empty.
///
/// Fails a precondition if `charStart > charEnd` or `charEnd` exceeds
/// the total content length (mirrors Rust `split_range`).
public func splitTspanRange(_ tspans: [Tspan],
                            charStart: Int,
                            charEnd: Int) -> (tspans: [Tspan], firstIdx: Int?, lastIdx: Int?) {
    precondition(charStart <= charEnd,
                 "splitTspanRange: charStart \(charStart) > charEnd \(charEnd)")
    let total = tspans.reduce(0) { $0 + $1.content.unicodeScalars.count }
    precondition(charEnd <= total,
                 "splitTspanRange: charEnd \(charEnd) exceeds content length \(total)")

    if charStart == charEnd {
        return (tspans, nil, nil)
    }

    var nextId: UInt32 = (tspans.map(\.id).max().map { $0 + 1 }) ?? 0
    var result: [Tspan] = []
    result.reserveCapacity(tspans.count + 2)
    var firstIdx: Int? = nil
    var lastIdx: Int? = nil
    var cursor = 0

    for t in tspans {
        let scalars = Array(t.content.unicodeScalars)
        let len = scalars.count
        let spanStart = cursor
        let spanEnd = cursor + len
        let overlapStart = max(charStart, spanStart)
        let overlapEnd = min(charEnd, spanEnd)

        if overlapStart >= overlapEnd {
            result.append(t)
        } else {
            let localStart = overlapStart - spanStart
            let localEnd = overlapEnd - spanStart

            if localStart > 0 {
                let prefix = withContent(t, content:
                    String(String.UnicodeScalarView(scalars[..<localStart])))
                result.append(prefix)
            }

            let middleContent = String(String.UnicodeScalarView(scalars[localStart..<localEnd]))
            var middle = withContent(t, content: middleContent)
            if localStart > 0 {
                middle = withId(middle, id: nextId)
                nextId += 1
            }
            let middleIdx = result.count
            if firstIdx == nil { firstIdx = middleIdx }
            lastIdx = middleIdx
            result.append(middle)

            if localEnd < len {
                let suffixContent = String(String.UnicodeScalarView(scalars[localEnd...]))
                let suffix = withContent(t, content: suffixContent, idOverride: nextId)
                nextId += 1
                result.append(suffix)
            }
        }
        cursor = spanEnd
    }

    return (result, firstIdx, lastIdx)
}

// MARK: - merge

/// Whether `t` marks where a paragraph starts and carries the paragraph's
/// attributes. It is empty, except in files that write the paragraph's letters
/// into it.
public func isParagraphMarker(_ t: Tspan) -> Bool { t.jasRole == "paragraph" }

/// Merge adjacent tspans with identical resolved override sets, and drop the
/// empty ones, but for the marker of a paragraph that has letters: it carries
/// the paragraph's attributes, and nothing is merged across it. The surviving
/// (left) tspan keeps its id; the right tspan's id is dropped.
///
/// A text with no letters keeps its first marker, if it has one, and one empty
/// tspan (the "at least one tspan" invariant).
public func mergeTspans(_ tspans: [Tspan]) -> [Tspan] {
    if tspans.allSatisfy({ $0.content.isEmpty }) {
        guard let marker = tspans.first(where: isParagraphMarker) else { return [Tspan.defaultTspan()] }
        return [marker, withId(Tspan.defaultTspan(), id: marker.id + 1)]
    }

    var result: [Tspan] = []
    result.reserveCapacity(tspans.count)
    // Only a marker is ever empty in the result.
    func dropBareMarker() {
        if let last = result.last, last.content.isEmpty { result.removeLast() }
    }
    for t in tspans {
        let marker = isParagraphMarker(t)
        if t.content.isEmpty && !marker { continue }
        if marker { dropBareMarker() }
        if !marker, let prev = result.last, !isParagraphMarker(prev), tspanAttrsEqual(prev, t) {
            result[result.count - 1] = withContent(prev, content: prev.content + t.content)
        } else {
            result.append(t)
        }
    }
    dropBareMarker()
    return result
}

// MARK: - attrsEqual

/// True when every override slot agrees. Content and id are ignored.
private func tspanAttrsEqual(_ a: Tspan, _ b: Tspan) -> Bool {
    a.baselineShift == b.baselineShift
        && a.dx == b.dx
        && a.fill == b.fill
        && a.stroke == b.stroke
        && a.fontFamily == b.fontFamily
        && a.fontSize == b.fontSize
        && a.fontStyle == b.fontStyle
        && a.fontVariant == b.fontVariant
        && a.fontWeight == b.fontWeight
        && a.jasAaMode == b.jasAaMode
        && a.jasFractionalWidths == b.jasFractionalWidths
        && a.jasKerningMode == b.jasKerningMode
        && a.jasNoBreak == b.jasNoBreak
        && a.jasScript == b.jasScript
        && a.horizontalScale == b.horizontalScale
        && a.verticalScale == b.verticalScale
        && a.letterSpacing == b.letterSpacing
        && a.lineHeight == b.lineHeight
        && a.rotate == b.rotate
        && a.styleName == b.styleName
        && a.textDecoration == b.textDecoration
        && a.textRendering == b.textRendering
        && a.textTransform == b.textTransform
        && a.transform == b.transform
        && a.xmlLang == b.xmlLang
}

// MARK: - copy_range / insert_tspans_at

/// Extract the covered slice `[charStart, charEnd)` of the input as
/// a fresh tspan array. Each returned tspan carries its source
/// tspan's overrides and id, with `content` truncated to the
/// overlap. Empty / inverted range → empty array; out-of-range
/// bounds saturate.
public func copyTspanRange(_ original: [Tspan], charStart: Int, charEnd: Int) -> [Tspan] {
    if charStart >= charEnd { return [] }
    let total = original.reduce(0) { $0 + $1.content.unicodeScalars.count }
    let start = min(charStart, total)
    let end = min(charEnd, total)
    if start >= end { return [] }

    var result: [Tspan] = []
    var cursor = 0
    for t in original {
        let scalars = Array(t.content.unicodeScalars)
        let tStart = cursor
        let tEnd = cursor + scalars.count
        let overlapStart = max(start, tStart)
        let overlapEnd = min(end, tEnd)
        if overlapStart < overlapEnd {
            let localStart = overlapStart - tStart
            let localEnd = overlapEnd - tStart
            let sliced = String(String.UnicodeScalarView(scalars[localStart..<localEnd]))
            result.append(withContent(t, content: sliced))
        }
        cursor = tEnd
    }
    return result
}

/// Splice `toInsert` into `original` at character position
/// `charPos`. Boundary insert slots between neighbours; mid-tspan
/// insert splits that tspan around the insertion. IDs on `toInsert`
/// are reassigned above `original`'s max id to avoid collisions.
/// Final merge pass collapses adjacent-equal tspans.
public func insertTspansAt(
    _ original: [Tspan], charPos: Int, _ toInsert: [Tspan]
) -> [Tspan] {
    let anyNonEmpty = toInsert.contains { !$0.content.isEmpty }
    if !anyNonEmpty { return original }

    let baseMax = original.map(\.id).max() ?? 0
    var nextId = baseMax + 1
    let reindexed = toInsert.map { t -> Tspan in
        let out = withId(t, id: nextId)
        nextId += 1
        return out
    }

    let total = original.reduce(0) { $0 + $1.content.unicodeScalars.count }
    let pos = min(charPos, total)
    var before: [Tspan] = []
    var after: [Tspan] = []
    var cursor = 0
    for t in original {
        let scalars = Array(t.content.unicodeScalars)
        let tEnd = cursor + scalars.count
        let nextParagraph = scalars.isEmpty && pos > 0 && cursor == pos
        if tEnd <= pos && !nextParagraph {
            before.append(t)
        } else if cursor >= pos {
            after.append(t)
        } else {
            let local = pos - cursor
            let leftContent = String(String.UnicodeScalarView(scalars[..<local]))
            let rightContent = String(String.UnicodeScalarView(scalars[local...]))
            before.append(withContent(t, content: leftContent))
            // Right half gets a fresh id to avoid colliding with the
            // left half keeping the original id.
            let right = withContent(t, content: rightContent, idOverride: nextId)
            nextId += 1
            after.append(right)
        }
        cursor = tEnd
    }
    var result: [Tspan] = []
    result.reserveCapacity(before.count + reindexed.count + after.count)
    result.append(contentsOf: before)
    result.append(contentsOf: reindexed)
    result.append(contentsOf: after)
    return mergeTspans(result)
}

// MARK: - reconcile

/// Reconcile a new flat content string back onto the original tspan
/// structure, preserving per-range overrides where possible.
///
/// Unchanged common prefix and suffix (byte-level, snapped to UTF-8
/// boundaries) keep their original tspan assignments. The changed
/// middle region is absorbed into the first overlapping tspan, with
/// adjacent-equal tspans collapsed by `mergeTspans`.
///
/// Mirrors Rust's `reconcile_content`. Used by
/// `TextEditSession.applyToDocument` so an edit inside one tspan
/// doesn't wipe out every other tspan's overrides.
public func reconcileTspanContent(_ original: [Tspan], _ newContent: String) -> [Tspan] {
    let oldContent = concatTspanContent(original)
    if oldContent == newContent { return original }
    if original.isEmpty {
        return [Tspan(id: 0, content: newContent)]
    }

    // Work with utf8 byte views for LCP/LCS; String.Index values are
    // byte offsets in utf8.
    let oldU8 = Array(oldContent.utf8)
    let newU8 = Array(newContent.utf8)

    let maxPrefix = min(oldU8.count, newU8.count)
    var prefixLen = 0
    while prefixLen < maxPrefix && oldU8[prefixLen] == newU8[prefixLen] {
        prefixLen += 1
    }
    // Back off to the nearest Unicode scalar boundary so we don't
    // split a multibyte codepoint.
    while prefixLen > 0 && !isUtf8Boundary(oldContent, byteOffset: prefixLen) {
        prefixLen -= 1
    }

    let maxSuffix = min(oldU8.count - prefixLen, newU8.count - prefixLen)
    var suffixLen = 0
    while suffixLen < maxSuffix
        && oldU8[oldU8.count - 1 - suffixLen] == newU8[newU8.count - 1 - suffixLen] {
        suffixLen += 1
    }
    while suffixLen > 0 && !isUtf8Boundary(oldContent, byteOffset: oldU8.count - suffixLen) {
        suffixLen -= 1
    }

    let oldMidStart = prefixLen
    let oldMidEnd = oldU8.count - suffixLen
    let newMiddleStart = prefixLen
    let newMiddleEnd = newU8.count - suffixLen
    let newMiddle = String(decoding: Array(newU8[newMiddleStart..<newMiddleEnd]), as: UTF8.self)

    // Pure insertion at a boundary: splice newMiddle into the tspan
    // containing oldMidStart; everything else pass-through.
    if oldMidStart == oldMidEnd {
        var result = original
        var pos = oldMidStart
        var absorbed = false
        for i in 0..<result.count {
            let tLen = result[i].content.utf8.count
            if tLen == 0 && isParagraphMarker(result[i]) { continue }
            if pos <= tLen {
                let content = result[i].content
                let beforeEnd = content.utf8.index(content.startIndex, offsetBy: pos)
                let before = String(content[..<beforeEnd])
                let after = String(content[beforeEnd...])
                result[i] = withContent(result[i], content: before + newMiddle + after)
                absorbed = true
                break
            }
            pos -= tLen
        }
        if !absorbed {
            // A paragraph's marker and nothing else.
            result.append(Tspan(id: (result.map(\.id).max() ?? 0) + 1, content: newMiddle))
        }
        return mergeTspans(result)
    }

    // Replacement (including pure deletion): walk tspans and absorb
    // newMiddle into the first overlapping tspan.
    var result: [Tspan] = []
    result.reserveCapacity(original.count + 1)
    var cursor = 0
    var middleConsumed = false

    for tspan in original {
        let tLen = tspan.content.utf8.count
        let tStart = cursor
        let tEnd = cursor + tLen

        if tEnd <= oldMidStart {
            result.append(tspan)
        } else if tStart >= oldMidEnd {
            result.append(tspan)
        } else {
            let beforeLen = max(0, oldMidStart - tStart)
            let afterOff = min(tLen, max(0, oldMidEnd - tStart))
            let content = tspan.content
            let beforeEnd = content.utf8.index(content.startIndex, offsetBy: beforeLen)
            let afterStart = content.utf8.index(content.startIndex, offsetBy: afterOff)
            let before = String(content[..<beforeEnd])
            let after = (tEnd > oldMidEnd) ? String(content[afterStart...]) : ""

            var newContentStr = before
            if !middleConsumed {
                newContentStr += newMiddle
                middleConsumed = true
            }
            newContentStr += after
            if !newContentStr.isEmpty {
                result.append(withContent(tspan, content: newContentStr))
            }
        }
        cursor = tEnd
    }

    if result.isEmpty {
        result.append(Tspan.defaultTspan())
    }
    return mergeTspans(result)
}

/// Whether `byteOffset` is a valid UTF-8 scalar boundary in `s`.
private func isUtf8Boundary(_ s: String, byteOffset: Int) -> Bool {
    if byteOffset <= 0 || byteOffset >= s.utf8.count { return true }
    // UTF-8 continuation bytes have the high bits 10xxxxxx.
    let byte = Array(s.utf8)[byteOffset]
    return (byte & 0xC0) != 0x80
}

// MARK: - rebuild helpers

/// Return a copy of `t` with a new content string (and optionally a new id).
private func withContent(_ t: Tspan, content: String, idOverride: UInt32? = nil) -> Tspan {
    var copy = t
    copy.content = content
    copy.id = idOverride ?? t.id
    return copy
}

private func withId(_ t: Tspan, id: UInt32) -> Tspan {
    withContent(t, content: t.content, idOverride: id)
}
