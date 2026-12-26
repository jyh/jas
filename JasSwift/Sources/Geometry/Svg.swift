import Foundation

/// Convert a Document to SVG format.
///
/// Internal coordinates are in points (pt). SVG coordinates are in pixels (px).
/// The conversion factor is 96/72 (CSS px per pt at 96 DPI).

private let ptToPx = 96.0 / 72.0

private func px(_ v: Double) -> Double { v * ptToPx }

/// FLOATSPELL — the one spelling of a FULL-PRECISION Double both ports must
/// write. Twin of Rust's `fmt_full`, and the port that actually needs work.
///
/// RULED 2026-08-05: the transform matrix carries full precision, positions and
/// radii stay 4 dp. Swift's default description diverges from Rust's in TWO
/// ways, both of which the old 4 dp floor was accidentally hiding (`{:.4}` and
/// `String(format:)` are fixed-notation in both languages):
///
///     value   Rust "{}"                 Swift "\(v)"
///     1e-7    0.0000001                 1e-07
///     1e21    1000000000000000000000    1e+21
///     1e15    1000000000000000          1000000000000000.0
///
/// The rule: shortest decimal that round-trips, FIXED notation, never exponent,
/// no trailing `.0`. Swift's interpolation already gives the shortest
/// round-trip digits, so this only has to re-spell them — expand any exponent
/// and drop a trailing `.0`. Pinned by
/// `test_fixtures/algorithms/float_format.json`, whose expected values are
/// computed from the RULE in Python rather than read out of either port, so the
/// corpus can catch Swift AND Rust.
func fmtFull(_ v: Double) -> String {
    var s = "\(v)"
    if s == "inf" || s == "-inf" || s == "nan" { return s }
    if s.hasSuffix(".0") { s.removeLast(2) }
    guard let eIdx = s.firstIndex(where: { $0 == "e" || $0 == "E" }) else { return s }

    var mant = String(s[s.startIndex..<eIdx])
    guard let exp = Int(s[s.index(after: eIdx)...]) else { return s }
    let neg = mant.hasPrefix("-")
    if neg { mant.removeFirst() }

    let parts = mant.split(separator: ".", maxSplits: 1, omittingEmptySubsequences: false)
    let intPart = String(parts[0])
    let fracPart = parts.count > 1 ? String(parts[1]) : ""
    let digits = intPart + fracPart
    // Where the decimal point lands once the exponent is spent.
    let point = intPart.count + exp

    var out: String
    if point <= 0 {
        out = "0." + String(repeating: "0", count: -point) + digits
    } else if point >= digits.count {
        out = digits + String(repeating: "0", count: point - digits.count)
    } else {
        let idx = digits.index(digits.startIndex, offsetBy: point)
        out = String(digits[..<idx]) + "." + String(digits[idx...])
    }
    if out.contains(".") {
        while out.hasSuffix("0") { out.removeLast() }
        if out.hasSuffix(".") { out.removeLast() }
    }
    if out.isEmpty { out = "0" }
    return (neg ? "-" : "") + out
}

/// `fmt` and `px`, for SvgForeign.swift and SvgLines.swift.
func svgFmt(_ v: Double) -> String { fmt(v) }
func svgPx(_ v: Double) -> Double { px(v) }

private func fmt(_ v: Double) -> String {
    let s = String(format: "%.4f", v)
    // Strip trailing zeros and dot
    var end = s.endIndex
    while end > s.startIndex && s[s.index(before: end)] == "0" {
        end = s.index(before: end)
    }
    if end > s.startIndex && s[s.index(before: end)] == "." {
        end = s.index(before: end)
    }
    let out = String(s[s.startIndex..<end])
    return out == "-0" ? "0" : out
}

/// THE MATRIX-ENTRY SPELLING RULE (JYH, R2, 2026-07-31). Print `v` so that
/// reading it back yields the SAME Double, bit for bit:
///
///   1. NO EXPONENT NOTATION, ever — positional digits at any magnitude.
///   2. EXACTLY ONE decimal point, always present.
///   3. Shortest digit string that round-trips, with trailing fraction
///      zeros stripped down to — but not past — ONE digit (`1` → `1.0`).
///   4. `-0.0` keeps its sign: `-0.0`.
///
/// SPELLED IDENTICALLY IN jas_dioxus — `fmt_matrix_entry` in
/// `jas_dioxus/src/geometry/svg.rs`. The two comments cross-reference each
/// other; neither may move without the other.
///
/// # Why matrix multipliers and not positions
///
/// `a`/`b`/`c`/`d` are MULTIPLIERS. 1e-4 of a multiplier is not 1e-4 of
/// anything — it is 1e-4 × whatever it multiplies, so 0.15pt on a 5000pt
/// element. Rotate 30°: `a = cos30 = 0.8660254037844387` printed at 4dp is
/// `0.866`, and the reopened matrix has `a² + b² = 0.999956` — NO LONGER
/// ORTHONORMAL, a 2.2e-5 shrink with a shear baked in. It COMPOUNDS, because
/// every later transform composes onto the drifted one (the Rust twin's
/// `op_apply.rs`, `matrix.multiply(&current)`): rotate a logo, save, reopen,
/// rotate back, and it does not land on its guides.
///
/// A POSITION at 4dp is 0.0001pt, far below what any artist or renderer
/// resolves. Same quantizer, two entirely different meanings — which is why
/// `x`, `y`, `cx`, `rx`, path coordinates and the matrix's OWN TRANSLATION
/// `e`/`f` all still go through `fmt`. `e`/`f` are positions that happen to
/// live in a matrix; they are also the only two entries that cross the pt↔px
/// conversion, which is not exactly invertible (`fl(4/3)` then ×0.75 loses an
/// ulp for ~18% of values), so full precision would buy them long noisy digit
/// strings and still not bit-exact reloading. At 4dp they SETTLE on the first
/// save and never move again — see
/// `aReopenedMatrixIsBitIdenticalOnEveryLaterSaveAndReopen`.
///
/// # Why this exact spelling, and not the language's own
///
/// This is a byte-level CROSS-PORT CONTRACT — the same artwork saved by
/// either port must be the same file — and "shortest round-trip" is spelled
/// three ways here. Rust's `Display` never uses exponent notation and never
/// appends `.0`; Swift's `.description` and Python's `repr` do both, outside
/// roughly [1e-4, 1e16). `1e-5` is `0.00001` in Rust and `1e-05` in Swift, so
/// a default-spelled port pair would diverge in BYTES while agreeing in
/// VALUE — the worst kind of divergence, invisible to a corpus that compares
/// parsed documents. Rules 1 and 2 pin the intersection: **rule 1 is what
/// Rust already does and Swift must be told to do** (hence the de-exponenting
/// below), **rule 2 is what Swift already does and Rust must be told to do**
/// (hence its lone `push_str(".0")`). A naive spelling also regresses `-0.0`
/// to `-0`; rule 2 restores the sign and the point in one move.
///
/// A LONG FIXED PRECISION was measured and rejected: `serde_json` and
/// `JSONSerialization` each mis-round a 19-significant-digit literal by
/// exactly 1 ulp, so `%.17f` breaks BOTH ports' readers. Precision is not the
/// same thing as fidelity.
///
/// THE SURFACE IS DELIBERATELY NARROW — matrix multipliers only, the two
/// `matrix(...)` writers below and nothing else. That narrowness is the whole
/// reason this is safe. Applying it corpus-wide would make byte-level float
/// formatting a cross-language contract in the very layer that exists to
/// detect contract breaks. DO NOT WIDEN IT.
///
/// Non-finite entries are excluded and keep their pre-existing behaviour
/// (`fmt`): SVG's number grammar cannot express them at any precision.
/// (This said `parseTransform` DROPS such a matrix on reload. It never did:
/// `Double(_:)` reads `nan` and `inf`, so the matrix reloads with its
/// non-finite entry; Rust's f64 parse reads them too. Measured 2026-09-26;
/// not pinned by an arm, since a shared spelling would be a cross-port
/// contract for an unrepresentable value.) A subnormal
/// entry expands to ~330 positional characters; that is a bounded cost on a
/// matrix already too singular to invert.
///
/// Internal rather than `private` — unlike every other helper in this file —
/// so the spelling gate can address the rule directly: it fuzzes 200k bit
/// patterns, and routing those through `documentToSvg` would spend a minute
/// of test time to say something about one function. The clause tests still
/// go through the emitted attribute, which is what pins the WRITERS to it.
func fmtMatrixEntry(_ v: Double) -> String {
    guard v.isFinite else { return fmt(v) }
    // `description` is rules 2 and 3 already: the shortest digit string that
    // round-trips (so never a strippable trailing zero), and always carrying
    // a decimal point. Rule 1 is the one addition — Swift switches to
    // exponent notation outside roughly [1e-4, 1e16), and we spell those
    // digits back out positionally.
    let s = v.description
    guard let eIdx = s.firstIndex(where: { $0 == "e" || $0 == "E" }) else {
        return s.contains(".") ? s : s + ".0"
    }
    guard let exp = Int(s[s.index(after: eIdx)...]) else { return s + ".0" }
    var mantissa = String(s[s.startIndex..<eIdx])
    let negative = mantissa.hasPrefix("-")
    if negative || mantissa.hasPrefix("+") { mantissa.removeFirst() }
    let halves = mantissa.split(separator: ".", maxSplits: 1,
                                omittingEmptySubsequences: false)
    let intDigits = String(halves[0])
    let digits = intDigits + (halves.count > 1 ? String(halves[1]) : "")
    // How many of `digits` fall to the LEFT of the point once the exponent
    // is spent. Negative or zero ⇒ the value is a leading-zeros fraction.
    let pointAt = intDigits.count + exp
    var out: String
    if pointAt <= 0 {
        out = "0." + String(repeating: "0", count: -pointAt) + digits
    } else if pointAt >= digits.count {
        out = digits + String(repeating: "0", count: pointAt - digits.count) + ".0"
    } else {
        let cut = digits.index(digits.startIndex, offsetBy: pointAt)
        out = String(digits[..<cut]) + "." + String(digits[cut...])
    }
    return negative ? "-" + out : out
}

private func colorStr(_ c: Color) -> String {
    let (cr, cg, cb, ca) = c.toRgba()
    // quantise8, so the emitted number is always in 0...255 — Rust's
    // `(rv * 255.0).round() as u8` saturates, and this port's bare `Int(...)`
    // is 64-bit, so an out-of-range component was written out VERBATIM as
    // `rgb(510,0,0)`, which is not valid CSS colour syntax. NaN / ±infinity
    // additionally trapped. Risk R9. Rust twin: geometry/svg.rs color_str.
    let r = quantise8(cr)
    let g = quantise8(cg)
    let b = quantise8(cb)
    if ca < 1.0 {
        let fa = fmt(ca)
        if fa != "1" { return "rgba(\(r),\(g),\(b),\(fa))" }
    }
    return "rgb(\(r),\(g),\(b))"
}

/// The workspace-private stroke PROFILE attributes: the variable-width points,
/// the brush slug and its per-instance overrides.
///
/// SVG is this app's SAVE format, so an attribute the writer omits is artwork
/// the artist loses on save. Rust's importer already accepted
/// `jas:stroke-brush` and neither port's writer ever emitted it; width points
/// were carried by neither side at all.
///
/// `jas:width-points` is a space-separated list of `t,left,right` triples,
/// each number through the same `fmt` as every other coordinate, so it
/// inherits the four-decimal floor rather than inventing a second precision
/// rule. Emitted ONLY when non-default, so existing files stay byte-identical.
/// Twin of Rust's `stroke_profile_attrs`.
func widthPointsValue(_ pts: [StrokeWidthPoint]) -> String {
    pts.map { "\(fmt($0.t)),\(fmt($0.widthLeft)),\(fmt($0.widthRight))" }
       .joined(separator: " ")
}

func parseWidthPoints(_ s: String) -> [StrokeWidthPoint] {
    splitSvgTokens(s).compactMap { triple in
        let f = triple.split(separator: ",", omittingEmptySubsequences: false)
        // A trailing field means a newer writer; refuse the row rather than
        // silently reading three of four.
        guard f.count == 3,
              let t = parseSvgNumberStrict(String(f[0])),
              let l = parseSvgNumberStrict(String(f[1])),
              let r = parseSvgNumberStrict(String(f[2]))
        else { return nil }
        return StrokeWidthPoint(t: t, widthLeft: l, widthRight: r)
    }
}

func strokeProfileAttrs(_ widthPoints: [StrokeWidthPoint],
                        _ strokeBrush: String?,
                        _ strokeBrushOverrides: String?) -> String {
    var s = ""
    if !widthPoints.isEmpty {
        s += " jas:width-points=\"\(widthPointsValue(widthPoints))\""
    }
    if let b = strokeBrush, !b.isEmpty {
        s += " jas:stroke-brush=\"\(escapeXml(b))\""
    }
    if let o = strokeBrushOverrides, !o.isEmpty {
        s += " jas:stroke-brush-overrides=\"\(escapeXml(o))\""
    }
    return s
}

/// The `#id` of a saved link, such that ``linkFragmentId(_:)`` (and a browser)
/// reads the id back: a `%` before two hex digits would be decoded, and a space
/// at the end would be trimmed. Every other id is written as it is. It goes by
/// bytes, for a `%` with a combining mark after it is one letter to Swift.
/// Mirrors Rust's `link_to`.
func linkTo(_ target: String) -> String {
    let id = Array(target.utf8)
    func isHex(_ i: Int) -> Bool {
        guard i < id.count else { return false }
        return (48...57).contains(id[i]) || (65...70).contains(id[i]) || (97...102).contains(id[i])
    }
    var link: [UInt8] = []
    for (i, b) in id.enumerated() {
        if b == 0x0D {
            link += Array("%0D".utf8)
            continue
        }
        link.append(b)
        if b == 0x25, isHex(i + 1), isHex(i + 2) { link += Array("25".utf8) }
    }
    // XML reads a tab or LF in an id as a space; CR is preserved as `&#13;` in
    // `id="..."` and percent-encoded above as `%0D`.
    if let last = link.last, [0x20, 0x09, 0x0A].contains(last) {
        link.removeLast()
        link += Array("%20".utf8)
    }
    return "#" + escapeXml(String(decoding: link, as: UTF8.self))
}

func escapeXml(_ s: String) -> String {
    var out = String.UnicodeScalarView()
    for c in s.unicodeScalars {
        switch c {
        case "&": out.append(contentsOf: "&amp;".unicodeScalars)
        case "<": out.append(contentsOf: "&lt;".unicodeScalars)
        case ">": out.append(contentsOf: "&gt;".unicodeScalars)
        case "\"": out.append(contentsOf: "&quot;".unicodeScalars)
        // XML 1.0 §2.11 normalizes raw CR / CRLF to LF on read.
        case "\r": out.append(contentsOf: "&#13;".unicodeScalars)
        // A character no file can hold is left out: with it the saved
        // drawing would not open again.
        default: if isXmlChar(c.value) { out.append(c) }
        }
    }
    return String(out)
}

private func hasFillOpacity(_ fill: Fill?) -> Bool {
    guard let fill = fill, fill.opacity < 1.0 else { return false }
    return fmt(fill.opacity) != "1"
}

func fillAttrs(_ fill: Fill?) -> String {
    guard let fill = fill else { return " fill=\"none\"" }
    var s = " fill=\"\(colorStr(fill.color))\""
    if fill.opacity < 1.0 {
        let fo = fmt(fill.opacity)
        if fo != "1" { s += " fill-opacity=\"\(fo)\"" }
    }
    return s
}

func strokeAttrs(_ stroke: Stroke?) -> String {
    guard let stroke = stroke else { return " stroke=\"none\"" }
    var s = " stroke=\"\(colorStr(stroke.color))\""
    s += " stroke-width=\"\(fmt(px(stroke.width)))\""
    switch stroke.linecap {
    case .butt: break
    case .round: s += " stroke-linecap=\"round\""
    case .square: s += " stroke-linecap=\"square\""
    }
    switch stroke.linejoin {
    case .miter: break
    case .round: s += " stroke-linejoin=\"round\""
    case .bevel: s += " stroke-linejoin=\"bevel\""
    }
    if stroke.opacity < 1.0 {
        let so = fmt(stroke.opacity)
        if so != "1" { s += " stroke-opacity=\"\(so)\"" }
    }
    // STANDARD SVG presentation attributes. Dash lengths ride the same pt→px
    // conversion as `stroke-width`; `stroke-miterlimit` is a ratio and is
    // unitless. SVG defaults an omitted `stroke-miterlimit` to 4 while this app
    // defaults strokes to 10, so `stroke-miterlimit` is always emitted
    // explicitly (row 589): Chrome and other viewers then keep our sharp
    // corners (10), and a 4 imported from another program round-trips as 4
    // rather than hitting the old-jas default (10). Mirrors `stroke_attrs` in
    // jas_dioxus/src/geometry/svg.rs.
    if !stroke.dashPattern.isEmpty {
        s += " stroke-dasharray=\"" + stroke.dashPattern.map { fmt(px($0)) }.joined(separator: ",") + "\""
    }
    if stroke.dashOffset != 0.0 && stroke.dashOffset.isFinite {
        let doff = fmt(px(stroke.dashOffset))
        if doff != "0" && doff != "-0" {
            s += " stroke-dashoffset=\"\(doff)\""
        }
    }
    s += " stroke-miterlimit=\"\(fmt(stroke.miterLimit))\""
    // Workspace-private attribute — see DASH_ALIGN.md §Persistence.
    // Identity-omitted when false; round-trips through jas-authored
    // files; ignored on import from non-jas SVG.
    if stroke.dashAlignAnchors { s += " data-jas-dash-align-anchors=\"true\"" }
    // Arrowheads — workspace-private, in the `jas:` namespace declared on the
    // root <svg>. Each attr is identity-omitted at its default so a plain stroke
    // stays byte-clean; parsed back by parseStroke, ignored on non-jas import.
    if stroke.startArrow != .none { s += " jas:start-arrow=\"\(stroke.startArrow.name)\"" }
    if stroke.endArrow != .none { s += " jas:end-arrow=\"\(stroke.endArrow.name)\"" }
    if stroke.startArrowScale != 100.0 { s += " jas:start-arrow-scale=\"\(fmt(stroke.startArrowScale))\"" }
    if stroke.endArrowScale != 100.0 { s += " jas:end-arrow-scale=\"\(fmt(stroke.endArrowScale))\"" }
    if stroke.arrowAlign == .centerAtEnd { s += " jas:arrow-align=\"center_at_end\"" }
    // SVG draws every stroke on the middle of its path and has no word for a
    // stroke inside or outside it.
    if stroke.align != .center { s += " jas:stroke-align=\"\(stroke.align == .inside ? "inside" : "outside")\"" }
    return s
}

/// The `matrix(a,b,c,d,e,f)` value shared by the two writers that emit one —
/// the standard `transform` attribute and the Symbols P4 private
/// `data-jas-instance-transform`. ONE function, so the multipliers cannot
/// gain precision at one site and silently keep 4dp at the other; see
/// `fmtMatrixEntry` for why the six entries split two ways. Mirrors Rust's
/// `matrix_value`.
func matrixValue(_ t: Transform) -> String {
    "matrix(\(fmtMatrixEntry(t.a)),\(fmtMatrixEntry(t.b)),\(fmtMatrixEntry(t.c)),"
        + "\(fmtMatrixEntry(t.d)),\(fmt(px(t.e))),\(fmt(px(t.f))))"
}

/// The render CTM.
private func transformAttr(_ t: Transform?) -> String {
    guard let t = t else { return "" }
    return " transform=\"\(matrixValue(t))\""
}

/// The Symbols P4 instance `transform` field (SYMBOLS.md §4 / Fork F2),
/// emitted as data-jas-instance-transform in the same matrix format as
/// `transformAttr`, and ONLY when set. Distinct from the render CTM, which
/// rides the `transform` attr — but it is the SAME matrix value, hence the
/// shared `matrixValue`.
func instanceTransformAttr(_ t: Transform?) -> String {
    guard let t = t else { return "" }
    return " data-jas-instance-transform=\"\(matrixValue(t))\""
}

private func opacityAttr(_ o: Double) -> String {
    if o >= 1.0 { return "" }
    let op = fmt(o)
    return op == "1" ? "" : " opacity=\"\(op)\""
}

/// User-visible element name → inkscape:label attribute. We use this
/// rather than a <title> child because most element writers emit
/// self-closing tags; switching every writer just to host a child
/// would be intrusive. Reader accepts both inkscape:label and a
/// <title> child for cross-tool interop.
private func nameAttr(_ name: String?) -> String {
    guard let n = name, !n.isEmpty else { return "" }
    return " inkscape:label=\"\(escapeXml(n))\""
}

/// The standard SVG `id` attribute for an element's stable identity, followed
/// by the workspace-private `jas:locked` flag.
///
/// `id` is emitted ONLY when set (non-nil/non-empty) and `jas:locked` ONLY when
/// true, so an id-less unlocked element serializes byte-identically to before —
/// keeping the SVG fixtures and the cross-language test_json comparison green.
/// Measured when `jas:locked` was added (LOCKSVG, 2026-07-28): 0 of the
/// elements across the 60 SVG fixtures carry `locked == true`, so the
/// conditional attribute moved ZERO goldens. Same convention as
/// `fill-rule="evenodd"` and the five arrowhead attributes.
///
/// WHY THE TWO FIELDS SHARE ONE HELPER, and it is not tidiness. `elementSvg`
/// hand-inlines its attribute list in FIFTEEN arms, so an attribute added
/// per-arm is added fifteen times and a missed arm is a silent drop — the
/// Swift copy-site omission class (`project_swift_copy_site_omission_class`),
/// which has bitten this project four times and survived two hand audits.
/// `idAttr` was already called by every arm, so widening its signature with a
/// REQUIRED `locked:` argument makes the COMPILER enumerate the fifteen sites
/// instead of a reviewer. Mirrors Rust's `id_lock_attrs`.
///
/// `urn:jas:1` is the namespace, not `sodipodi:insensitive` or `data-locked`:
/// it is where the sibling CommonProps field `toolOrigin` already lives
/// (`jas:tool-origin`), and `documentToSvg` declares `xmlns:jas` by matching
/// the ` jas:` PREFIX in the emitted body, so a new `jas:`-namespaced attribute
/// is covered by that guard automatically. An attribute in any OTHER prefix
/// would need its own declaration trigger, and the last time one was missed
/// Foundation rejected the WHOLE document and the artwork came back empty.
private func idLockAttrs(_ id: String?, locked: Bool) -> String {
    var s = ""
    if let v = id, !v.isEmpty { s += " id=\"\(escapeXml(v))\"" }
    if locked { s += " jas:locked=\"true\"" }
    return s
}

/// The Opacity panel's two page-level blending flags, as workspace-private
/// attributes on a `<g>`. Written ONLY when true, so an ordinary group or
/// layer serializes byte-identically to before and no shipped golden moved.
///
/// WHY A `jas:` EXTENSION AND NOT A STANDARD ATTRIBUTE. There is no standard
/// one. CSS `isolation: isolate` is the nearest thing to isolated blending,
/// but it is a RENDERING property a jas file would then be promising to
/// honour, and neither port's renderer implements either flag yet
/// (transcripts/OPACITY.md marks both `pending_renderer`); knockout groups are
/// a PDF transparency-group concept with no SVG analogue at all. So this takes
/// the shape `jas:locked` landed in one day earlier — a workspace-private
/// boolean in the `urn:jas:1` namespace that `documentToSvg`'s ` jas:` prefix
/// guard already declares. Mirrors Rust's `container_blend_attrs`.
private func containerBlendAttrs(_ elem: Element) -> String {
    let flags = containerBlendFlags(elem)
    var s = ""
    if flags.isolatedBlending { s += " jas:isolated-blending=\"true\"" }
    if flags.knockoutGroup { s += " jas:knockout-group=\"true\"" }
    return s
}

/// A layer's own colour (STATUS-jas row 53(b)) as `jas:layer-color`, only
/// when it has one. Other SVG editors ignore the attribute, so the colour
/// survives a jas round trip and not a foreign save. Mirrors Rust's
/// `layer_color_attr`.
private func layerColorAttr(_ color: String?) -> String {
    guard let c = color else { return "" }
    return " jas:layer-color=\"\(escapeXml(c))\""
}

private func pathData(_ commands: [PathCommand]) -> String {
    commands.map { cmd in
        switch cmd {
        case .moveTo(let x, let y):
            return "M\(fmt(px(x))),\(fmt(px(y)))"
        case .lineTo(let x, let y):
            return "L\(fmt(px(x))),\(fmt(px(y)))"
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            return "C\(fmt(px(x1))),\(fmt(px(y1))) \(fmt(px(x2))),\(fmt(px(y2))) \(fmt(px(x))),\(fmt(px(y)))"
        case .smoothCurveTo(let x2, let y2, let x, let y):
            return "S\(fmt(px(x2))),\(fmt(px(y2))) \(fmt(px(x))),\(fmt(px(y)))"
        case .quadTo(let x1, let y1, let x, let y):
            return "Q\(fmt(px(x1))),\(fmt(px(y1))) \(fmt(px(x))),\(fmt(px(y)))"
        case .smoothQuadTo(let x, let y):
            return "T\(fmt(px(x))),\(fmt(px(y)))"
        case .arcTo(let rx, let ry, let rot, let large, let sweep, let x, let y):
            return "A\(fmt(px(rx))),\(fmt(px(ry))) \(fmt(rot)) \(large ? 1 : 0),\(sweep ? 1 : 0) \(fmt(px(x))),\(fmt(px(y)))"
        case .closePath:
            return "Z"
        }
    }.joined(separator: " ")
}

/// Build the attribute-string fragment for the 11 Character-panel
/// attributes, emitting each attribute only when non-empty (per
/// CHARACTER.md's identity-omission rule).
private func textExtraAttrs(textTransform: String, fontVariant: String,
                            baselineShift: String, lineHeight: String,
                            letterSpacing: String, xmlLang: String,
                            aaMode: String, rotate: String,
                            horizontalScale: String, verticalScale: String,
                            kerning: String, textAnchor: String = "") -> String {
    var s = ""
    let _ = textTransform
    if !fontVariant.isEmpty { s += " font-variant=\"\(escapeXml(fontVariant))\"" }
    if !baselineShift.isEmpty { s += " baseline-shift=\"\(escapeXml(baselineShift))\"" }
    if !lineHeight.isEmpty { s += " line-height=\"\(escapeXml(lineHeight))\"" }
    if !letterSpacing.isEmpty { s += " letter-spacing=\"\(escapeXml(letterSpacing))\"" }
    if !xmlLang.isEmpty { s += " xml:lang=\"\(escapeXml(xmlLang))\"" }
    if !aaMode.isEmpty { s += " jas:aa-mode=\"\(escapeXml(aaMode))\"" }
    if !rotate.isEmpty { s += " rotate=\"\(escapeXml(rotate))\"" }
    if !horizontalScale.isEmpty { s += " horizontal-scale=\"\(escapeXml(horizontalScale))\"" }
    if !verticalScale.isEmpty { s += " vertical-scale=\"\(escapeXml(verticalScale))\"" }
    // Point-text `text-anchor` sits just before the kerning mode, as in
    // Rust's writer; both are emitted only when set, so a file without
    // either is byte-identical to what this writer produced before.
    if !textAnchor.isEmpty { s += " text-anchor=\"\(escapeXml(textAnchor))\"" }
    if !kerning.isEmpty { s += " jas:kerning-mode=\"\(escapeXml(kerning))\"" }
    return s
}

/// The clipboard's `image/svg+xml` form of a tspan list (TSPAN.md "Cut /
/// copy"): the same tspans serialized per the SVG serialization rules, each
/// exactly as `tspanSvg` writes it into a document, in a `<text>` root that
/// declares the `jas:` prefix those attributes use. Parent attributes are left
/// to the receiver. Mirrors Rust `tspans_to_svg_fragment` (svg.rs).
public func tspansToSvgFragment(_ tspans: [Tspan]) -> String {
    #"<text xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" xml:space="preserve">"#
        + tspans.map(tspanSvg).joined() + "</text>"
}

/// Read an `image/svg+xml` clipboard fragment as the document reader reads a
/// file: the first `<text>` at or under the root, its `<tspan>` children
/// through `parseTspan` (so a bare length is in user units, px), with fresh
/// ids from 0. `nil` when it does not parse, or has no `<text>` with a
/// `<tspan>`. Mirrors Rust `tspans_from_svg_fragment` (svg.rs).
public func tspansFromSvgFragment(_ svg: String) -> [Tspan]? {
    func findText(_ e: XMLElement) -> XMLElement? {
        if e.localName == "text" { return e }
        for case let c as XMLElement in e.children ?? [] {
            if let t = findText(c) { return t }
        }
        return nil
    }
    guard let root = svgRootElement(svg), let text = findText(root) else { return nil }
    for case let child as XMLElement in text.children ?? [] where child.localName == "tspan" {
        if let style = child.attribute(forName: "style")?.stringValue,
           let tt = flattenParseStyleMap(style)["text-transform"], !tt.isEmpty {
            child.say("text-transform", tt)
        }
    }
    let tspans = collectTspanChildren(text)
    return tspans.isEmpty ? nil : tspans
}

/// Emit a single Tspan as an SVG `<tspan ...>content</tspan>` element.
/// Only overridden attributes are emitted (inherited values are
/// absent). Matches the Rust `tspan_svg` — the 5 attributes that
/// round-trip via SVG natively: font-family, font-size, font-weight,
/// font-style, text-decoration.
private func tspanStrokeAttrs(_ stroke: TspanStroke?, _ parentStroke: Stroke?) -> String {
    guard let stroke else { return "" }
    let s: Stroke
    switch stroke {
    case .noStroke: return " stroke=\"none\""
    case .paint(let p): s = p
    }
    var out = " stroke=\"\(colorStr(s.color))\""
    func opStr(_ op: Double) -> String {
        if op < 1.0 {
            let v = fmt(op)
            if v != "1" { return v }
        }
        return "1"
    }
    func dashStr(_ st: Stroke) -> String {
        st.dashPattern.isEmpty ? "none" : st.dashPattern.map { fmt(px($0)) }.joined(separator: ",")
    }
    func doffStr(_ v: Double) -> String {
        if v != 0.0 && v.isFinite {
            let d = fmt(px(v))
            if d != "0" && d != "-0" { return d }
        }
        return "0"
    }
    let sw = fmt(px(s.width))
    let inhSw = parentStroke.map { fmt(px($0.width)) } ?? "1"
    if sw != inhSw { out += " stroke-width=\"\(sw)\"" }
    let inhLc = parentStroke?.linecap ?? .butt
    if s.linecap != inhLc {
        let lcS: String = switch s.linecap { case .butt: "butt"; case .round: "round"; case .square: "square" }
        out += " stroke-linecap=\"\(lcS)\""
    }
    let inhLj = parentStroke?.linejoin ?? .miter
    if s.linejoin != inhLj {
        let ljS: String = switch s.linejoin { case .miter: "miter"; case .round: "round"; case .bevel: "bevel" }
        out += " stroke-linejoin=\"\(ljS)\""
    }
    let so = opStr(s.opacity)
    let inhSo = parentStroke.map { opStr($0.opacity) } ?? "1"
    if so != inhSo { out += " stroke-opacity=\"\(so)\"" }
    let sd = dashStr(s)
    let inhSd = parentStroke.map(dashStr) ?? "none"
    if sd != inhSd { out += " stroke-dasharray=\"\(sd)\"" }
    let sdo = doffStr(s.dashOffset)
    let inhSdo = parentStroke.map { doffStr($0.dashOffset) } ?? "0"
    if sdo != inhSdo { out += " stroke-dashoffset=\"\(sdo)\"" }
    let sm = fmt(s.miterLimit)
    let inhSm = parentStroke.map { fmt($0.miterLimit) } ?? "4"
    if parentStroke == nil || sm != inhSm { out += " stroke-miterlimit=\"\(sm)\"" }
    let inhDaa = parentStroke?.dashAlignAnchors ?? false
    if s.dashAlignAnchors != inhDaa {
        out += s.dashAlignAnchors ? " data-jas-dash-align-anchors=\"true\"" : " data-jas-dash-align-anchors=\"false\""
    }
    let inhAl = parentStroke?.align ?? .center
    if s.align != inhAl {
        let alS: String = switch s.align { case .center: "center"; case .inside: "inside"; case .outside: "outside" }
        out += " jas:stroke-align=\"\(alS)\""
    }
    return out
}

func tspanSvg(_ t: Tspan) -> String { tspanSvg(t, around: escapeXml(t.content), parentStroke: nil) }

/// Whether the line of a whole text is said round its ranges and not by the text
/// (TSPAN.md): SVG draws a text's line under every letter, also under a range that
/// says another or none. Mirrors Rust `says_line_in_ranges`.
private func saysLineInRanges(_ line: String, _ tspans: [Tspan]) -> Bool {
    line != "none" && !line.isEmpty && tspans.contains { $0.textDecoration != nil }
}

/// The ranges as `write` writes each. Where the text's `line` is said in them, each
/// row of them that says none of its own is in one tspan with that line, which so
/// keeps the text's colour. `takeLineUp` gives it back to the text. Mirrors Rust
/// `join_ranges`.
private func joinRanges(_ line: String, _ tspans: [Tspan], _ write: (Tspan) -> String) -> String {
    let said = saysLineInRanges(line, tspans)
    var out = "", inside = false
    for t in tspans {
        if said, (t.textDecoration == nil) != inside {
            inside.toggle()
            out += inside ? "<tspan text-decoration=\"\(escapeXml(line))\">" : "</tspan>"
        }
        out += write(t)
    }
    return inside ? out + "</tspan>" : out
}

/// Whether a reader that keeps no spaces would draw `s` otherwise: it folds a
/// run of them to one, drops those at either end, and has no tab and no line end.
/// By bytes: to Swift a space with an accent on it, or `\r\n`, is one letter of its own.
private func folds(_ s: String) -> Bool {
    let b = s.utf8
    return b.first == 0x20 || b.last == 0x20 || b.contains { $0 == 0x09 || $0 == 0x0A || $0 == 0x0D }
        || zip(b, b.dropFirst()).contains { $0 == 0x20 && $1 == 0x20 }
}

/// `tspanSvg` around its content already written as XML.
private func tspanSvg(_ t: Tspan, around body: String, parentTranslucent: Bool = false, parentStroke: Stroke? = nil) -> String {
    var attrs = ""
    if let fill = t.fill {
        switch fill {
        case .noFill:
            attrs += " fill=\"none\""
        case .paint(let f):
            attrs += " fill=\"\(colorStr(f.color))\""
            if f.opacity < 1.0, case let fo = fmt(f.opacity), fo != "1" {
                attrs += " fill-opacity=\"\(fo)\""
            } else if parentTranslucent {
                attrs += " fill-opacity=\"1\""
            }
        }
    }
    if t.stroke != nil {
        attrs += tspanStrokeAttrs(t.stroke, parentStroke)
    }
    if let v = t.fontFamily {
        attrs += " font-family=\"\(escapeXml(familyToCss(v)))\""
    }
    if let v = t.fontSize {
        attrs += " font-size=\"\(fmt(px(v)))\""
    }
    if let v = t.fontWeight {
        attrs += " font-weight=\"\(escapeXml(v))\""
    }
    if let v = t.fontStyle {
        attrs += " font-style=\"\(escapeXml(v))\""
    }
    if let members = t.textDecoration {
        let joined = members.isEmpty ? "none" : members.joined(separator: " ")
        attrs += " text-decoration=\"\(escapeXml(joined))\""
    }
    // Per-tspan rotation. Our model stores a single Double per tspan,
    // so per-glyph varying rotations require each glyph to live in
    // its own tspan (enforced by the Touch Type tool). SVG's
    // multi-value `rotate="a1 a2 …"` form is handled on the parse
    // side by splitting the tspan into one per glyph — see parseTspan.
    if let v = t.rotate {
        attrs += " rotate=\"\(fmt(v))\""
    }
    // The per-range character attributes, in Rust's `tspan_svg` order. Each
    // length carries the model's unit, which SVG reads as written and which
    // reopens exactly: a baseline shift in pt (+ is up), tracking and a dx in
    // em; leading is a multiplier, as CSS's unitless `line-height` is.
    if let v = t.baselineShift {
        attrs += " baseline-shift=\"\(fmt(v))pt\""
    }
    if let v = t.dx {
        attrs += " dx=\"\(fmt(v))em\""
    }
    if let v = t.letterSpacing {
        attrs += " letter-spacing=\"\(fmt(v))em\""
    }
    if let v = t.lineHeight {
        attrs += " line-height=\"\(fmt(v))\""
    }
    if let tt = t.textTransform {
        let v = tt.isEmpty ? "none" : tt
        attrs += " style=\"text-transform: \(escapeXml(v));\""
    }
    for (name, v) in [
        ("font-variant", t.fontVariant),
        ("text-rendering", t.textRendering),
        ("xml:lang", t.xmlLang),
        ("jas:style-name", t.styleName),
        ("jas:aa-mode", t.jasAaMode),
        ("jas:kerning-mode", t.jasKerningMode),
    ] {
        if let v { attrs += " \(name)=\"\(escapeXml(v))\"" }
    }
    if let v = t.jasFractionalWidths {
        attrs += " jas:fractional-widths=\"\(v)\""
    }
    if let v = t.jasNoBreak {
        attrs += " jas:no-break=\"\(v)\""
    }
    attrs += transformAttr(t.transform)
    if let v = t.jasRole {
        attrs += " jas:role=\"\(escapeXml(v))\""
    }
    if let v = t.jasLeftIndent {
        attrs += " jas:left-indent=\"\(fmt(v))\""
    }
    if let v = t.jasRightIndent {
        attrs += " jas:right-indent=\"\(fmt(v))\""
    }
    if let v = t.jasHyphenate {
        attrs += " jas:hyphenate=\"\(v)\""
    }
    if let v = t.jasHangingPunctuation {
        attrs += " jas:hanging-punctuation=\"\(v)\""
    }
    if let v = t.jasListStyle {
        attrs += " jas:list-style=\"\(escapeXml(v))\""
    }
    if let v = t.textAlign {
        attrs += " text-align=\"\(escapeXml(v))\""
    }
    if let v = t.textAlignLast {
        attrs += " text-align-last=\"\(escapeXml(v))\""
    }
    if let v = t.textIndent {
        attrs += " text-indent=\"\(fmt(v))\""
    }
    if let v = t.jasSpaceBefore {
        attrs += " jas:space-before=\"\(fmt(v))\""
    }
    if let v = t.jasSpaceAfter {
        attrs += " jas:space-after=\"\(fmt(v))\""
    }
    if let v = t.jasWordSpacingMin {
        attrs += " jas:word-spacing-min=\"\(fmt(v))\""
    }
    if let v = t.jasWordSpacingDesired {
        attrs += " jas:word-spacing-desired=\"\(fmt(v))\""
    }
    if let v = t.jasWordSpacingMax {
        attrs += " jas:word-spacing-max=\"\(fmt(v))\""
    }
    if let v = t.jasLetterSpacingMin {
        attrs += " jas:letter-spacing-min=\"\(fmt(v))\""
    }
    if let v = t.jasLetterSpacingDesired {
        attrs += " jas:letter-spacing-desired=\"\(fmt(v))\""
    }
    if let v = t.jasLetterSpacingMax {
        attrs += " jas:letter-spacing-max=\"\(fmt(v))\""
    }
    if let v = t.jasGlyphScalingMin {
        attrs += " jas:glyph-scaling-min=\"\(fmt(v))\""
    }
    if let v = t.jasGlyphScalingDesired {
        attrs += " jas:glyph-scaling-desired=\"\(fmt(v))\""
    }
    if let v = t.jasGlyphScalingMax {
        attrs += " jas:glyph-scaling-max=\"\(fmt(v))\""
    }
    if let v = t.jasAutoLeading {
        attrs += " jas:auto-leading=\"\(fmt(v))\""
    }
    if let v = t.jasSingleWordJustify {
        attrs += " jas:single-word-justify=\"\(escapeXml(v))\""
    }
    if let v = t.jasHyphenateMinWord {
        attrs += " jas:hyphenate-min-word=\"\(fmt(v))\""
    }
    if let v = t.jasHyphenateMinBefore {
        attrs += " jas:hyphenate-min-before=\"\(fmt(v))\""
    }
    if let v = t.jasHyphenateMinAfter {
        attrs += " jas:hyphenate-min-after=\"\(fmt(v))\""
    }
    if let v = t.jasHyphenateLimit {
        attrs += " jas:hyphenate-limit=\"\(fmt(v))\""
    }
    if let v = t.jasHyphenateZone {
        attrs += " jas:hyphenate-zone=\"\(fmt(v))\""
    }
    if let v = t.jasHyphenateBias {
        attrs += " jas:hyphenate-bias=\"\(fmt(v))\""
    }
    if let v = t.jasHyphenateCapitalized {
        attrs += " jas:hyphenate-capitalized=\"\(v)\""
    }
    return "<tspan\(attrs)>\(body)</tspan>"
}

/// A standard `<linearGradient>` / `<radialGradient>` read from the file
/// (I1b-2): its geometry attributes as written, and its stops resolved.
/// Mirrors Rust's `StdGradientDef`.
struct StdGradientDef {
    let radial: Bool
    let userSpace: Bool
    let attrs: [String: String]
    let stops: [GradientStop]
    let rawColors: [Color]
}

/// The standard gradients of the import in progress, by `id`; bound only for the
/// duration of `svgToDocument`, exactly as `SvgImportUnit` is.
private enum SvgStdGradients {
    @TaskLocal static var defs: [String: StdGradientDef] = [:]
    /// The ids of the file's patterns, which are not read (row 900).
    @TaskLocal static var patterns: Set<String> = []

    /// The standard gradient that a paint `url(#id) …` names, if the file has it.
    static func named(by paint: String) -> StdGradientDef? {
        paintUrlId(paint).flatMap { defs[$0] }
    }
}

private func collectPatternIds(_ root: XMLElement) -> Set<String> {
    var out: Set<String> = [], stack = [root]
    while let node = stack.popLast() {
        if node.localName == "pattern", let id = node.said("id") { out.insert(id) }
        for case let c as XMLElement in node.children ?? [] { stack.append(c) }
    }
    return out
}

private func nodeCurrentColor(_ node: XMLElement, _ inherited: C4CssColor?) -> C4CssColor? {
    guard let raw = node.attribute(forName: "color")?.stringValue else { return inherited }
    let t = trimSvgWs(raw)
    let low = cssAsciiLower(t)
    if low == "initial" { return nil }
    if low == "inherit" || low == "unset" || low == "revert" || low == "currentcolor" { return inherited }
    if low == "transparent" { return C4CssColor(space: "srgb", c0: 0.0, c1: 0.0, c2: 0.0, alpha: 0.0) }
    return parseCssColor4Raw(t, currentColor: inherited ?? c4BlackCss) ?? inherited
}

private enum StopColorVal {
    case fixed(Color, Double)
    case expr(String)
}

private func nodeStopOpacity(_ node: XMLElement, _ parentSo: Double) -> Double {
    guard let raw = node.attribute(forName: "stop-opacity")?.stringValue else { return 1.0 }
    let t = trimSvgWs(raw)
    if t.utf8.allSatisfy({ $0 < 128 }) {
        let low = cssAsciiLower(t)
        if low == "inherit" { return parentSo }
        if low == "initial" || low == "unset" || low == "revert" { return 1.0 }
    }
    if let v = parseCssAlpha(t) { return min(max(v, 0.0), 1.0) }
    return 1.0
}

/// The computed `stop-color`; `.expr` holds an expression using `currentColor`, which goes down
/// to what inherits it unresolved so the stop's own `color` answers it.
private func nodeStopColor(_ node: XMLElement, _ parentSc: StopColorVal) -> StopColorVal {
    guard let raw = node.attribute(forName: "stop-color")?.stringValue else { return .fixed(.black, 1) }
    let t = trimSvgWs(raw)
    if t.utf8.allSatisfy({ $0 < 128 }) {
        let low = cssAsciiLower(t)
        if low == "inherit" { return parentSc }
        if low == "initial" || low == "unset" || low == "revert" { return .fixed(.black, 1) }
        if low == "transparent" { return .fixed(.black, 0) }
    }
    if colorUsesCurrentColor(t) && isValidSvgColorValue(t) {
        return .expr(t)
    }
    if let c = parseColorOpt(t) {
        let (r, g, b, a) = c.toRgba()
        return .fixed(Color(r: r, g: g, b: b), min(max(a, 0), 1))
    }
    return .fixed(.black, 1)
}

func collectStdGradients(
    _ root: XMLElement,
    inheritedColor: C4CssColor? = nil,
    into out: inout [String: StdGradientDef]
) {
    let blackStop: (Color, Double) = (.black, 1)
    var stack: [(XMLElement, C4CssColor?, Double, StopColorVal)] = [(root, inheritedColor, 1.0, .fixed(.black, 1))]
    while let (node, parentColor, parentSo, parentSc) = stack.popLast() {
        let hereColor = nodeCurrentColor(node, parentColor)
        let hereSo = nodeStopOpacity(node, parentSo)
        let hereSc = nodeStopColor(node, parentSc)
        let tag = node.localName ?? ""
        if tag == "linearGradient" || tag == "radialGradient",
           let id = node.said("id") {
            var stops: [GradientStop] = []
            var rawColors: [Color] = []
            var prevOff = 0.0
            for case let c as XMLElement in node.children ?? [] where c.localName == "stop" {
                let raw = c.attribute(forName: "offset")?.stringValue ?? "0"
                let off = max(min(max(parseSvgNumberOrPct(raw) ?? 0, 0), 1), prevOff)
                prevOff = off
                let stopCur = nodeCurrentColor(c, hereColor)
                let (color, colorAlpha): (Color, Double)
                switch nodeStopColor(c, hereSc) {
                case .fixed(let col, let a):
                    (color, colorAlpha) = (col, a)
                case .expr(let expr):
                    if let parsed = parseCssColor4WithCurrent(expr, allowTransparent: true, currentColor: stopCur ?? c4BlackCss) {
                        let (r, g, b, a) = parsed.toRgba()
                        (color, colorAlpha) = (Color(r: r, g: g, b: b), min(max(a, 0), 1))
                    } else {
                        (color, colorAlpha) = blackStop
                    }
                }
                let so = nodeStopOpacity(c, hereSo)
                let opacity = so * colorAlpha
                rawColors.append(color)
                stops.append(GradientStop(color: "#" + color.toHex(), opacity: opacity * 100,
                                          location: off * 100, midpointToNext: 50))
            }
            var attrs: [String: String] = [:]
            for a in node.attributes ?? [] { if let n = a.name, let v = a.stringValue { attrs[n] = v } }
            out[id] = StdGradientDef(radial: tag == "radialGradient",
                                     userSpace: attrs["gradientUnits"] == "userSpaceOnUse",
                                     attrs: attrs, stops: stops, rawColors: rawColors)
        }
        if let kids = node.children {
            for child in kids.reversed() {
                if let c = child as? XMLElement {
                    stack.append((c, hereColor, hereSo, hereSc))
                }
            }
        }
    }
}

/// The gradient attributes an `href` passes down (SVG 1.1 §13.2.2–3).
/// Mirrors Rust's `STD_GRADIENT_INHERITED`.
let stdGradientInherited = [
    "x1", "y1", "x2", "y2", "cx", "cy", "r", "fx", "fy",
    "gradientUnits", "gradientTransform", "spreadMethod",
]

/// I1b-3: resolve `href` / `xlink:href` between standard gradients (Inkscape's
/// stops-only gradient plus a referencing one). Stops come from the nearest
/// referenced gradient when a gradient has none; each inheritable attribute
/// it does not set comes from the nearest one that does; a cycle or a missing
/// target ends the walk. Mirrors Rust's `resolve_std_gradient_hrefs`.
func resolveStdGradientHrefs(_ found: inout [String: StdGradientDef]) {
    func hrefOf(_ d: StdGradientDef) -> String? {
        (d.attrs["href"] ?? d.attrs[svgXlinkHrefAttr]).flatMap(linkFragmentId)
    }
    var resolved: [String: StdGradientDef] = [:]
    for (id, own) in found {
        var attrs = own.attrs
        var stops = own.stops
        var rawColors = own.rawColors
        var seen: Set<String> = [id]
        var next = hrefOf(own)
        while let target = next, seen.insert(target).inserted, let anc = found[target] {
            for k in stdGradientInherited where attrs[k] == nil {
                if let v = anc.attrs[k] { attrs[k] = v }
            }
            if stops.isEmpty {
                stops = anc.stops
                rawColors = anc.rawColors
            }
            next = hrefOf(anc)
        }
        resolved[id] = StdGradientDef(radial: own.radial,
                                      userSpace: attrs["gradientUnits"] == "userSpaceOnUse",
                                      attrs: attrs, stops: stops, rawColors: rawColors)
    }
    found = resolved
}

/// Parse a leading CSS `url(...)` token (case-insensitive, quoted or unquoted).
/// Returns `(urlHead, url, fallbackRest)`, the address with its escapes read and the
/// spaces round it gone, or `nil`. The end of the value closes what is still open, as in
/// CSS. It goes by scalars: a letter and its accent are two.
func splitPaintUrl(_ v: String) -> (head: String, rawUrl: String, rest: String)? {
    let t = Array(trimSvgWs(v).unicodeScalars)
    let n = t.count
    guard n >= 5, t[0] == "u" || t[0] == "U", t[1] == "r" || t[1] == "R",
          t[2] == "l" || t[2] == "L", t[3] == "(" else { return nil }
    func text(_ part: ArraySlice<Unicode.Scalar>) -> String {
        var u = String.UnicodeScalarView()
        u.append(contentsOf: part)
        return String(u)
    }
    var i = 4
    while i < n && isSvgWsScalar(t[i]) { i += 1 }
    var out: [Unicode.Scalar] = []
    if i < n && (t[i] == "'" || t[i] == "\"") {
        let q = t[i]
        i += 1
        while i < n {
            let c = t[i]
            if c == q {
                i += 1
                break
            }
            if c == "\\" {
                if i + 1 >= n {
                    i = n
                } else if let (ch, next) = cssDecodeEscape(t, i) {
                    out.append(ch)
                    i = next
                } else {
                    // A line end behind a backslash is not in the string.
                    i = skipCssEscapeScalars(t, i)
                }
            } else if c == "\n" || c == "\r" || c == "\u{0C}" {
                return nil
            } else {
                out.append(c)
                i += 1
            }
        }
    } else {
        while i < n && t[i] != ")" && !isSvgWsScalar(t[i]) {
            if t[i] == "'" || t[i] == "\"" || t[i] == "(" { return nil }
            if t[i] == "\\" {
                guard let (ch, next) = cssDecodeEscape(t, i) else { return nil }
                out.append(ch)
                i = next
            } else {
                out.append(t[i])
                i += 1
            }
        }
    }
    while i < n && isSvgWsScalar(t[i]) { i += 1 }
    if i < n && t[i] != ")" { return nil }
    let end = min(i + 1, n)
    return (text(t[..<end]), trimSvgWs(text(out[...])), trimSvgWs(text(t[end...])))
}

/// Decode a same-document SVG/CSS link URL (`#id`) to its target element id.
///
/// Mirrors WHATWG URL fragment parsing + Blink's `DecodeURLEscapeSequences`
/// (Row 768): ASCII tabs and newlines (`\t`, `\n`, `\r`) are stripped from the
/// URL, leading/trailing SVG whitespace is trimmed, one leading `#` is removed,
/// valid `%XX` hex escapes are percent-decoded on UTF-8 bytes (broken `%`
/// sequences stay literal), and the byte buffer is decoded as strict UTF-8 with
/// ISO-8859-1 fallback. Returns `nil` when there is no leading `#` or the
/// fragment is empty. Operates purely on UTF-8 bytes (never Swift graphemes).
internal func linkFragmentId(_ raw: String) -> String? {
    var cleaned: [UInt8] = []
    cleaned.reserveCapacity(raw.utf8.count)
    for b in raw.utf8 where b != 0x09 && b != 0x0A && b != 0x0D {
        cleaned.append(b)
    }
    var lo = 0
    var hi = cleaned.count
    while lo < hi && (cleaned[lo] == 0x20 || cleaned[lo] == 0x0C) { lo += 1 }
    while hi > lo && (cleaned[hi - 1] == 0x20 || cleaned[hi - 1] == 0x0C) { hi -= 1 }
    guard hi - lo >= 2, cleaned[lo] == 0x23 else { return nil } // '#'
    func hexVal(_ b: UInt8) -> UInt8? {
        if b >= 48 && b <= 57 { return b - 48 }
        if b >= 65 && b <= 70 { return b - 55 }
        if b >= 97 && b <= 102 { return b - 87 }
        return nil
    }
    var out: [UInt8] = []
    out.reserveCapacity(hi - lo - 1)
    var i = lo + 1
    while i < hi {
        if cleaned[i] == 0x25, i + 2 < hi,
           let h1 = hexVal(cleaned[i + 1]), let h2 = hexVal(cleaned[i + 2]) {
            out.append((h1 << 4) | h2)
            i += 3
            continue
        }
        out.append(cleaned[i])
        i += 1
    }
    // Not `String(bytes:encoding:)`, which drops a byte order mark at the start.
    let decoded = String(decoding: out, as: UTF8.self)
    if decoded.utf8.elementsEqual(out) { return decoded }
    var scalars = String.UnicodeScalarView()
    scalars.reserveCapacity(out.count)
    for b in out {
        scalars.append(Unicode.Scalar(b))
    }
    return String(scalars)
}

/// The `id` in a paint value of the form `url(#id)` or `url(#id) <fallback>`.
private func paintUrlId(_ v: String) -> String? {
    guard let sp = splitPaintUrl(v) else { return nil }
    return linkFragmentId(sp.rawUrl)
}

/// What follows `url(#id)` in a paint value: SVG's fallback paint.
private func paintFallback(_ v: String) -> String {
    splitPaintUrl(v)?.rest ?? ""
}

/// The box each element kind resolves its gradients on, as the painter does
/// (`CanvasSubwindow`'s per-kind `bbox`): Rect and Ellipse raw, polys their
/// points, Line and Path `bounds`. Mirrors Rust's `gradient_bbox`.
func gradientBBox(_ elem: Element) -> GradientBBox {
    func pts(_ p: [(Double, Double)]) -> GradientBBox {
        guard let f = p.first else { return (0, 0, 0, 0) }
        var (x0, y0, x1, y1) = (f.0, f.1, f.0, f.1)
        for (x, y) in p { x0 = min(x0, x); y0 = min(y0, y); x1 = max(x1, x); y1 = max(y1, y) }
        return (x0, y0, x1 - x0, y1 - y0)
    }
    switch elem {
    case .rect(let v): return (v.x, v.y, v.width, v.height)
    case .ellipse(let v): return (v.cx - v.rx, v.cy - v.ry, v.rx * 2, v.ry * 2)
    case .polyline(let v): return pts(v.points)
    case .polygon(let v): return pts(v.points)
    default:
        let b = elem.bounds
        return (b.x, b.y, b.width, b.height)
    }
}

private typealias ObbAabb = (Double, Double, Double, Double)

private func rectToAabb(_ r: GradientBBox?) -> ObbAabb? {
    guard let (x, y, w, h) = r else { return nil }
    return (x, y, x + w, y + h)
}

private func aabbToRect(_ b: ObbAabb?) -> GradientBBox {
    guard let (x0, y0, x1, y1) = b else { return (0, 0, 0, 0) }
    return (x0, y0, x1 - x0, y1 - y0)
}

private func transformObbAabb(_ b: ObbAabb, _ tf: Transform?) -> ObbAabb {
    guard let t = tf else { return b }
    let (x0, y0, x1, y1) = b
    let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
    var cx0 = Double.infinity, cy0 = Double.infinity
    var cx1 = -Double.infinity, cy1 = -Double.infinity
    for (x, y) in corners {
        let wx = t.a * x + t.c * y + t.e
        let wy = t.b * x + t.d * y + t.f
        cx0 = min(cx0, wx); cy0 = min(cy0, wy)
        cx1 = max(cx1, wx); cy1 = max(cy1, wy)
    }
    return (cx0, cy0, cx1, cy1)
}

private func unionAabb(_ a: ObbAabb?, _ b: ObbAabb?) -> ObbAabb? {
    switch (a, b) {
    case (nil, let b): return b
    case (let a, nil): return a
    case (let a?, let b?): return (min(a.0, b.0), min(a.1, b.1), max(a.2, b.2), max(a.3, b.3))
    }
}

private func hasCssHidden(_ node: XMLElement) -> Bool {
    node.attribute(forName: cssHiddenMark)?.stringValue.map { cssSame($0, "1") } ?? false
}

private func leafObjectBBox(_ elem: Element) -> GradientBBox? {
    func pts(_ p: [(Double, Double)]) -> GradientBBox? {
        guard let f = p.first else { return nil }
        var (x0, y0, x1, y1) = (f.0, f.1, f.0, f.1)
        for (x, y) in p { x0 = min(x0, x); y0 = min(y0, y); x1 = max(x1, x); y1 = max(y1, y) }
        return (x0, y0, x1 - x0, y1 - y0)
    }
    switch elem {
    case .rect(let v): return (v.width > 0 && v.height > 0) ? (v.x, v.y, v.width, v.height) : nil
    case .ellipse(let v): return (v.rx > 0 && v.ry > 0) ? (v.cx - v.rx, v.cy - v.ry, v.rx * 2, v.ry * 2) : nil
    case .line(let v): return (min(v.x1, v.x2), min(v.y1, v.y2), abs(v.x2 - v.x1), abs(v.y2 - v.y1))
    case .polyline(let v): return pts(v.points)
    case .polygon(let v): return pts(v.points)
    case .path(let v):
        guard !v.d.isEmpty else { return nil }
        let b = pathBounds(v.d)
        return (b.x, b.y, b.width, b.height)
    case .textPath(let v):
        guard !v.d.isEmpty else { return nil }
        let b = pathBounds(v.d)
        return (b.x, b.y, b.width, b.height)
    case .text(let v):
        if !v.isAreaText && v.tspans.allSatisfy({ $0.content.isEmpty }) { return nil }
        let b = v.bounds
        return (b.x, b.y, b.width, b.height)
    case .live(.compoundShape(let cs)):
        let ps = cs.evaluate(precision: DEFAULT_PRECISION)
        guard ps.contains(where: { !$0.isEmpty }) else { return nil }
        let b = boundsOfPolygonSet(ps)
        return (b.x, b.y, b.width, b.height)
    case .group, .layer, .live:
        return nil
    }
}

private func hasUnresolvedLive(_ elem: Element) -> Bool {
    var stack: [Element] = [elem]
    while let cur = stack.popLast() {
        switch cur {
        case .live(.reference), .live(.generated), .live(.recorded):
            return true
        case .group(let g):
            stack.append(contentsOf: g.children)
        case .layer(let l):
            stack.append(contentsOf: l.children)
        case .live(.transformed(let t)):
            stack.append(t.child)
        case .live(.compoundShape(let cs)):
            stack.append(contentsOf: cs.operands)
        default:
            break
        }
    }
    return false
}

private func compoundShapeObb(
    _ cs: CompoundShape,
    elem: Element,
    childObbs: [ObbAabb?]
) -> ObbAabb? {
    guard hasUnresolvedLive(elem) else {
        return rectToAabb(leafObjectBBox(elem))
    }
    let placed: [ObbAabb?] = zip(cs.operands, childObbs).map { c, cObb in
        cObb.map { transformObbAabb($0, c.transform) }
    }
    switch cs.operation {
    case .subtractFront:
        guard !placed.isEmpty else { return nil }
        let survivors = placed.count < 2 ? placed[...] : placed.dropLast()
        var ownObb: ObbAabb? = nil
        for b in survivors {
            ownObb = unionAabb(ownObb, b)
        }
        return ownObb
    case .intersection:
        guard !placed.isEmpty else { return nil }
        var acc: ObbAabb? = nil
        for b in placed {
            guard let b else { return nil }
            if let a = acc {
                let x0 = max(a.0, b.0)
                let y0 = max(a.1, b.1)
                let x1 = min(a.2, b.2)
                let y1 = min(a.3, b.3)
                if x0 >= x1 || y0 >= y1 {
                    return nil
                }
                acc = (x0, y0, x1, y1)
            } else {
                acc = b
            }
        }
        return acc
    case .union, .exclude:
        var ownObb: ObbAabb? = nil
        for b in placed {
            ownObb = unionAabb(ownObb, b)
        }
        return ownObb
    }
}

/// Unstroked SVG 2 geometric `objectBoundingBox` in `elem`'s own local
/// coordinate space. A container's box is the union of its children's boxes,
/// each mapped level-by-level into its parent (a box of boxes, matching
/// Chrome 159 `getBBox()`; iterative for deep groups).
private func objectBoundingBox(_ elem: Element) -> GradientBBox {
    var order: [(Element, Int?)] = [(elem, nil)]
    var i = 0
    while i < order.count {
        let cur = order[i].0
        switch cur {
        case .group(let g):
            for c in g.children { order.append((c, i)) }
        case .layer(let l):
            for c in l.children { order.append((c, i)) }
        case .live(.transformed(let t)):
            order.append((t.child, i))
        default:
            break
        }
        i += 1
    }
    var boxes: [ObbAabb?] = Array(repeating: nil, count: order.count)
    for k in stride(from: order.count - 1, through: 0, by: -1) {
        let (cur, up) = order[k]
        switch cur {
        case .group, .layer, .live(.transformed):
            break
        default:
            boxes[k] = rectToAabb(leafObjectBBox(cur))
        }
        guard let up else { break }
        guard var b = boxes[k], cur.visibility != .invisible else { continue }
        b = transformObbAabb(b, cur.transform)
        if case .live(.transformed(let t)) = order[up].0 {
            b = transformObbAabb(b, t.matrix)
        }
        boxes[up] = unionAabb(boxes[up], b)
    }
    return aabbToRect(boxes[0])
}

private enum StdGradientPaint {
    case fallback
    case empty
    case solid(Color, Double)
    case firstStop(Color, Double)
    case gradient(Gradient)
}

/// Whether `elem`'s unstroked geometric `objectBoundingBox` has zero width or
/// height (SVG 2 / Chrome 159: `objectBoundingBox` gradients cannot apply to
/// flat shapes and fall back to the paint's fallback colour, row 740).
private func hasEmptyObjectBBox(_ elem: Element) -> Bool {
    func polyEmpty(_ points: [(Double, Double)]) -> Bool {
        guard !points.isEmpty else { return true }
        var minX = Double.infinity, maxX = -Double.infinity
        var minY = Double.infinity, maxY = -Double.infinity
        for (x, y) in points {
            if x < minX { minX = x }; if x > maxX { maxX = x }
            if y < minY { minY = y }; if y > maxY { maxY = y }
        }
        return (maxX - minX) <= 0 || (maxY - minY) <= 0
    }
    switch elem {
    case .rect(let v): return v.width <= 0 || v.height <= 0
    case .ellipse(let v): return v.rx <= 0 || v.ry <= 0
    case .line(let v): return abs(v.x2 - v.x1) <= 0 || abs(v.y2 - v.y1) <= 0
    case .polyline(let v): return polyEmpty(v.points)
    case .polygon(let v): return polyEmpty(v.points)
    case .path(let v):
        let b = pathBounds(v.d)
        return b.width <= 0 || b.height <= 0
    case .group, .layer:
        return false
    case .text, .textPath, .live:
        return false
    }
}

private func stdGradientStopSolid(_ stop: GradientStop, _ rawColor: Color? = nil) -> (Color, Double)? {
    guard let c = rawColor ?? parseColor(stop.color) else { return nil }
    return (c, stop.opacity / 100.0)
}

/// Unpremultiplied per-channel trapezoidal average of a gradient ramp over
/// `[0, 1]` (Chrome 159 / Skia rule for `spreadMethod="repeat"|"reflect"` on a
/// zero-length linear vector or zero/negative-radius radial gradient, row 740).
private func stdGradientAverageSolid(_ stops: [GradientStop], _ rawColors: [Color] = []) -> (Color, Double)? {
    var pts: [(Double, Double, Double, Double, Double)] = []
    pts.reserveCapacity(stops.count)
    var prevT = 0.0
    for (idx, s) in stops.enumerated() {
        guard let c = (idx < rawColors.count ? rawColors[idx] : parseColor(s.color)) else { return nil }
        let (r, g, b, _) = c.toRgba()
        let a = s.opacity / 100.0
        let t = min(1.0, max(prevT, s.location / 100.0))
        prevT = t
        pts.append((t, r, g, b, a))
    }
    guard let first = pts.first, let last = pts.last else { return nil }
    var sr = first.0 * first.1
    var sg = first.0 * first.2
    var sb = first.0 * first.3
    var sa = first.0 * first.4
    if pts.count >= 2 {
        for i in 0..<(pts.count - 1) {
            let a = pts[i], b = pts[i + 1]
            let dt = b.0 - a.0
            sr += dt * 0.5 * (a.1 + b.1)
            sg += dt * 0.5 * (a.2 + b.2)
            sb += dt * 0.5 * (a.3 + b.3)
            sa += dt * 0.5 * (a.4 + b.4)
        }
    }
    let tail = 1.0 - last.0
    sr += tail * last.1
    sg += tail * last.2
    sb += tail * last.3
    sa += tail * last.4
    return (.rgb(r: sr, g: sg, b: sb, a: 1.0), sa)
}

/// Single reader for standard SVG gradients shared by shapes and text
/// (I1b-2, Row 606, Row 677, Row 740). Mirrors Rust `resolve_std_gradient`.
private func resolveStdGradient(_ def: StdGradientDef, _ bbox: GradientBBox?, emptyObb: Bool, obbBBox: GradientBBox? = nil) -> StdGradientPaint {
    if !def.userSpace && emptyObb { return .fallback }
    let own = def.attrs["gradientTransform"].flatMap { parseTransformString($0, scaleLengths: def.userSpace) } ?? .identity
    if abs(own.a * own.d - own.b * own.c) <= 1e-12 { return .fallback }
    if def.stops.isEmpty { return .empty }
    if def.stops.count == 1 {
        if let (c, a) = stdGradientStopSolid(def.stops[0], def.rawColors.first) { return .solid(c, a) }
        return .empty
    }
    // The exact word, as in a browser: anything else is a pad.
    let spread = def.attrs["spreadMethod"].flatMap(SpreadMethod.init(rawValue:)) ?? .pad
    // `settlePlace` made each one a number.
    func said(_ k: String) -> Double? {
        def.attrs[k].flatMap(parseSvgNumberStrict).map { def.userSpace ? toPt($0) : $0 }
    }
    func at(_ k: String) -> Double { said(k) ?? 0 }
    func degenerateSolid() -> StdGradientPaint {
        if spread == .pad {
            let rawLast = def.rawColors.count == def.stops.count ? def.rawColors.last : nil
            if let last = def.stops.last, let (c, a) = stdGradientStopSolid(last, rawLast) { return .solid(c, a) }
            return .empty
        }
        let raws = def.rawColors.count == def.stops.count ? def.rawColors : []
        if let (c, a) = stdGradientAverageSolid(def.stops, raws) { return .solid(c, a) }
        return .empty
    }
    if !def.radial {
        let (gx0, gy0, gx1, gy1) = (at("x1"), at("y1"), at("x2"), at("y2"))
        let vx = gx1 - gx0
        let vy = gy1 - gy0
        if vx * vx + vy * vy <= 0 { return degenerateSolid() }
        guard let bbox = bbox else {
            if let (c, a) = stdGradientStopSolid(def.stops[0], def.rawColors.first) { return .firstStop(c, a) }
            return .empty
        }
        let (bx, by, bw, bh) = bbox
        let (ox, oy, ow, oh) = obbBBox ?? bbox
        let a: Transform = def.userSpace
            ? own
            : Transform(a: ow, b: 0, c: 0, d: oh, e: ox, f: oy).multiply(own)
        let q0 = a.applyPoint(gx0, gy0)
        let q1 = a.applyPoint(gx1, gy1)
        let det = a.a * a.d - a.b * a.c
        let ux: Double
        let uy: Double
        if abs(det) > 1e-12 {
            let tx = -a.a * vy + a.c * vx
            let ty = -a.b * vy + a.d * vx
            let tlen = hypot(tx, ty)
            guard tlen > 1e-12 else { return .fallback }
            let sign: Double = det < 0 ? -1 : 1
            ux = sign * ty / tlen
            uy = sign * -tx / tlen
        } else {
            let dx = q1.0 - q0.0
            let dy = q1.1 - q0.1
            let d = hypot(dx, dy)
            guard d > 0 else { return .fallback }
            ux = dx / d
            uy = dy / d
        }
        let s0 = q0.0 * ux + q0.1 * uy
        let s1 = q1.0 * ux + q1.1 * uy
        let span = s1 - s0
        guard span > 0 && span.isFinite else { return .fallback }
        let angle = atan2(-uy + 0.0, ux) * (180 / Double.pi) + 0.0  // -0.0 -> 0.0, as Rust
        let side = span / 2.0.squareRoot()
        let midX = (q0.0 + q1.0) / 2
        let midY = (q0.1 + q1.1) / 2
        let parent: GradientBBox = (midX - side / 2, midY - side / 2, side, side)
        let halfLine = hypot(bw, bh) / 2
        var placed: ([GradientStop], SpreadMethod) = ([], .pad)
        if spread == .pad || halfLine <= 0 {
            placed.0 = remapLinearStops(def.stops, angleDeg: angle, parent: parent, fragment: bbox)
        } else {
            let centre = (bx + bw / 2) * ux + (by + bh / 2) * uy
            func at(_ s: Double) -> Double { 50 * ((s - centre) / halfLine + 1) }
            placed = spreadLinear(def.stops, spread, from: at(s0), to: at(s1))
        }
        let stops = placed.0.map {
            GradientStop(color: $0.color, opacity: $0.opacity, location: ($0.location * 1e9).rounded() / 1e9,
                         midpointToNext: $0.midpointToNext)
        }
        // Snapped to 1e-9 percent above: the remap's arithmetic depends on where the
        // shape sits, and one gradient on same-sized shapes otherwise came back
        // differing in the last bits (flask STATUS §530). As Rust.
        var g = Gradient(type: .linear, angle: angle, stops: stops)
        g.spreadMethod = placed.1
        return .gradient(g)
    }
    // The file's circle; `m` below lays it on the page: a gradient's own
    // transform, and the shape's box where the circle is said in parts of it.
    let c = (at("cx"), at("cy")), r = at("r")
    let f = (said("fx") ?? c.0, said("fy") ?? c.1)
    if r <= 0 { return degenerateSolid() }
    guard let (bx, by, bw, bh) = bbox else {
        if let (col, a) = stdGradientStopSolid(def.stops[0], def.rawColors.first) { return .firstStop(col, a) }
        return .empty
    }
    let (ox, oy, ow, oh) = obbBBox ?? (bx, by, bw, bh)
    let m: Transform = def.userSpace
        ? own
        : Transform(a: ow, b: 0, c: 0, d: oh, e: ox, f: oy).multiply(own)
    // One length of a radial that goes on ends at its last stop.
    var stops = def.stops
    if spread != .pad, let last = stops.last, last.location < 100 {
        stops.append(GradientStop(color: last.color, opacity: last.opacity, location: 100, midpointToNext: last.midpointToNext))
    }
    var g = Gradient(type: .radial, stops: stops)
    g.spreadMethod = spread
    let half = max(bw, bh) / 2
    // The circle's image is an oval, and the colours depend on that oval and on
    // where the focus goes (GRADIENT.md, *Where a radial stands*).
    let (first, second, turn) = ovalAxes(m, r)
    if half > 0, first > 0, first.isFinite {
        // No upper bound: a letter under a gradient as wide as the page has many
        // times its own size.
        g.radius = 100 * first / half
        g.aspectRatio = min(max(100 * second / first, 0.01), 100)
        // Snapped, so that a circle is one whatever its matrix was made of.
        if g.aspectRatio > 100 - 1e-6 { g.aspectRatio = 100 } else { g.angle = turn }
    }
    func part(_ v: Double, _ at: Double, _ len: Double) -> Double { len > 0 ? ((v - at) / len * 1e9).rounded() / 1e9 : 0.5 }
    let at = m.applyPoint(c.0, c.1)
    g.centerX = part(at.0, bx, bw)
    g.centerY = part(at.1, by, bh)
    if f != c {
        let at = m.applyPoint(f.0, f.1)
        g.focusX = part(at.0, bx, bw)
        g.focusY = part(at.1, by, bh)
    }
    return .gradient(g)
}

/// The half-axes of the oval that `m` makes of a circle of radius `r`, the longer
/// first, and how the longer one is turned: degrees, counter-clockwise, more than
/// -90 and at most 90. Mirrors Rust's `oval_axes`.
private func ovalAxes(_ m: Transform, _ r: Double) -> (first: Double, second: Double, turn: Double) {
    // m mᵀ is the oval's quadratic form; its eigenvalues are the squares.
    let p = m.a * m.a + m.c * m.c, q = m.b * m.b + m.d * m.d, s = m.a * m.b + m.c * m.d
    let first = ((p + q) / 2 + hypot((p - q) / 2, s)).squareRoot()
    let det = abs(m.a * m.d - m.b * m.c)
    let turn = -(0.5 * atan2(2 * s, p - q)) * (180 / Double.pi)
    return (first * r, first > 0 ? det / first * r : 0, (turn <= -90 ? turn + 180 : turn) + 0.0)
}

/// The standard gradient elements the export in progress has written, so
/// `documentToSvg` can put them in a `<defs>` (I1b-2b). Unbound outside an
/// export, so a bare `elementSvg` call writes no `url(#…)` it cannot define.
/// Mirrors Rust's `EXPORT_DEFS`.
private final class ExportDefs: @unchecked Sendable {
    var defs: [String] = []
    var gradSeq: Int = 0
    var maskSeq: Int = 0
}
private enum SvgExportDefs { @TaskLocal static var box: ExportDefs? = nil }

/// One element's SVG together with the standard gradients it paints with, for
/// a STANDALONE thumbnail (the Layers row): the same scope `documentToSvg`
/// opens, so the fill points at a `<linearGradient>` the caller puts in a
/// `<defs>`. Twin of Rust's `svg::element_svg_with_defs`.
func elementSvgWithDefs(_ elem: Element, indent: String) -> (body: String, defs: [String]) {
    let box = ExportDefs()
    var body = ""
    SvgExportDefs.$box.withValue(box) { body = elementSvg(elem, indent: indent) }
    return (body, box.defs)
}

/// A jas gradient as the standard SVG element that paints the same ramp on
/// `bbox` (pt), or nil for freeform or fewer than two stops. Mirrors Rust's
/// `standard_gradient_xml`, where the geometry is explained.
private func standardGradientXml(_ id: String, _ g: Gradient, _ bbox: GradientBBox) -> String? {
    // Re-read `g` through the exact 6dp `jas:*-gradient` JSON form written beside
    // this `<defs>` element so save 1's `<stop offset>` and geometry match save 2.
    let savedG: Gradient? = {
        guard let data = gradientJson(g).data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        return parseGradient(obj)
    }()
    let g = savedG ?? g
    guard g.stops.count >= 2, g.type != .freeform else { return nil }
    let (bx, by, bw, bh) = bbox
    let (cx, cy) = (bx + bw / 2, by + bh / 2)
    // Of one that goes on, the file says one length: a linear's from its first stop
    // to its last, a radial's from its focus to its last.
    var from = 0.0, to = 1.0, spread = ""
    let start = g.type == .linear ? g.stops[0].location : 0, end = g.stops[g.stops.count - 1].location
    if g.spreadMethod != .pad, end > start {
        from = start / 100
        to = end / 100
        spread = " spreadMethod=\"\(g.spreadMethod.rawValue)\""
    }
    var xml: String
    if g.type == .linear {
        let hd = (bw * bw + bh * bh).squareRoot() / 2
        let rad = g.angle * (Double.pi / 180)
        let (dx, dy) = (cos(rad) * hd, -sin(rad) * hd)
        func at(_ t: Double) -> (String, String) { (fmtFull(px(cx + (2 * t - 1) * dx)), fmtFull(px(cy + (2 * t - 1) * dy))) }
        let p = at(from), q = at(to)
        xml = "    <linearGradient id=\"\(id)\" gradientUnits=\"userSpaceOnUse\" x1=\"\(p.0)\" y1=\"\(p.1)\" x2=\"\(q.0)\" y2=\"\(q.1)\"\(spread)>\n"
    } else {
        let place = g.place(on: bbox)
        // An oval is said as a circle on the origin of its own frame.
        let (at, focus, frame) = place.circle
        // The circle at a part of the way from the focus out: its centre is on the
        // line between the two.
        let centre = (x: focus.x + (at.x - focus.x) * to, y: focus.y + (at.y - focus.y) * to)
        xml = "    <radialGradient id=\"\(id)\" gradientUnits=\"userSpaceOnUse\" cx=\"\(fmtFull(px(centre.x)))\" cy=\"\(fmtFull(px(centre.y)))\" r=\"\(fmtFull(px(place.first * to)))\""
        if g.focusX != nil || g.focusY != nil {
            xml += " fx=\"\(fmtFull(px(focus.x)))\" fy=\"\(fmtFull(px(focus.y)))\""
        }
        if let m = frame {
            let line = [m.a, m.b, m.c, m.d].map(fmtFull) + [fmtFull(px(m.e)), fmtFull(px(m.f))]
            xml += " gradientTransform=\"matrix(\(line.joined(separator: " ")))\""
        }
        xml += "\(spread)>\n"
    }
    for st in g.stops {
        let (r, gr, b, a) = (Color.fromHex(st.color) ?? .black).toRgba()
        let alpha = st.opacity == 100 ? a : st.opacity / 100
        let offset = (st.location / 100 - from) / (to - from)
        xml += "      <stop offset=\"\(fmtFull(offset))\" stop-color=\"rgb(\(Int((r * 255).rounded())),\(Int((gr * 255).rounded())),\(Int((b * 255).rounded())))\""
        if alpha < 1 { xml += " stop-opacity=\"\(fmtFull(alpha))\"" }
        xml += "/>\n"
    }
    xml += g.type == .linear ? "    </linearGradient>" : "    </radialGradient>"
    return xml
}

/// Point the opening tag's `key` paint at `url(#id)`, keeping the colour as
/// SVG's fallback (`none` becomes the bare url). Mirrors Rust's `point_paint_at`.
private func pointPaintAt(_ out: String, _ key: String, _ id: String) -> String {
    let tagEnd = out.firstIndex(of: ">") ?? out.endIndex
    guard let r = out.range(of: " \(key)=\"", range: out.startIndex..<tagEnd),
          let close = out[r.upperBound...].firstIndex(of: "\"") else { return out }
    let val = String(out[r.upperBound..<close])
    let paint = val == "none" ? "url(#\(id))" : "url(#\(id)) \(val)"
    return String(out[..<r.upperBound]) + paint + String(out[close...])
}

/// During an export, write each of the element's linear or radial gradients
/// as a standard element and point its paint at it (I1b-2b).
private func addStandardGradients(_ elem: Element, _ out: String) -> String {
    // The box is asked of a copy of the element, a group's children with it, so
    // only for an element that has a gradient.
    guard let box = SvgExportDefs.box, elem.fillGradient != nil || elem.strokeGradient != nil else { return out }
    let bbox = gradientBBox(quantizeElemForSvgBounds(elem))
    var out = out
    for (key, g) in [("fill", elem.fillGradient), ("stroke", elem.strokeGradient)] {
        guard let g = g else { continue }
        box.gradSeq += 1
        let id = "jas-g\(box.gradSeq)"
        guard let xml = standardGradientXml(id, g, bbox) else { continue }
        box.defs.append(xml)
        out = pointPaintAt(out, key, id)
    }
    return out
}

private func isIdentityTransform(_ t: Transform) -> Bool {
    abs(t.a - 1) < 1e-9 && abs(t.b) < 1e-9 && abs(t.c) < 1e-9
        && abs(t.d - 1) < 1e-9 && abs(t.e) < 1e-9 && abs(t.f) < 1e-9
}

private func invertSvgTransform(_ t: Transform) -> Transform? {
    let det = t.a * t.d - t.b * t.c
    guard abs(det) > 1e-12 else { return nil }
    return Transform(
        a: t.d / det, b: -t.b / det, c: -t.c / det, d: t.a / det,
        e: (t.c * t.f - t.d * t.e) / det, f: (t.b * t.e - t.a * t.f) / det
    )
}

func transformAABB(_ b: (Double, Double, Double, Double), _ tf: Transform?) -> (Double, Double, Double, Double) {
    let (bx, by, bw, bh) = b
    guard let t = tf else { return (bx, by, max(bw, 0), max(bh, 0)) }
    let corners = [(bx, by), (bx + bw, by), (bx, by + bh), (bx + bw, by + bh)]
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    for (x, y) in corners {
        let wx = t.a * x + t.c * y + t.e
        let wy = t.b * x + t.d * y + t.f
        minX = min(minX, wx); minY = min(minY, wy)
        maxX = max(maxX, wx); maxY = max(maxY, wy)
    }
    return (minX, minY, max(maxX - minX, 0), max(maxY - minY, 0))
}

private func unionBBox(_ acc: (Double, Double, Double, Double)?, _ b: (Double, Double, Double, Double)) -> (Double, Double, Double, Double)? {
    guard b.2 > 0 && b.3 > 0 else { return acc }
    guard let a = acc else { return b }
    let x0 = min(a.0, b.0), y0 = min(a.1, b.1)
    let x1 = max(a.0 + a.2, b.0 + b.2), y1 = max(a.1 + a.3, b.1 + b.3)
    return (x0, y0, x1 - x0, y1 - y0)
}

/// Extra stroke padding needed when `gradientBBox` returns unstroked bounds.
private func maskStrokePad(_ elem: Element) -> Double {
    switch elem {
    case .rect(let r): return (r.stroke?.width ?? 0) * 2
    case .ellipse(let e): return (e.stroke?.width ?? 0) * 2
    case .polygon(let p): return (p.stroke?.width ?? 0) * 2
    case .polyline(let p): return (p.stroke?.width ?? 0) * 2
    case .group(let g): return g.children.reduce(0.0) { max($0, maskStrokePad($1)) }
    case .layer(let l): return l.children.reduce(0.0) { max($0, maskStrokePad($1)) }
    case .line, .path, .text, .textPath, .live: return 0
    }
}

/// During an export, serialize `elem.mask` as `<mask id="jas-mN" ...>` in
/// `<defs>` and return ` mask="url(#jas-mN)"` (enabled) or
/// ` jas:mask="url(#jas-mN)"` (disabled, so other SVG viewers do not apply
/// a disabled mask). Row 607 PR A + row 564 PR B. Mirrors Rust `export_mask_attr`.
private func exportMaskAttr(_ elem: Element) -> String {
    guard let mask = elem.mask, let box = SvgExportDefs.box else { return "" }
    box.maskSeq += 1
    let seq = box.maskSeq
    let id = "jas-m\(seq)"

    let ownTf = elem.transform
    // The `<g>` of an operation that scales strokes wears W·M, and its mask goes
    // by W alone, as the canvas paints it.
    let underMatrix: Transform?
    if case .live(.transformed(let t)) = elem, t.scaleStrokes {
        underMatrix = t.matrix
    } else {
        underMatrix = nil
    }
    let elemTf: Transform?
    switch (ownTf, underMatrix) {
    case (let w?, let m?): elemTf = w.multiply(m)
    case (nil, let m?): elemTf = m
    case (let w?, nil): elemTf = w
    case (nil, nil): elemTf = nil
    }
    let undoTf: Transform?
    if mask.linked {
        undoTf = underMatrix.flatMap(invertSvgTransform).flatMap { isIdentityTransform($0) ? nil : $0 }
    } else {
        let raw: Transform?
        if let e = elemTf {
            raw = invertSvgTransform(e).map { eInv in
                mask.unlinkTransform.map { eInv.multiply($0) } ?? eInv
            }
        } else {
            raw = mask.unlinkTransform
        }
        undoTf = raw.flatMap { isIdentityTransform($0) ? nil : $0 }
    }

    let seen = drawnInside(elem)
    var (ex, ey, ew, eh) = gradientBBox(seen)
    let pad = maskStrokePad(seen)
    if pad > 0 && ew >= 0 && eh >= 0 {
        ex -= pad; ey -= pad; ew += pad * 2; eh += pad * 2
    }

    let subTf = mask.subtreeElement.transform
    let subLocalTf: Transform?
    switch (undoTf, subTf) {
    case (let u?, let s?): subLocalTf = u.multiply(s)
    case (let u?, nil): subLocalTf = u
    case (nil, let s?): subLocalTf = s
    case (nil, nil): subLocalTf = nil
    }
    let mb = mask.subtreeElement.bounds
    let subBounds = (mb.x, mb.y, mb.width, mb.height)
    let maskLocalBox = transformAABB(subBounds, subLocalTf)

    var revealBoxLocal: (Double, Double, Double, Double)? = nil
    var revealHoleXml: String? = nil
    if !mask.clip && !mask.invert {
        let maskXf = mask.linked ? ownTf : mask.unlinkTransform
        let parentTf: Transform?
        switch (maskXf, subTf) {
        case (let m?, let s?): parentTf = m.multiply(s)
        case (let m?, nil): parentTf = m
        case (nil, let s?): parentTf = s
        case (nil, nil): parentTf = nil
        }
        let (pbx, pby, pbw, pbh) = transformAABB(subBounds, parentTf)
        if pbw > 0 && pbh > 0 {
            if let e = elemTf {
                if let eInv = invertSvgTransform(e) {
                    let corners = [
                        (pbx, pby), (pbx + pbw, pby),
                        (pbx + pbw, pby + pbh), (pbx, pby + pbh),
                    ]
                    let mapped = corners.map { (x, y) in
                        (eInv.a * x + eInv.c * y + eInv.e, eInv.b * x + eInv.d * y + eInv.f)
                    }
                    let minX = mapped.map { $0.0 }.min()!
                    let minY = mapped.map { $0.1 }.min()!
                    let maxX = mapped.map { $0.0 }.max()!
                    let maxY = mapped.map { $0.1 }.max()!
                    revealBoxLocal = (minX, minY, max(maxX - minX, 0), max(maxY - minY, 0))
                    if abs(e.b) < 1e-9 && abs(e.c) < 1e-9 {
                        revealHoleXml = "      <rect x=\"\(fmt(px(minX)))\" y=\"\(fmt(px(minY)))\" width=\"\(fmt(px(max(maxX - minX, 0))))\" height=\"\(fmt(px(max(maxY - minY, 0))))\" fill=\"rgb(0,0,0)\" stroke=\"none\" data-jas-mask-helper=\"bbox\"/>"
                    } else {
                        let pts = mapped.map { "\(fmt(px($0.0))),\(fmt(px($0.1)))" }.joined(separator: " ")
                        revealHoleXml = "      <polygon points=\"\(pts)\" fill=\"rgb(0,0,0)\" stroke=\"none\" data-jas-mask-helper=\"bbox\"/>"
                    }
                }
            } else {
                revealBoxLocal = (pbx, pby, pbw, pbh)
                revealHoleXml = "      <rect x=\"\(fmt(px(pbx)))\" y=\"\(fmt(px(pby)))\" width=\"\(fmt(px(pbw)))\" height=\"\(fmt(px(pbh)))\" fill=\"rgb(0,0,0)\" stroke=\"none\" data-jas-mask-helper=\"bbox\"/>"
            }
        }
    }

    var acc = unionBBox(nil, (ex, ey, ew, eh))
    acc = unionBBox(acc, maskLocalBox)
    if let rb = revealBoxLocal { acc = unionBBox(acc, rb) }
    let (ux, uy, uw, uh) = acc ?? (0, 0, 1, 1)

    let needsFilter = mask.invert || !mask.clip
    let subIndent: String
    switch (needsFilter, undoTf != nil) {
    case (false, false): subIndent = "      "
    case (true, false), (false, true): subIndent = "        "
    case (true, true): subIndent = "          "
    }
    var inner = elementSvg(mask.subtreeElement, indent: subIndent)
    if let u = undoTf {
        let gIndent = needsFilter ? "        " : "      "
        inner = "\(gIndent)<g transform=\"\(matrixValue(u))\" data-jas-mask-helper=\"unlink\">\n\(inner)\n\(gIndent)</g>"
    }

    var filterXml: String? = nil
    let body: String
    if needsFilter {
        let fid = "jas-mf\(seq)"
        let values = mask.invert
            ? "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0"
            : "0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0"
        filterXml = "    <filter id=\"\(fid)\" filterUnits=\"userSpaceOnUse\" x=\"\(fmt(px(ux)))\" y=\"\(fmt(px(uy)))\" width=\"\(fmt(px(uw)))\" height=\"\(fmt(px(uh)))\" color-interpolation-filters=\"sRGB\"><feColorMatrix type=\"matrix\" values=\"\(values)\"/></filter>"
        let ground = "      <rect x=\"\(fmt(px(ux)))\" y=\"\(fmt(px(uy)))\" width=\"\(fmt(px(uw)))\" height=\"\(fmt(px(uh)))\" fill=\"rgb(255,255,255)\" stroke=\"none\" data-jas-mask-helper=\"ground\"/>"
        let wrapped = "      <g filter=\"url(#\(fid))\" data-jas-mask-helper=\"subtree\">\n\(inner)\n      </g>"
        if let hole = revealHoleXml {
            body = "\(ground)\n\(hole)\n\(wrapped)"
        } else {
            body = "\(ground)\n\(wrapped)"
        }
    } else {
        body = inner
    }

    var flags = ""
    if !mask.clip { flags += " jas:clip=\"false\"" }
    if mask.invert { flags += " jas:invert=\"true\"" }
    if mask.disabled { flags += " jas:disabled=\"true\"" }
    if !mask.linked { flags += " jas:linked=\"false\"" }
    if let ut = mask.unlinkTransform {
        flags += " jas:unlink-transform=\"\(matrixValue(ut))\""
    }
    let maskXml =
        "    <mask id=\"\(id)\" maskUnits=\"userSpaceOnUse\" maskContentUnits=\"userSpaceOnUse\"" +
        " x=\"\(fmt(px(ux)))\" y=\"\(fmt(px(uy)))\" width=\"\(fmt(px(uw)))\" height=\"\(fmt(px(uh)))\"\(flags)>\n" +
        "\(body)\n" +
        "    </mask>"
    if let fx = filterXml { box.defs.append(fx) }
    box.defs.append(maskXml)
    return mask.disabled ? " jas:mask=\"url(#\(id))\"" : " mask=\"url(#\(id))\""
}

/// An element's gradients as `jas:fill-gradient` / `jas:stroke-gradient` (I1b-1).
///
/// The value is the canonical test-JSON gradient (`gradientJson`), the one form
/// both ports already write byte-identically and parse. Standard SVG gradients
/// cannot carry `midpoint_to_next`, `aspect_ratio`, `method`, `dither`,
/// `stroke_sub_mode` or a freeform gradient's nodes, and a round trip may not
/// narrow anything, so this attribute is the record.
private func gradientAttrs(_ elem: Element) -> String {
    var s = ""
    if let g = elem.fillGradient {
        s += " jas:fill-gradient=\"\(escapeXml(gradientJson(g)))\""
    }
    if let g = elem.strokeGradient {
        s += " jas:stroke-gradient=\"\(escapeXml(gradientJson(g)))\""
    }
    return s
}

private func readJasGradientAttr(_ node: XMLElement, _ key: String) -> Gradient? {
    guard let raw = node.attribute(forName: key)?.stringValue,
          let data = raw.data(using: .utf8),
          let v = try? JSONSerialization.jsonObject(with: data) else { return nil }
    return parseGradient(v)
}

/// The inverse of ``gradientAttrs(_:)``: an attribute that does not parse is
/// ignored, as every other unreadable `jas:` attribute is.
private func applyGradientAttrs(
    _ node: XMLElement, _ elem: Element, targetObb: GradientBBox? = nil
) -> Element {
    func read(_ key: String) -> Gradient? { readJasGradientAttr(node, key) }
    func standard(_ key: String, _ e: Element, textNoSlot: Bool = false) -> (StdGradientPaint, String)? {
        guard let raw = node.attribute(forName: key)?.stringValue, splitPaintUrl(raw) != nil else { return nil }
        guard let def = SvgStdGradients.named(by: raw) else {
            // The colour after the link, or nothing. A pattern is there and is not
            // read: its line stays, in black.
            if let id = paintUrlId(raw), SvgStdGradients.patterns.contains(id) { return nil }
            return (.fallback, raw)
        }
        if textNoSlot {
            return (resolveStdGradient(def, nil, emptyObb: false), raw)
        }
        return (resolveStdGradient(def, gradientBBox(e), emptyObb: hasEmptyObjectBBox(e), obbBBox: targetObb ?? objectBoundingBox(e)), raw)
    }
    var out = elem
    let isText: Bool
    switch out {
    case .text, .textPath: isText = true
    default: isText = false
    }
    if let g = read("jas:fill-gradient") {
        out = withFillGradient(out, fillGradient: g)
    } else if !isText, let (paint, _) = standard("fill", out) {
        switch paint {
        case .gradient(let g):
            // The fade of a fill lives on the Fill, which a gradient without a
            // fallback colour does not have: it gets the solid under a gradient,
            // the colour of the first stop (GRADIENT.md, Demotion to solid).
            // First, for `withFill` takes a gradient away.
            let opacity = attrF(node, "fill-opacity", 1.0)
            if out.fill == nil, opacity < 1 {
                let first = g.stops.first.flatMap { Color.fromHex($0.color) }
                out = withFill(out, fill: first.map { Fill(color: $0, opacity: opacity) })
            }
            out = withFillGradient(out, fillGradient: g)
        case .solid(let color, let stopAlpha), .firstStop(let color, let stopAlpha):
            let opacity = attrF(node, "fill-opacity", 1.0) * stopAlpha
            out = withFill(out, fill: Fill(color: color, opacity: opacity))
        case .empty:
            out = withFill(out, fill: nil)
        case .fallback:
            break
        }
    }
    if let g = read("jas:stroke-gradient") {
        out = withStrokeGradient(out, strokeGradient: g)
    } else if !isText, let (paint, raw) = standard("stroke", out, textNoSlot: false) {
        switch paint {
        case .gradient(let g):
            out = withStrokeGradient(out, strokeGradient: g)
        case .solid(let color, let stopAlpha), .firstStop(let color, let stopAlpha):
            if let st = out.stroke {
                let updated = Stroke(
                    color: color, width: st.width, linecap: st.linecap, linejoin: st.linejoin,
                    miterLimit: st.miterLimit, align: st.align,
                    dashPattern: st.dashPattern, dashOffset: st.dashOffset,
                    dashAlignAnchors: st.dashAlignAnchors,
                    startArrow: st.startArrow, endArrow: st.endArrow,
                    startArrowScale: st.startArrowScale, endArrowScale: st.endArrowScale,
                    arrowAlign: st.arrowAlign, opacity: st.opacity * stopAlpha
                )
                out = withStroke(out, stroke: updated)
            }
        case .empty:
            out = withStroke(out, stroke: nil)
        case .fallback:
            let fb = paintFallback(raw)
            let hasFb = !fb.isEmpty && cssAsciiLower(fb) != "none" && parseColor(fb) != nil
            if !hasFb {
                out = withStroke(out, stroke: nil)
            }
        }
    }
    return out
}

public func elementSvg(_ elem: Element, indent: String) -> String {
    var out = elementSvgBody(elem, indent: indent)
    let gradients = gradientAttrs(elem)
    if !gradients.isEmpty { out = addStandardGradients(elem, out) }
    let maskAttr = exportMaskAttr(elem)
    let attrs = keptAttrs(elem) + maskAttr + gradients
    if attrs.isEmpty, elem.blendMode == .normal, !containerBlendFlags(elem).isolatedBlending { return out }
    // Inserted right after the tag name, in both ports, so the two writers
    // agree on where the attribute sits.
    func nameEnd(_ s: String) -> String.Index {
        s[s.index(s.startIndex, offsetBy: indent.count + 1)...]
            .firstIndex { !($0.isASCII && ($0.isLetter || $0.isNumber)) } ?? s.endIndex
    }
    out = sayBlend(elem, out, nameEnd: nameEnd(out))
    let end = nameEnd(out)
    return out[..<end] + attrs + out[end...]
}

private func elementSvgBody(_ elem: Element, indent: String) -> String {
    switch elem {
    case .line(let v):
        // A Line carries a width profile (the Width tool and the eyedropper
        // both write one) and no stroke brush, so the profile helper is
        // called with the brush pair absent.
        return "\(indent)<line x1=\"\(fmt(px(v.x1)))\" y1=\"\(fmt(px(v.y1)))\"" +
            " x2=\"\(fmt(px(v.x2)))\" y2=\"\(fmt(px(v.y2)))\"" +
            "\(strokeAttrs(v.stroke))\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))" +
            "\(strokeProfileAttrs(v.widthPoints, nil, nil))/>"

    case .rect(let v):
        // Both or neither: a reader takes one alone for both.
        let rxText = fmt(px(v.rx))
        let ryText = fmt(px(v.ry))
        let rxy = rxText != "0" || ryText != "0" ? " rx=\"\(rxText)\" ry=\"\(ryText)\"" : ""
        return "\(indent)<rect x=\"\(fmt(px(v.x)))\" y=\"\(fmt(px(v.y)))\"" +
            " width=\"\(fmt(px(v.width)))\" height=\"\(fmt(px(v.height)))\"" +
            "\(rxy)\(fillAttrs(v.fill))\(strokeAttrs(v.stroke))" +
            "\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))/>"

    case .ellipse(let v):
        // THE TAG IS RE-DERIVED, not stored. Equal radii emit `<circle>`, so a
        // file's circles survive a round trip though the model has no circle
        // kind. THE MIRROR IS A REWRITE WE ACCEPT: a deliberate
        // `<ellipse rx="5" ry="5">` comes back out as `<circle>`. That is the
        // price of one kind, pinned by the shared corpus so it stays a decision.
        //
        // THE TAG IS DECIDED FROM THE VALUES AS THEY WILL BE PRINTED, so the
        // export is SELF-CONSISTENT: what we write is what we would read back.
        // `fmt` prints four decimals, and an exact `rx == ry` test asked a
        // question the file cannot answer -- radii differing below that
        // precision (rx=5.00001, ry=5.00002) both print "5", so the element
        // went out as `<ellipse rx="5" ry="5">`, a file that reopens EXACTLY
        // round. The tag flipped to `<circle>` on the very next save, and the
        // derived type token (`layersTypeValue`) and the auto-generated label
        // flipped with it. Comparing the PRINTED strings settles both
        // directions at once: the `<circle>` we write re-reads round, and an
        // `<ellipse>` we write re-reads squashed. Rust twin:
        // jas_dioxus/src/geometry/svg.rs, the Element::Ellipse arm.
        let common = "\(fillAttrs(v.fill))\(strokeAttrs(v.stroke))" +
            "\(opacityAttr(v.opacity))\(transformAttr(v.transform))" +
            "\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))/>"
        // The very strings the attributes will carry, so the tag cannot
        // disagree with the numbers beside it.
        let rxText = fmt(px(v.rx))
        let ryText = fmt(px(v.ry))
        if rxText == ryText {
            return "\(indent)<circle cx=\"\(fmt(px(v.cx)))\" cy=\"\(fmt(px(v.cy)))\"" +
                " r=\"\(rxText)\"" + common
        }
        return "\(indent)<ellipse cx=\"\(fmt(px(v.cx)))\" cy=\"\(fmt(px(v.cy)))\"" +
            " rx=\"\(rxText)\" ry=\"\(ryText)\"" + common

    case .polyline(let v):
        let ps = v.points.map { "\(fmt(px($0.0))),\(fmt(px($0.1)))" }.joined(separator: " ")
        return "\(indent)<polyline points=\"\(ps)\"" +
            "\(fillAttrs(v.fill))\(strokeAttrs(v.stroke))" +
            "\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))/>"

    case .polygon(let v):
        let ps = v.points.map { "\(fmt(px($0.0))),\(fmt(px($0.1)))" }.joined(separator: " ")
        return "\(indent)<polygon points=\"\(ps)\"" +
            "\(fillAttrs(v.fill))\(strokeAttrs(v.stroke))" +
            "\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))/>"

    case .path(let v):
        let toolOriginAttr = (v.toolOrigin.flatMap { $0.isEmpty ? nil : " jas:tool-origin=\"\(escapeXml($0))\"" }) ?? ""
        // The carried rule leaves the document here. `nonzero` is the
        // SVG default and is written by omission; `evenodd` must be
        // stated or a re-import would silently change what the artwork
        // means. Mirrors Rust `geometry::svg::element_svg`.
        let fillRuleAttr = v.fillRule == .evenodd ? " fill-rule=\"evenodd\"" : ""
        return "\(indent)<path d=\"\(pathData(v.d))\"" +
            "\(fillAttrs(v.fill))\(strokeAttrs(v.stroke))\(fillRuleAttr)" +
            "\(opacityAttr(v.opacity))\(transformAttr(v.transform))" +
            "\(toolOriginAttr)\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))" +
            "\(strokeProfileAttrs(v.widthPoints, v.strokeBrush, v.strokeBrushOverrides))/>"

    case .text(let v):
        var styleParts: [String] = []
        if v.isAreaText {
            styleParts.append("inline-size: \(fmt(px(v.width)))px; white-space: pre-wrap;")
        }
        if !v.textTransform.isEmpty {
            styleParts.append("text-transform: \(escapeXml(v.textTransform));")
        }
        let areaAttrs = (styleParts.isEmpty ? "" : " style=\"\(styleParts.joined(separator: " "))\"")
            + (v.isAreaText ? " jas:box-height=\"\(fmt(px(v.height)))\"" : "")
        let fwAttr = v.fontWeight != "normal" ? " font-weight=\"\(escapeXml(v.fontWeight))\"" : ""
        let fsAttr = v.fontStyle != "normal" ? " font-style=\"\(escapeXml(v.fontStyle))\"" : ""
        let tdAttr = (v.textDecoration != "none" && !v.textDecoration.isEmpty
                      && !saysLineInRanges(v.textDecoration, v.tspans))
            ? " text-decoration=\"\(escapeXml(v.textDecoration))\"" : ""
        let extraAttrs = textExtraAttrs(
            textTransform: v.textTransform, fontVariant: v.fontVariant,
            baselineShift: v.baselineShift, lineHeight: v.lineHeight,
            letterSpacing: v.letterSpacing, xmlLang: v.xmlLang,
            aaMode: v.aaMode, rotate: v.rotate,
            horizontalScale: v.horizontalScale, verticalScale: v.verticalScale,
            kerning: v.kerning, textAnchor: v.textAnchor)
        // SVG `y` is the baseline of the first line; internally `v.y`
        // is the *top* of the layout box, so add the ascent (0.8 *
        // fontSize, the same value `text_layout` uses).
        let svgY = v.y + v.fontSize * 0.8
        // A flat text has no tspan of its own (TSPAN.md SVG serialization).
        let isFlat = v.tspans.count == 1 && v.tspans[0].hasNoOverrides
        var placed = SvgPlacedLines(v, baseline: svgY)
        func words(_ t: Tspan) -> String { placed?.write(t.content) ?? escapeXml(t.content) }
        let parentTranslucent = hasFillOpacity(v.fill)
        let body = isFlat ? words(v.tspans[0]) : joinRanges(v.textDecoration, v.tspans) { tspanSvg($0, around: words($0), parentTranslucent: parentTranslucent, parentStroke: v.stroke) }
        // Spaces a reader would fold are kept by saying so.
        let spaceAttr = (!isFlat || placed != nil || folds(v.content) ? " xml:space=\"preserve\"" : "")
            + (placed != nil ? " \(svgLinesMark)=\"placed\"" : "")
        return "\(indent)<text x=\"\(fmt(px(v.x)))\" y=\"\(fmt(px(svgY)))\"" +
            " font-family=\"\(escapeXml(familyToCss(v.fontFamily)))\" font-size=\"\(fmt(px(v.fontSize)))\"" +
            "\(fwAttr)\(fsAttr)\(tdAttr)\(extraAttrs)" +
            "\(areaAttrs)" +
            "\(fillAttrs(v.fill))\(strokeAttrs(v.stroke))" +
            "\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))\(spaceAttr)>" +
            "\(body)</text>"

    case .textPath(let v):
        let d = pathData(v.d)
        let fwAttr = v.fontWeight != "normal" ? " font-weight=\"\(escapeXml(v.fontWeight))\"" : ""
        let fsAttr = v.fontStyle != "normal" ? " font-style=\"\(escapeXml(v.fontStyle))\"" : ""
        let tdAttr = (v.textDecoration != "none" && !v.textDecoration.isEmpty
                      && !saysLineInRanges(v.textDecoration, v.tspans))
            ? " text-decoration=\"\(escapeXml(v.textDecoration))\"" : ""
        let extraAttrs = textExtraAttrs(
            textTransform: v.textTransform, fontVariant: v.fontVariant,
            baselineShift: v.baselineShift, lineHeight: v.lineHeight,
            letterSpacing: v.letterSpacing, xmlLang: v.xmlLang,
            aaMode: v.aaMode, rotate: v.rotate,
            horizontalScale: v.horizontalScale, verticalScale: v.verticalScale,
            kerning: v.kerning, textAnchor: v.textAnchor)
        let isFlat = v.tspans.count == 1 && v.tspans[0].hasNoOverrides
        let tpBody: String
        let tpSpaceAttr: String
        let parentTranslucent = hasFillOpacity(v.fill)
        if isFlat {
            tpBody = escapeXml(v.content)
            tpSpaceAttr = folds(v.content) ? " xml:space=\"preserve\"" : ""
        } else {
            tpBody = joinRanges(v.textDecoration, v.tspans) { tspanSvg($0, around: escapeXml($0.content), parentTranslucent: parentTranslucent, parentStroke: v.stroke) }
            tpSpaceAttr = " xml:space=\"preserve\""
        }
        let offsetPct = fmt(v.startOffset * 100)
        let offsetAttr = (abs(v.startOffset) > 1e-12 && offsetPct != "0" && offsetPct != "-0")
            ? " startOffset=\"\(offsetPct)%\"" : ""
        let tpStyle = v.textTransform.isEmpty ? "" : " style=\"text-transform: \(escapeXml(v.textTransform));\""
        return "\(indent)<text\(fillAttrs(v.fill))\(strokeAttrs(v.stroke))" +
            " font-family=\"\(escapeXml(familyToCss(v.fontFamily)))\" font-size=\"\(fmt(px(v.fontSize)))\"" +
            "\(fwAttr)\(fsAttr)\(tdAttr)\(extraAttrs)\(tpStyle)" +
            "\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))>" +
            "<textPath path=\"\(d)\"" +
            offsetAttr +
            "\(tpSpaceAttr)>\(tpBody)</textPath></text>"

    case .group(let v):
        var lines = ["\(indent)<g\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(containerBlendAttrs(elem))>"]
        for child in v.children {
            lines.append(elementSvg(child, indent: indent + "  "))
        }
        lines.append("\(indent)</g>")
        return lines.joined(separator: "\n")

    case .layer(let v):
        // inkscape:groupmode="layer" lets the parser distinguish a
        // Layer from a named Group (both carry inkscape:label).
        var lines = ["\(indent)<g inkscape:groupmode=\"layer\"\(idLockAttrs(v.id, locked: v.locked))\(nameAttr(v.name))\(opacityAttr(v.opacity))\(transformAttr(v.transform))\(containerBlendAttrs(elem))\(layerColorAttr(v.color))>"]
        for child in v.children {
            lines.append(elementSvg(child, indent: indent + "  "))
        }
        lines.append("\(indent)</g>")
        return lines.joined(separator: "\n")

    case .live(let v):
        switch v {
        case .compoundShape(let cs):
            // REFERENCE_GRAPH.md Phase 2a: a compound shape emits
            // <g data-jas-live="compound_shape" data-jas-operation="...">
            // with its operands as children. The operation attribute lets
            // the reader rebuild a CompoundShape instead of demoting to a
            // plain Group (and losing the operation).
            // opacity + transform + id + NAME. The name maps to
            // inkscape:label like every other element's; both ports used to
            // route the live arms through a name-less attribute tail, so a
            // named compound came back from a save unnamed EVEN IN RUST,
            // whose reader lifted the label correctly on the way in.
            // `nameAttr` emits nothing when the name is nil, so an unnamed
            // compound is byte-identical to before.
            // The wrapper's own paint (BOOLEAN.md: a compound "carries paint
            // of its own on the wrapper"), written only when present so an
            // unpainted compound is byte-identical to before, and placed
            // after the operation as Rust places it.
            let paint = (cs.fill == nil ? "" : fillAttrs(cs.fill))
                + (cs.stroke == nil ? "" : strokeAttrs(cs.stroke))
            var lines = ["\(indent)<g data-jas-live=\"compound_shape\"" +
                " data-jas-operation=\"\(cs.operation.rawValue)\" data-jas-schema=\"\(compoundSchema)\"" + paint +
                "\(opacityAttr(cs.opacity))\(transformAttr(cs.transform))\(idLockAttrs(cs.id, locked: cs.locked))\(nameAttr(cs.name))>"]
            for child in cs.operands {
                lines.append(elementSvg(child, indent: indent + "  "))
            }
            lines.append("\(indent)</g>")
            return lines.joined(separator: "\n")
        case .reference(let r):
            // REFERENCE_GRAPH.md Phase 2a: a reference is native SVG
            // <use href="#id">. Its own id/opacity/transform ride the
            // common attrs; the target is the href. Any <use> imports back
            // as a live reference (the F-svg-use decision).
            //
            // Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance `transform`
            // field is distinct from the render CTM (which rides the
            // <use transform=...> attr via transformAttr). It is emitted as
            // data-jas-instance-transform in the same matrix format as
            // transformAttr, and ONLY when set so existing <use> fixtures stay
            // byte-identical.
            let common = "\(opacityAttr(r.opacity))\(transformAttr(r.transform))\(idLockAttrs(r.id, locked: r.locked))\(nameAttr(r.name))"
            return paintedCopySvg(r, common: common, indent: indent)
                ?? "\(indent)<use href=\"\(linkTo(r.target.id))\"\(common)\(instanceTransformAttr(r.instanceTransform))/>"
        case .recorded(let rec):
            return recordedSvg(rec, common: "\(opacityAttr(rec.opacity))\(transformAttr(rec.transform))\(idLockAttrs(rec.id, locked: rec.locked))\(nameAttr(rec.name))", indent: indent)
        case .generated(let gen):
            return generatedSvg(gen, common: "\(opacityAttr(gen.opacity))\(transformAttr(gen.transform))\(idLockAttrs(gen.id, locked: gen.locked))\(nameAttr(gen.name))", indent: indent)
        case .transformed(let t):
            if !t.scaleStrokes {
                // Row 594: Scale Strokes OFF writes the drawn (mapped) geometry
                // for foreign viewers with ONLY `t.transform` (W) on `<g>`
                // (never M), and hides `t.child` in
                // `<g display="none" data-jas-transformed-source="true">`.
                let common = "\(opacityAttr(t.opacity))\(transformAttr(t.transform))\(idLockAttrs(t.id, locked: t.locked))\(nameAttr(t.name))"
                return transformedOffSvg(t, common: common, indent: indent)
            }
            // Scale Strokes ON exports as a data-jas-live group around the
            // child, with W·M as `transform` so foreign viewers draw ON
            // exactly; `data-jas-matrix` (M) and `data-jas-own-transform` (W)
            // carry the split. Mirrors Rust.
            let outer = t.transform.map { $0.multiply(t.matrix) } ?? t.matrix
            let own = t.transform.map { " data-jas-own-transform=\"\(matrixValue($0))\"" } ?? ""
            return "\(indent)<g data-jas-live=\"transformed\" data-jas-scale-strokes=\"true\"" +
                " data-jas-matrix=\"\(matrixValue(t.matrix))\"\(own)" +
                "\(opacityAttr(t.opacity))\(transformAttr(outer))\(idLockAttrs(t.id, locked: t.locked))\(nameAttr(t.name))>\n" +
                elementSvg(t.child, indent: indent + "  ") + "\n\(indent)</g>"
        }
    }
}

public func documentToSvg(_ doc: Document) -> String {
    SvgOriginals.$current.withValue(SvgOriginals(doc)) { documentSvg(doc) }
}

private func qPt(_ v: Double) -> Double {
    guard v.isFinite else { return v }
    return (Double(fmt(px(v))) ?? px(v)) * (72.0 / 96.0)
}

private func qTransform(_ t: Transform?) -> Transform? {
    guard let t else { return nil }
    return Transform(a: t.a, b: t.b, c: t.c, d: t.d, e: qPt(t.e), f: qPt(t.f))
}

private func qStroke(_ s: Stroke?) -> Stroke? {
    s.map { $0.withWidth(qPt($0.width)) }
}

private func qPathCmds(_ cmds: [PathCommand]) -> [PathCommand] {
    cmds.map { c in
        switch c {
        case .moveTo(let x, let y):
            return .moveTo(qPt(x), qPt(y))
        case .lineTo(let x, let y):
            return .lineTo(qPt(x), qPt(y))
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            return .curveTo(x1: qPt(x1), y1: qPt(y1), x2: qPt(x2), y2: qPt(y2), x: qPt(x), y: qPt(y))
        case .smoothCurveTo(let x2, let y2, let x, let y):
            return .smoothCurveTo(x2: qPt(x2), y2: qPt(y2), x: qPt(x), y: qPt(y))
        case .quadTo(let x1, let y1, let x, let y):
            return .quadTo(x1: qPt(x1), y1: qPt(y1), x: qPt(x), y: qPt(y))
        case .smoothQuadTo(let x, let y):
            return .smoothQuadTo(qPt(x), qPt(y))
        case .arcTo(let rx, let ry, let rot, let la, let sw, let x, let y):
            let qrot = rot.isFinite ? (Double(fmt(rot)) ?? rot) : rot
            return .arcTo(rx: qPt(rx), ry: qPt(ry), rotation: qrot, largeArc: la, sweep: sw, x: qPt(x), y: qPt(y))
        case .closePath:
            return .closePath
        }
    }
}

private func quantizeElemForSvgBounds(_ root: Element) -> Element {
    enum Frame {
        case visit(Element)
        case rebuildGroup(Group, Int)
        case rebuildLayer(Layer, Int)
        case rebuildCompound(CompoundShape, Int)
        case rebuildTransformed(TransformedElem)
    }
    var stack: [Frame] = [.visit(root)]
    var done: [Element] = []
    while let frame = stack.popLast() {
        switch frame {
        case .visit(let el):
            switch el {
            case .line(var v):
                v.x1 = qPt(v.x1); v.y1 = qPt(v.y1); v.x2 = qPt(v.x2); v.y2 = qPt(v.y2)
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.line(v))
            case .rect(var v):
                v.x = qPt(v.x); v.y = qPt(v.y); v.width = qPt(v.width); v.height = qPt(v.height)
                v.rx = qPt(v.rx); v.ry = qPt(v.ry)
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.rect(v))
            case .ellipse(var v):
                v.cx = qPt(v.cx); v.cy = qPt(v.cy); v.rx = qPt(v.rx); v.ry = qPt(v.ry)
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.ellipse(v))
            case .polyline(var v):
                v.points = v.points.map { (qPt($0.0), qPt($0.1)) }
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.polyline(v))
            case .polygon(var v):
                v.points = v.points.map { (qPt($0.0), qPt($0.1)) }
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.polygon(v))
            case .path(var v):
                v.d = qPathCmds(v.d)
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.path(v))
            case .text(var v):
                let qFs = qPt(v.fontSize)
                let qY = qPt(v.y + v.fontSize * 0.8) - qFs * 0.8
                v.x = qPt(v.x); v.y = qY; v.fontSize = qFs
                v.width = qPt(v.width)
                v.tspans = v.tspans.map { ts in
                    var t = ts
                    t.fontSize = t.fontSize.map(qPt)
                    return t
                }
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.text(v))
            case .textPath(var v):
                v.d = qPathCmds(v.d); v.fontSize = qPt(v.fontSize)
                v.tspans = v.tspans.map { ts in
                    var t = ts
                    t.fontSize = t.fontSize.map(qPt)
                    return t
                }
                v.stroke = qStroke(v.stroke); v.transform = qTransform(v.transform)
                done.append(.textPath(v))
            case .group(let g):
                stack.append(.rebuildGroup(g, g.children.count))
                for ch in g.children.reversed() { stack.append(.visit(ch)) }
            case .layer(let l):
                stack.append(.rebuildLayer(l, l.children.count))
                for ch in l.children.reversed() { stack.append(.visit(ch)) }
            case .live(let lv):
                switch lv {
                case .compoundShape(let cs):
                    stack.append(.rebuildCompound(cs, cs.operands.count))
                    for op in cs.operands.reversed() { stack.append(.visit(op)) }
                case .transformed(let t):
                    stack.append(.rebuildTransformed(t))
                    stack.append(.visit(t.child))
                case .reference(var r):
                    r.transform = qTransform(r.transform)
                    r.instanceTransform = qTransform(r.instanceTransform)
                    done.append(.live(.reference(r)))
                case .recorded(var r):
                    r.transform = qTransform(r.transform)
                    done.append(.live(.recorded(r)))
                case .generated(var g):
                    g.transform = qTransform(g.transform)
                    done.append(.live(.generated(g)))
                }
            }
        case .rebuildGroup(var g, let n):
            let start = done.count - n
            g.children = Array(done[start...])
            done.removeSubrange(start...)
            g.transform = qTransform(g.transform)
            done.append(.group(g))
        case .rebuildLayer(var l, let n):
            let start = done.count - n
            l.children = Array(done[start...])
            done.removeSubrange(start...)
            l.transform = qTransform(l.transform)
            done.append(.layer(l))
        case .rebuildCompound(var cs, let n):
            let start = done.count - n
            cs.operands = Array(done[start...])
            done.removeSubrange(start...)
            cs.transform = qTransform(cs.transform)
            done.append(.live(.compoundShape(cs)))
        case .rebuildTransformed(var t):
            t.child = done.removeLast()
            t.matrix = Transform(a: t.matrix.a, b: t.matrix.b, c: t.matrix.c, d: t.matrix.d,
                                 e: qPt(t.matrix.e), f: qPt(t.matrix.f))
            t.transform = qTransform(t.transform)
            done.append(.live(.transformed(t)))
        }
    }
    return done[0]
}

private func quantizeDocForSvgBounds(_ doc: Document) -> Document {
    let layers = doc.layers.map { layer -> Layer in
        if case .layer(let l) = quantizeElemForSvgBounds(.layer(layer)) { return l }
        return layer
    }
    let symbols = doc.symbols.isEmpty ? doc.symbols : doc.symbols.map(quantizeElemForSvgBounds)
    return doc.replacing(layers: layers, symbols: symbols)
}

private func documentSvg(_ doc: Document) -> String {
    let b = quantizeDocForSvgBounds(doc).bounds
    let vb = "\(fmt(px(b.x))) \(fmt(px(b.y))) \(fmt(px(b.width))) \(fmt(px(b.height)))"
    let setupDefault = doc.documentSetup == DocumentSetup.default
    let prefsDefault = doc.printPreferences == PrintPreferences.default
    // PAGESAVE (2026-08-06): artboards ride the namedview too. This port READ
    // `<inkscape:page>` from the day artboards landed and never WROTE one, so a
    // Swift save silently dropped every artboard while a Rust save round-tripped
    // them — a one-directional loss, which is why it survived: a file from the
    // other port always looked fine coming in.
    let optionsAttrs = artboardOptionsAttrs(doc.artboardOptions)
    let needsNamedview = !setupDefault || !prefsDefault || !doc.artboards.isEmpty || !optionsAttrs.isEmpty

    // Build the body (symbols + layers) first so we can decide whether the root
    // <svg> must declare xmlns:jas: an arrowed stroke emits jas:*-namespaced
    // attributes (ARROWFIX2 item 2), and Foundation's strict XML parser rejects
    // an undeclared prefix on import. Detecting from the emitted body keeps the
    // namespace off plain documents (byte-clean, fixtures unchanged).
    var bodyLines: [String] = []
    // Symbols (master store, SYMBOLS.md §5 / Fork S3): masters serialize
    // inside a single <defs> block (each as its normal element SVG, carrying
    // its id), placed before the layer content so the standard SVG
    // non-rendered-definition mechanism applies. Emitted only when the store
    // is non-empty (so existing fixtures stay byte-identical), sorted by id
    // (the §2 deterministic-order rule). Instances ride the existing
    // <use href="#id"> path in the layer tree. On import, <defs> children
    // become doc.symbols (see svgToDocument).
    let exportDefs = ExportDefs()
    var at = 0
    SvgExportDefs.$box.withValue(exportDefs) {
        if !doc.symbols.isEmpty {
            let sortedMasters = doc.symbols.sorted { ($0.id ?? "") < ($1.id ?? "") }
            bodyLines.append("  <defs>")
            for master in sortedMasters {
                bodyLines.append(elementSvg(master, indent: "    "))
            }
            bodyLines.append("  </defs>")
        }
        at = bodyLines.count
        for layer in doc.layers {
            bodyLines.append(elementSvg(.layer(layer), indent: "  "))
        }
    }
    if !exportDefs.defs.isEmpty {
        bodyLines.insert(contentsOf: ["  <defs>"] + exportDefs.defs + ["  </defs>"], at: at)
    }
    // ANY jas:-prefixed attribute in the body obliges the declaration, not just
    // the five arrowhead ones this test used to enumerate. The enumeration was
    // an undercount: `jas:tool-origin` is written by the <path> arm below and
    // was not in the list, so a Blob Brush stroke with no arrowhead produced a
    // file whose prefix is undeclared — and Foundation's strict parser rejects
    // the WHOLE DOCUMENT on that, not the attribute, so the artwork came back
    // empty. Matching the prefix itself is what keeps the next jas: attribute
    // from re-opening the same hole. The leading space anchors it to an
    // attribute position, so an element or text content mentioning "jas:"
    // cannot trigger it.
    let hasJasAttr = bodyLines.contains { $0.contains(" jas:") }
    let needsJasNs = needsNamedview || hasJasAttr
    let needsSodipodi = needsNamedview

    var nsAttrs = " xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\""
    if needsSodipodi {
        nsAttrs += " xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\""
    }
    if needsJasNs {
        nsAttrs += " xmlns:jas=\"urn:jas:1\""
    }
    var lines = [
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        "<svg\(nsAttrs) viewBox=\"\(vb)\" width=\"\(fmt(px(b.width)))\" height=\"\(fmt(px(b.height)))\">",
    ]
    // PRINT.md §Phase 2: persist DocumentSetup and PrintPreferences
    // as <jas:*> children of a <sodipodi:namedview> block so reopening
    // a saved SVG restores the bleed, print-dialog, and
    // marks-and-bleed state. Conservative writer: emit nothing when
    // both are default. Artboards aren't yet persisted in this
    // port's SVG (separate cross-port follow-up).
    if needsNamedview {
        lines.append("  <sodipodi:namedview id=\"namedview1\"\(optionsAttrs)>")
        // Byte-identical to Rust's `document_to_svg`: same attribute order,
        // same pt->px scale, same escaping. The two ports write one format.
        for ab in doc.artboards {
            lines.append(
                "    <inkscape:page x=\"\(fmt(px(ab.x)))\" y=\"\(fmt(px(ab.y)))\""
                + " width=\"\(fmt(px(ab.width)))\" height=\"\(fmt(px(ab.height)))\""
                + " id=\"\(escapeXml(ab.id))\" inkscape:label=\"\(escapeXml(ab.name))\"\(artboardAttrs(ab))/>")
        }
        if !setupDefault {
            lines.append(documentSetupToSvg(doc.documentSetup, indent: "    "))
        }
        if !prefsDefault {
            lines.append(printPreferencesToSvg(doc.printPreferences, indent: "    "))
        }
        lines.append("  </sodipodi:namedview>")
    }
    lines += bodyLines
    lines.append("</svg>")
    return lines.joined(separator: "\n")
}

private func boolStr(_ b: Bool) -> String { b ? "true" : "false" }

private func documentSetupToSvg(_ s: DocumentSetup, indent: String) -> String {
    return "\(indent)<jas:document-setup"
        + " bleed-top=\"\(fmt(s.bleedTop))\""
        + " bleed-right=\"\(fmt(s.bleedRight))\""
        + " bleed-bottom=\"\(fmt(s.bleedBottom))\""
        + " bleed-left=\"\(fmt(s.bleedLeft))\""
        + " bleed-uniform=\"\(boolStr(s.bleedUniform))\""
        + " show-images-outline=\"\(boolStr(s.showImagesOutline))\""
        + " highlight-substituted-glyphs=\"\(boolStr(s.highlightSubstitutedGlyphs))\""
        + " grid-size=\"\(fmt(s.gridSize))\""
        + " grid-color=\"\(escapeXml(s.gridColor))\""
        + " paper-color=\"\(escapeXml(s.paperColor))\""
        + " simulate-colored-paper=\"\(boolStr(s.simulateColoredPaper))\""
        + " transparency-flattener-preset=\"\(s.transparencyFlattenerPreset.rawValue)\""
        + " discard-white-overprint=\"\(boolStr(s.discardWhiteOverprint))\""
        // The page flags (row 192 A1) are written only when true.
        + (s.pageIsolatedBlending ? " page-isolated-blending=\"true\"" : "")
        + (s.pageKnockoutGroup ? " page-knockout-group=\"true\"" : "")
        + "/>"
}

private func advancedToSvg(_ a: Advanced, indent: String) -> String {
    return "\(indent)<jas:advanced"
        + " print-as-bitmap=\"\(boolStr(a.printAsBitmap))\""
        + " overprint-flattener-preset=\"\(a.overprintFlattenerPreset.rawValue)\""
        + "/>"
}

private func inkOverrideToSvg(_ ink: InkOverride, indent: String) -> String {
    return "\(indent)<jas:ink"
        + " name=\"\(escapeXml(ink.name))\""
        + " print=\"\(boolStr(ink.print))\""
        + " frequency=\"\(fmt(ink.frequency))\""
        + " angle=\"\(fmt(ink.angle))\""
        + " dot-shape=\"\(ink.dotShape.rawValue)\""
        + "/>"
}

private func colorManagementToSvg(_ c: ColorManagement, indent: String) -> String {
    return "\(indent)<jas:color-management"
        + " document-profile=\"\(escapeXml(c.documentProfile))\""
        + " color-handling=\"\(c.colorHandling.rawValue)\""
        + " printer-profile=\"\(escapeXml(c.printerProfile))\""
        + " rendering-intent=\"\(c.renderingIntent.rawValue)\""
        + " preserve-rgb-numbers=\"\(boolStr(c.preserveRgbNumbers))\""
        + "/>"
}

private func graphicsToSvg(_ g: Graphics, indent: String) -> String {
    return "\(indent)<jas:graphics"
        + " flatness=\"\(fmt(g.flatness))\""
        + " font-download=\"\(g.fontDownload.rawValue)\""
        + " postscript-level=\"\(g.postscriptLevel.rawValue)\""
        + " data-format=\"\(g.dataFormat.rawValue)\""
        + " compatible-gradient-printing=\"\(boolStr(g.compatibleGradientPrinting))\""
        + " raster-effects-resolution=\"\(fmt(g.rasterEffectsResolution))\""
        + "/>"
}

private func outputToSvg(_ o: Output, indent: String) -> String {
    let inner = indent + "  "
    var s = "\(indent)<jas:output"
    s += " mode=\"\(o.mode.rawValue)\""
    s += " emulsion=\"\(o.emulsion.rawValue)\""
    s += " image-polarity=\"\(o.imagePolarity.rawValue)\""
    s += " printer-resolution=\"\(escapeXml(o.printerResolution))\""
    s += " convert-spot-to-process=\"\(boolStr(o.convertSpotToProcess))\""
    s += " overprint-black=\"\(boolStr(o.overprintBlack))\""
    s += ">"
    for ink in o.inks {
        s += "\n" + inkOverrideToSvg(ink, indent: inner)
    }
    s += "\n\(indent)</jas:output>"
    return s
}

private func marksAndBleedToSvg(_ m: MarksAndBleed, indent: String) -> String {
    return "\(indent)<jas:marks-and-bleed"
        + " all-printer-marks=\"\(boolStr(m.allPrinterMarks))\""
        + " trim-marks=\"\(boolStr(m.trimMarks))\""
        + " registration-marks=\"\(boolStr(m.registrationMarks))\""
        + " color-bars=\"\(boolStr(m.colorBars))\""
        + " page-information=\"\(boolStr(m.pageInformation))\""
        + " printer-mark-type=\"\(m.printerMarkType.rawValue)\""
        + " trim-mark-weight=\"\(fmt(m.trimMarkWeight))\""
        + " mark-offset=\"\(fmt(m.markOffset))\""
        + " use-document-bleed=\"\(boolStr(m.useDocumentBleed))\""
        + " bleed-top=\"\(fmt(m.bleedTop))\""
        + " bleed-right=\"\(fmt(m.bleedRight))\""
        + " bleed-bottom=\"\(fmt(m.bleedBottom))\""
        + " bleed-left=\"\(fmt(m.bleedLeft))\""
        + "/>"
}

private func printPreferencesToSvg(_ p: PrintPreferences, indent: String) -> String {
    var s = "\(indent)<jas:print-preferences"
    s += " preset-name=\"\(escapeXml(p.presetName))\""
    s += " copies=\"\(p.copies)\""
    s += " collate=\"\(boolStr(p.collate))\""
    s += " reverse-order=\"\(boolStr(p.reverseOrder))\""
    s += " artboard-range-mode=\"\(p.artboardRangeMode.rawValue)\""
    s += " artboard-range=\"\(escapeXml(p.artboardRange))\""
    s += " ignore-artboards=\"\(boolStr(p.ignoreArtboards))\""
    s += " skip-blank-artboards=\"\(boolStr(p.skipBlankArtboards))\""
    s += " media-size=\"\(p.mediaSize.rawValue)\""
    s += " media-width=\"\(fmt(p.mediaWidth))\""
    s += " media-height=\"\(fmt(p.mediaHeight))\""
    s += " orientation=\"\(p.orientation.rawValue)\""
    s += " auto-rotate=\"\(boolStr(p.autoRotate))\""
    s += " transverse=\"\(boolStr(p.transverse))\""
    s += " print-layers=\"\(p.printLayers.rawValue)\""
    s += " placement-x=\"\(fmt(p.placementX))\""
    s += " placement-y=\"\(fmt(p.placementY))\""
    s += " scaling-mode=\"\(p.scalingMode.rawValue)\""
    s += " custom-scale=\"\(fmt(p.customScale))\""
    s += " tile-overlap-h=\"\(fmt(p.tileOverlapH))\""
    s += " tile-overlap-v=\"\(fmt(p.tileOverlapV))\""
    s += " tile-range=\"\(escapeXml(p.tileRange))\""
    if let pn = p.printerName {
        s += " printer-name=\"\(escapeXml(pn))\""
    }
    s += ">\n"
    s += marksAndBleedToSvg(p.marksAndBleed, indent: indent + "  ")
    s += "\n"
    s += outputToSvg(p.output, indent: indent + "  ")
    s += "\n"
    s += graphicsToSvg(p.graphics, indent: indent + "  ")
    s += "\n"
    s += colorManagementToSvg(p.colorManagement, indent: indent + "  ")
    s += "\n"
    s += advancedToSvg(p.advanced, indent: indent + "  ")
    s += "\n\(indent)</jas:print-preferences>"
    return s
}

// MARK: - SVG Import

private let pxToPt = 72.0 / 96.0

/// Points per USER UNIT for the import in progress. It is `pxToPt` unless
/// the root `<svg>` sizes a `viewBox` in real units (see
/// `rootUserUnitPt`), and it is bound only for the duration of one
/// `svgToDocument` call, so it cannot leak into the next import. Mirrors
/// Rust's `USER_UNIT_PT` + `UserUnitScope`.
private enum SvgImportUnit {
    @TaskLocal static var ptPerUnit: Double = pxToPt
}

/// Default `stroke-miterlimit` when an imported stroke omits the attribute
/// (row 589): 4.0 per SVG 1.1 §11.4 / SVG 2 §13.5 for foreign files, 10.0 for
/// old files saved by this app before `stroke-miterlimit` was always emitted.
/// Bound only for the duration of one `svgToDocument` call. Mirrors Rust's
/// `DEFAULT_MITER_LIMIT` + `DefaultMiterScope`.
private enum SvgImportMiter {
    @TaskLocal static var defaultLimit: Double = 4.0
}

/// Whether `root` was written by an older version of this app, where an
/// omitted `stroke-miterlimit` meant 10 rather than SVG's 4 (row 589).
/// Inspects the XML DOM (namespaces, tags, attributes) so comments and text
/// nodes cannot trigger a false match:
///   1. Declares or uses `urn:jas:1` (`xmlns:jas`, `jas:*`, `urn:jas:1:*`)
///      or any `data-jas-*` attribute; OR
///   2. Uses Inkscape layer markup (`xmlns:inkscape` + `<g inkscape:groupmode="layer">`)
///      with NONE of Inkscape's own generator attributes (`inkscape:version`,
///      `sodipodi:docname`).
private func isOldJasSvg(_ root: XMLElement, syntheticPrefixes: Set<[UInt8]> = []) -> Bool {
    let jasNs = "urn:jas:1"
    let inkNs = "http://www.inkscape.org/namespaces/inkscape"
    let sodNs = "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
    var hasJas = false
    var hasInkNs = false
    var hasInkLayer = false
    var hasInkMeta = false

    // Iterative walk carrying active prefix->URI bindings so we never call
    // Foundation's O(depth) `el.uri` / `a.uri` ancestor walk on deep trees.
    var stack: [(XMLElement, [String: String])] = [(root, [:])]
    while let (el, parentNs) = stack.popLast() {
        var nsMap = parentNs
        if let namespaces = el.namespaces, !namespaces.isEmpty {
            for ns in namespaces {
                let uri = ns.stringValue ?? ""
                let isSynthetic = (el === root) && (ns.name.map { syntheticPrefixes.contains(Array($0.utf8)) } ?? false)
                if !isSynthetic {
                    if uri == jasNs { hasJas = true }
                    if uri == inkNs { hasInkNs = true }
                }
                nsMap[ns.name ?? ""] = uri
            }
        }
        let elName = el.name ?? ""
        if elName.hasPrefix("jas:") {
            hasJas = true
        } else if let colon = elName.firstIndex(of: ":") {
            if nsMap[String(elName[..<colon])] == jasNs { hasJas = true }
        } else if nsMap[""] == jasNs {
            hasJas = true
        }
        let isG = el.localName == "g"
        if let attrs = el.attributes {
            for a in attrs {
                let name = a.name ?? ""
                let local: String
                let uri: String
                if let colon = name.firstIndex(of: ":") {
                    let prefix = String(name[..<colon])
                    local = String(name[name.index(after: colon)...])
                    uri = nsMap[prefix] ?? ""
                } else {
                    local = name
                    uri = ""
                }
                if uri == jasNs || name.hasPrefix("jas:") || name.hasPrefix("urn:jas:1:") || name.hasPrefix("data-jas-") {
                    hasJas = true
                }
                if (uri == inkNs && local == "version") || name == "inkscape:version"
                    || (uri == sodNs && local == "docname") || name == "sodipodi:docname" {
                    hasInkMeta = true
                }
                if isG
                    && ((uri == inkNs && local == "groupmode") || name == "inkscape:groupmode")
                    && a.stringValue == "layer" {
                    hasInkLayer = true
                }
            }
        }
        if let children = el.children {
            for child in children {
                if let sub = child as? XMLElement {
                    stack.append((sub, nsMap))
                }
            }
        }
    }

    return hasJas || (hasInkNs && hasInkLayer && !hasInkMeta)
}

/// A user-unit length from the file, in pt. Every length the importer reads
/// goes through here, so the root's unit reaches all of them at once.
private func toPt(_ v: Double) -> Double { v * SvgImportUnit.ptPerUnit }

/// An absolute SVG length (`2in`, `25.4mm`, `72pt`, `96px`, `96`) in CSS px.
/// nil for relative units (`%`, `em`, `ex`) and anything unparseable: those
/// say nothing about paper size. Mirrors Rust `absolute_length_px`.
private func absoluteLengthPx(_ raw: String) -> Double? {
    length(raw, .nan, .nan, .nan).flatMap { $0.isFinite ? $0 : nil }
}

/// Computed root `<svg>` font-size in CSS px (default 16 px, matching Chrome).
/// Mirrors Rust `root_font_px`.
private func rootFontPx(_ root: XMLElement) -> Double {
    guard let raw = root.attribute(forName: "font-size")?.stringValue else { return 16.0 }
    let (initVw, initVh) = rootViewportSize(root, 16.0)
    if let v = fontSizeVp(raw, 16.0, 16.0, initVw, initVh), v.isFinite {
        return v
    }
    return 16.0
}

/// Concrete root `<svg>` width/height length in CSS px (absolute, font-relative,
/// or `calc()` thereof; rejects `%`, viewport-relative units, and negative values).
/// Mirrors Rust `root_length_px`.
private func rootLengthPx(_ raw: String, _ rootFont: Double) -> Double? {
    length(raw, .nan, rootFont, rootFont).flatMap { $0.isFinite && $0 >= 0 ? $0 : nil }
}

/// Points per user unit, from the root `<svg>`'s `width`/`height` over its
/// `viewBox` (SVG 1.1 §7.7). With no `viewBox`, user units are px whatever
/// the root size says. With both axes sized, the default
/// `preserveAspectRatio` (`xMidYMid meet`) fits the viewBox INSIDE the
/// viewport, so the smaller axis scale wins.
///
/// Only the SCALE is taken. The viewBox origin is a window onto user space,
/// not a shift of it: coordinates keep their values, which is also what
/// jas's own writer relies on (it emits a viewBox whose origin is the
/// drawing's bounds and whose size equals the unitless root size, k = 1 px).
/// Mirrors Rust `root_user_unit_pt`.
private func rootUserUnitPt(_ root: XMLElement) -> Double {
    guard let vbRaw = root.attribute(forName: "viewBox")?.stringValue,
          let vb = parseViewBox(vbRaw) else { return pxToPt }
    let rootFont = rootFontPx(root)
    let sx = root.attribute(forName: "width")?.stringValue.flatMap { rootLengthPx($0, rootFont) }.map { $0 / vb[2] }
    let sy = root.attribute(forName: "height")?.stringValue.flatMap { rootLengthPx($0, rootFont) }.map { $0 / vb[3] }
    let pxPerUnit: Double
    switch (sx, sy) {
    case let (a?, b?): pxPerUnit = min(a, b)
    case let (a?, nil), let (nil, a?): pxPerUnit = a
    case (nil, nil): pxPerUnit = 1
    }
    return pxPerUnit.isFinite && pxPerUnit > 0 ? pxPerUnit * pxToPt : pxToPt
}

private let namedColors: [String: (Int, Int, Int)] = [
    "aliceblue": (240, 248, 255), "antiquewhite": (250, 235, 215), "aqua": (0, 255, 255),
    "aquamarine": (127, 255, 212), "azure": (240, 255, 255), "beige": (245, 245, 220),
    "bisque": (255, 228, 196), "black": (0, 0, 0), "blanchedalmond": (255, 235, 205),
    "blue": (0, 0, 255), "blueviolet": (138, 43, 226), "brown": (165, 42, 42),
    "burlywood": (222, 184, 135), "cadetblue": (95, 158, 160), "chartreuse": (127, 255, 0),
    "chocolate": (210, 105, 30), "coral": (255, 127, 80), "cornflowerblue": (100, 149, 237),
    "cornsilk": (255, 248, 220), "crimson": (220, 20, 60), "cyan": (0, 255, 255),
    "darkblue": (0, 0, 139), "darkcyan": (0, 139, 139), "darkgoldenrod": (184, 134, 11),
    "darkgray": (169, 169, 169), "darkgreen": (0, 100, 0), "darkgrey": (169, 169, 169),
    "darkkhaki": (189, 183, 107), "darkmagenta": (139, 0, 139), "darkolivegreen": (85, 107, 47),
    "darkorange": (255, 140, 0), "darkorchid": (153, 50, 204), "darkred": (139, 0, 0),
    "darksalmon": (233, 150, 122), "darkseagreen": (143, 188, 143), "darkslateblue": (72, 61, 139),
    "darkslategray": (47, 79, 79), "darkslategrey": (47, 79, 79), "darkturquoise": (0, 206, 209),
    "darkviolet": (148, 0, 211), "deeppink": (255, 20, 147), "deepskyblue": (0, 191, 255),
    "dimgray": (105, 105, 105), "dimgrey": (105, 105, 105), "dodgerblue": (30, 144, 255),
    "firebrick": (178, 34, 34), "floralwhite": (255, 250, 240), "forestgreen": (34, 139, 34),
    "fuchsia": (255, 0, 255), "gainsboro": (220, 220, 220), "ghostwhite": (248, 248, 255),
    "gold": (255, 215, 0), "goldenrod": (218, 165, 32), "gray": (128, 128, 128),
    "green": (0, 128, 0), "greenyellow": (173, 255, 47), "grey": (128, 128, 128),
    "honeydew": (240, 255, 240), "hotpink": (255, 105, 180), "indianred": (205, 92, 92),
    "indigo": (75, 0, 130), "ivory": (255, 255, 240), "khaki": (240, 230, 140),
    "lavender": (230, 230, 250), "lavenderblush": (255, 240, 245), "lawngreen": (124, 252, 0),
    "lemonchiffon": (255, 250, 205), "lightblue": (173, 216, 230), "lightcoral": (240, 128, 128),
    "lightcyan": (224, 255, 255), "lightgoldenrodyellow": (250, 250, 210),
    "lightgray": (211, 211, 211), "lightgreen": (144, 238, 144), "lightgrey": (211, 211, 211),
    "lightpink": (255, 182, 193), "lightsalmon": (255, 160, 122), "lightseagreen": (32, 178, 170),
    "lightskyblue": (135, 206, 250), "lightslategray": (119, 136, 153),
    "lightslategrey": (119, 136, 153), "lightsteelblue": (176, 196, 222),
    "lightyellow": (255, 255, 224), "lime": (0, 255, 0), "limegreen": (50, 205, 50),
    "linen": (250, 240, 230), "magenta": (255, 0, 255), "maroon": (128, 0, 0),
    "mediumaquamarine": (102, 205, 170), "mediumblue": (0, 0, 205), "mediumorchid": (186, 85, 211),
    "mediumpurple": (147, 112, 219), "mediumseagreen": (60, 179, 113),
    "mediumslateblue": (123, 104, 238), "mediumspringgreen": (0, 250, 154),
    "mediumturquoise": (72, 209, 204), "mediumvioletred": (199, 21, 133),
    "midnightblue": (25, 25, 112), "mintcream": (245, 255, 250), "mistyrose": (255, 228, 225),
    "moccasin": (255, 228, 181), "navajowhite": (255, 222, 173), "navy": (0, 0, 128),
    "oldlace": (253, 245, 230), "olive": (128, 128, 0), "olivedrab": (107, 142, 35),
    "orange": (255, 165, 0), "orangered": (255, 69, 0), "orchid": (218, 112, 214),
    "palegoldenrod": (238, 232, 170), "palegreen": (152, 251, 152),
    "paleturquoise": (175, 238, 238), "palevioletred": (219, 112, 147),
    "papayawhip": (255, 239, 213), "peachpuff": (255, 218, 185), "peru": (205, 133, 63),
    "pink": (255, 192, 203), "plum": (221, 160, 221), "powderblue": (176, 224, 230),
    "purple": (128, 0, 128), "rebeccapurple": (102, 51, 153), "red": (255, 0, 0),
    "rosybrown": (188, 143, 143), "royalblue": (65, 105, 225), "saddlebrown": (139, 69, 19),
    "salmon": (250, 128, 114), "sandybrown": (244, 164, 96), "seagreen": (46, 139, 87),
    "seashell": (255, 245, 238), "sienna": (160, 82, 45), "silver": (192, 192, 192),
    "skyblue": (135, 206, 235), "slateblue": (106, 90, 205), "slategray": (112, 128, 144),
    "slategrey": (112, 128, 144), "snow": (255, 250, 250), "springgreen": (0, 255, 127),
    "steelblue": (70, 130, 180), "tan": (210, 180, 140), "teal": (0, 128, 128),
    "thistle": (216, 191, 216), "tomato": (255, 99, 71), "turquoise": (64, 224, 208),
    "violet": (238, 130, 238), "wheat": (245, 222, 179), "white": (255, 255, 255),
    "whitesmoke": (245, 245, 245), "yellow": (255, 255, 0), "yellowgreen": (154, 205, 50),
]

/// SVG/CSS named-color lookup, shared with the overlay-style color parser
/// (`parseOverlayColor` in YamlTool.swift) so an overlay's `stroke`/`fill`
/// resolves the same named colors an element fill does. Returns nil for an
/// unknown name. The `namedColors` map above is the single source of truth.
func svgNamedColor(_ name: String) -> Color? {
    guard let (r, g, b) = namedColors[cssAsciiLower(trimSvgWs(name))]
    else { return nil }
    return Color(r: Double(r) / 255.0, g: Double(g) / 255.0, b: Double(b) / 255.0)
}

/// Split an SVG comma-or-whitespace separated token list (`stroke-dasharray`),
/// Split an SVG comma-or-whitespace separated token list (`stroke-dasharray`),
/// refusing leading, trailing, or consecutive commas, while keeping parenthesized
/// expressions like `calc(10px + 5px)` intact. Mirrors Rust `split_comma_wsp`.
func splitCommaWsp(_ raw: String) -> [String]? {
    // By bytes: "\r\n" is one Character here, and would be read as part of a word.
    let bytes = Array(trimSvgWs(raw).utf8)
    func isWs(_ b: UInt8) -> Bool { b == 32 || b == 9 || b == 10 || b == 12 || b == 13 }
    var out: [String] = []
    var i = 0
    while i < bytes.count {
        let start = i
        var depth = 0
        while i < bytes.count {
            if bytes[i] == 40 {
                depth += 1
            } else if bytes[i] == 41 {
                if depth == 0 { return nil }
                depth -= 1
            } else if depth == 0 && (bytes[i] == 44 || isWs(bytes[i])) {
                break
            }
            i += 1
        }
        if depth != 0 || i == start { return nil }
        out.append(String(decoding: bytes[start..<i], as: UTF8.self))
        while i < bytes.count && isWs(bytes[i]) { i += 1 }
        if i < bytes.count && bytes[i] == 44 {
            i += 1
            while i < bytes.count && isWs(bytes[i]) { i += 1 }
            if i >= bytes.count || bytes[i] == 44 { return nil }
        }
    }
    return out
}

/// Parse an SVG `<list-of-numbers>` (`rotate`, etc.). Mirrors Rust `parse_svg_number_list`.
func parseSvgNumberList(_ raw: String) -> [Double]? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return [] }
    let bytes = Array(s.utf8)
    var i = 0
    func isWs(_ b: UInt8) -> Bool { b == 32 || b == 9 || b == 10 || b == 12 || b == 13 }
    if bytes[i] == 44 { return nil }
    var out: [Double] = []
    while i < bytes.count {
        let start = i
        if bytes[i] == 43 || bytes[i] == 45 { i += 1 }
        let intStart = i
        while i < bytes.count && bytes[i] >= 48 && bytes[i] <= 57 { i += 1 }
        var any = i > intStart
        if i < bytes.count && bytes[i] == 46 {
            i += 1
            let fracStart = i
            while i < bytes.count && bytes[i] >= 48 && bytes[i] <= 57 { i += 1 }
            any = any || (i > fracStart)
        }
        if !any { return nil }
        if i < bytes.count && (bytes[i] == 101 || bytes[i] == 69) {
            var j = i + 1
            if j < bytes.count && (bytes[j] == 43 || bytes[j] == 45) { j += 1 }
            let expStart = j
            while j < bytes.count && bytes[j] >= 48 && bytes[j] <= 57 { j += 1 }
            if j > expStart { i = j }
        }
        let numStr = String(decoding: bytes[start..<i], as: UTF8.self)
        guard let v = parseSvgNumberStrict(numStr) else { return nil }
        out.append(v)
        while i < bytes.count && isWs(bytes[i]) { i += 1 }
        if i >= bytes.count { break }
        if bytes[i] == 44 {
            i += 1
            while i < bytes.count && isWs(bytes[i]) { i += 1 }
            // One comma after the last number is no harm to a browser.
            if i < bytes.count && bytes[i] == 44 { return nil }
        }
    }
    return out
}

func lookupSvgNamedColor(_ low: String) -> (Int, Int, Int)? {
    namedColors[low]
}

/// Split functional CSS colour arguments (`rgb(...)`, `hsl(...)`) -> delegated to `SvgColor4.swift`.
private func parseColorOpt(_ s: String) -> Color? {
    parseCssColor4(s)
}

private func parseColor(_ s: String) -> Color? {
    let trimmed = trimSvgWs(s)
    if trimmed.isEmpty || cssAsciiLower(trimmed) == "none" { return nil }
    if let c = parseColorOpt(trimmed) { return c }
    print("Warning: unrecognized SVG color value: \(trimmed)")
    return nil
}

private func isCssWideKeyword(_ s: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(s))
    return low == "inherit" || low == "initial" || low == "unset" || low == "revert"
}

/// Whether `s` is a valid CSS `color` value (not an unknown name).
func isValidSvgColorValue(_ s: String) -> Bool {
    parseCssColor4Raw(s, currentColor: c4BlackCss) != nil
}

/// Whether `s` is a valid SVG `fill`/`stroke` paint value.
func isValidSvgPaintValue(_ s: String) -> Bool {
    let t = trimSvgWs(s)
    if cssAsciiLower(t) == "none" { return true }
    let tb = Array(t.utf8)
    if tb.count >= 4,
       (tb[0] | 0x20) == UInt8(ascii: "u"),
       (tb[1] | 0x20) == UInt8(ascii: "r"),
       (tb[2] | 0x20) == UInt8(ascii: "l"),
       tb[3] == UInt8(ascii: "(") {
        guard let sp = splitPaintUrl(t) else { return false }
        if sp.rest.isEmpty || cssAsciiLower(sp.rest) == "none" { return true }
        return isValidSvgColorValue(sp.rest)
    }
    return isValidSvgColorValue(t)
}

/// Parse an SVG `<tspan>` child node into one or more Tspans. Only
/// attributes present on the node become non-`nil` overrides; absent
/// attributes remain `nil` (tspan inherits from the parent element).
///
/// Returns an array so SVG's multi-value `rotate="a b c …"` can be
/// expanded into one tspan per glyph (each carrying its own rotate
/// angle). The single-value case returns a one-element array. Ids
/// are left at `0`; the caller assigns fresh sequential ids across
/// the whole tspan list.
/// A tspan's own baseline shift in pt (+ is up): `3.5pt` as `tspanSvg`
/// writes it, or a bare number in user units (px), as another application
/// writes it. A keyword or a percentage is not a tspan's numeric shift.
private func tspanBaselineShift(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    if s.hasSuffix("pt") { return parseSvgNumber(String(s.dropLast(2))) }
    if s.hasSuffix("px") { return parseSvgNumber(String(s.dropLast(2))).map(toPt) }
    return parseSvgNumberStrict(s).map(toPt)
}

/// A length in em (`0.1em`), the unit tracking and a dx are stored in.
private func emValue(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    guard s.hasSuffix("em") else { return nil }
    return parseSvgNumber(String(s.dropLast(2)))
}

/// A `<tspan>` as one or more Tspans (a multi-value `rotate` splits it), each
/// carrying the per-range character attributes `tspanSvg` writes.
private func parseTspanFill(_ node: XMLElement) -> TspanFill? {
    guard let val = node.attribute(forName: "fill")?.stringValue else { return nil }
    let low = cssAsciiLower(trimSvgWs(val))
    if low == "none" || low == "transparent" {
        return .noFill
    }
    if let fill = parseTextFill(node) {
        return .paint(fill)
    }
    if splitPaintUrl(val) != nil && isValidSvgPaintValue(val) {
        return .noFill
    }
    return nil
}

private func parseTextStroke(_ node: XMLElement) -> Stroke? {
    guard let val = node.attribute(forName: "stroke")?.stringValue,
          cssAsciiLower(trimSvgWs(val)) != "none" else { return nil }
    var stopAlpha = 1.0
    let color: Color
    if splitPaintUrl(val) != nil {
        if let def = SvgStdGradients.named(by: val) {
            switch resolveStdGradient(def, nil, emptyObb: false) {
            case .solid(let c, let sa), .firstStop(let c, let sa):
                color = c
                stopAlpha = sa
            case .empty:
                return nil
            case .fallback, .gradient:
                let fb = paintFallback(val)
                guard !fb.isEmpty, cssAsciiLower(fb) != "none", let c = parseColor(fb) else { return nil }
                color = c
            }
        } else {
            let fb = paintFallback(val)
            guard !fb.isEmpty, cssAsciiLower(fb) != "none", let c = parseColor(fb) else { return nil }
            color = c
        }
    } else {
        guard let c = parseColor(val) else { return nil }
        color = c
    }
    guard let st = parseStroke(node) else { return nil }
    return Stroke(
        color: color, width: st.width, linecap: st.linecap, linejoin: st.linejoin,
        miterLimit: st.miterLimit, align: st.align,
        dashPattern: st.dashPattern, dashOffset: st.dashOffset,
        dashAlignAnchors: st.dashAlignAnchors,
        startArrow: st.startArrow, endArrow: st.endArrow,
        startArrowScale: st.startArrowScale, endArrowScale: st.endArrowScale,
        arrowAlign: st.arrowAlign, opacity: st.opacity * stopAlpha
    )
}

private func dashFitSix(_ vals: [Double]) -> [Double] {
    let n = vals.count
    if n <= 6 { return vals }
    let eff = (n % 2 == 0) ? vals : (vals + vals)
    let effLen = eff.count
    for p in 1...6 {
        let cand = Array(vals[0..<p])
        let cyc = (p % 2 == 0) ? cand : (cand + cand)
        let c = cyc.count
        if effLen % c == 0 && (0..<effLen).allSatisfy({ abs(eff[$0] - cyc[$0 % c]) <= 1e-9 }) {
            return cand
        }
    }
    return Array(vals[0..<6])
}

private func parseDashAttr(_ raw: String) -> [Double] {
    if cssAsciiLower(trimSvgWs(raw)) == "none" { return [] }
    guard let toks = splitCommaWsp(raw) else { return [] }
    var vals: [Double] = []
    vals.reserveCapacity(toks.count)
    for tok in toks {
        guard let v = parseSvgNumberStrict(tok) else { return [] }
        vals.append(toPt(v))
    }
    return dashFitSix(vals)
}

private func parseTspanStroke(_ node: XMLElement, _ parentStroke: Stroke? = nil) -> TspanStroke? {
    let attrNames = [
        "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
        "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray",
        "stroke-dashoffset", "data-jas-dash-align-anchors", "jas:stroke-align",
    ]
    let hasAny = attrNames.contains { node.attribute(forName: $0)?.stringValue != nil }
    if !hasAny { return nil }

    var stopAlpha = 1.0
    let color: Color
    if let val = node.attribute(forName: "stroke")?.stringValue {
        let low = cssAsciiLower(trimSvgWs(val))
        if low == "none" || low == "transparent" {
            return .noStroke
        }
        if splitPaintUrl(val) != nil {
            if let def = SvgStdGradients.named(by: val) {
                switch resolveStdGradient(def, nil, emptyObb: false) {
                case .solid(let c, let sa), .firstStop(let c, let sa):
                    color = c
                    stopAlpha = sa
                case .empty:
                    return parentStroke != nil ? .noStroke : nil
                case .fallback, .gradient:
                    let fb = paintFallback(val)
                    if !fb.isEmpty, cssAsciiLower(fb) != "none", let c = parseColor(fb) {
                        color = c
                    } else {
                        return parentStroke != nil ? .noStroke : nil
                    }
                }
            } else {
                let fb = paintFallback(val)
                if !fb.isEmpty, cssAsciiLower(fb) != "none", let c = parseColor(fb) {
                    color = c
                } else if isValidSvgPaintValue(val) {
                    return parentStroke != nil ? .noStroke : nil
                } else if let p = parentStroke {
                    color = p.color
                } else {
                    return nil
                }
            }
        } else if let c = parseColor(val) {
            color = c
        } else if let p = parentStroke {
            color = p.color
        } else {
            return nil
        }
    } else if let p = parentStroke {
        color = p.color
    } else {
        return nil
    }

    let width: Double = node.attribute(forName: "stroke-width")?.stringValue != nil
        ? toPt(attrF(node, "stroke-width", 1.0))
        : (parentStroke?.width ?? toPt(1.0))
    let linecap: LineCap
    if let v = node.attribute(forName: "stroke-linecap")?.stringValue {
        switch v { case "round": linecap = .round; case "square": linecap = .square; default: linecap = .butt }
    } else {
        linecap = parentStroke?.linecap ?? .butt
    }
    let linejoin: LineJoin
    if let v = node.attribute(forName: "stroke-linejoin")?.stringValue {
        switch v { case "round": linejoin = .round; case "bevel": linejoin = .bevel; default: linejoin = .miter }
    } else {
        linejoin = parentStroke?.linejoin ?? .miter
    }
    let baseOp: Double = node.attribute(forName: "stroke-opacity")?.stringValue != nil
        ? attrF(node, "stroke-opacity", 1.0)
        : (parentStroke?.opacity ?? 1.0)
    let opacity = baseOp * stopAlpha
    let dashPattern: [Double]
    if let raw = node.attribute(forName: "stroke-dasharray")?.stringValue {
        dashPattern = parseDashAttr(raw)
    } else {
        dashPattern = parentStroke?.dashPattern ?? []
    }
    let dashOffset: Double
    if node.attribute(forName: "stroke-dashoffset")?.stringValue != nil {
        let raw = attrF(node, "stroke-dashoffset", 0.0)
        dashOffset = (raw.isFinite && raw != 0.0) ? toPt(raw) : 0.0
    } else {
        dashOffset = parentStroke?.dashOffset ?? 0.0
    }
    let miterLimit: Double
    if node.attribute(forName: "stroke-miterlimit")?.stringValue != nil {
        miterLimit = attrF(node, "stroke-miterlimit", SvgImportMiter.defaultLimit)
    } else {
        miterLimit = parentStroke?.miterLimit ?? SvgImportMiter.defaultLimit
    }
    let dashAlignAnchors: Bool
    if let v = node.attribute(forName: "data-jas-dash-align-anchors")?.stringValue {
        let s = trimSvgWs(v)
        dashAlignAnchors = (s == "true" || s == "1")
    } else {
        dashAlignAnchors = parentStroke?.dashAlignAnchors ?? false
    }
    let align: StrokeAlign
    if let v = node.attribute(forName: "jas:stroke-align")?.stringValue {
        switch v { case "inside": align = .inside; case "outside": align = .outside; default: align = .center }
    } else {
        align = parentStroke?.align ?? .center
    }
    let resolved = Stroke(
        color: color, width: width, linecap: linecap, linejoin: linejoin,
        miterLimit: miterLimit, align: align,
        dashPattern: dashPattern, dashOffset: dashOffset,
        dashAlignAnchors: dashAlignAnchors,
        opacity: opacity
    )
    if let p = parentStroke, normalizeStroke(resolved) == normalizeStroke(p) {
        return nil
    }
    return .paint(resolved)
}

private func parseTspan(_ node: XMLElement, parentStroke: Stroke? = nil) -> [Tspan] {
    let a = { (name: String) in node.attribute(forName: name)?.stringValue }
    let fill = parseTspanFill(node)
    let stroke = parseTspanStroke(node, parentStroke)
    return parseTspanLayout(node).map { t in
        mergeFields(t,
            baselineShift: .some(a("baseline-shift").flatMap(tspanBaselineShift)),
            dx: .some(a("dx").flatMap(emValue)),
            fill: .some(fill),
            stroke: .some(stroke),
            fontVariant: .some(a("font-variant")),
            jasAaMode: .some(a("jas:aa-mode")),
            jasFractionalWidths: .some(a("jas:fractional-widths").map { $0 == "true" }),
            jasKerningMode: .some(a("jas:kerning-mode")),
            jasNoBreak: .some(a("jas:no-break").map { $0 == "true" }),
            letterSpacing: .some(a("letter-spacing").flatMap(emValue)),
            lineHeight: .some(a("line-height").flatMap(parseSvgNumber)),
            styleName: .some(a("jas:style-name")),
            textRendering: .some(a("text-rendering")),
            textTransform: .some(a("text-transform")),
            transform: .some(parseTransform(node)),
            xmlLang: .some(a("xml:lang")))
    }
}

private func parseTspanLayout(_ node: XMLElement) -> [Tspan] {
    let content = svgOwnText(node)
    let fontFamily = node.attribute(forName: "font-family")?.stringValue.map(familyFromCss)
    let fontSize = (node.attribute(forName: "font-size")?.stringValue)
        .flatMap(absoluteLengthPx).map(toPt)
    let fontWeight = node.attribute(forName: "font-weight")?.stringValue
    let fontStyle = node.attribute(forName: "font-style")?.stringValue
    let decoration = (node.attribute(forName: "text-decoration")?.stringValue).map { raw -> [String] in
        splitSvgTokens(raw)
            .filter { $0 != "none" && !$0.isEmpty }
            .sorted()
    }
    let rotateVals: [Double] = (node.attribute(forName: "rotate")?.stringValue)
        .flatMap(parseSvgNumberList) ?? []
    let jasRole = node.attribute(forName: "jas:role")?.stringValue
    let jasLeftIndent = (node.attribute(forName: "jas:left-indent")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasRightIndent = (node.attribute(forName: "jas:right-indent")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasHyphenate = (node.attribute(forName: "jas:hyphenate")?.stringValue)
        .map { $0 == "true" }
    let jasHangingPunctuation = (node.attribute(forName: "jas:hanging-punctuation")?.stringValue)
        .map { $0 == "true" }
    let jasListStyle = node.attribute(forName: "jas:list-style")?.stringValue
    let textAlign = node.attribute(forName: "text-align")?.stringValue
    let textAlignLast = node.attribute(forName: "text-align-last")?.stringValue
    let textIndent = (node.attribute(forName: "text-indent")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasSpaceBefore = (node.attribute(forName: "jas:space-before")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasSpaceAfter = (node.attribute(forName: "jas:space-after")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasWordSpacingMin = (node.attribute(forName: "jas:word-spacing-min")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasWordSpacingDesired = (node.attribute(forName: "jas:word-spacing-desired")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasWordSpacingMax = (node.attribute(forName: "jas:word-spacing-max")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasLetterSpacingMin = (node.attribute(forName: "jas:letter-spacing-min")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasLetterSpacingDesired = (node.attribute(forName: "jas:letter-spacing-desired")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasLetterSpacingMax = (node.attribute(forName: "jas:letter-spacing-max")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasGlyphScalingMin = (node.attribute(forName: "jas:glyph-scaling-min")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasGlyphScalingDesired = (node.attribute(forName: "jas:glyph-scaling-desired")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasGlyphScalingMax = (node.attribute(forName: "jas:glyph-scaling-max")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasAutoLeading = (node.attribute(forName: "jas:auto-leading")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasSingleWordJustify = node.attribute(forName: "jas:single-word-justify")?.stringValue
    let jasHyphenateMinWord = (node.attribute(forName: "jas:hyphenate-min-word")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasHyphenateMinBefore = (node.attribute(forName: "jas:hyphenate-min-before")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasHyphenateMinAfter = (node.attribute(forName: "jas:hyphenate-min-after")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasHyphenateLimit = (node.attribute(forName: "jas:hyphenate-limit")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasHyphenateZone = (node.attribute(forName: "jas:hyphenate-zone")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasHyphenateBias = (node.attribute(forName: "jas:hyphenate-bias")?.stringValue)
        .flatMap(parseSvgNumber)
    let jasHyphenateCapitalized = (node.attribute(forName: "jas:hyphenate-capitalized")?.stringValue)
        .map { $0 == "true" }
    let chars = Array(content)

    // Fast paths: no rotate, or single-value rotate, or single char.
    if rotateVals.isEmpty {
        return [Tspan(
            id: 0, content: content,
            fontFamily: fontFamily, fontSize: fontSize,
            fontStyle: fontStyle, fontWeight: fontWeight,
            jasRole: jasRole,
            jasLeftIndent: jasLeftIndent, jasRightIndent: jasRightIndent,
            jasHyphenate: jasHyphenate, jasHangingPunctuation: jasHangingPunctuation,
            jasListStyle: jasListStyle,
            textAlign: textAlign, textAlignLast: textAlignLast,
            textIndent: textIndent,
            jasSpaceBefore: jasSpaceBefore, jasSpaceAfter: jasSpaceAfter,
            jasWordSpacingMin: jasWordSpacingMin,
            jasWordSpacingDesired: jasWordSpacingDesired,
            jasWordSpacingMax: jasWordSpacingMax,
            jasLetterSpacingMin: jasLetterSpacingMin,
            jasLetterSpacingDesired: jasLetterSpacingDesired,
            jasLetterSpacingMax: jasLetterSpacingMax,
            jasGlyphScalingMin: jasGlyphScalingMin,
            jasGlyphScalingDesired: jasGlyphScalingDesired,
            jasGlyphScalingMax: jasGlyphScalingMax,
            jasAutoLeading: jasAutoLeading,
            jasSingleWordJustify: jasSingleWordJustify,
            jasHyphenateMinWord: jasHyphenateMinWord,
            jasHyphenateMinBefore: jasHyphenateMinBefore,
            jasHyphenateMinAfter: jasHyphenateMinAfter,
            jasHyphenateLimit: jasHyphenateLimit,
            jasHyphenateZone: jasHyphenateZone,
            jasHyphenateBias: jasHyphenateBias,
            jasHyphenateCapitalized: jasHyphenateCapitalized,
            textDecoration: decoration)]
    }
    if rotateVals.count == 1 || chars.count <= 1 {
        return [Tspan(
            id: 0, content: content,
            fontFamily: fontFamily, fontSize: fontSize,
            fontStyle: fontStyle, fontWeight: fontWeight,
            jasRole: jasRole,
            jasLeftIndent: jasLeftIndent, jasRightIndent: jasRightIndent,
            jasHyphenate: jasHyphenate, jasHangingPunctuation: jasHangingPunctuation,
            jasListStyle: jasListStyle,
            textAlign: textAlign, textAlignLast: textAlignLast,
            textIndent: textIndent,
            jasSpaceBefore: jasSpaceBefore, jasSpaceAfter: jasSpaceAfter,
            jasWordSpacingMin: jasWordSpacingMin,
            jasWordSpacingDesired: jasWordSpacingDesired,
            jasWordSpacingMax: jasWordSpacingMax,
            jasLetterSpacingMin: jasLetterSpacingMin,
            jasLetterSpacingDesired: jasLetterSpacingDesired,
            jasLetterSpacingMax: jasLetterSpacingMax,
            jasGlyphScalingMin: jasGlyphScalingMin,
            jasGlyphScalingDesired: jasGlyphScalingDesired,
            jasGlyphScalingMax: jasGlyphScalingMax,
            jasAutoLeading: jasAutoLeading,
            jasSingleWordJustify: jasSingleWordJustify,
            jasHyphenateMinWord: jasHyphenateMinWord,
            jasHyphenateMinBefore: jasHyphenateMinBefore,
            jasHyphenateMinAfter: jasHyphenateMinAfter,
            jasHyphenateLimit: jasHyphenateLimit,
            jasHyphenateZone: jasHyphenateZone,
            jasHyphenateBias: jasHyphenateBias,
            jasHyphenateCapitalized: jasHyphenateCapitalized,
            rotate: rotateVals[0],
            textDecoration: decoration)]
    }
    // Multi-value rotate: split the tspan into one per glyph. Each
    // inherits the other override fields and gets the matching
    // rotate angle; the last angle is reused for any trailing glyphs
    // past the end of the list (per SVG spec).
    let lastAngle = rotateVals.last!
    return chars.enumerated().map { (i, c) in
        Tspan(
            id: 0, content: String(c),
            fontFamily: fontFamily, fontSize: fontSize,
            fontStyle: fontStyle, fontWeight: fontWeight,
            jasRole: jasRole,
            jasLeftIndent: jasLeftIndent, jasRightIndent: jasRightIndent,
            jasHyphenate: jasHyphenate, jasHangingPunctuation: jasHangingPunctuation,
            jasListStyle: jasListStyle,
            textAlign: textAlign, textAlignLast: textAlignLast,
            textIndent: textIndent,
            jasSpaceBefore: jasSpaceBefore, jasSpaceAfter: jasSpaceAfter,
            jasWordSpacingMin: jasWordSpacingMin,
            jasWordSpacingDesired: jasWordSpacingDesired,
            jasWordSpacingMax: jasWordSpacingMax,
            jasLetterSpacingMin: jasLetterSpacingMin,
            jasLetterSpacingDesired: jasLetterSpacingDesired,
            jasLetterSpacingMax: jasLetterSpacingMax,
            jasGlyphScalingMin: jasGlyphScalingMin,
            jasGlyphScalingDesired: jasGlyphScalingDesired,
            jasGlyphScalingMax: jasGlyphScalingMax,
            jasAutoLeading: jasAutoLeading,
            jasSingleWordJustify: jasSingleWordJustify,
            jasHyphenateMinWord: jasHyphenateMinWord,
            jasHyphenateMinBefore: jasHyphenateMinBefore,
            jasHyphenateMinAfter: jasHyphenateMinAfter,
            jasHyphenateLimit: jasHyphenateLimit,
            jasHyphenateZone: jasHyphenateZone,
            jasHyphenateBias: jasHyphenateBias,
            jasHyphenateCapitalized: jasHyphenateCapitalized,
            rotate: i < rotateVals.count ? rotateVals[i] : lastAngle,
            textDecoration: decoration)
    }
}

/// Collect `<tspan>` children from an XMLElement and return them as
/// a list of parsed Tspans, in document order. Returns an empty list
/// when no `<tspan>` children are present (caller falls back to the
/// flat-content single-tspan default).
private func collectTspanChildren(_ elem: XMLElement, parentStroke: Stroke? = nil) -> [Tspan] {
    guard let children = elem.children else { return [] }
    var result: [Tspan] = []
    for child in children {
        if let xml = child as? XMLElement, xml.localName == "tspan" {
            result.append(contentsOf: parseTspan(xml, parentStroke: parentStroke))
        }
    }
    // Assign fresh sequential ids across the whole list so any
    // split-on-parse (multi-value rotate) gets consistent ids.
    for i in 0..<result.count {
        var t = result[i]
        t = Tspan(
            id: UInt32(i), content: t.content,
            baselineShift: t.baselineShift, dx: t.dx,
            fill: t.fill,
            stroke: t.stroke,
            fontFamily: t.fontFamily, fontSize: t.fontSize,
            fontStyle: t.fontStyle, fontVariant: t.fontVariant,
            fontWeight: t.fontWeight,
            jasAaMode: t.jasAaMode, jasFractionalWidths: t.jasFractionalWidths,
            jasKerningMode: t.jasKerningMode, jasNoBreak: t.jasNoBreak,
            jasRole: t.jasRole,
            jasLeftIndent: t.jasLeftIndent, jasRightIndent: t.jasRightIndent,
            jasHyphenate: t.jasHyphenate,
            jasHangingPunctuation: t.jasHangingPunctuation,
            jasListStyle: t.jasListStyle,
            textAlign: t.textAlign, textAlignLast: t.textAlignLast,
            textIndent: t.textIndent,
            jasSpaceBefore: t.jasSpaceBefore, jasSpaceAfter: t.jasSpaceAfter,
            jasWordSpacingMin: t.jasWordSpacingMin,
            jasWordSpacingDesired: t.jasWordSpacingDesired,
            jasWordSpacingMax: t.jasWordSpacingMax,
            jasLetterSpacingMin: t.jasLetterSpacingMin,
            jasLetterSpacingDesired: t.jasLetterSpacingDesired,
            jasLetterSpacingMax: t.jasLetterSpacingMax,
            jasGlyphScalingMin: t.jasGlyphScalingMin,
            jasGlyphScalingDesired: t.jasGlyphScalingDesired,
            jasGlyphScalingMax: t.jasGlyphScalingMax,
            jasAutoLeading: t.jasAutoLeading,
            jasSingleWordJustify: t.jasSingleWordJustify,
            jasHyphenateMinWord: t.jasHyphenateMinWord,
            jasHyphenateMinBefore: t.jasHyphenateMinBefore,
            jasHyphenateMinAfter: t.jasHyphenateMinAfter,
            jasHyphenateLimit: t.jasHyphenateLimit,
            jasHyphenateZone: t.jasHyphenateZone,
            jasHyphenateBias: t.jasHyphenateBias,
            jasHyphenateCapitalized: t.jasHyphenateCapitalized,
            letterSpacing: t.letterSpacing, lineHeight: t.lineHeight,
            rotate: t.rotate, styleName: t.styleName,
            textDecoration: t.textDecoration, textRendering: t.textRendering,
            textTransform: t.textTransform, transform: t.transform,
            xmlLang: t.xmlLang)
        result[i] = t
    }
    return result
}

/// Text elements (`<text>`, `<tspan>`, `<textPath>`) do not carry a
/// `fillGradient`; ask the same standard-gradient reader as shapes so
/// degenerate gradients resolve in one place (rows 677, 740). Mirrors Rust
/// `parse_text_fill`.
private func parseTextFill(_ node: XMLElement) -> Fill? {
    guard let val = node.attribute(forName: "fill")?.stringValue else { return nil }
    let low = cssAsciiLower(trimSvgWs(val))
    guard low != "none" else { return nil }
    if let def = SvgStdGradients.named(by: val) {
        switch resolveStdGradient(def, nil, emptyObb: false) {
        case .solid(let color, let stopAlpha), .firstStop(let color, let stopAlpha):
            let opacity = attrF(node, "fill-opacity", 1.0) * stopAlpha
            return Fill(color: color, opacity: opacity)
        case .empty:
            return nil
        case .fallback, .gradient:
            break
        }
    }
    return parseFill(node)
}

private func parseFill(_ node: XMLElement) -> Fill? {
    guard let val = node.attribute(forName: "fill")?.stringValue else { return nil }
    let low = cssAsciiLower(trimSvgWs(val))
    guard low != "none" else { return nil }
    // `url(#g) <colour>`: the colour is the element's own fill; a bare
    // `url(#g)` has none (I1b-2, as Rust's `parse_fill`).
    guard let c = parseColor(splitPaintUrl(val)?.rest ?? val) else { return nil }
    let opacity = attrF(node, "fill-opacity", 1.0)
    return Fill(color: c, opacity: opacity)
}

private func parseStroke(_ node: XMLElement) -> Stroke? {
    guard let val = node.attribute(forName: "stroke")?.stringValue else { return nil }
    let low = cssAsciiLower(trimSvgWs(val))
    guard low != "none" else { return nil }
    // A `url(#g)` stroke keeps its Stroke, because the width lives there; its
    // colour is the fallback when given, else black (I1b-2, as Rust). A pattern,
    // which is not read, keeps that black; `applyGradientAttrs` takes it off where
    // the link names nothing.
    let urlColor: Color? = splitPaintUrl(val).map { parseColor($0.rest) ?? .black }
    guard let c = urlColor ?? parseColor(val) else { return nil }
    let width = toPt(attrF(node, "stroke-width", 1.0))
    let lcStr = node.attribute(forName: "stroke-linecap")?.stringValue ?? "butt"
    let ljStr = node.attribute(forName: "stroke-linejoin")?.stringValue ?? "miter"
    let lc: LineCap = lcStr == "round" ? .round : lcStr == "square" ? .square : .butt
    let lj: LineJoin = ljStr == "round" ? .round : ljStr == "bevel" ? .bevel : .miter
    let opacity = attrF(node, "stroke-opacity", 1.0)
    // `stroke-dasharray` accepts commas, whitespace, or both as separators
    // (SVG 1.1 "list of lengths"), and `none` for no dashing. Values arrive in
    // px and are stored in pt. The model holds at most SIX, so a longer list
    // from a foreign file is TRUNCATED rather than silently reinterpreted —
    // mirrors the Rust ceiling, which is a fixed [f64; 6].
    let dashRaw = (node.attribute(forName: "stroke-dasharray")?.stringValue ?? "")
    let dashPattern = parseDashAttr(dashRaw)
    let dashOffsetRaw = attrF(node, "stroke-dashoffset", 0.0)
    let dashOffset = dashOffsetRaw != 0.0 ? toPt(dashOffsetRaw) : 0.0
    let miterLimit = attrF(node, "stroke-miterlimit", SvgImportMiter.defaultLimit)
    let dashAlign = trimSvgWs(node.attribute(forName: "data-jas-dash-align-anchors")?.stringValue ?? "")
    let dashAlignAnchors = (dashAlign == "true" || dashAlign == "1")
    // Arrowheads — round-tripped from the `jas:` namespace (see strokeAttrs).
    // Each defaults to its identity value when the attr is absent (plain SVG).
    let startArrow = Arrowhead(rawValue: node.attribute(forName: "jas:start-arrow")?.stringValue ?? "none") ?? .none
    let endArrow = Arrowhead(rawValue: node.attribute(forName: "jas:end-arrow")?.stringValue ?? "none") ?? .none
    let startArrowScale = attrF(node, "jas:start-arrow-scale", 100.0)
    let endArrowScale = attrF(node, "jas:end-arrow-scale", 100.0)
    let arrowAlign: ArrowAlign =
        (node.attribute(forName: "jas:arrow-align")?.stringValue == "center_at_end") ? .centerAtEnd : .tipAtEnd
    let align: StrokeAlign
    switch node.attribute(forName: "jas:stroke-align")?.stringValue {
    case "inside": align = .inside
    case "outside": align = .outside
    default: align = .center
    }
    return Stroke(color: c, width: width, linecap: lc, linejoin: lj,
                  miterLimit: miterLimit, align: align,
                  dashPattern: dashPattern, dashOffset: dashOffset, dashAlignAnchors: dashAlignAnchors,
                  startArrow: startArrow, endArrow: endArrow,
                  startArrowScale: startArrowScale, endArrowScale: endArrowScale,
                  arrowAlign: arrowAlign, opacity: opacity)
}

/// A `transform` attribute: a LIST of functions (SVG 1.1 §7.6), composed so
/// the RIGHTMOST applies first — `translate(10,0) rotate(90)` rotates, then
/// translates. Every function SVG defines is read: `matrix`, `translate`,
/// `scale`, `rotate` (with its optional centre), `skewX`, `skewY`. Lengths
/// (translations, the rotate centre, the matrix's e/f) are user units and go
/// through `toPt`; the rest are unitless.
///
/// A list with any function this cannot read imports as NO transform rather
/// than as the part it could read, which would place the element somewhere
/// the file never put it. Mirrors Rust `parse_transform`.
/// The model's spelling of an SVG `text-anchor`: `middle` and `end` are kept,
/// and `start`, an absent attribute or anything unknown is the empty default,
/// so a file that says `start` reads exactly like one that says nothing.
/// Mirrors Rust `text_anchor_from_attr`.
private func textAnchorFromAttr(_ v: String) -> String {
    switch trimSvgWs(v) {
    case "middle": return "middle"
    case "end": return "end"
    default: return ""
    }
}

private func parseTransform(_ node: XMLElement) -> Transform? {
    guard let val = node.attribute(forName: "transform")?.stringValue else { return nil }
    return parseTransformString(val, scaleLengths: true)
}

func parseTransformString(_ val: String, scaleLengths: Bool) -> Transform? {
    // nil until the first function, which is then taken AS IS: composing it
    // onto the identity would compute `1*(-0) + 0*1 = +0` and lose the sign
    // of a zero entry, and a saved matrix must reopen bit-exactly.
    func len(_ v: Double) -> Double { scaleLengths ? toPt(v) : v }
    func isSvgWsChar(_ c: Character) -> Bool {
        c.unicodeScalars.allSatisfy { s in
            s == " " || s == "\t" || s == "\n" || s == "\u{0C}" || s == "\r"
        }
    }
    var acc: Transform? = nil
    var rest = Substring(trimSvgWs(val))
    while !rest.isEmpty {
        if acc != nil {
            rest = rest.drop(while: isSvgWsChar)
            if rest.first == "," { rest = rest.dropFirst() }
            rest = rest.drop(while: isSvgWsChar)
        }
        guard let open = rest.firstIndex(of: "("),
              let close = rest[open...].firstIndex(of: ")") else { return nil }
        var nameEnd = open
        while nameEnd > rest.startIndex {
            let prev = rest.index(before: nameEnd)
            if !isSvgWsChar(rest[prev]) { break }
            nameEnd = prev
        }
        let name = String(rest[..<nameEnd])
        guard let args = SvgNumbers(rest[rest.index(after: open)..<close]).all() else { return nil }
        let f: Transform
        switch (name, args.count) {
        case ("matrix", 6):
            f = Transform(a: args[0], b: args[1], c: args[2], d: args[3],
                          e: len(args[4]), f: len(args[5]))
        case ("translate", 1): f = .translate(len(args[0]), 0)
        case ("translate", 2): f = .translate(len(args[0]), len(args[1]))
        case ("scale", 1): f = .scale(args[0], args[0])
        case ("scale", 2): f = .scale(args[0], args[1])
        case ("rotate", 1): f = .rotate(args[0])
        case ("rotate", 3): f = Transform.rotate(args[0]).aroundPoint(len(args[1]), len(args[2]))
        case ("skewX", 1): f = .shear(tan(args[0] * (Double.pi / 180)), 0)
        case ("skewY", 1): f = .shear(0, tan(args[0] * (Double.pi / 180)))
        default: return nil
        }
        acc = acc.map { $0.multiply(f) } ?? f
        rest = rest[rest.index(after: close)...]
    }
    return acc
}

/// Whether a saved compound shape says it was written under the schema in which
/// its operands are drawn through their own transforms. An absent or unreadable
/// `data-jas-schema` is an old file. Mirrors Rust's.
private func saysCurrentCompoundSchema(_ node: XMLElement) -> Bool {
    // Integer schema version counter, not an SVG floating-point attribute.
    let said = node.attribute(forName: "data-jas-schema")?.stringValue.flatMap { Int($0) }
    return (said ?? 1) >= compoundSchema
}

/// Parse a `matrix(a,b,c,d,e,f)` value from the named attribute, returning
/// nil when the attribute is absent or malformed. Used for the Symbols P4
/// instance transform (data-jas-instance-transform); e/f are converted from px
/// to pt to match the render CTM (`transform`) attr (SYMBOLS.md §4 / Fork F2).
func parseMatrixAttr(_ node: XMLElement, _ attr: String) -> Transform? {
    guard let raw = node.attribute(forName: attr)?.stringValue else { return nil }
    let val = trimSvgWs(raw)
    guard val.hasPrefix("matrix("), val.hasSuffix(")") else { return nil }
    guard let parts = SvgNumbers(val.dropFirst(7).dropLast(1)).all(), parts.count == 6 else { return nil }
    return Transform(a: parts[0], b: parts[1], c: parts[2],
                     d: parts[3], e: toPt(parts[4]), f: toPt(parts[5]))
}

private func parseOpacity(_ node: XMLElement) -> Double {
    attrF(node, "opacity", 1)
}

private func parsePoints(_ s: String) -> [(Double, Double)] {
    let v = SvgNumbers(s).pointsList()
    return stride(from: 0, to: v.count - 1, by: 2).map { (toPt(v[$0]), toPt(v[$0 + 1])) }
}

/// Byte cursor for SVG 2 section 9.3.9 path data. Matches browser error
/// handling: a path must start with `M`/`m`, and parsing stops at the first
/// syntax fault while keeping every complete segment parsed before it.
private struct PathCursor {
    let b: [UInt8]
    var i = 0

    init(_ s: String) { b = Array(s.utf8) }

    var peek: UInt8? { i < b.count ? b[i] : nil }

    private static func isWsp(_ c: UInt8) -> Bool {
        c == 32 || c == 9 || c == 10 || c == 12 || c == 13
    }

    mutating func skipWsp() {
        while i < b.count && Self.isWsp(b[i]) { i += 1 }
    }

    mutating func skipCommaWsp() {
        skipWsp()
        if peek == 44 {
            i += 1
            skipWsp()
        }
    }

    mutating func nextNum() -> Double? {
        let start = i
        if let c = peek, c == 43 || c == 45 { i += 1 }
        let intStart = i
        while i < b.count && (48...57).contains(b[i]) { i += 1 }
        let hasInt = i > intStart
        if peek == 46 {
            i += 1
            let fracStart = i
            while i < b.count && (48...57).contains(b[i]) { i += 1 }
            if i == fracStart { return nil }
        } else if !hasInt {
            return nil
        }
        // Chrome's SVG number parser only enters the exponent branch when a
        // character follows `e`/`E` (so `L79 76e` at EOF keeps `76` and stops
        // at `e`, whereas `L79 76e V7` stops before the `L`).
        if i + 1 < b.count, let c = peek, c == 101 || c == 69 {
            i += 1
            if let s = peek, s == 43 || s == 45 { i += 1 }
            let expStart = i
            while i < b.count && (48...57).contains(b[i]) { i += 1 }
            if i == expStart { return nil }
        }
        // Path `d` cursor: ASCII digits/dot/exponent already validated above, plus finite & Float range check below.
        guard let v = Double(String(decoding: b[start..<i], as: UTF8.self)),
              v.isFinite, Float(v).isFinite else { return nil }
        skipCommaWsp()
        return v
    }

    /// An arc flag is a single `'0'` or `'1'` digit (`a2 2 0 012 2`).
    mutating func nextFlag() -> Bool? {
        guard let c = peek, c == 48 || c == 49 else { return nil }
        i += 1
        skipCommaWsp()
        return c == 49
    }
}

private func isPathCmd(_ c: UInt8) -> Bool {
    switch c {
    case 77, 109, 76, 108, 72, 104, 86, 118,
         67, 99, 83, 115, 81, 113, 84, 116,
         65, 97, 90, 122:
        return true
    default:
        return false
    }
}

/// Reverse plain-segment path geometry for SVG 2 `<textPath side="right">`:
/// reverse every subpath's segments and emit subpaths in reverse order so text
/// flows from the end to the start (`parsePathD` expands S/T/A via
/// `plainSegments`).
func reversePathCommands(_ cmds: [PathCommand]) -> [PathCommand] {
    struct Subpath {
        let start: (Double, Double)
        let end: (Double, Double)
        let segs: [((Double, Double), PathCommand)]
        let closed: Bool
    }
    var subpaths: [Subpath] = []
    var curX = 0.0, curY = 0.0
    var startX = 0.0, startY = 0.0
    var hasSubpath = false
    var curSegs: [((Double, Double), PathCommand)] = []

    func flush(_ closed: Bool) {
        guard hasSubpath else { return }
        subpaths.append(Subpath(start: (startX, startY), end: (curX, curY), segs: curSegs, closed: closed))
        curSegs = []
        hasSubpath = false
    }

    for cmd in cmds {
        switch cmd {
        case .moveTo(let x, let y):
            flush(false)
            curX = x; curY = y; startX = x; startY = y
            hasSubpath = true
        case .lineTo(let x, let y),
             .curveTo(_, _, _, _, let x, let y),
             .quadTo(_, _, let x, let y):
            if !hasSubpath {
                startX = curX; startY = curY
                hasSubpath = true
            }
            curSegs.append(((curX, curY), cmd))
            curX = x; curY = y
        case .closePath:
            if hasSubpath {
                if abs(curX - startX) > 1e-9 || abs(curY - startY) > 1e-9 {
                    curSegs.append(((curX, curY), .lineTo(startX, startY)))
                }
                curX = startX; curY = startY
                flush(true)
            }
        default:
            break
        }
    }
    flush(false)

    if subpaths.contains(where: { !$0.segs.isEmpty }) {
        subpaths.removeAll { $0.segs.isEmpty }
    }

    var out: [PathCommand] = []
    out.reserveCapacity(cmds.count)
    for sp in subpaths.reversed() {
        let (mx, my) = sp.closed ? sp.start : sp.end
        out.append(.moveTo(mx, my))
        for ((p0x, p0y), seg) in sp.segs.reversed() {
            switch seg {
            case .lineTo:
                out.append(.lineTo(p0x, p0y))
            case .curveTo(let x1, let y1, let x2, let y2, _, _):
                out.append(.curveTo(x1: x2, y1: y2, x2: x1, y2: y1, x: p0x, y: p0y))
            case .quadTo(let x1, let y1, _, _):
                out.append(.quadTo(x1: x1, y1: y1, x: p0x, y: p0y))
            default:
                break
            }
        }
        if sp.closed {
            out.append(.closePath)
        }
    }
    return out
}

func parsePathD(_ d: String) -> [PathCommand] { readPathD(d).segments }

/// The segments before the first fault, and whether there is no fault: the text is
/// one whole path, or no text at all.
private func readPathD(_ d: String) -> (segments: [PathCommand], whole: Bool) {
    var cur = PathCursor(d)
    cur.skipWsp()
    guard let first = cur.peek, first == 77 || first == 109 else { return ([], cur.peek == nil) }

    var commands: [PathCommand] = []
    var curX = 0.0, curY = 0.0
    var startX = 0.0, startY = 0.0
    var command: UInt8 = 0

    func update(_ x: Double, _ y: Double) { curX = x; curY = y }

    // A command is said once for all the segments that follow it, and the
    // numbers after a move draw lines.
    while let c = cur.peek {
        if isPathCmd(c) {
            command = c
            cur.i += 1
            cur.skipWsp()
        } else if command == 0 || command == 90 || command == 122 {
            return (plainSegments(commands), false)
        }
        switch command {
        case 77: // M
            guard let x = cur.nextNum(), let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.moveTo(toPt(x), toPt(y)))
            update(x, y); startX = x; startY = y
            command = 76 // L
        case 109: // m
            guard let dx = cur.nextNum(), let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let x = curX + dx, y = curY + dy
            commands.append(.moveTo(toPt(x), toPt(y)))
            update(x, y); startX = x; startY = y
            command = 108 // l
        case 76: // L
            guard let x = cur.nextNum(), let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.lineTo(toPt(x), toPt(y)))
            update(x, y)
        case 108: // l
            guard let dx = cur.nextNum(), let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let x = curX + dx, y = curY + dy
            commands.append(.lineTo(toPt(x), toPt(y)))
            update(x, y)
        case 72: // H
            guard let x = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.lineTo(toPt(x), toPt(curY)))
            curX = x
        case 104: // h
            guard let dx = cur.nextNum() else { return (plainSegments(commands), false) }
            let x = curX + dx
            commands.append(.lineTo(toPt(x), toPt(curY)))
            curX = x
        case 86: // V
            guard let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.lineTo(toPt(curX), toPt(y)))
            curY = y
        case 118: // v
            guard let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let y = curY + dy
            commands.append(.lineTo(toPt(curX), toPt(y)))
            curY = y
        case 67: // C
            guard let x1 = cur.nextNum(), let y1 = cur.nextNum(),
                  let x2 = cur.nextNum(), let y2 = cur.nextNum(),
                  let x = cur.nextNum(), let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.curveTo(x1: toPt(x1), y1: toPt(y1), x2: toPt(x2), y2: toPt(y2), x: toPt(x), y: toPt(y)))
            update(x, y)
        case 99: // c
            guard let dx1 = cur.nextNum(), let dy1 = cur.nextNum(),
                  let dx2 = cur.nextNum(), let dy2 = cur.nextNum(),
                  let dx = cur.nextNum(), let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let x1 = curX + dx1, y1 = curY + dy1
            let x2 = curX + dx2, y2 = curY + dy2
            let x = curX + dx, y = curY + dy
            commands.append(.curveTo(x1: toPt(x1), y1: toPt(y1), x2: toPt(x2), y2: toPt(y2), x: toPt(x), y: toPt(y)))
            update(x, y)
        case 83: // S
            guard let x2 = cur.nextNum(), let y2 = cur.nextNum(),
                  let x = cur.nextNum(), let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.smoothCurveTo(x2: toPt(x2), y2: toPt(y2), x: toPt(x), y: toPt(y)))
            update(x, y)
        case 115: // s
            guard let dx2 = cur.nextNum(), let dy2 = cur.nextNum(),
                  let dx = cur.nextNum(), let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let x2 = curX + dx2, y2 = curY + dy2
            let x = curX + dx, y = curY + dy
            commands.append(.smoothCurveTo(x2: toPt(x2), y2: toPt(y2), x: toPt(x), y: toPt(y)))
            update(x, y)
        case 81: // Q
            guard let x1 = cur.nextNum(), let y1 = cur.nextNum(),
                  let x = cur.nextNum(), let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.quadTo(x1: toPt(x1), y1: toPt(y1), x: toPt(x), y: toPt(y)))
            update(x, y)
        case 113: // q
            guard let dx1 = cur.nextNum(), let dy1 = cur.nextNum(),
                  let dx = cur.nextNum(), let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let x1 = curX + dx1, y1 = curY + dy1
            let x = curX + dx, y = curY + dy
            commands.append(.quadTo(x1: toPt(x1), y1: toPt(y1), x: toPt(x), y: toPt(y)))
            update(x, y)
        case 84: // T
            guard let x = cur.nextNum(), let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.smoothQuadTo(toPt(x), toPt(y)))
            update(x, y)
        case 116: // t
            guard let dx = cur.nextNum(), let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let x = curX + dx, y = curY + dy
            commands.append(.smoothQuadTo(toPt(x), toPt(y)))
            update(x, y)
        case 65: // A
            guard let rx = cur.nextNum(), let ry = cur.nextNum(),
                  let rot = cur.nextNum(),
                  let large = cur.nextFlag(), let sweep = cur.nextFlag(),
                  let x = cur.nextNum(), let y = cur.nextNum() else { return (plainSegments(commands), false) }
            commands.append(.arcTo(rx: toPt(rx), ry: toPt(ry), rotation: rot, largeArc: large, sweep: sweep, x: toPt(x), y: toPt(y)))
            update(x, y)
        case 97: // a
            guard let rx = cur.nextNum(), let ry = cur.nextNum(),
                  let rot = cur.nextNum(),
                  let large = cur.nextFlag(), let sweep = cur.nextFlag(),
                  let dx = cur.nextNum(), let dy = cur.nextNum() else { return (plainSegments(commands), false) }
            let x = curX + dx, y = curY + dy
            commands.append(.arcTo(rx: toPt(rx), ry: toPt(ry), rotation: rot, largeArc: large, sweep: sweep, x: toPt(x), y: toPt(y)))
            update(x, y)
        case 90, 122: // Z, z
            commands.append(.closePath)
            curX = startX; curY = startY
        default:
            return (plainSegments(commands), false)
        }
    }
    return (plainSegments(commands), true)
}

/// The number `name` says. `inf` and `nan` parse, and a size without an end is no
/// size, so they are as if the file did not say it.
/// SVG/CSS ASCII whitespace: space, tab, line feed, form feed, carriage return.
/// Non-ASCII whitespace (e.g. U+00A0) makes a number unreadable in Chrome.
func trimSvgWs(_ s: String) -> String {
    let b = Array(s.utf8)
    func isWs(_ c: UInt8) -> Bool { c == 0x20 || c == 0x09 || c == 0x0A || c == 0x0C || c == 0x0D }
    var lo = 0
    var hi = b.count
    while lo < hi && isWs(b[lo]) { lo += 1 }
    while hi > lo && isWs(b[hi - 1]) { hi -= 1 }
    return String(decoding: b[lo..<hi], as: UTF8.self)
}

func isSvgWsChar(_ c: Character) -> Bool {
    !c.unicodeScalars.isEmpty && c.unicodeScalars.allSatisfy {
        let v = $0.value
        return v == 0x20 || v == 0x09 || v == 0x0A || v == 0x0C || v == 0x0D
    }
}

/// Split on SVG ASCII whitespace (space, tab, LF, FF, CR) and optionally `,` / `/`.
/// Operates on UTF-8 bytes so `\r\n` is split cleanly and U+00A0 is never a separator.
func splitSvgTokens(_ s: String, comma: Bool = false, slash: Bool = false) -> [String] {
    let b = Array(s.utf8)
    var out: [String] = []
    var start = 0
    var i = 0
    while i < b.count {
        let c = b[i]
        let sep = c == 0x20 || c == 0x09 || c == 0x0A || c == 0x0C || c == 0x0D
            || (comma && c == 0x2C) || (slash && c == 0x2F)
        if sep {
            if i > start { out.append(String(decoding: b[start..<i], as: UTF8.self)) }
            start = i + 1
        }
        i += 1
    }
    if i > start { out.append(String(decoding: b[start..<i], as: UTF8.self)) }
    return out
}

/// The four numbers of a `viewBox`, or `nil` when it cannot be read. Between
/// two numbers stands white space with at most one comma in it, or nothing
/// where the next number can only be the next number (`0-5`). Any other thing
/// in it, a fifth number too, makes the whole box unreadable, and so does a
/// size below zero: a browser draws as if there were no box. A browser draws
/// nothing at all in a box of size zero; an editor opens what is in it.
func parseViewBox(_ v: String) -> [Double]? {
    var left = SvgNumbers(trimSvgWs(v))
    var nums: [Double] = []
    for i in 0..<4 {
        if i > 0 { left.oneComma() }
        guard let n = left.nextHere() else { return nil }
        nums.append(n)
    }
    return (left.isDone && nums[2] > 0 && nums[3] > 0) ? nums : nil
}

/// Parse an untrimmed SVG/CSS finite ASCII number (`[+-]?([0-9]+(\.[0-9]+)?|\.[0-9]+)([eE][+-]?[0-9]+)?`).
/// A point wants a digit after it: `5.` is no number to a browser. The readers that find a
/// number inside a list or before a unit take the point too, and end here.
/// Rejects surrounding whitespace, underscores, non-ASCII digits, `NaN`, and `±inf`.
func parseSvgNumberStrict(_ s: String) -> Double? {
    let b = Array(s.utf8)
    let n = b.count
    var i = (n > 0 && (b[0] == 43 || b[0] == 45)) ? 1 : 0
    let intStart = i
    while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
    var any = i > intStart
    if i < n && b[i] == 46 {
        i += 1
        let fracStart = i
        while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
        guard i > fracStart else { return nil }
        any = true
    }
    guard any else { return nil }
    if i < n && (b[i] == 101 || b[i] == 69) {
        i += 1
        if i < n && (b[i] == 43 || b[i] == 45) { i += 1 }
        let expStart = i
        while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
        guard i > expStart else { return nil }
    }
    // The single `Double(_:)` backing the unified SVG number parser (above loop validates ASCII syntax).
    guard i == n, let v = Double(s), v.isFinite else { return nil }
    return v
}

/// Parse an SVG numeric attribute string: trims SVG ASCII whitespace ONLY and
/// applies ``parseSvgNumberStrict(_:)``.
func parseSvgNumber(_ s: String) -> Double? {
    parseSvgNumberStrict(trimSvgWs(s))
}

/// Parse an SVG number or percentage (`50%` → `0.5`). Space before `%` (`50 %`)
/// is rejected because the prefix is parsed without re-trimming.
func parseSvgNumberOrPct(_ s: String) -> Double? {
    let t = trimSvgWs(s)
    if t.hasSuffix("%") {
        return parseSvgNumberStrict(String(t.dropLast())).map { $0 / 100.0 }
    }
    return parseSvgNumberStrict(t)
}

private func attrF(_ node: XMLElement, _ name: String, _ def: Double = 0) -> Double {
    guard let s = node.attribute(forName: name)?.stringValue,
          let v = parseSvgNumber(s) else { return def }
    return v
}

/// User-visible name from inkscape:label (preferred) or <title> child.
/// nil → element is unnamed (UI shows <Type> fallback).
private func parseName(_ elem: XMLElement) -> String? {
    let label = elem.attribute(forName: "label")?.stringValue
              ?? elem.attribute(forName: "inkscape:label")?.stringValue
    if let label = label, !label.isEmpty {
        return label
    }
    if let title = elem.children?.first(where: { ($0 as? XMLElement)?.localName == "title" }) as? XMLElement,
       let text = title.stringValue, !text.isEmpty {
        return text
    }
    return nil
}

/// Stable element identity from the standard SVG `id` attribute.
/// Absent or empty → nil (the element has no id). Mirrors `parseName`:
/// reading a foreign `id` is fine, it just becomes our stable id.
private func parseId(_ elem: XMLElement) -> String? {
    guard let s = elem.attribute(forName: "id")?.stringValue, !s.isEmpty else {
        return nil
    }
    return s
}

/// Parse one SVG node into an Element, then apply the workspace-private
/// `jas:locked` flag written by `idLockAttrs`.
///
/// WHY THE FLAG IS APPLIED HERE AND NOT THREADED THROUGH THE ARMS. The body
/// below builds fourteen different structs, each with its own initializer and
/// its own `locked: Bool = false` default — the exact shape of the Swift
/// copy-site omission class, where a field added to thirteen arms and forgotten
/// in the fourteenth is a silent drop. `Element.withLocked` is ONE call whose
/// own switch the compiler already checks for exhaustiveness over all twelve
/// cases (and `LiveVariant.withLocked` over the four live kinds), so no arm can
/// be missed by construction. Rust reaches the same guarantee differently: its
/// reader funnels every kind through a single `parse_common`, which is where
/// `locked` was hard-coded `false` until 2026-07-28.
///
/// Only the exact string "true" locks: a foreign or malformed value must not
/// silently protect artwork the artist never protected. Mirrors Rust
/// `parse_common`.
private enum CachedObbAabb {
    case none
    case some(ObbAabb)
}

private final class MaskDefsState: @unchecked Sendable {
    var clipPaths: [String: XMLElement] = [:]
    var savedMasks: [String: XMLElement] = [:]
    var byId: [[UInt8]: XMLElement] = [:]
    var targetAabbs: [[UInt8]: CachedObbAabb] = [:]
    var visitingClips: Set<String> = []
    var visitingMasks: Set<String> = []
}
private enum SvgMaskDefs { @TaskLocal static var state: MaskDefsState? = nil }

/// True when `node` is a `<mask>` written by jas's own SVG writer (row 607 PR A):
/// either its `id` starts with `"jas-m"` or it carries any `jas:*` attribute.
/// Mirrors Rust `is_jas_saved_mask`.
private func isJasSavedMask(_ node: XMLElement) -> Bool {
    guard (node.localName ?? node.name ?? "") == "mask" else { return false }
    if let id = node.attribute(forName: "id")?.stringValue, id.hasPrefix("jas-m") {
        return true
    }
    return (node.attributes ?? []).contains { ($0.name ?? "").hasPrefix("jas:") }
}

private func collectMaskDefs(_ root: XMLElement, into state: MaskDefsState) {
    var stack: [XMLElement] = [root]
    while let node = stack.popLast() {
        let tag = node.localName ?? node.name ?? ""
        if let id = node.attribute(forName: "id")?.stringValue, !id.isEmpty {
            let idBytes = Array(id.utf8)
            if state.byId[idBytes] == nil { state.byId[idBytes] = node }
            if tag == "clipPath" {
                if state.clipPaths[id] == nil { state.clipPaths[id] = node }
            } else if tag == "mask" {
                if state.savedMasks[id] == nil { state.savedMasks[id] = node }
            }
        }
        if let children = node.children {
            for c in children.reversed() {
                if let el = c as? XMLElement { stack.append(el) }
            }
        }
    }
}

private func isClipChildHidden(_ node: XMLElement) -> Bool {
    let disp = cssAsciiLower(trimSvgWs(node.attribute(forName: "display")?.stringValue ?? ""))
    if disp == "none" { return true }
    let vis = cssAsciiLower(trimSvgWs(node.attribute(forName: "visibility")?.stringValue ?? ""))
    return vis == "hidden" || vis == "collapse"
}

private func makeEvenOddClipPath(_ points: [(Double, Double)], transform: Transform?, fill: Fill) -> Element {
    var cmds: [PathCommand] = [.moveTo(points[0].0, points[0].1)]
    for p in points.dropFirst() { cmds.append(.lineTo(p.0, p.1)) }
    cmds.append(.closePath)
    return .path(Path(d: cmds, fill: fill, stroke: nil, opacity: 1.0,
                      transform: transform, fillRule: .evenodd))
}

private func normalizeClipElement(_ elem: Element, clipRule: FillRule) -> Element {
    let white = Fill(color: .white, opacity: 1.0)
    switch elem {
    case .polygon(var v):
        if clipRule == .evenodd && v.points.count >= 2 {
            return makeEvenOddClipPath(v.points, transform: v.transform, fill: white)
        }
        v.fill = white; v.stroke = nil; v.fillGradient = nil; v.strokeGradient = nil
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .polygon(v)
    case .polyline(var v):
        if clipRule == .evenodd && v.points.count >= 2 {
            return makeEvenOddClipPath(v.points, transform: v.transform, fill: white)
        }
        v.fill = white; v.stroke = nil; v.fillGradient = nil; v.strokeGradient = nil
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .polyline(v)
    case .path(var v):
        v.fill = white; v.stroke = nil; v.fillGradient = nil; v.strokeGradient = nil
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.fillRule = clipRule; v.id = nil
        return .path(v)
    case .rect(var v):
        v.fill = white; v.stroke = nil; v.fillGradient = nil; v.strokeGradient = nil
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .rect(v)
    case .ellipse(var v):
        v.fill = white; v.stroke = nil; v.fillGradient = nil; v.strokeGradient = nil
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .ellipse(v)
    case .text(var v):
        v.fill = white; v.stroke = nil
        v.tspans = v.tspans.map { var t = $0; t.fill = nil; t.stroke = nil; return t }
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .text(v)
    case .textPath(var v):
        v.fill = white; v.stroke = nil
        v.tspans = v.tspans.map { var t = $0; t.fill = nil; t.stroke = nil; return t }
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .textPath(v)
    case .line(var v):
        v.stroke = nil; v.strokeGradient = nil
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .line(v)
    case .group(var v):
        v.children = v.children.map { normalizeClipElement($0, clipRule: clipRule) }
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .group(v)
    case .layer(var v):
        v.children = v.children.map { normalizeClipElement($0, clipRule: clipRule) }
        v.opacity = 1.0; v.visibility = .preview; v.blendMode = .normal; v.id = nil
        return .layer(v)
    case .live(.transformed(var t)):
        t.child = normalizeClipElement(t.child, clipRule: clipRule)
        t.opacity = 1.0; t.visibility = .preview; t.blendMode = .normal; t.id = nil
        return .live(.transformed(t))
    case .live(let lv):
        return .live(lv.withFill(white).withStroke(nil).withOpacity(1.0).withVisibility(.preview).withBlendMode(.normal).withId(nil))
    }
}

/// Lay `mask` over `subtree` in the space AROUND it. A mask that an element
/// holds is evaluated inside that element's own transform, and an element
/// holds only one mask: if `subtree` carries a mask, a transform, or is a
/// `TransformedElem` wrapper, wrap it in a plain group first.
private func maskOutside(_ subtree: Element, mask: Mask) -> Element {
    let isTransformed: Bool
    if case .live(.transformed) = subtree { isTransformed = true } else { isTransformed = false }
    if subtree.mask == nil && subtree.transform == nil && !isTransformed {
        return withMask(subtree, mask: mask)
    }
    return .group(Group(children: [subtree], mask: mask))
}

private func resolveClipPath(
    _ clipId: String, target: Element, targetObb: GradientBBox? = nil
) -> Mask? {
    guard let state = SvgMaskDefs.state,
          let cpNode = state.clipPaths[clipId],
          state.visitingClips.insert(clipId).inserted else { return nil }
    defer { state.visitingClips.remove(clipId) }

    let isObb = cpNode.attribute(forName: "clipPathUnits")?.stringValue == "objectBoundingBox"
    let outerRule: FillRule =
        (cpNode.attribute(forName: "clip-rule")?.stringValue.map { cssAsciiLower(trimSvgWs($0)) } == "evenodd")
        ? .evenodd : .nonzero
    // Parse `<clipPath transform="...">` in outer user units (Chrome-verified).
    let cpTransform = parseTransform(cpNode)

    func parseClipChildren() -> [Element] {
        var out: [Element] = []
        for case let child as XMLElement in cpNode.children ?? [] {
            if child.said(clipSkipAttr) != nil || isClipChildHidden(child) { continue }
            let childElems = (child.children ?? []).compactMap { $0 as? XMLElement }
            let ruleNode = (cssSame(child.localName ?? child.name ?? "", "g") && childElems.count == 1)
                ? childElems[0] : child
            let childRuleStr = ruleNode.attribute(forName: "clip-rule")?.stringValue.map {
                cssAsciiLower(trimSvgWs($0))
            }
            let rule: FillRule
            if let childRuleStr, cssSame(childRuleStr, "evenodd") { rule = .evenodd }
            else if let childRuleStr, cssSame(childRuleStr, "nonzero") { rule = .nonzero }
            else { rule = outerRule }
            guard let parsed = parseElement(child) else { continue }
            out.append(normalizeClipElement(parsed, clipRule: rule))
        }
        return out
    }

    let children: [Element] = isObb
        ? SvgImportUnit.$ptPerUnit.withValue(1.0) { parseClipChildren() }
        : parseClipChildren()

    let combinedTransform: Transform?
    if isObb {
        let (bx, by, bw, bh) = targetObb ?? objectBoundingBox(target)
        if !(bw > 0 && bh > 0) {
            return Mask(subtreeElement: .group(Group(children: [])),
                        clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil)
        }
        let bMat = Transform(a: bw, b: 0, c: 0, d: bh, e: bx, f: by)
        combinedTransform = cpTransform.map { $0.multiply(bMat) } ?? bMat
    } else {
        combinedTransform = cpTransform
    }

    var subtree: Element
    if children.isEmpty {
        subtree = .group(Group(children: [], transform: combinedTransform))
    } else if children.count == 1 && combinedTransform == nil {
        subtree = children[0]
    } else {
        subtree = .group(Group(children: children, transform: combinedTransform))
    }

    // Clip-of-a-clip: `<clipPath id="c2" clip-path="url(#c1)">` intersects c2 with c1.
    if let parentVal = cpNode.attribute(forName: "clip-path")?.stringValue,
       let parentCid = clipPathUrlId(parentVal),
       let parentMask = resolveClipPath(parentCid, target: target, targetObb: targetObb) {
        subtree = maskOutside(subtree, mask: parentMask)
    }

    return Mask(subtreeElement: subtree, clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil)
}

private func recolorAlphaMaskElement(_ elem: Element) -> Element {
    func whitenFill(_ f: Fill?) -> Fill? {
        guard let f else { return nil }
        let (_, _, _, a) = f.color.toRgba()
        return Fill(color: Color(r: 1.0, g: 1.0, b: 1.0, a: a), opacity: f.opacity)
    }
    func whitenStroke(_ s: Stroke?) -> Stroke? {
        guard let s else { return nil }
        let (_, _, _, a) = s.color.toRgba()
        return Stroke(
            color: Color(r: 1.0, g: 1.0, b: 1.0, a: a),
            width: s.width, linecap: s.linecap, linejoin: s.linejoin,
            miterLimit: s.miterLimit, align: s.align,
            dashPattern: s.dashPattern, dashOffset: s.dashOffset, dashAlignAnchors: s.dashAlignAnchors,
            startArrow: s.startArrow, endArrow: s.endArrow,
            startArrowScale: s.startArrowScale, endArrowScale: s.endArrowScale,
            arrowAlign: s.arrowAlign, opacity: s.opacity
        )
    }
    func whitenGradient(_ g: Gradient?) -> Gradient? {
        guard var copy = g else { return nil }
        copy.stops = copy.stops.map {
            GradientStop(color: "#ffffff", opacity: $0.opacity, location: $0.location, midpointToNext: $0.midpointToNext)
        }
        copy.nodes = copy.nodes.map {
            GradientNode(x: $0.x, y: $0.y, color: "#ffffff", opacity: $0.opacity, spread: $0.spread)
        }
        return copy
    }
    switch elem {
    case .group(var v):
        v.blendMode = .normal
        v.children = v.children.map(recolorAlphaMaskElement)
        return .group(v)
    case .layer(var v):
        v.blendMode = .normal
        v.children = v.children.map(recolorAlphaMaskElement)
        return .layer(v)
    case .rect(var v):
        v.fill = whitenFill(v.fill); v.stroke = whitenStroke(v.stroke)
        v.fillGradient = whitenGradient(v.fillGradient); v.strokeGradient = whitenGradient(v.strokeGradient)
        v.blendMode = .normal
        return .rect(v)
    case .ellipse(var v):
        v.fill = whitenFill(v.fill); v.stroke = whitenStroke(v.stroke)
        v.fillGradient = whitenGradient(v.fillGradient); v.strokeGradient = whitenGradient(v.strokeGradient)
        v.blendMode = .normal
        return .ellipse(v)
    case .path(var v):
        v.fill = whitenFill(v.fill); v.stroke = whitenStroke(v.stroke)
        v.fillGradient = whitenGradient(v.fillGradient); v.strokeGradient = whitenGradient(v.strokeGradient)
        v.blendMode = .normal
        return .path(v)
    case .polygon(var v):
        v.fill = whitenFill(v.fill); v.stroke = whitenStroke(v.stroke)
        v.fillGradient = whitenGradient(v.fillGradient); v.strokeGradient = whitenGradient(v.strokeGradient)
        v.blendMode = .normal
        return .polygon(v)
    case .polyline(var v):
        v.fill = whitenFill(v.fill); v.stroke = whitenStroke(v.stroke)
        v.fillGradient = whitenGradient(v.fillGradient); v.strokeGradient = whitenGradient(v.strokeGradient)
        v.blendMode = .normal
        return .polyline(v)
    case .line(var v):
        v.stroke = whitenStroke(v.stroke); v.strokeGradient = whitenGradient(v.strokeGradient)
        v.blendMode = .normal
        return .line(v)
    case .text(var v):
        v.fill = whitenFill(v.fill); v.stroke = whitenStroke(v.stroke)
        v.blendMode = .normal
        v.tspans = v.tspans.map { ts in
            var copy = ts
            if case .paint(let f) = copy.fill, let wf = whitenFill(f) { copy.fill = .paint(wf) }
            if case .paint(let s) = copy.stroke, let ws = whitenStroke(s) { copy.stroke = .paint(ws) }
            return copy
        }
        return .text(v)
    case .textPath(var v):
        v.fill = whitenFill(v.fill); v.stroke = whitenStroke(v.stroke)
        v.blendMode = .normal
        v.tspans = v.tspans.map { ts in
            var copy = ts
            if case .paint(let f) = copy.fill, let wf = whitenFill(f) { copy.fill = .paint(wf) }
            if case .paint(let s) = copy.stroke, let ws = whitenStroke(s) { copy.stroke = .paint(ws) }
            return copy
        }
        return .textPath(v)
    case .live:
        return elem
    }
}

private func maskHasAlphaType(_ node: XMLElement) -> Bool {
    node.attribute(forName: "mask-type")?.stringValue.map({ cssAsciiLower(trimSvgWs($0)) }) == "alpha"
}

private func maskLayerTokens(_ raw: String) -> ([String], Bool) {
    let s = trimSvgWs(cssCloseOpenEof(stripCssComments(raw)))
    if s.isEmpty { return ([], false) }
    let bytes = Array(s.utf8)
    var depth = 0
    var inQ: UInt8? = nil
    var tok: [UInt8] = []
    var tokens: [String] = []
    var hasComma = false
    var i = 0
    while i < bytes.count {
        let ch = bytes[i]
        if let q = inQ {
            if ch == 92 && i + 1 < bytes.count {
                tok.append(bytes[i])
                tok.append(bytes[i + 1])
                i += 2
                continue
            }
            if ch == q { inQ = nil }
            tok.append(ch)
        } else if ch == 92 && i + 1 < bytes.count {
            tok.append(bytes[i])
            tok.append(bytes[i + 1])
            i += 2
            continue
        } else if ch == 39 || ch == 34 {
            inQ = ch
            tok.append(ch)
        } else if ch == 40 {
            depth += 1
            tok.append(ch)
        } else if ch == 41 {
            if depth > 0 { depth -= 1 }
            tok.append(ch)
            if depth == 0 {
                tokens.append(String(decoding: tok, as: UTF8.self))
                tok.removeAll(keepingCapacity: true)
            }
        } else if ch == 44 && depth == 0 {
            hasComma = true
            break
        } else if ch == 47 && depth == 0 {
            if !tok.isEmpty {
                tokens.append(String(decoding: tok, as: UTF8.self))
                tok.removeAll(keepingCapacity: true)
            }
            tokens.append("/")
        } else if (ch == 32 || ch == 9 || ch == 10 || ch == 13 || ch == 12) && depth == 0 {
            if !tok.isEmpty {
                tokens.append(String(decoding: tok, as: UTF8.self))
                tok.removeAll(keepingCapacity: true)
            }
        } else {
            tok.append(ch)
        }
        i += 1
    }
    if !tok.isEmpty {
        tokens.append(String(decoding: tok, as: UTF8.self))
    }
    return (tokens, hasComma)
}

private let cssMaskImgFuncs: [String] = [
    "url(", "linear-gradient(", "radial-gradient(", "conic-gradient(",
    "repeating-linear-gradient(", "repeating-radial-gradient(",
    "repeating-conic-gradient(", "image-set(", "cross-fade(", "element(", "image(",
]
private let cssMaskModes: Set<String> = ["alpha", "luminance", "match-source"]
private let cssMaskComps: Set<String> = ["add", "subtract", "intersect", "exclude"]
private let cssMaskRepeats: Set<String> = ["repeat-x", "repeat-y", "repeat", "space", "round", "no-repeat"]
private let cssMaskBoxes: Set<String> = [
    "content-box", "padding-box", "border-box", "fill-box", "stroke-box",
    "view-box", "no-clip",
]
private let cssMaskPosSize: Set<String> = ["left", "right", "top", "bottom", "center", "auto", "cover", "contain", "/"]
private let cssMaskLenUnits: Set<String> = [
    "%", "px", "pt", "pc", "mm", "cm", "in", "q",
    "em", "ex", "rem", "ch", "cap", "ic", "lh", "rlh",
    "vw", "vh", "vi", "vb", "vmin", "vmax",
    "svw", "svh", "lvw", "lvh", "dvw", "dvh",
    "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
]
private let cssTextTransformWords: Set<String> = [
    "none", "uppercase", "lowercase", "capitalize", "full-width", "full-size-kana",
]

private func cssMaskIsLenPct(_ tok: String, allowUnitless: Bool = false) -> Bool {
    let low = cssAsciiLower(tok)
    if ["calc(", "min(", "max(", "clamp("].contains(where: { low.hasPrefix($0) }) && low.hasSuffix(")") {
        if allowUnitless { return true }
        return evalCssCalc(low, mode: .length, whole: 100.0, font: 16.0, rootFont: 16.0, rootVw: 100.0, rootVh: 100.0, allowUnitless: false, allowPct: true, pctAsNumber: false) != nil
    }
    let bytes = Array(low.utf8)
    var i = 0
    let n = bytes.count
    if i < n && (bytes[i] == 43 || bytes[i] == 45) { i += 1 }
    var intDig = false
    while i < n && bytes[i] >= 48 && bytes[i] <= 57 { intDig = true; i += 1 }
    var fracDig = false
    if i < n && bytes[i] == 46 {
        i += 1
        while i < n && bytes[i] >= 48 && bytes[i] <= 57 { fracDig = true; i += 1 }
        if !fracDig { return false }
    }
    if !(intDig || fracDig) { return false }
    if i < n && bytes[i] == 101 {
        var j = i + 1
        if j < n && (bytes[j] == 43 || bytes[j] == 45) { j += 1 }
        var k = j
        while k < n && bytes[k] >= 48 && bytes[k] <= 57 { k += 1 }
        if k > j { i = k }
    }
    let unit = String(decoding: bytes[i..<n], as: UTF8.self)
    if unit.isEmpty {
        if allowUnitless { return true }
        let numStr = String(decoding: bytes[0..<i], as: UTF8.self)
        return Double(numStr) == 0.0
    }
    return cssMaskLenUnits.contains(unit)
}

private func cssMaskIsNegLen(_ tok: String) -> Bool {
    let low = cssAsciiLower(tok)
    guard low.hasPrefix("-") else { return false }
    let bytes = Array(low.utf8)
    var i = 1
    let n = bytes.count
    while i < n && ((bytes[i] >= 48 && bytes[i] <= 57) || bytes[i] == 46) { i += 1 }
    if i < n && bytes[i] == 101 {
        var j = i + 1
        if j < n && (bytes[j] == 43 || bytes[j] == 45) { j += 1 }
        var k = j
        while k < n && bytes[k] >= 48 && bytes[k] <= 57 { k += 1 }
        if k > j { i = k }
    }
    let numStr = String(decoding: bytes[0..<i], as: UTF8.self)
    return (Double(numStr) ?? 0.0) < 0.0
}

private func clipPathUrlId(_ raw: String) -> String? {
    guard isValidCssClipPath(raw) else { return nil }
    return paintUrlId(raw)
}

private let cssClipBoxWords: Set<String> = [
    "border-box", "padding-box", "content-box", "margin-box",
    "fill-box", "stroke-box", "view-box",
]
private let cssClipShapeFuncs: [String] = [
    "path(", "circle(", "ellipse(", "inset(", "polygon(", "rect(", "xywh(", "shape(",
]

private func isValidCssClipPath(_ raw: String) -> Bool {
    let s = trimSvgWs(cssCloseOpenEof(stripCssComments(raw)))
    if s.isEmpty { return false }
    if cssAsciiLower(s) == "none" { return true }
    let bytes = Array(s.utf8)
    var depth = 0
    var inQ: UInt8? = nil
    var i = 0
    while i < bytes.count {
        let ch = bytes[i]
        if let q = inQ {
            if ch == 92 && i + 1 < bytes.count { i += 2; continue }
            if ch == q { inQ = nil }
        } else if ch == 92 && i + 1 < bytes.count {
            i += 2
            continue
        } else if ch == 39 || ch == 34 {
            inQ = ch
        } else if ch == 40 {
            depth += 1
        } else if ch == 41 {
            if depth == 0 { return false }
            depth -= 1
        } else if ch == 44 && depth == 0 {
            return false
        }
        i += 1
    }
    if depth != 0 || inQ != nil { return false }
    let (toks, _) = maskLayerTokens(s)
    if toks.isEmpty { return false }
    if toks.count == 1 && cssAsciiLower(toks[0]).hasPrefix("url(") && toks[0].hasSuffix(")") {
        return true
    }
    if toks.count > 2 { return false }
    var nBox = 0, nShape = 0
    for t in toks {
        let low = cssAsciiLower(t)
        if cssClipBoxWords.contains(low) {
            nBox += 1
            if nBox > 1 { return false }
        } else if cssClipShapeFuncs.contains(where: { low.hasPrefix($0) }) && t.hasSuffix(")") {
            nShape += 1
            if nShape > 1 { return false }
        } else {
            return false
        }
    }
    return true
}

private func isValidCssMaskValue(_ raw: String, allowUnitless: Bool = false) -> Bool {
    let s = trimSvgWs(cssCloseOpenEof(stripCssComments(raw)))
    if s.isEmpty { return false }
    let bytes = Array(s.utf8)
    var layers: [String] = []
    var depth = 0
    var inQ: UInt8? = nil
    var start = 0
    var i = 0
    while i < bytes.count {
        let ch = bytes[i]
        if let q = inQ {
            if ch == 92 && i + 1 < bytes.count { i += 2; continue }
            if ch == q { inQ = nil }
        } else if ch == 92 && i + 1 < bytes.count {
            i += 2
            continue
        } else if ch == 39 || ch == 34 {
            inQ = ch
        } else if ch == 40 {
            depth += 1
        } else if ch == 41 {
            if depth == 0 { return false }
            depth -= 1
        } else if ch == 44 && depth == 0 {
            layers.append(String(decoding: bytes[start..<i], as: UTF8.self))
            start = i + 1
        }
        i += 1
    }
    if depth != 0 || inQ != nil { return false }
    layers.append(String(decoding: bytes[start..<bytes.count], as: UTF8.self))
    let posKw: Set<String> = ["left", "right", "top", "bottom", "center"]
    let sizeKw: Set<String> = ["auto", "cover", "contain"]
    for layer in layers {
        let (toks, _) = maskLayerTokens(layer)
        if toks.isEmpty { return false }
        var nRef = 0, nMode = 0, nComp = 0, nBox = 0, nNoClip = 0
        var repToks: [String] = []
        var posToks: [String] = []
        var sizeToks: [String] = []
        var seenSlash = false
        var inPosSize = false
        var posSizeClosed = false
        for t in toks {
            let low = cssAsciiLower(t)
            let isPosKw = posKw.contains(low)
            let isSizeKw = sizeKw.contains(low)
            let isLen = cssMaskIsLenPct(t, allowUnitless: allowUnitless)
            let isPs = low == "/" || isPosKw || isSizeKw || isLen
            if !isPs && inPosSize {
                posSizeClosed = true
                inPosSize = false
            }
            if low == "none" || (cssMaskImgFuncs.contains(where: { low.hasPrefix($0) }) && t.hasSuffix(")")) {
                nRef += 1
                if nRef > 1 { return false }
            } else if cssMaskModes.contains(low) {
                nMode += 1
                if nMode > 1 { return false }
            } else if cssMaskComps.contains(low) {
                nComp += 1
                if nComp > 1 { return false }
            } else if cssMaskRepeats.contains(low) {
                repToks.append(low)
                if repToks.count > 2 { return false }
            } else if cssMaskBoxes.contains(low) {
                nBox += 1
                if nBox > 2 { return false }
                if low == "no-clip" {
                    nNoClip += 1
                    if nNoClip > 1 { return false }
                }
            } else if isPs {
                if posSizeClosed { return false }
                inPosSize = true
                if low == "/" {
                    if seenSlash || posToks.isEmpty { return false }
                    seenSlash = true
                } else if seenSlash {
                    if isSizeKw || isLen {
                        sizeToks.append(low)
                    } else {
                        return false
                    }
                } else {
                    if isSizeKw { return false }
                    posToks.append(low)
                }
            } else {
                return false
            }
        }
        if repToks.count > 1 && (repToks.contains("repeat-x") || repToks.contains("repeat-y")) {
            return false
        }
        if seenSlash {
            if sizeToks.isEmpty || sizeToks.count > 2 { return false }
            if sizeToks.count > 1 && (sizeToks.contains("cover") || sizeToks.contains("contain")) {
                return false
            }
            if sizeToks.contains(where: { !sizeKw.contains($0) && cssMaskIsNegLen($0) }) {
                return false
            }
        }
        if !posToks.isEmpty {
            let m = posToks.count
            if m > 4 { return false }
            let isH: (String) -> Bool = { $0 == "left" || $0 == "right" }
            let isV: (String) -> Bool = { $0 == "top" || $0 == "bottom" }
            let isPosLen: (String) -> Bool = { !posKw.contains($0) }
            if m == 2 {
                let (a, b) = (posToks[0], posToks[1])
                let ok2 = ((isH(a) || a == "center" || isPosLen(a)) && (isV(b) || b == "center" || isPosLen(b)))
                    || (isV(a) && (isH(b) || b == "center"))
                    || (a == "center" && isH(b))
                if !ok2 { return false }
            } else if m == 3 {
                let (a, b, c) = (posToks[0], posToks[1], posToks[2])
                let ok3 = (isH(a) && isPosLen(b) && (isV(c) || c == "center"))
                    || (isV(a) && isPosLen(b) && (isH(c) || c == "center"))
                    || ((isH(a) || a == "center") && isV(b) && isPosLen(c))
                    || ((isV(a) || a == "center") && isH(b) && isPosLen(c))
                if !ok3 { return false }
            } else if m == 4 {
                let (a, b, c, d) = (posToks[0], posToks[1], posToks[2], posToks[3])
                let ok4 = isPosLen(b) && isPosLen(d) && ((isH(a) && isV(c)) || (isV(a) && isH(c)))
                if !ok4 { return false }
            }
        }
    }
    return true
}

private func maskShorthandMode(_ raw: String) -> String? {
    guard isValidCssMaskValue(raw, allowUnitless: true) else { return nil }
    let (tokens, _) = maskLayerTokens(raw)
    for t in tokens {
        let low = cssAsciiLower(t)
        if cssMaskModes.contains(low) {
            return low
        }
    }
    return nil
}

private func maskUrlId(_ raw: String) -> String? {
    guard isValidCssMaskValue(raw, allowUnitless: true) else { return nil }
    let (tokens, _) = maskLayerTokens(raw)
    var found: String? = nil
    for tok in tokens {
        if cssAsciiLower(tok).hasPrefix("url(") {
            if found != nil { return nil }
            guard let uid = paintUrlId(tok) else { return nil }
            found = uid
        }
    }
    return found
}

private func resolveMaskCropRect(
    _ mNode: XMLElement, target: Element, targetObb: GradientBBox? = nil
) -> (Double, Double, Double, Double)? {
    let usu = mNode.attribute(forName: "maskUnits")?.stringValue == "userSpaceOnUse"
    // `settlePlace` made each one a number.
    func at(_ k: String) -> Double { mNode.attribute(forName: k)?.stringValue.flatMap(parseSvgNumberStrict) ?? 0 }
    let x = at("x"), y = at("y"), w = at("width"), h = at("height")
    let (rx, ry, rw, rh): (Double, Double, Double, Double)
    if usu {
        (rx, ry, rw, rh) = (toPt(x), toPt(y), toPt(w), toPt(h))
    } else {
        let (bx, by, bw, bh) = targetObb ?? objectBoundingBox(target)
        (rx, ry, rw, rh) = (bx + x * bw, by + y * bh, w * bw, h * bh)
    }
    // A region with no width or no height, or less than none, shows nothing of what it masks.
    return (rw > 0 && rh > 0) ? (rx, ry, rw, rh) : (rx, ry, 0, 0)
}

private func transformedElementBounds(_ elem: Element) -> (Double, Double, Double, Double) {
    let b = elem.bounds
    guard let t = elem.transform else { return (b.x, b.y, max(b.width, 0), max(b.height, 0)) }
    let corners = [(b.x, b.y), (b.x + b.width, b.y), (b.x, b.y + b.height), (b.x + b.width, b.y + b.height)]
    var x0 = Double.infinity, y0 = Double.infinity, x1 = -Double.infinity, y1 = -Double.infinity
    for (x, y) in corners {
        let wx = t.a * x + t.c * y + t.e
        let wy = t.b * x + t.d * y + t.f
        x0 = min(x0, wx); y0 = min(y0, wy)
        x1 = max(x1, wx); y1 = max(y1, wy)
    }
    return (x0, y0, max(x1 - x0, 0), max(y1 - y0, 0))
}

private func resolveMaskNode(
    _ maskId: String, target: Element, forceDisabled: Bool, maskMode: String? = nil, targetObb: GradientBBox? = nil
) -> Mask? {
    guard let state = SvgMaskDefs.state,
          let mNode = state.savedMasks[maskId],
          state.visitingMasks.insert(maskId).inserted else { return nil }
    defer { state.visitingMasks.remove(maskId) }

    if forceDisabled || isJasSavedMask(mNode) {
        func collectJasMaskChildren(_ node: XMLElement, into out: inout [Element]) {
            for case let child as XMLElement in node.children ?? [] {
                switch child.attribute(forName: "data-jas-mask-helper")?.stringValue.map(trimSvgWs) {
                case "ground", "bbox": continue
                case "subtree", "unlink": collectJasMaskChildren(child, into: &out)
                default:
                    if let parsed = parseElement(child) { out.append(parsed) }
                }
            }
        }
        var children: [Element] = []
        collectJasMaskChildren(mNode, into: &children)
        let subtree: Element = children.count == 1 ? children[0] : .group(Group(children: children))
        let clip = mNode.attribute(forName: "jas:clip")?.stringValue != "false"
        let invert = mNode.attribute(forName: "jas:invert")?.stringValue == "true"
        let disabled = forceDisabled || (mNode.attribute(forName: "jas:disabled")?.stringValue == "true")
        let linked = mNode.attribute(forName: "jas:linked")?.stringValue != "false"
        let unlinkTransform = parseMatrixAttr(mNode, "jas:unlink-transform")
        return Mask(subtreeElement: subtree, clip: clip, invert: invert, disabled: disabled, linked: linked, unlinkTransform: unlinkTransform)
    }

    // External SVG `<mask>` (row 607 PR B). Per SVG 1.1 §14.4 (and verified in
    // Chrome), `<mask>` itself does not take a `transform` attribute; child
    // elements inside `<mask>` carry their own transforms.
    let isObb = mNode.attribute(forName: "maskContentUnits")?.stringValue == "objectBoundingBox"
    let combinedTransform: Transform?
    if isObb {
        let (bx, by, bw, bh) = targetObb ?? objectBoundingBox(target)
        if !(bw > 0 && bh > 0) {
            return Mask(subtreeElement: .group(Group(children: [])),
                        clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil)
        }
        combinedTransform = Transform(a: bw, b: 0, c: 0, d: bh, e: bx, f: by)
    } else {
        combinedTransform = nil
    }

    let alphaType: Bool
    if maskMode == "alpha" {
        alphaType = true
    } else if maskMode == "luminance" {
        alphaType = false
    } else {
        alphaType = maskHasAlphaType(mNode)
    }
    func parseMaskChildren() -> [Element] {
        var out: [Element] = []
        for case let child as XMLElement in mNode.children ?? [] {
            if isClipChildHidden(child) { continue }
            guard let parsed = parseElement(child) else { continue }
            if parsed.visibility == .invisible { continue }
            out.append(alphaType ? recolorAlphaMaskElement(parsed) : parsed)
        }
        return out
    }
    let children: [Element] = isObb
        ? SvgImportUnit.$ptPerUnit.withValue(1.0) { parseMaskChildren() }
        : parseMaskChildren()

    var subtree: Element
    if children.isEmpty {
        subtree = .group(Group(children: [], transform: combinedTransform))
    } else if children.count == 1 && combinedTransform == nil {
        subtree = children[0]
    } else {
        subtree = .group(Group(children: children, transform: combinedTransform))
    }

    if let (rx, ry, rw, rh) = resolveMaskCropRect(mNode, target: target, targetObb: targetObb) {
        let (sx, sy, sw, sh) = transformedElementBounds(subtree)
        if rx > sx + 1e-3 || ry > sy + 1e-3 || rx + rw < sx + sw - 1e-3 || ry + rh < sy + sh - 1e-3 {
            let cropMask = Mask(
                subtreeElement: .rect(Rect(x: rx, y: ry, width: rw, height: rh, fill: Fill(color: .white))),
                clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil
            )
            subtree = maskOutside(subtree, mask: cropMask)
        }
    }

    return Mask(subtreeElement: subtree, clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil)
}

private func stripOuterPropsForMaskWrapper(_ elem: Element) -> (inner: Element, transform: Transform?, opacity: Double, blendMode: BlendMode, visibility: Visibility) {
    let t = elem.transform
    let op = elem.opacity
    let bm = elem.blendMode
    let vis = elem.visibility
    let inner: Element
    switch elem {
    case .line(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .line(v)
    case .rect(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .rect(v)
    case .ellipse(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .ellipse(v)
    case .polyline(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .polyline(v)
    case .polygon(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .polygon(v)
    case .path(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .path(v)
    case .text(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .text(v)
    case .textPath(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .textPath(v)
    case .group(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .group(v)
    case .layer(var v): v.transform = nil; v.opacity = 1.0; v.blendMode = .normal; v.visibility = .preview; inner = .layer(v)
    case .live(let lv): inner = .live(lv.withTransform(nil).withOpacity(1.0).withBlendMode(.normal).withVisibility(.preview))
    }
    return (inner, t, op, bm, vis)
}

private func maxTransformScale(_ tf: Transform?) -> Double {
    guard let t = tf else { return 1.0 }
    return max(hypot(t.a, t.b), hypot(t.c, t.d))
}

private func maxStrokePad(_ elem: Element) -> Double {
    let ownPad = elem.stroke.map { s -> Double in
        let half = s.width * 0.5
        switch s.linejoin {
        case .miter: return half * max(s.miterLimit, 1.0)
        case .round, .bevel: return half
        }
    } ?? 0.0
    let childPad: Double
    switch elem {
    case .group(let g):
        childPad = g.children.reduce(0.0) { max($0, maxStrokePad($1)) }
    case .layer(let l):
        childPad = l.children.reduce(0.0) { max($0, maxStrokePad($1)) }
    case .live(.transformed(let t)):
        childPad = maxStrokePad(t.child) * maxTransformScale(t.matrix)
    case .line, .rect, .ellipse, .polyline, .polygon, .path, .text, .textPath, .live:
        childPad = 0.0
    }
    return max(ownPad, childPad) * maxTransformScale(elem.transform)
}

private func elementFitsInRect(_ elem: Element, rx: Double, ry: Double, rw: Double, rh: Double) -> Bool {
    func childFits(_ c: Element) -> Bool {
        let (x, y, w, h) = transformedElementBounds(c)
        let pad = maxStrokePad(c)
        return x.isFinite && y.isFinite && w.isFinite && h.isFinite
            && x - pad >= rx && y - pad >= ry
            && x + w + pad <= rx + rw && y + h + pad <= ry + rh
    }
    switch elem {
    case .group(let g): return g.children.allSatisfy(childFits)
    case .layer(let l): return l.children.allSatisfy(childFits)
    default: return childFits(elem)
    }
}

func softSymbolCrossesViewport(_ node: XMLElement, wide: Double, tall: Double) -> Bool {
    guard let elem = parseElement(node) else { return false }
    return !elementFitsInRect(elem, rx: 0.0, ry: 0.0, rw: toPt(wide), rh: toPt(tall))
}

private func clipPathHasUrl(_ raw: String) -> Bool {
    guard isValidCssClipPath(raw) else { return false }
    let s = trimSvgWs(cssCloseOpenEof(stripCssComments(raw)))
    return cssAsciiLower(s).hasPrefix("url(") && s.hasSuffix(")")
}

private func maskHasUrl(_ raw: String) -> Bool {
    guard isValidCssMaskValue(raw, allowUnitless: true) else { return false }
    let s = trimSvgWs(stripCssComments(raw))
    if s.isEmpty || cssAsciiLower(s) == "none" { return false }
    for layer in unreadSplitTopLevelCommas(s) {
        let (tokens, _) = maskLayerTokens(layer)
        if tokens.contains(where: { cssAsciiLower($0).hasPrefix("url(") && $0.hasSuffix(")") }) {
            return true
        }
    }
    return false
}

private func elemHasBlending(_ elem: Element) -> Bool {
    if elem.blendMode != .normal { return true }
    switch elem {
    case .group(let g): return g.children.contains(where: elemHasBlending)
    case .layer(let l): return l.children.contains(where: elemHasBlending)
    case .live(.transformed(let t)): return elemHasBlending(t.child)
    default: return false
    }
}

private func hasUnresolvedBoundsElem(_ elem: Element) -> Bool {
    switch elem {
    case .group(let g): return g.children.contains(where: hasUnresolvedBoundsElem)
    case .layer(let l): return l.children.contains(where: hasUnresolvedBoundsElem)
    case .live(.transformed(let t)): return hasUnresolvedBoundsElem(t.child)
    case .text(_), .textPath(_), .live(.reference(_)), .live(.recorded(_)), .live(.generated(_)): return true
    default: return false
    }
}

private func isolationIsolate(_ node: XMLElement) -> Bool {
    guard let v = node.attribute(forName: "isolation")?.stringValue else { return false }
    return cssAsciiLower(trimSvgWs(v)) == "isolate"
}

private func resolveVpClip(_ node: XMLElement, _ elem: Element) -> Mask? {
    guard let raw = node.attribute(forName: svgVpClipAttr)?.stringValue.map(trimSvgWs),
          !raw.isEmpty else { return nil }
    if raw == "empty" {
        return Mask(subtreeElement: .group(Group(children: [])),
                    clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil)
    }
    let rawParts = splitSvgTokens(raw)
    guard rawParts.count == 4 else { return nil }
    var parts: [Double] = []
    parts.reserveCapacity(4)
    for tok in rawParts {
        guard let v = parseSvgNumberStrict(tok) else { return nil }
        parts.append(v)
    }
    guard parts[2] > 0, parts[3] > 0 else { return nil }
    if elemHasBlending(elem) && !hasUnresolvedBoundsElem(elem) && elementFitsInRect(elem, rx: toPt(parts[0]), ry: toPt(parts[1]), rw: toPt(parts[2]), rh: toPt(parts[3])) {
        return nil
    }
    let rect = Element.rect(Rect(
        x: toPt(parts[0]), y: toPt(parts[1]), width: toPt(parts[2]), height: toPt(parts[3]),
        fill: Fill(color: .white, opacity: 1.0), stroke: nil
    ))
    return Mask(subtreeElement: rect, clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil)
}

private func applyClipAndMaskAttrs(
    _ node: XMLElement, _ elem: Element, targetObb: GradientBBox? = nil
) -> Element {
    let clipVal = node.attribute(forName: "clip-path")?.stringValue
    let explicitClip: Mask? = clipVal
        .flatMap(clipPathUrlId)
        .flatMap { resolveClipPath($0, target: elem, targetObb: targetObb) }
    let vpClip = resolveVpClip(node, elem)
    let clipMask: Mask?
    if var vp = vpClip, let ex = explicitClip {
        vp = Mask(subtreeElement: withMask(vp.subtreeElement, mask: ex),
                  clip: vp.clip, invert: vp.invert, disabled: vp.disabled,
                  linked: vp.linked, unlinkTransform: vp.unlinkTransform)
        clipMask = vp
    } else {
        clipMask = vpClip ?? explicitClip
    }
    let inClip = !(SvgMaskDefs.state?.visitingClips.isEmpty ?? true)
    let jasMaskVal = inClip ? nil : node.attribute(forName: "jas:mask")?.stringValue
    let stdMaskVal = inClip ? nil : node.attribute(forName: "mask")?.stringValue
    let savedMask: Mask?
    if let jv = jasMaskVal, let id = paintUrlId(jv) {
        savedMask = resolveMaskNode(id, target: elem, forceDisabled: true, targetObb: targetObb)
    } else if let sv = stdMaskVal, let id = maskUrlId(sv) {
        let rawMm = node.attribute(forName: "mask-mode")?.stringValue.map({ cssAsciiLower(trimSvgWs($0)) })
        let mm = (rawMm == "alpha" || rawMm == "luminance" || rawMm == "match-source") ? rawMm : nil
        savedMask = resolveMaskNode(id, target: elem, forceDisabled: false, maskMode: mm, targetObb: targetObb)
    } else {
        savedMask = nil
    }
    switch (clipMask, savedMask) {
    case (nil, nil):
        let isolates = clipVal.map(clipPathHasUrl) == true
            || (jasMaskVal == nil && stdMaskVal.map(maskHasUrl) == true)
        if isolates {
            switch elem {
            case .group(var g):
                g.isolatedBlending = true
                return .group(g)
            case .layer(var l):
                l.isolatedBlending = true
                return .layer(l)
            default:
                return elem
            }
        }
        return elem
    case (let cm?, nil):
        return withMask(elem, mask: cm)
    case (nil, let sm?):
        return withMask(elem, mask: sm)
    case (let cm?, let sm?):
        // Both clip-path and mask on one element: inner element keeps its id
        // and wears the clip-path; outer Group has id=nil and wears the mask,
        // transform, opacity, blendMode, and visibility (SVG §14.4).
        let (stripped, t, op, bm, vis) = stripOuterPropsForMaskWrapper(elem)
        let inner = withMask(stripped, mask: cm)
        return .group(Group(children: [inner], opacity: op, transform: t,
                            visibility: vis, blendMode: bm, mask: sm, id: nil))
    }
}

private func parseElement(_ node: XMLNode) -> Element? {
    parseElementWithObb(node)?.0
}

private func targetAabb(_ target: String) -> ObbAabb? {
    guard let state = SvgMaskDefs.state else { return nil }
    let key = Array(target.utf8)
    if let cached = state.targetAabbs[key] {
        switch cached {
        case .none: return nil
        case .some(let b): return b
        }
    }
    // `= .none` alone would be Optional's own, and take the key out: then a `<use>` that
    // reaches itself is never seen to be open.
    state.targetAabbs[key] = CachedObbAabb.none
    guard let node = state.byId[key] else { return nil }
    if let (elem, obb) = parseElementWithObb(node), let b = obb {
        let res = transformObbAabb(b, elem.transform)
        state.targetAabbs[key] = .some(res)
        return res
    }
    return nil
}

private func parseElementWithObb(_ node: XMLNode) -> (Element, ObbAabb?)? {
    guard let elem = node as? XMLElement else { return nil }
    let parsedPair: (Element, ObbAabb?)?
    if elem.localName == "g" {
        parsedPair = parseGroupElementWithObb(elem)
    } else if let body = parseElementBody(elem) {
        if case .live(.reference(let r)) = body {
            let obb = targetAabb(r.target.id).map { transformObbAabb($0, r.instanceTransform) }
            parsedPair = (body, obb)
        } else {
            parsedPair = (body, rectToAabb(leafObjectBBox(body)))
        }
    } else {
        parsedPair = nil
    }
    guard let (parsed, ownObb) = parsedPair else { return nil }
    let ownRect = aabbToRect(ownObb)
    let locked = elem.attribute(forName: "jas:locked")?.stringValue == "true"
    let base = applyGradientAttrs(elem, wearKept(elem, parsed.withLocked(locked)), targetObb: ownRect)
    let finalElem = applyClipAndMaskAttrs(elem, base, targetObb: ownRect)
    let counts = finalElem.visibility != .invisible || hasCssHidden(elem)
    return (finalElem, counts ? ownObb : nil)
}

@inline(never)
private func parseGroupElementWithObb(_ elem: XMLElement) -> (Element, ObbAabb?)? {
    let opacity = parseOpacity(elem)
    let transform = parseTransform(elem)
    let name = parseName(elem)
    let id = parseId(elem)
    if let live = keptLive(elem, name: name, id: id, transform: transform, opacity: opacity,
                           fill: parseFill(elem), stroke: parseStroke(elem)) {
        // A kept live copy's objectBoundingBox is the box of what its `<g>`
        // holds in the file (as for a plain group), read once bottom-up.
        var ownObb: ObbAabb? = nil
        if let childNodes = elem.children {
            for child in childNodes {
                if let (parsed, cObb) = parseElementWithObb(child), let b = cObb {
                    ownObb = unionAabb(ownObb, transformObbAabb(b, parsed.transform))
                }
            }
        }
        return (live, ownObb)
    }
    // Row 594: Scale Strokes OFF carries drawn sibling(s) for foreign viewers
    // beside `<g display="none" data-jas-transformed-source="true">` holding
    // the original child. Parse ONLY the source child so the drawn fallback is
    // ignored and the operation reopens whole. Mirrors Rust.
    if elem.attribute(forName: "data-jas-live")?.stringValue == "transformed",
       let kids = elem.children,
       let srcGroup = kids.compactMap({ $0 as? XMLElement }).first(where: {
           $0.tag == "g" && $0.attribute(forName: "data-jas-transformed-source")?.stringValue == "true"
       }) {
        let srcPairs = (srcGroup.children ?? []).compactMap { parseElementWithObb($0) }
        if srcPairs.count == 1 {
            let (srcElem, srcObb) = srcPairs[0]
            let matrix = parseMatrixAttr(elem, "data-jas-matrix") ?? transform ?? .identity
            let own = parseMatrixAttr(elem, "data-jas-own-transform") ?? transform
            let scaleStrokes = elem.attribute(forName: "data-jas-scale-strokes")?.stringValue == "true"
            var srcChild = srcElem
            var wrapId = id
            if wrapId == nil, let cid = srcChild.id {
                wrapId = cid
                srcChild = srcChild.withId(nil)
            }
            let ownObb = srcObb.map { transformObbAabb(transformObbAabb($0, srcChild.transform), matrix) }
            return (.live(.transformed(TransformedElem(
                child: srcChild, matrix: matrix, scaleStrokes: scaleStrokes,
                name: name, id: wrapId, transform: own, opacity: opacity))), ownObb)
        }
    }
    var children: [Element] = []
    var childObbs: [ObbAabb?] = []
    // What each child wears AS SAVED: a compound shape of the old schema
    // has had its own transform rewritten by the time it is a child.
    var wornAsSaved: [Transform?] = []
    if let childNodes = elem.children {
        for child in childNodes {
            if let (parsed, cObb) = parseElementWithObb(child) {
                children.append(parsed)
                childObbs.append(cObb)
                if case .live(.compoundShape) = parsed, let node = child as? XMLElement {
                    wornAsSaved.append(parseTransform(node))
                } else {
                    wornAsSaved.append(parsed.transform)
                }
            }
        }
    }
    // A live compound shape is <g data-jas-live="compound_shape">
    // (REFERENCE_GRAPH.md Phase 2a): rebuild it instead of demoting
    // to a plain Group. The operation comes from data-jas-operation
    // (default union when absent / unrecognized).
    let liveKind = elem.attribute(forName: "data-jas-live")?.stringValue
    if liveKind == "compound_shape" {
        let opStr = elem.attribute(forName: "data-jas-operation")?.stringValue ?? ""
        let operation = CompoundOperation(rawValue: opStr) ?? .union
        let worn = saysCurrentCompoundSchema(elem)
            ? transform : withoutCarriedTransform(transform, operandsWorn: wornAsSaved)
        // `name` came off inkscape:label in the common read above, the
        // same attribute that names a rect or a group. It used to be
        // discarded here for want of a slot.
        let csVal = CompoundShape(
            operation: operation, operands: children, name: name, id: id,
            fill: parseFill(elem), stroke: parseStroke(elem),
            opacity: opacity, transform: worn)
        let cs: Element = .live(.compoundShape(csVal))
        return (cs, compoundShapeObb(csVal, elem: cs, childObbs: childObbs))
    }
    // A Transformed wrapper is <g data-jas-live="transformed"> around
    // exactly ONE child (route 4). Its `transform` is W·M; the split rides
    // `data-jas-matrix` (M) and `data-jas-own-transform` (W). Without the
    // split (a hand-written file) the whole `transform` is the matrix and
    // there is no wrapper transform: the same picture. Any other child
    // count falls through to a plain group. Mirrors Rust's reader.
    if liveKind == "transformed", children.count == 1 {
        let matrix: Transform
        let own: Transform?
        if let m = parseMatrixAttr(elem, "data-jas-matrix") {
            matrix = m
            own = parseMatrixAttr(elem, "data-jas-own-transform")
        } else {
            matrix = transform ?? .identity
            own = nil
        }
        let scaleStrokes = elem.attribute(forName: "data-jas-scale-strokes")?.stringValue == "true"
        var wrapChild = children[0]
        var wrapId = id
        if wrapId == nil, let cid = wrapChild.id {
            wrapId = cid
            wrapChild = wrapChild.withId(nil)
        }
        let ownObb = childObbs[0].map { transformObbAabb(transformObbAabb($0, wrapChild.transform), matrix) }
        return (.live(.transformed(TransformedElem(
            child: wrapChild, matrix: matrix, scaleStrokes: scaleStrokes,
            name: name, id: wrapId, transform: own, opacity: opacity))), ownObb)
    }
    var ownObb: ObbAabb? = nil
    for (c, cObb) in zip(children, childObbs) {
        if let b = cObb {
            ownObb = unionAabb(ownObb, transformObbAabb(b, c.transform))
        }
    }
    // Layer detection: only explicit inkscape:groupmode="layer"
    // marks a Layer. Plain naming (inkscape:label) on a <g> means
    // a named Group, not a Layer.
    let groupMode = elem.attribute(forName: "groupmode")?.stringValue
                  ?? elem.attribute(forName: "inkscape:groupmode")?.stringValue
    // The two container-only flags ride workspace-private attributes (see
    // `containerBlendAttrs`); absent means false, so every pre-existing
    // file still reads exactly as it was authored.
    let iso = (elem.attribute(forName: "jas:isolated-blending")?.stringValue == "true") || isolationIsolate(elem)
    let ko = elem.attribute(forName: "jas:knockout-group")?.stringValue == "true"
    if groupMode == "layer" {
        return (.layer(Layer(name: name ?? "", children: children,
                             opacity: opacity, transform: transform,
                             isolatedBlending: iso, knockoutGroup: ko,
                             id: id,
                             color: normalizeLayerColor(
                                 elem.attribute(forName: "jas:layer-color")?.stringValue))), ownObb)
    }
    return (.group(Group(children: children,
                         opacity: opacity, transform: transform,
                         isolatedBlending: iso, knockoutGroup: ko,
                         name: name, id: id)), ownObb)
}

@inline(never)
private func parseElementBody(_ elem: XMLElement) -> Element? {
    guard let tag = elem.localName else { return nil }

    let fill = parseFill(elem)
    let stroke = parseStroke(elem)
    let opacity = parseOpacity(elem)
    let transform = parseTransform(elem)
    let name = parseName(elem)
    let id = parseId(elem)

    switch tag {
    case "line":
        return .line(Line(
            x1: toPt(attrF(elem, "x1")), y1: toPt(attrF(elem, "y1")),
            x2: toPt(attrF(elem, "x2")), y2: toPt(attrF(elem, "y2")),
            stroke: stroke,
            widthPoints: parseWidthPoints(
                elem.attribute(forName: "jas:width-points")?.stringValue ?? ""),
            opacity: opacity, transform: transform,
            name: name, id: id))

    case "rect":
        return .rect(Rect(
            x: toPt(attrF(elem, "x")), y: toPt(attrF(elem, "y")),
            width: toPt(attrF(elem, "width")), height: toPt(attrF(elem, "height")),
            rx: toPt(attrF(elem, "rx")), ry: toPt(attrF(elem, "ry")),
            fill: fill, stroke: stroke, opacity: opacity, transform: transform,
            name: name, id: id))

    // ONE ROUND KIND (JYH, 2026-07-30). `<circle r>` is an ellipse whose radii
    // are equal. A separate kind made the type PROVENANCE rather than geometry:
    // scaling composes a matrix onto `transform` and never touches the radii,
    // so a `circle` stayed typed `circle` while being drawn as an egg. The tag
    // is re-derived on the way out, so `<circle>` still round-trips.
    case "circle":
        let circleR = toPt(attrF(elem, "r"))
        return .ellipse(Ellipse(
            cx: toPt(attrF(elem, "cx")), cy: toPt(attrF(elem, "cy")),
            rx: circleR, ry: circleR,
            fill: fill, stroke: stroke, opacity: opacity, transform: transform,
            name: name, id: id))

    case "ellipse":
        return .ellipse(Ellipse(
            cx: toPt(attrF(elem, "cx")), cy: toPt(attrF(elem, "cy")),
            rx: toPt(attrF(elem, "rx")), ry: toPt(attrF(elem, "ry")),
            fill: fill, stroke: stroke, opacity: opacity, transform: transform,
            name: name, id: id))

    case "polyline", "polygon":
        let pts = parsePoints(elem.attribute(forName: "points")?.stringValue ?? "")
        if let fr = elem.attribute(forName: "fill-rule")?.stringValue, cssSame(fr, "evenodd") {
            var d: [PathCommand] = []
            if let first = pts.first {
                d.reserveCapacity(pts.count + (tag == "polygon" ? 1 : 0))
                d.append(.moveTo(first.0, first.1))
                for pt in pts.dropFirst() {
                    d.append(.lineTo(pt.0, pt.1))
                }
                if tag == "polygon" {
                    d.append(.closePath)
                }
            }
            return .path(Path(d: d, fill: fill, stroke: stroke,
                              opacity: opacity, transform: transform,
                              name: name, id: id, fillRule: .evenodd))
        }
        if tag == "polyline" {
            return .polyline(Polyline(points: pts, fill: fill, stroke: stroke,
                                      opacity: opacity, transform: transform,
                                      name: name, id: id))
        }
        return .polygon(Polygon(points: pts, fill: fill, stroke: stroke,
                                opacity: opacity, transform: transform,
                                name: name, id: id))

    case "path":
        let d = parsePathD(elem.attribute(forName: "d")?.stringValue ?? "")
        let toolOrigin = elem.attribute(forName: "jas:tool-origin")?.stringValue
        // The carried rule enters the document here. Anything other
        // than "evenodd" — including the attribute being absent — is
        // SVG's nonzero default. Mirrors the Rust importer.
        let fillRule: FillRule =
            (elem.attribute(forName: "fill-rule")?.stringValue == "evenodd")
                ? .evenodd : .nonzero
        let widthPoints = parseWidthPoints(
            elem.attribute(forName: "jas:width-points")?.stringValue ?? "")
        // `XMLElement` decodes entities for us, so the JSON overrides come
        // back with their quotes intact; Rust hand-parses and unescapes.
        let strokeBrush = elem.attribute(forName: "jas:stroke-brush")?.stringValue
        let strokeBrushOverrides =
            elem.attribute(forName: "jas:stroke-brush-overrides")?.stringValue
        return .path(Path(d: d, fill: fill, stroke: stroke,
                              widthPoints: widthPoints,
                              opacity: opacity, transform: transform,
                              strokeBrush: strokeBrush,
                              strokeBrushOverrides: strokeBrushOverrides,
                              toolOrigin: toolOrigin,
                              name: name, id: id,
                              fillRule: fillRule))

    case "title":
        // <title> children of an element are name-bearers (handled
        // by parseName via the parent's child traversal). When the
        // walker hits the title element itself, skip it — otherwise
        // it would surface as a stray nameless element.
        return nil

    case "text":
        let textFill = parseTextFill(elem)
        let textStroke = parseTextStroke(elem)
        let ff = familyFromCss(elem.attribute(forName: "font-family")?.stringValue ?? "sans-serif")
        // A CSS px is one user unit, so `16px` and `12pt` read as `16` does;
        // a relative size (`em`, `%`) keeps the default. Mirrors Rust.
        let fs = toPt((elem.attribute(forName: "font-size")?.stringValue).flatMap(absoluteLengthPx) ?? 16.0)
        let fw = elem.attribute(forName: "font-weight")?.stringValue ?? "normal"
        let fst = elem.attribute(forName: "font-style")?.stringValue ?? "normal"
        let td = elem.attribute(forName: "text-decoration")?.stringValue ?? "none"
        let tt = elem.attribute(forName: "text-transform")?.stringValue ?? ""
        let fv = elem.attribute(forName: "font-variant")?.stringValue ?? ""
        let bs = elem.attribute(forName: "baseline-shift")?.stringValue ?? ""
        let lh = elem.attribute(forName: "line-height")?.stringValue ?? ""
        let ls = elem.attribute(forName: "letter-spacing")?.stringValue ?? ""
        let lang = elem.attribute(forName: "xml:lang")?.stringValue
                ?? elem.attribute(forName: "lang")?.stringValue ?? ""
        let aa = elem.attribute(forName: "jas:aa-mode")?.stringValue ?? ""
        let rotate = elem.attribute(forName: "rotate")?.stringValue ?? ""
        let hScale = elem.attribute(forName: "horizontal-scale")?.stringValue ?? ""
        let vScale = elem.attribute(forName: "vertical-scale")?.stringValue ?? ""
        let kern = elem.attribute(forName: "jas:kerning-mode")?.stringValue ?? ""
        // Check for <textPath> child
        if let children = elem.children {
            for child in children {
                guard let tpElem = child as? XMLElement, tpElem.localName == "textPath" else { continue }
                var d = textPathCommands(tpElem)
                if let side = tpElem.attribute(forName: "side")?.stringValue,
                   side.utf8.elementsEqual("right".utf8), !d.isEmpty {
                    d = reversePathCommands(d)
                }
                // A share of the path's length. This app writes a percentage; a
                // file may say how far along, in user units, scaled by the
                // referenced path's `pathLength` when present.
                var startOffset = 0.0
                var totalLen: Double? = nil
                let offsetStr = trimSvgWs(tpElem.attribute(forName: "startOffset")?.stringValue ?? "0")
                if offsetStr.hasSuffix("%") {
                    startOffset = (parseSvgNumberStrict(String(offsetStr.dropLast())) ?? 0) / 100.0
                } else {
                    let alongU = absoluteLengthPx(offsetStr) ?? 0
                    if let rawPl = tpElem.attribute(forName: textPathPathLengthAttr)?.stringValue {
                        if let pl = parseSvgNumberStrict(trimSvgWs(rawPl)), pl.isFinite, pl > 0 {
                            let all = pathLength(d)
                            totalLen = all
                            if all > 0 {
                                let off = alongU / pl
                                if !off.isFinite { return nil }
                                startOffset = off
                            } else {
                                startOffset = 0
                            }
                        } else if let pl = parseSvgNumberStrict(trimSvgWs(rawPl)), pl.isFinite, pl < 0 {
                            let along = toPt(alongU), all = pathLength(d)
                            totalLen = all
                            startOffset = all > 0 ? along / all : 0
                        } else {
                            if alongU != 0 { return nil }
                            startOffset = 0
                        }
                    } else {
                        let along = toPt(alongU), all = pathLength(d)
                        totalLen = all
                        startOffset = all > 0 ? along / all : 0
                    }
                }
                if let extraRaw = tpElem.attribute(forName: textPathExtraOffsetAttr)?.stringValue,
                   let extraPx = parseSvgNumberStrict(trimSvgWs(extraRaw)),
                   extraPx.isFinite, extraPx != 0 {
                    let all = totalLen ?? pathLength(d)
                    if all > 0 {
                        startOffset += toPt(extraPx) / all
                    }
                }
                let tpAnchor = textAnchorFromAttr(elem.attribute(forName: "text-anchor")?.stringValue ?? "")
                // Prefer <tspan> children inside the <textPath>; fall
                // back to flat string content when none are present.
                let tpTspanChildren = collectTspanChildren(tpElem, parentStroke: textStroke)
                if !tpTspanChildren.isEmpty {
                    return .textPath(TextPath(
                        d: d, tspans: tpTspanChildren, startOffset: startOffset,
                        fontFamily: ff, fontSize: fs,
                        fontWeight: fw, fontStyle: fst, textDecoration: td,
                        textTransform: tt, fontVariant: fv,
                        baselineShift: bs, lineHeight: lh, letterSpacing: ls,
                        xmlLang: lang, aaMode: aa, rotate: rotate,
                        horizontalScale: hScale, verticalScale: vScale, kerning: kern,
                        textAnchor: tpAnchor,
                        fill: textFill, stroke: textStroke, opacity: opacity, transform: transform,
                        name: name, id: id))
                }
                let tpContent = svgOwnText(tpElem)
                return .textPath(TextPath(
                    d: d, content: tpContent, startOffset: startOffset,
                    fontFamily: ff, fontSize: fs,
                    fontWeight: fw, fontStyle: fst, textDecoration: td,
                    textTransform: tt, fontVariant: fv,
                    baselineShift: bs, lineHeight: lh, letterSpacing: ls,
                    xmlLang: lang, aaMode: aa, rotate: rotate,
                    horizontalScale: hScale, verticalScale: vScale, kerning: kern,
                    textAnchor: tpAnchor,
                    fill: textFill, stroke: textStroke, opacity: opacity, transform: transform,
                    name: name, id: id))
            }
        }
        let tspanChildren = collectTspanChildren(elem, parentStroke: textStroke)
        let content = tspanChildren.isEmpty
            ? svgOwnText(elem)
            : tspanChildren.map(\.content).joined()
        var tw = 0.0
        if let style = elem.attribute(forName: "style")?.stringValue {
            if let range = style.range(of: #"inline-size:[ \t\n\f\r]*([0-9.]+)px"#, options: .regularExpression) {
                let match = style[range]
                if let numRange = match.range(of: #"[0-9.]+"#, options: .regularExpression),
                   let v = parseSvgNumberStrict(String(match[numRange])) {
                    tw = toPt(v)
                }
            }
        }
        var th = 0.0
        if tw > 0, let h = elem.attribute(forName: "jas:box-height")?.stringValue.flatMap(parseSvgNumber), h > 0 {
            th = toPt(h)
        } else if tw > 0 {
            // A file that does not say it (none did before 2026-12-18, nor does
            // another program's) gets room for its letters.
            // Kept in Double and rounded UP, exactly as Rust's
            // `.ceil().max(1.0)` does — it performs no integer conversion here
            // at all. The old `Int(x) + 1` differed from `ceil(x)` at every
            // exact integer (a whole extra line of height), and trapped
            // outright on a non-finite `font-size`, which `attrF` accepts
            // because `Double("nan")` succeeds — as does Rust's
            // `parse::<f64>()`, so both ports READ such a file. Risk R9.
            // Argument order matters: Swift's `max(x, y)` is `y >= x ? y : x`,
            // so the constant must come FIRST for NaN to yield 1.0 the way
            // Rust's `f64::max` does.
            let lines = max(1.0, (Double(content.unicodeScalars.count) * fs * approxCharWidthFactor / tw)
                                     .rounded(.up))
            th = lines * fs * 1.2
        }
        // SVG `y` is the baseline of the first line; convert to the
        // layout-box top by subtracting the ascent (0.8 * fs).
        let svgY = toPt(attrF(elem, "y"))
        let anchor = textAnchorFromAttr(elem.attribute(forName: "text-anchor")?.stringValue ?? "")
        if !tspanChildren.isEmpty {
            return .text(Text(
                x: toPt(attrF(elem, "x")), y: svgY - fs * 0.8,
                tspans: tspanChildren,
                fontFamily: ff, fontSize: fs,
                fontWeight: fw, fontStyle: fst, textDecoration: td,
                textTransform: tt, fontVariant: fv,
                baselineShift: bs, lineHeight: lh, letterSpacing: ls,
                xmlLang: lang, aaMode: aa, rotate: rotate,
                horizontalScale: hScale, verticalScale: vScale, kerning: kern,
                textAnchor: anchor,
                width: tw, height: th,
                fill: textFill, stroke: textStroke, opacity: opacity, transform: transform,
                name: name, id: id))
        }
        return .text(Text(
            x: toPt(attrF(elem, "x")), y: svgY - fs * 0.8,
            content: content, fontFamily: ff, fontSize: fs,
            fontWeight: fw, fontStyle: fst, textDecoration: td,
            textTransform: tt, fontVariant: fv,
            baselineShift: bs, lineHeight: lh, letterSpacing: ls,
            xmlLang: lang, aaMode: aa, rotate: rotate,
            horizontalScale: hScale, verticalScale: vScale, kerning: kern,
            textAnchor: anchor,
            width: tw, height: th,
            fill: textFill, stroke: textStroke, opacity: opacity, transform: transform,
            name: name, id: id))

    case "g":
        return parseGroupElementWithObb(elem)?.0

    case "use":
        // Native SVG <use href="#id"> imports as a live reference
        // (F-svg-use: any <use> becomes a reference, incl. foreign).
        // The reference's own id/opacity/transform came from the
        // element above; href (minus the leading '#') is the target.
        let href = elem.svgHref() ?? ""
        let target = linkFragmentId(href) ?? ""
        // Symbols P4: the instance `transform` field rides
        // data-jas-instance-transform (same matrix format as the render CTM
        // attr; e/f are px on the wire, pt in the model). Distinct from
        // `transform` (the render CTM, already parsed above).
        return .live(.reference(ReferenceElem(
            target: ElementRef(target), name: name, id: id,
            transform: transform,
            instanceTransform: parseMatrixAttr(elem, "data-jas-instance-transform"),
            opacity: opacity)))

    default:
        return nil
    }
}

/// A file written before 2026-10-15 spells jas's attributes `urn:jas:1:<name>`,
/// an undeclared prefix, and XMLDocument refuses the WHOLE file for it (the
/// document opened empty). Rewrite that spelling to `jas:<name>` and declare
/// the namespace if the file does not, so old files open with their values.
/// The `urn:jas:1:` needle ends in a colon, so the namespace VALUE
/// (`xmlns:jas="urn:jas:1"`) is never rewritten.
func normalizeLegacyJasAttributes(_ svg: String) -> String {
    guard svg.contains("urn:jas:1:") else { return svg }
    var out = svg.replacingOccurrences(
        of: #"(\s)urn:jas:1:"#, with: "$1jas:", options: .regularExpression)
    if !out.contains("xmlns:jas="), let r = out.range(of: "<svg") {
        out.replaceSubrange(r, with: "<svg xmlns:jas=\"urn:jas:1\"")
    }
    return out
}

/// The root of a file's tree plus any namespace prefixes synthesized onto the
/// root, or `nil` when it cannot be read. A sound file bypasses the mend (row
/// 860 review), unless it holds what stops the parser when it is not sound.
private func svgRootElementWithMended(_ svg: String) -> (XMLElement, Set<[UInt8]>)? {
    guard let body = svgBodyForParser(normalizeLegacyJasAttributes(svg)) else { return nil }
    func tree(_ text: String) -> XMLElement? {
        guard let data = svgMarkTextGaps(text).data(using: .utf8) else { return nil }
        return (try? XMLDocument(data: data, options: .nodeLoadExternalEntitiesNever))?.rootElement()
    }
    let mendFirst = holdsARelativeDefaultNamespace(body) || holdsNonAsciiElementPrefix(body)
    if !mendFirst, let root = tree(body) {
        canonicalizeXlinkHref(root)
        return (root, [])
    }
    guard let mend = mendSvgNamespaces(body),
          mendFirst || !mend.added.isEmpty || mend.rewrote,
          let root = tree(mend.text) else { return nil }
    if mend.rewrote { restoreSaidNamespaces(root) }
    canonicalizeXlinkHref(root)
    return (root, mend.added)
}

/// The root of a file's tree, or `nil` when it cannot be read. EVERY reader of
/// SVG text goes through here: what Foundation's parser must not be shown, and
/// what it would lose, is settled by `svgBodyForParser`. It is told to load no
/// external entity as well, since it would read any file one names.
func svgRootElement(_ svg: String) -> XMLElement? {
    svgRootElementWithMended(svg)?.0
}

// MARK: - Deep nested group flattening (Row 615)

let maxGroupDepth = 64
private let flattenUseCloneLimit = 100_000
private let flattenInheritedAttrs: [String] = [
    "fill", "fill-opacity", "fill-rule",
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
    "color",
    "font-family", "font-size", "font-weight", "font-style", "font-variant",
    "text-transform", "text-anchor", "text-decoration", "letter-spacing", "line-height",
    "dominant-baseline", "direction",
    "visibility",
]
let flattenNonVisualTags: Set<String> = [
    "defs", "style", "title", "desc", "metadata", "script", "namedview",
    "linearGradient", "radialGradient", "stop",
    "clipPath", "mask", "filter", "pattern", "marker",
]

func flattenParseStyleMap(_ style: String) -> [String: String] {
    var map: [String: String] = [:]
    for item in splitCssDeclarations(style) {
        guard let colon = item.firstIndex(of: ":") else { continue }
        let k = cssAsciiLower(trimSvgWs(String(item[..<colon])))
        let (v, _) = stripTopLevelImportant(trimSvgWs(String(item[item.index(after: colon)...])))
        if !k.isEmpty && !v.isEmpty {
            map[k] = v
        }
    }
    return map
}

private func flattenParseOpacity(_ raw: String) -> Double? {
    guard let v = parseSvgNumberOrPct(raw) else { return nil }
    return min(1.0, max(0.0, v))
}

struct FlattenOutcome {
    var flattened: Bool = false
    var droppedClip: Bool = false
    var droppedMask: Bool = false
    var droppedFilter: Bool = false
}

private func isDeepContainer(_ local: String, depth: Int, inText: Bool) -> Bool {
    local == "g" || (!inText && local == "a") || local == "switch" || (local == "svg" && depth > 0)
}

private func isTier1ContainerAttrs(_ local: String, _ elem: XMLElement) -> Bool {
    switch local {
    case "g", "switch":
        return (elem.attributes ?? []).allSatisfy { attr in
            let n = attr.name ?? ""
            return n == "transform" || n == "xmlns" || n.hasPrefix("xmlns:")
        }
    case "a":
        return (elem.attributes ?? []).allSatisfy { attr in
            let n = attr.name ?? ""
            if cssSame(n, "transform") || cssSame(n, "href") || cssSame(n, svgXlinkHrefAttr)
                || cssSame(n, "target") || cssSame(n, "xmlns") || n.utf8.starts(with: "xmlns:".utf8)
            {
                return true
            }
            if let u = attr.uri, cssSame(u, svgXlinkNs),
               let colon = n.utf8.firstIndex(of: 0x3A),
               n.utf8[n.utf8.index(after: colon)...].elementsEqual("href".utf8)
            {
                return true
            }
            return false
        }
    default:
        return false
    }
}

private func flattenNonNoneProp(_ elem: XMLElement, _ name: String) -> String? {
    guard let raw = elem.said(name).map(trimSvgWs),
          !raw.isEmpty, cssAsciiLower(raw) != "none" else { return nil }
    return raw
}

func overflowClipsFromRaw(_ raw: String?) -> Bool? {
    guard let raw else { return nil }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty || low == "inherit" || low == "revert" { return nil }
    if low == "initial" || low == "unset" { return false }
    let toks = splitSvgWs(low)
    let valid: Set<String> = ["visible", "hidden", "clip", "scroll", "auto"]
    if (1...2).contains(toks.count) && toks.allSatisfy({ valid.contains($0) }) {
        return toks[0] != "visible" && toks[0] != "auto"
    }
    return nil
}

/// Whether a drawing in a drawing is cut at its edges: unless it says `visible`,
/// `auto`, `initial`, or `unset` (taking the first word of a pair).
func nestedSvgClips(_ elem: XMLElement) -> Bool {
    return overflowClipsFromRaw(elem.said("overflow")) ?? true
}

private func hasDeepGroup(_ root: XMLElement) -> Bool {
    var stack: [(XMLElement, Int, Bool)] = [(root, 0, false)]
    while let (node, depth, inText) = stack.popLast() {
        let local = node.tag
        if depth > maxGroupDepth && isDeepContainer(local, depth: depth, inText: inText) {
            return true
        }
        let childInText = inText || local == "text"
        if let kids = node.children {
            for child in kids {
                if let el = child as? XMLElement {
                    stack.append((el, depth + 1, childInText))
                }
            }
        }
    }
    return false
}

/// Flatten container elements (`<g>`, `<a>`, `<switch>`, nested `<svg>`) nested
/// deeper than 64 levels (rows 615, 617, 618). Mirrors Rust `flatten_deep_groups`
/// and Python `_flatten_deep_groups`.
@discardableResult
internal func flattenDeepGroups(_ root: XMLElement) -> FlattenOutcome {
    guard hasDeepGroup(root) else { return FlattenOutcome() }

    enum RawChild {
        case elem(Int)
        case other(XMLNode)
    }

    struct FlatNode {
        let elem: XMLElement
        let local: String
        let parent: Int?
        var elemChildren: [Int]
        var rawChildren: [RawChild]
        let depth: Int
        let isContainer: Bool
        let isTier1: Bool
        let hasProtected: Bool
        let svgVpTf: String?
        let svgClips: Bool
        /// The size of its letters, NaN where only a `use` tells.
        let font: Double
        var open: Bool
    }

    struct UndoOpened {
        let transformCount: Int
        let pushedAttrs: [String]
        let prevOpacity: Double
        let hadDisplayNone: Bool
        let prevClipPath: String?
    }

    struct FlattenCarry {
        var transforms: [String] = []
        var inherited: [String: [String]] = [:]
        var opacity: Double = 1.0
        var displayNoneDepth: Int = 0
        var clipPath: String? = nil

        var isEmpty: Bool {
            transforms.isEmpty && opacity >= 1.0 && displayNoneDepth == 0
                && clipPath == nil
                && inherited.values.allSatisfy(\.isEmpty)
        }

        mutating func pushOpened(
            _ node: FlatNode,
            _ nodes: [FlatNode],
            _ rootFont: Double,
            _ rootVw: Double,
            _ rootVh: Double,
            _ outcome: inout FlattenOutcome
        ) -> UndoOpened {
            let elem = node.elem

            var transformCount = 0
            if let t = elem.said("transform").map(trimSvgWs), !t.isEmpty {
                transforms.append(t)
                transformCount += 1
            }
            if let vpTf = node.svgVpTf {
                transforms.append(vpTf)
                transformCount += 1
            }

            var pushedAttrs: [String] = []
            for attr in flattenInheritedAttrs {
                if let raw = elem.said(attr).map(trimSvgWs),
                   !raw.isEmpty && cssAsciiLower(raw) != "inherit" {
                    inherited[attr, default: []].append(carriedLength(attr, raw, node.font, rootFont, rootVw, rootVh))
                    pushedAttrs.append(attr)
                }
            }

            let prevOpacity = opacity
            if let opS = elem.said("opacity"), let op = flattenParseOpacity(opS) {
                // Multiplying opacity when opening a group is exact for a single child
                // and not for siblings that lie over one another; the Row 552 notice covers it.
                opacity *= op
            }

            var hadDisplayNone = false
            if let disp = elem.said("display"),
               cssAsciiLower(trimSvgWs(disp)) == "none" {
                displayNoneDepth += 1
                hadDisplayNone = true
            }

            if node.svgClips { outcome.droppedClip = true }
            if flattenNonNoneProp(elem, "mask") != nil { outcome.droppedMask = true }
            if flattenNonNoneProp(elem, "filter") != nil { outcome.droppedFilter = true }

            let prevClipPath = clipPath
            let myClip = flattenNonNoneProp(elem, "clip-path")
            let visualChildren = node.elemChildren.filter { !flattenNonVisualTags.contains(nodes[$0].local) }
            let hasOwnTf = transformCount > 0

            if let outerCp = prevClipPath {
                if hasOwnTf || visualChildren.count != 1 {
                    outcome.droppedClip = true
                    clipPath = nil
                } else if let mc = myClip, mc != outerCp {
                    outcome.droppedClip = true
                    clipPath = nil
                }
            }

            if let mc = myClip {
                if visualChildren.count == 1 {
                    let lone = nodes[visualChildren[0]]
                    let loneHasTf = !(lone.elem.said("transform").map(trimSvgWs)?.isEmpty ?? true)
                        || lone.svgVpTf != nil
                    if loneHasTf {
                        outcome.droppedClip = true
                    } else if clipPath == nil {
                        clipPath = mc
                    }
                } else if !visualChildren.isEmpty {
                    outcome.droppedClip = true
                }
            }

            return UndoOpened(
                transformCount: transformCount,
                pushedAttrs: pushedAttrs,
                prevOpacity: prevOpacity,
                hadDisplayNone: hadDisplayNone,
                prevClipPath: prevClipPath
            )
        }

        mutating func popOpened(_ undo: UndoOpened) {
            for _ in 0..<undo.transformCount { _ = transforms.popLast() }
            for attr in undo.pushedAttrs {
                _ = inherited[attr]?.popLast()
            }
            opacity = undo.prevOpacity
            if undo.hadDisplayNone && displayNoneDepth > 0 {
                displayNoneDepth -= 1
            }
            clipPath = undo.prevClipPath
        }

        func applyTo(_ elem: XMLElement, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double, _ outcome: inout FlattenOutcome) {
            guard !isEmpty else { return }
            if !(inherited["font-size"] ?? []).isEmpty, let own = elem.said("font-size") {
                elem.say("font-size", carriedLength("font-size", own, font, rootFont, rootVw, rootVh))
            }
            let hadOwnTf = !(elem.said("transform").map(trimSvgWs)?.isEmpty ?? true)
            if !transforms.isEmpty {
                var combined = transforms.joined(separator: " ")
                if let own = elem.said("transform").map(trimSvgWs), !own.isEmpty {
                    combined += " " + own
                }
                elem.say("transform", combined)
            }
            for (attr, stack) in inherited {
                if let val = stack.last {
                    let cur = elem.said(attr).map(trimSvgWs) ?? ""
                    if cur.isEmpty || cssAsciiLower(cur) == "inherit" {
                        elem.say(attr, val)
                    }
                }
            }
            if displayNoneDepth > 0 {
                elem.say("display", "none")
            }
            if opacity < 1.0 {
                let ownOp = elem.said("opacity").flatMap(flattenParseOpacity) ?? 1.0
                // Multiplying opacity when opening a group is exact for a single child
                // and not for siblings that lie over one another; the Row 552 notice covers it.
                let combined = min(1.0, max(0.0, opacity * ownOp))
                elem.say("opacity", String(combined))
            }
            if let cp = clipPath {
                let existing = flattenNonNoneProp(elem, "clip-path")
                if hadOwnTf {
                    outcome.droppedClip = true
                } else if let ex = existing {
                    if ex != cp { outcome.droppedClip = true }
                } else {
                    elem.say("clip-path", cp)
                }
            }
        }
    }

    // 1. Extract pre-order flat arena and detach children so re-parenting is O(N).
    let initVp = rootViewportSize(root, 16.0)
    let rootFont = ownSize(root, 16, 16, initVp.0, initVp.1)
    let (rootVw, rootVh) = rootViewportSize(root, rootFont)
    let rootVp: (Double, Double) = {
        if let vb = viewBox(root) { return (vb[2], vb[3]) }
        let w = root.said("width").flatMap { lengthVp($0, 300, rootFont, rootFont, rootVw, rootVh, clampNonNeg: true) } ?? 300
        let h = root.said("height").flatMap { lengthVp($0, 150, rootFont, rootFont, rootVw, rootVh, clampNonNeg: true) } ?? 150
        return (w, h)
    }()
    var nodes: [FlatNode] = []
    var useTargets: Set<String> = []
    var extractStack: [(parent: Int?, slot: Int?, elem: XMLElement, depth: Int, inText: Bool, vpW: Double, vpH: Double, font: Double)] = [
        (nil, nil, root, 0, false, rootVp.0, rootVp.1, rootFont)
    ]
    while let (parentIdx, slotIdx, elem, depth, inText, vpW, vpH, outerFont) = extractStack.popLast() {
        let idx = nodes.count
        if let p = parentIdx {
            nodes[p].elemChildren.append(idx)
            if let s = slotIdx {
                nodes[p].rawChildren[s] = .elem(idx)
            }
        }
        let local = elem.tag
        let isContainer = isDeepContainer(local, depth: depth, inText: inText)

        var font = outerFont
        if depth > 0 {
            font = ownSize(elem, local == "defs" || local == "symbol" ? .nan : outerFont, rootFont, rootVw, rootVh)
        }
        let svgVpTf: String?
        let childVpW: Double
        let childVpH: Double
        let svgClips: Bool
        if local == "svg" && depth > 0 {
            let vp = innerSvgViewport(elem, parentW: vpW, parentH: vpH, font: font.isFinite ? font : rootFont, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh)
            svgVpTf = vp.tf
            childVpW = vp.childW
            childVpH = vp.childH
            svgClips = nestedSvgClips(elem)
        } else {
            svgVpTf = nil
            childVpW = vpW
            childVpH = vpH
            svgClips = false
        }

        let isTier1 = isContainer && isTier1ContainerAttrs(local, elem)
        let hasClass = !(elem.said("class").map(trimSvgWs)?.isEmpty ?? true)
        let svgNeedsUseFont = local == "svg" && depth > 0 && !font.isFinite
        let hasProtected = isContainer && (
            flattenNonNoneProp(elem, "clip-path") != nil
                || flattenNonNoneProp(elem, "mask") != nil
                || flattenNonNoneProp(elem, "filter") != nil
                || elem.said("isolation").map({ cssAsciiLower(trimSvgWs($0)) == "isolate" }) == true
                || hasClass
                || svgClips
                || svgNeedsUseFont
        )

        if local == "use" {
            if let tid = linkFragmentId(elem.svgHref() ?? "") {
                useTargets.insert(tid)
            }
        }
        let origKids = elem.children ?? []
        elem.setChildren(nil)
        let rawKids: [XMLNode]
        if local == "switch" {
            if let chosen = firstDrawn(origKids.compactMap { $0 as? XMLElement }) {
                rawKids = [chosen]
            } else {
                rawKids = []
            }
        } else {
            rawKids = origKids
        }
        var rawSlots: [RawChild] = []
        rawSlots.reserveCapacity(rawKids.count)
        var pendingElems: [(Int, XMLElement)] = []
        for child in rawKids {
            if let childEl = child as? XMLElement {
                let s = rawSlots.count
                rawSlots.append(.elem(-1))
                pendingElems.append((s, childEl))
            } else {
                rawSlots.append(.other(child))
            }
        }
        let childInText = inText || local == "text"
        nodes.append(FlatNode(
            elem: elem,
            local: local,
            parent: parentIdx,
            elemChildren: [],
            rawChildren: rawSlots,
            depth: depth,
            isContainer: isContainer,
            isTier1: isTier1,
            hasProtected: hasProtected,
            svgVpTf: svgVpTf,
            svgClips: svgClips,
            font: font,
            open: false
        ))
        for (s, childEl) in pendingElems.reversed() {
            extractStack.append((idx, s, childEl, depth + 1, childInText, childVpW, childVpH, font))
        }
    }

    let n = nodes.count

    // 2. Pass 1 (Tier 1, bottom-up): open lossless containers anywhere in a deep branch first.
    var subtreeMax = Array(repeating: 0, count: n)
    for i in stride(from: n - 1, through: 0, by: -1) {
        var maxChild = 0
        for c in nodes[i].elemChildren {
            if subtreeMax[c] > maxChild { maxChild = subtreeMax[c] }
        }
        let m = nodes[i].isContainer ? max(maxChild, nodes[i].depth) : maxChild
        if nodes[i].isTier1 && m > maxGroupDepth {
            nodes[i].open = true
            subtreeMax[i] = max(0, maxChild - 1)
        } else {
            subtreeMax[i] = m
        }
    }

    // 3. Pass 2 (Tier 2, bottom-up): open unprotected containers anywhere in a deep branch.
    var keptDepth = Array(repeating: 0, count: n)
    for i in 0..<n {
        let childDepth = nodes[i].open ? keptDepth[i] : keptDepth[i] + 1
        for c in nodes[i].elemChildren {
            keptDepth[c] = childDepth
        }
    }
    var subtreeMax2 = Array(repeating: 0, count: n)
    for i in stride(from: n - 1, through: 0, by: -1) {
        var maxChild = 0
        for c in nodes[i].elemChildren {
            if subtreeMax2[c] > maxChild { maxChild = subtreeMax2[c] }
        }
        if nodes[i].open {
            subtreeMax2[i] = maxChild
        } else {
            let m = nodes[i].isContainer ? max(maxChild, keptDepth[i]) : maxChild
            if nodes[i].isContainer && !nodes[i].hasProtected && m > maxGroupDepth {
                nodes[i].open = true
                subtreeMax2[i] = max(0, maxChild - 1)
            } else {
                subtreeMax2[i] = m
            }
        }
    }

    // 4. Pass 3 (Tier 3, top-down): open remaining containers from depth 65 downward.
    for i in 0..<n { keptDepth[i] = 0 }
    for i in 0..<n {
        if !nodes[i].open && nodes[i].isContainer && keptDepth[i] > maxGroupDepth {
            nodes[i].open = true
        }
        let childDepth = nodes[i].open ? keptDepth[i] : keptDepth[i] + 1
        for c in nodes[i].elemChildren {
            keptDepth[c] = childDepth
        }
    }

    let anyOpened = nodes.contains(where: \.open)

    func shallowCopyElement(_ orig: XMLElement, forceGroupTag: Bool = false) -> XMLElement {
        let copy = XMLElement(name: forceGroupTag ? "g" : (orig.name ?? orig.tag))
        for attr in orig.attributes ?? [] {
            if let name = attr.name, let val = attr.stringValue {
                copy.addAttribute(XMLNode.attribute(withName: name, stringValue: val) as! XMLNode)
            }
        }
        return copy
    }

    enum Step {
        case enter(Int)
        case literal(XMLNode)
        case exitOpened(UndoOpened)
        case exitKept(FlattenCarry)
    }

    func buildSubtree(
        startIdx: Int,
        clone: Bool,
        stripDescendantIds: Bool,
        budget: inout Int,
        outcome: inout FlattenOutcome
    ) -> XMLElement? {
        var carry = FlattenCarry()
        var outStack: [XMLElement] = []
        var outChildren: [[XMLNode]] = []
        var work: [Step] = [.enter(startIdx)]

        while let step = work.popLast() {
            switch step {
            case .literal(let raw):
                if !outChildren.isEmpty {
                    let node = clone ? (raw.copy() as! XMLNode) : raw
                    outChildren[outChildren.count - 1].append(node)
                }
            case .enter(let idx):
                let isRoot = idx == startIdx
                if !isRoot && nodes[idx].open {
                    let undo = carry.pushOpened(nodes[idx], nodes, rootFont, rootVw, rootVh, &outcome)
                    work.append(.exitOpened(undo))
                    for rc in nodes[idx].rawChildren.reversed() {
                        if case .elem(let c) = rc {
                            work.append(.enter(c))
                        }
                    }
                } else {
                    if budget <= 0 { return nil }
                    budget -= 1
                    let forceG = isRoot && startIdx > 0 && nodes[idx].open
                    let node = clone ? shallowCopyElement(nodes[idx].elem, forceGroupTag: forceG) : nodes[idx].elem
                    if forceG {
                        if !clone { node.name = "g" }
                        if let vpTf = nodes[idx].svgVpTf {
                            let outer = node.said("transform").map { $0 + " " } ?? ""
                            node.say("transform", "\(outer)\(vpTf)")
                        }
                    }
                    if !isRoot {
                        if stripDescendantIds {
                            node.removeAttribute(forName: "id")
                        }
                        if !flattenNonVisualTags.contains(nodes[idx].local) {
                            carry.applyTo(node, nodes[idx].font, rootFont, rootVw, rootVh, &outcome)
                        }
                    }
                    let prevCarry = carry
                    carry = FlattenCarry()
                    outStack.append(node)
                    outChildren.append([])
                    work.append(.exitKept(prevCarry))
                    for rc in nodes[idx].rawChildren.reversed() {
                        switch rc {
                        case .elem(let c): work.append(.enter(c))
                        case .other(let raw): work.append(.literal(raw))
                        }
                    }
                }
            case .exitOpened(let undo):
                carry.popOpened(undo)
            case .exitKept(let prevCarry):
                carry = prevCarry
                let finished = outStack.removeLast()
                let kids = outChildren.removeLast()
                if !kids.isEmpty {
                    finished.setChildren(kids)
                }
                if !outChildren.isEmpty {
                    outChildren[outChildren.count - 1].append(finished)
                } else {
                    return finished
                }
            }
        }
        return nil
    }

    // 5. Stash opened containers — and kept nodes whose immediate parent is
    //    opened (so step 6 will apply ancestor carry onto the live copy) —
    //    whenever their id is referenced by any <use> (Row 724).
    var stashedDefs: [XMLElement] = []
    var cloneBudget = flattenUseCloneLimit
    var dummyOutcome = FlattenOutcome()
    if !useTargets.isEmpty {
        for i in 1..<n {
            let parentOpen = nodes[i].parent.map { nodes[$0].open } ?? false
            if (nodes[i].open || parentOpen), let id = nodes[i].elem.said("id"), useTargets.contains(id) {
                if let cloned = buildSubtree(startIdx: i, clone: true, stripDescendantIds: true, budget: &cloneBudget, outcome: &dummyOutcome) {
                    stashedDefs.append(cloned)
                }
            }
        }
    }

    // 6. Rebuild live tree in place.
    var outcome = FlattenOutcome(flattened: anyOpened)
    var liveBudget = n + 1
    _ = buildSubtree(startIdx: 0, clone: false, stripDescendantIds: false, budget: &liveBudget, outcome: &outcome)

    // 7. Attach stashed <use> targets to a <defs> at index 0 so `openUses`
    //    resolves them before any mutated live element carrying the same id.
    if !stashedDefs.isEmpty {
        if let first = (root.children ?? []).compactMap({ $0 as? XMLElement }).first, first.tag == "defs" {
            for s in stashedDefs { first.addChild(s) }
        } else {
            let defs = XMLElement(name: "defs")
            for s in stashedDefs { defs.addChild(s) }
            root.insertChild(defs, at: 0)
        }
    }

    return outcome
}

/// Parse an SVG string and return a `Document`, or `nil` if the XML is
/// ill-formed. Mirrors Rust `try_svg_to_document` and Python `try_svg_to_document`.
public func trySvgToDocument(_ svg: String) -> Document? {
    guard let (root, synthetic) = svgRootElementWithMended(svg) else {
        return nil
    }
    return parseSvgRootElement(root, syntheticPrefixes: synthetic, captureSheet: false).0
}

public func svgToDocument(_ svg: String) -> Document {
    guard let (root, synthetic) = svgRootElementWithMended(svg) else {
        print("Warning: Failed to parse SVG XML")
        // SVG has no artboards concept — return with empty artboards
        // so the load-time invariant repair (at the app layer) can
        // seed a default on actual file open.
        return Document(layers: [Layer(name: "Layer", children: [])], artboards: [])
    }
    return parseSvgRootElement(root, syntheticPrefixes: synthetic, captureSheet: false).0
}

/// `syntheticPrefixes` has no default on purpose: every way in (File > Open too)
/// says which namespaces the mend declared, or the old-file miter rule reads them.
private func stripCssOnlyXmlAttrs(_ root: XMLElement, keepTextTransform: Bool) {
    var stack: [XMLElement] = [root]
    while let node = stack.popLast() {
        node.removeAttribute(forName: "mix-blend-mode")
        node.removeAttribute(forName: "isolation")
        node.removeAttribute(forName: "mask-mode")
        node.removeAttribute(forName: "text-decoration-style")
        node.removeAttribute(forName: "text-decoration-thickness")
        node.removeAttribute(forName: "white-space")
        node.removeAttribute(forName: "white-space-collapse")
        node.removeAttribute(forName: "overflow-x")
        node.removeAttribute(forName: "overflow-inline")
        node.removeAttribute(forName: "font-variant-caps")
        if !keepTextTransform {
            node.removeAttribute(forName: "text-transform")
        }
        if let kids = node.children {
            for ch in kids {
                if let el = ch as? XMLElement {
                    stack.append(el)
                }
            }
        }
    }
}

private func parseSvgRootElement(
    _ root: XMLElement, syntheticPrefixes: Set<[UInt8]>, captureSheet: Bool
) -> (Document, Artboard?) {
    let oldJas = isOldJasSvg(root, syntheticPrefixes: syntheticPrefixes)
    stripCssOnlyXmlAttrs(root, keepTextTransform: oldJas)
    let useCssCtx = applyCssOnly(root, recordUseVars: true)
    let defaultMiter = oldJas ? 10.0 : 4.0
    setAsideUndrawn(root)
    let deferFlatten = useCssCtx?.hasCtxRules ?? false
    if !deferFlatten {
        flattenDeepGroups(root)
    }
    let unit = rootUserUnitPt(root)
    let sheet: Artboard? = captureSheet ? SvgImportUnit.$ptPerUnit.withValue(unit) { rootSheet(root) } : nil
    SvgImportUnit.$ptPerUnit.withValue(unit) {
        SvgImportMiter.$defaultLimit.withValue(defaultMiter) {
            settleForeignSvg(root, unit: unit, useCssCtx: useCssCtx)
        }
    }
    // Row 574: `<use>` expansion during `settleForeignSvg` can compose shallow
    // definitions into >64 nested groups; flatten a second time (fast no-op
    // when depth <= 64).
    flattenDeepGroups(root)
    var gradients: [String: StdGradientDef] = [:]
    collectStdGradients(root, into: &gradients)
    resolveStdGradientHrefs(&gradients)
    let maskDefs = MaskDefsState()
    collectMaskDefs(root, into: maskDefs)
    let doc = SvgImportUnit.$ptPerUnit.withValue(unit) {
        SvgImportMiter.$defaultLimit.withValue(defaultMiter) {
            SvgStdGradients.$defs.withValue(gradients) {
                SvgStdGradients.$patterns.withValue(collectPatternIds(root)) {
                    SvgMaskDefs.$state.withValue(maskDefs) {
                        svgRootToDocument(root)
                    }
                }
            }
        }
    }
    return (doc, sheet)
}

// MARK: - CSS at import (G1): a style sheet and inline `style`
//
// The cascade runs ONCE, on the XML tree, before any element is read: every
// winning declaration is written into the element's attributes, so each reader
// sees exactly the value a presentation attribute would have held. Mirrors
// Rust `apply_style_sheet` (svg.rs), whose block comment is the full statement
// of what is and is not honoured; the shared vector is
// `test_fixtures/svg/css_class_paint.svg` against its attribute-only twin.
//
// Honoured: every `<style>` element's text in document order (CDATA or not),
// `/* comments */` removed; selectors of type names, classes, ids and `*`, alone
// or together, inside one another or directly inside (`>`), in a comma list, with
// CSS's specificity; the inline `style` attribute. Precedence, lowest first:
// presentation attribute < sheet rule < inline style < sheet `!important` <
// inline `!important`; within a tier, higher specificity, then the later rule,
// then the later declaration. Presentation properties only. NOT honoured, skipped
// rule by rule: selectors by attribute, state, sibling or namespace; at-rules
// with their blocks.
// A class on a group reaches the group; `settleForeignSvg` takes it to the shapes.

/// SVG 1.1's presentation attributes (§M.2), plus the CSS text properties this
/// codec reads as attributes on text. Mirrors Rust `PRESENTATION_PROPERTIES`.
private let presentationProperties: Set<String> = [
    "alignment-baseline", "baseline-shift", "clip", "clip-path", "clip-rule",
    "color", "color-interpolation", "color-interpolation-filters",
    "color-profile", "color-rendering", "cursor", "direction", "display",
    "dominant-baseline", "enable-background", "fill", "fill-opacity",
    "fill-rule", "filter", "flood-color", "flood-opacity",
    "font-family", "font-size", "font-size-adjust", "font-stretch",
    "font-style", "font-variant", "font-variant-caps", "font-weight",
    "glyph-orientation-horizontal", "glyph-orientation-vertical",
    "image-rendering", "kerning", "letter-spacing", "lighting-color",
    "marker", "marker-end", "marker-mid", "marker-start", "mask", "mask-image", "mask-mode", "mask-type", "opacity",
    "overflow", "overflow-x", "overflow-inline", "paint-order", "pointer-events", "shape-rendering", "stop-color",
    "stop-opacity", "stroke", "stroke-dasharray", "stroke-dashoffset",
    "stroke-linecap", "stroke-linejoin", "stroke-miterlimit",
    "stroke-opacity", "stroke-width", "text-anchor", "text-decoration",
    "text-decoration-line", "text-decoration-style", "text-decoration-thickness",
    "text-rendering", "unicode-bidi", "visibility", "white-space", "white-space-collapse", "word-spacing",
    "writing-mode",
    "line-height", "text-align", "text-align-last", "text-indent",
    "text-transform",
    // CSS alone has it, so only a `style` or a sheet can say it.
    "mix-blend-mode",
    "isolation",
    "transform", "transform-origin", "transform-box",
    "translate", "rotate", "scale",
]

/// SVG 2 geometry properties (§4.2). Mirrors Rust `GEOMETRY_PROPERTIES`.
private let geometryProperties: Set<String> = [
    "x", "y", "width", "height", "cx", "cy", "r", "rx", "ry", "d",
]

/// As Chrome has it: of a drawing only the outermost takes its size from CSS (one inside
/// another keeps its attributes), and of a use only the place.
private func cssGeometryApplies(_ tag: String, _ prop: String, outermost: Bool) -> Bool {
    switch prop {
    case "x", "y", "width", "height":
        if tag == "svg" { return outermost && (prop == "width" || prop == "height") }
        if tag == "use" { return prop == "x" || prop == "y" }
        return tag == "rect" || tag == "image" || tag == "foreignObject"
    case "cx", "cy":
        return tag == "circle" || tag == "ellipse"
    case "r":
        return tag == "circle"
    case "rx", "ry":
        return tag == "rect" || tag == "ellipse"
    case "d":
        return tag == "path"
    default:
        return false
    }
}

/// Unwrap CSS `d` (`path('...')`, `path("...")`, or `none`). Mirrors Rust `parse_css_path_d`.
/// A path that is not whole is refused: the attribute keeps what stands before a fault, CSS none of it.
private func parseCssPathD(_ raw: String) -> String? {
    let s = trimSvgWs(raw)
    if cssAsciiLower(s) == "none" { return "" }
    guard s.count >= 6, cssAsciiLower(String(s.prefix(5))) == "path(", s.last == ")" else { return nil }
    let inner = trimSvgWs(String(s.dropFirst(5).dropLast()))
    guard inner.count >= 2, let quote = inner.first, (quote == "'" || quote == "\""), inner.last == quote else {
        return nil
    }
    // Letter by letter as CSS counts them: a `Character` may be two (a carriage return and a line feed).
    let body = Array(inner.unicodeScalars.dropFirst().dropLast())
    var out = String.UnicodeScalarView()
    var i = 0
    func hexDigit(_ at: Int) -> UInt32? {
        guard at < body.count, body[at].isASCII else { return nil }
        return Character(body[at]).hexDigitValue.map(UInt32.init)
    }
    while i < body.count {
        let c = body[i]
        i += 1
        if c == "\\" {
            guard i < body.count else { return nil }
            if var code = hexDigit(i) {
                // One to six hex digits, and one white space after them, name a letter by its number.
                i += 1
                var digits = 1
                while digits < 6, let d = hexDigit(i) { code = code * 16 + d; digits += 1; i += 1 }
                if i < body.count, [" ", "\t", "\n", "\u{0C}", "\r"].contains(body[i]) {
                    i += body[i] == "\r" && i + 1 < body.count && body[i + 1] == "\n" ? 2 : 1
                }
                guard let letter = Unicode.Scalar(code) else { return nil }
                out.append(letter)
            } else if ["\n", "\u{0C}", "\r"].contains(body[i]) {
                // A line end after the backslash is dropped.
                i += body[i] == "\r" && i + 1 < body.count && body[i + 1] == "\n" ? 2 : 1
            } else {
                out.append(body[i])
                i += 1
            }
        } else if c == quote.unicodeScalars.first || c == "\n" || c == "\r" || c == "\u{0C}" {
            return nil
        } else {
            out.append(c)
        }
    }
    let path = String(out)
    return readPathD(path).whole ? path : nil
}

/// Validate a CSS geometry length (number with optional unit directly attached,
/// or a valid `calc(...)` expression). Mirrors Rust `is_valid_css_geometry_length`.
private func isValidCssGeometryLength(_ raw: String, nonNegative: Bool, calcAllowUnitless: Bool = true) -> Bool {
    let s = trimSvgWs(raw)
    if isCssCalc(s) {
        return evalCssCalc(
            s,
            mode: .length,
            whole: 100.0,
            font: 16.0,
            rootFont: 16.0,
            rootVw: 100.0,
            rootVh: 100.0,
            allowUnitless: calcAllowUnitless,
            allowPct: true,
            pctAsNumber: false
        ) != nil
    }
    let bytes = Array(s.utf8)
    var i = 0
    if i < bytes.count && (bytes[i] == 43 || bytes[i] == 45) { i += 1 }
    let intStart = i
    while i < bytes.count && bytes[i] >= 48 && bytes[i] <= 57 { i += 1 }
    var any = i > intStart
    if i < bytes.count && bytes[i] == 46 {
        i += 1
        let fracStart = i
        while i < bytes.count && bytes[i] >= 48 && bytes[i] <= 57 { i += 1 }
        any = any || (i > fracStart)
    }
    if !any { return false }
    if i < bytes.count && (bytes[i] == 101 || bytes[i] == 69) {
        var j = i + 1
        if j < bytes.count && (bytes[j] == 43 || bytes[j] == 45) { j += 1 }
        let expStart = j
        while j < bytes.count && bytes[j] >= 48 && bytes[j] <= 57 { j += 1 }
        if j > expStart { i = j }
    }
    let numStr = String(decoding: bytes[0..<i], as: UTF8.self)
    guard let v = parseSvgNumberStrict(numStr) else { return false }
    if nonNegative && v < 0.0 { return false }
    let unit = cssAsciiLower(String(decoding: bytes[i..<bytes.count], as: UTF8.self))
    switch unit {
    case "", "px", "in", "cm", "mm", "q", "pt", "pc", "%",
         "em", "rem", "ex", "rex", "ch", "rch", "ic", "ric", "lh", "rlh", "cap", "rcap",
         "vw", "vh", "vi", "vb", "vmin", "vmax",
         "svw", "svh", "svi", "svb", "svmin", "svmax",
         "lvw", "lvh", "lvi", "lvb", "lvmin", "lvmax",
         "dvw", "dvh", "dvi", "dvb", "dvmin", "dvmax",
         "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax":
        return true
    default:
        return false
    }
}

/// Validate and normalize one CSS geometry property value for `node`.
/// Mirrors Rust `resolve_css_geometry_value`.
private func resolveCssGeometryValue(_ prop: String, _ raw: String, _ parentGeom: [String: String]) -> String? {
    let s = trimSvgWs(raw)
    let low = cssAsciiLower(s)
    if low == "inherit" {
        if let inherited = parentGeom[prop] { return inherited }
        return prop == "d" ? "" : ["x", "y", "cx", "cy", "r"].contains(prop) ? "0" : "auto"
    }
    // None of the ten is handed down, so `unset` and `revert` are the initial value too.
    if ["initial", "unset", "revert"].contains(low) {
        return prop == "d" ? "" : ["x", "y", "cx", "cy", "r"].contains(prop) ? "0" : "auto"
    }
    if prop == "d" { return parseCssPathD(s) }
    if (prop == "width" || prop == "height" || prop == "rx" || prop == "ry") && low == "auto" {
        return "auto"
    }
    let nonNegative = (prop == "width" || prop == "height" || prop == "r" || prop == "rx" || prop == "ry")
    let calcAllowUnitless = !(prop == "width" || prop == "height")
    return isValidCssGeometryLength(s, nonNegative: nonNegative, calcAllowUnitless: calcAllowUnitless) ? s : nil
}

private struct CssDecl {
    let prop: String
    let value: String
    let important: Bool
}

private final class CssSelectorListBox {
    let arms: [[CssStep]]
    init(_ arms: [[CssStep]]) { self.arms = arms }
}

private final class CssScopeChainBox {
    let scopes: [CssScope]
    let hasEndPrefix: [Bool]
    init(_ scopes: [CssScope]) {
        self.scopes = scopes
        var prefix: [Bool] = []
        prefix.reserveCapacity(scopes.count)
        var anyEnd = false
        for sc in scopes {
            if sc.endArms != nil { anyEnd = true }
            prefix.append(anyEnd)
        }
        self.hasEndPrefix = prefix
    }
}

private struct CssScope {
    let implicitNid: Int?
    let startArms: [[CssStep]]?
    let endArms: [[CssStep]]?
}

/// One selector with its rule's declarations; `order` is the rule's position in
/// the concatenated sheet.
private struct CssRule {
    let steps: [CssStep]
    /// CSS's specificity: ids, then classes, then types.
    let weight: Int
    let decls: [CssDecl]
    let order: Int
    let layerId: Int
    let scopeChain: CssScopeChainBox
}

private enum CssComb {
    case descendant
    case child
    case adjacent
    case generalSibling
}

private enum CssNsFilter {
    case any
    case none
    case uri(String)
}

private enum CssAttrOp {
    case exists
    case eq
    case includes
    case dashMatch
    case prefix
    case suffix
    case substring
}

/// A name of CSS, held and compared code point by code point as a browser does it.
/// Swift's own `==` goes by letters: an `\u{E9}` and an `e` with U+0301 after it are one there.
private struct CssWord: Hashable {
    let text: String

    static func == (a: CssWord, b: CssWord) -> Bool { cssSame(a.text, b.text) }

    func hash(into hasher: inout Hasher) {
        for byte in text.utf8 { hasher.combine(byte) }
        hasher.combine(0xFF as UInt8)
    }
}

func cssSame(_ a: String, _ b: String) -> Bool { a.utf8.elementsEqual(b.utf8) }

/// Whether `want` stands somewhere in `got`, by code points: `e` stands in an `e` with an accent after it.
private func cssHolds(_ got: String, _ want: String) -> Bool {
    let g = Array(got.utf8), w = Array(want.utf8)
    guard !w.isEmpty, g.count >= w.count else { return false }
    return (0...(g.count - w.count)).contains { g[$0..<($0 + w.count)].elementsEqual(w) }
}

private struct CssAttrKey: Hashable {
    let ns: CssWord
    let name: CssWord

    init(ns: String, name: String) {
        self.ns = CssWord(text: ns)
        self.name = CssWord(text: name)
    }
}

private struct CssAttrMatcher {
    let ns: CssNsFilter
    let name: String
    let op: CssAttrOp
    let value: String
    let ci: Bool
}

private indirect enum CssPseudo {
    case root
    case scope
    case whereScope
    case neverMatch
    case empty
    case firstChild
    case lastChild
    case onlyChild
    case firstOfType
    case lastOfType
    case onlyOfType
    case nthChild(Int, Int, Int, [[CssStep]]?)
    case nthLastChild(Int, Int, Int, [[CssStep]]?)
    case nthOfType(Int, Int)
    case nthLastOfType(Int, Int)
    case not(CssSelectorListBox)
    case isAny(CssSelectorListBox)
    case has(Int, [(CssComb, [CssStep])])
    case lang([String])
}

/// What an element must be: `svg|rect.a#b[k=v]:not(.q)`. `*` asks nothing.
private struct CssStep {
    var comb: CssComb = .descendant
    var ns: CssNsFilter = .any
    var tag: String? = nil
    var ids: [String] = []
    var classes: [String] = []
    var attrs: [CssAttrMatcher] = []
    var pseudos: [CssPseudo] = []
}

/// Pre-order DOM snapshot node for CSS selector matching.
private final class CssNode {
    let tag: String
    let ns: String
    let id: String?
    let classes: Set<CssWord>
    let attrs: [CssAttrKey: String]
    let parent: Int?
    var children: [Int] = []
    let childIndex: Int
    var typeIndex: Int = 0
    var typeCount: Int = 1
    let hasNonEmptyText: Bool
    let lang: String?
    let isShadow: Bool

    init(tag: String, ns: String, id: String?, classes: Set<CssWord>, attrs: [CssAttrKey: String],
         parent: Int?, childIndex: Int, hasNonEmptyText: Bool, lang: String?, isShadow: Bool = false) {
        self.tag = tag
        self.ns = ns
        self.id = id
        self.classes = classes
        self.attrs = attrs
        self.parent = parent
        self.childIndex = childIndex
        self.hasNonEmptyText = hasNonEmptyText
        self.lang = lang
        self.isShadow = isShadow
    }
}

private struct CssOfCacheKey: Hashable {
    let parent: Int
    let pseudoId: Int
    let scopeRoot: Int
}

private struct CssHasCacheKey: Hashable {
    let parent: Int
    let pseudoId: Int
    let armIdx: Int
    let scopeRoot: Int
}

private struct CssIsCacheKey: Hashable {
    let boxId: ObjectIdentifier
    let nid: Int
    let scopeRoot: Int
}

private struct CssScopeInCacheKey: Hashable {
    let chainId: ObjectIdentifier
    let idx: Int
    let r: Int
    let target: Int
}

private final class CssMatchCache {
    var ofMap: [CssOfCacheKey: [Int: (Int, Int)]] = [:]
    var hasTilde: [CssHasCacheKey: Int] = [:]
    var isMap: [CssIsCacheKey: Bool] = [:]
    var notMap: [CssIsCacheKey: Bool] = [:]
    var scopeIn: [CssScopeInCacheKey: Bool] = [:]
}

func cssAsciiLower(_ s: String) -> String {
    var out = String.UnicodeScalarView()
    out.reserveCapacity(s.unicodeScalars.count)
    for u in s.unicodeScalars {
        if u.value >= 65 && u.value <= 90, let low = Unicode.Scalar(u.value + 32) {
            out.append(low)
        } else {
            out.append(u)
        }
    }
    return String(out)
}

private func cssAnPlusBMatches(_ a: Int, _ b: Int, _ pos1: Int) -> Bool {
    if a <= -1_073_741_824 || a >= 1_073_741_824 || b <= -1_073_741_824 || b >= 1_073_741_824 {
        return false
    }
    if a == 0 { return pos1 == b }
    let diff = Int64(pos1) - Int64(b)
    let a64 = Int64(a)
    return diff % a64 == 0 && (a > 0 ? diff >= 0 : diff <= 0)
}

private func cssAttrValMatches(_ gotRaw: String, _ m: CssAttrMatcher) -> Bool {
    if m.op == .exists { return true }
    let got = m.ci ? cssAsciiLower(gotRaw) : gotRaw
    let want = m.ci ? cssAsciiLower(m.value) : m.value
    switch m.op {
    case .exists: return true
    case .eq: return cssSame(got, want)
    case .includes:
        if want.isEmpty || want.unicodeScalars.contains(where: isSvgWsScalar) { return false }
        return splitSvgWs(got).contains { cssSame($0, want) }
    case .dashMatch:
        if cssSame(got, want) { return true }
        let g = Array(got.unicodeScalars), w = Array(want.unicodeScalars)
        return g.count > w.count && Array(g.prefix(w.count)) == w && g[w.count] == "-"
    case .prefix:
        if want.isEmpty { return false }
        let g = Array(got.unicodeScalars), w = Array(want.unicodeScalars)
        return g.count >= w.count && Array(g.prefix(w.count)) == w
    case .suffix:
        if want.isEmpty { return false }
        let g = Array(got.unicodeScalars), w = Array(want.unicodeScalars)
        return g.count >= w.count && Array(g.suffix(w.count)) == w
    case .substring:
        return cssHolds(got, want)
    }
}

private func cssAttrMatches(_ attrs: [CssAttrKey: String], _ m: CssAttrMatcher) -> Bool {
    switch m.ns {
    case .none:
        guard let got = attrs[CssAttrKey(ns: "", name: m.name)] else { return false }
        return cssAttrValMatches(got, m)
    case .uri(let u):
        guard let got = attrs[CssAttrKey(ns: u, name: m.name)] else { return false }
        return cssAttrValMatches(got, m)
    case .any:
        for (k, got) in attrs where cssSame(k.name.text, m.name) {
            if cssAttrValMatches(got, m) { return true }
        }
        return false
    }
}

private func cssPrevSibling(_ dom: [CssNode], _ nid: Int) -> Int? {
    guard let p = dom[nid].parent else { return nil }
    let idx = dom[nid].childIndex
    return idx > 0 ? dom[p].children[idx - 1] : nil
}

private func cssStepMatchesDom(
    _ step: CssStep,
    _ dom: [CssNode],
    _ nid: Int,
    _ cache: CssMatchCache,
    _ scopeRoot: Int? = nil
) -> Bool {
    let node = dom[nid]
    switch step.ns {
    case .any: break
    case .none: if !node.ns.isEmpty { return false }
    case .uri(let u): if !cssSame(node.ns, u) { return false }
    }
    if let t = step.tag, !cssSame(t, node.tag) { return false }
    for id in step.ids where !(node.id.map { cssSame($0, id) } ?? false) { return false }
    for c in step.classes where !node.classes.contains(CssWord(text: c)) { return false }
    for am in step.attrs where !cssAttrMatches(node.attrs, am) { return false }
    func siblings() -> ([Int], Int) {
        if let p = node.parent { return (dom[p].children, node.childIndex) }
        return ([nid], 0)
    }
    for ps in step.pseudos {
        switch ps {
        case .root: if node.parent != nil || node.isShadow { return false }
        case .scope, .whereScope:
            if let sr = scopeRoot {
                if nid != sr { return false }
            } else {
                if node.parent != nil || node.isShadow { return false }
            }
        case .neverMatch: return false
        case .empty: if !node.children.isEmpty || node.hasNonEmptyText { return false }
        case .firstChild: if siblings().1 != 0 { return false }
        case .lastChild:
            let (sibs, idx) = siblings()
            if idx + 1 != sibs.count { return false }
        case .onlyChild: if siblings().0.count != 1 { return false }
        case .firstOfType: if node.typeIndex != 0 { return false }
        case .lastOfType: if node.typeIndex + 1 != node.typeCount { return false }
        case .onlyOfType: if node.typeCount != 1 { return false }
        case .nthOfType(let a, let b):
            if !cssAnPlusBMatches(a, b, node.typeIndex + 1) { return false }
        case .nthLastOfType(let a, let b):
            if !cssAnPlusBMatches(a, b, node.typeCount - node.typeIndex) { return false }
        case .nthChild(let a, let b, let pid, let ofSels),
             .nthLastChild(let a, let b, let pid, let ofSels):
            let isLast: Bool
            if case .nthLastChild = ps { isLast = true } else { isLast = false }
            let (sibs, idx) = siblings()
            if let sels = ofSels {
                let ck = CssOfCacheKey(parent: node.parent ?? -1, pseudoId: pid, scopeRoot: scopeRoot ?? -1)
                let map: [Int: (Int, Int)]
                if let cached = cache.ofMap[ck] {
                    map = cached
                } else {
                    var matched: [Int] = []
                    for sib in sibs {
                        if sels.contains(where: { cssSelectsDom($0, dom, sib, nil, cache, scopeRoot) }) {
                            matched.append(sib)
                        }
                    }
                    let total = matched.count
                    var built: [Int: (Int, Int)] = [:]
                    built.reserveCapacity(total)
                    for (pos, s) in matched.enumerated() {
                        built[s] = (pos, total)
                    }
                    cache.ofMap[ck] = built
                    map = built
                }
                guard let (pos, total) = map[nid] else { return false }
                let pos1 = isLast ? (total - pos) : (pos + 1)
                if !cssAnPlusBMatches(a, b, pos1) { return false }
            } else {
                let pos1 = isLast ? (sibs.count - idx) : (idx + 1)
                if !cssAnPlusBMatches(a, b, pos1) { return false }
            }
        case .not(let box):
            let ck = CssIsCacheKey(boxId: ObjectIdentifier(box), nid: nid, scopeRoot: scopeRoot ?? -1)
            let hit: Bool
            if let cached = cache.notMap[ck] {
                hit = cached
            } else {
                hit = box.arms.contains(where: { cssSelectsDom($0, dom, nid, nil, cache, scopeRoot) })
                cache.notMap[ck] = hit
            }
            if hit { return false }
        case .isAny(let box):
            let ck = CssIsCacheKey(boxId: ObjectIdentifier(box), nid: nid, scopeRoot: scopeRoot ?? -1)
            let hit: Bool
            if let cached = cache.isMap[ck] {
                hit = cached
            } else {
                hit = box.arms.contains(where: { cssSelectsDom($0, dom, nid, nil, cache, scopeRoot) })
                cache.isMap[ck] = hit
            }
            if !hit { return false }
        case .has(let pid, let relList):
            if !cssHasMatchesDom(pid, relList, dom, nid, cache, scopeRoot) { return false }
        case .lang(let langs):
            guard let lang = node.lang else { return false }
            let ll = Array(cssAsciiLower(lang).unicodeScalars)
            let hit = langs.contains { rng in
                let r = Array(rng.unicodeScalars)
                return ll == r || (ll.count > r.count && Array(ll.prefix(r.count)) == r && ll[r.count] == "-")
            }
            if !hit { return false }
        }
    }
    return true
}

/// Iterative right-to-left frontier matcher over `steps` against `dom[nid]`.
/// Each combinator step visits every candidate ancestor/sibling at most once,
/// keeping matching O(N) per step with zero recursion (row 741).
private func cssSelectsDom(
    _ steps: [CssStep],
    _ dom: [CssNode],
    _ nid: Int,
    _ anchor: (CssComb, Int)?,
    _ cache: CssMatchCache,
    _ scopeRoot: Int? = nil
) -> Bool {
    if steps.isEmpty { return true }
    let lastIdx = steps.count - 1
    if !cssStepMatchesDom(steps[lastIdx], dom, nid, cache, scopeRoot) { return false }
    var curSet: [Int] = [nid]
    if lastIdx > 0 {
        for stepIdx in stride(from: lastIdx, through: 1, by: -1) {
            let comb = steps[stepIdx].comb
            let prevStep = steps[stepIdx - 1]
            var nextSet: [Int] = []
            var visited: Set<Int> = []
            switch comb {
            case .child:
                for cur in curSet {
                    if let p = dom[cur].parent, visited.insert(p).inserted,
                       cssStepMatchesDom(prevStep, dom, p, cache, scopeRoot) {
                        nextSet.append(p)
                    }
                }
            case .descendant:
                for cur in curSet {
                    var p = dom[cur].parent
                    while let pid = p {
                        if !visited.insert(pid).inserted { break }
                        if cssStepMatchesDom(prevStep, dom, pid, cache, scopeRoot) {
                            nextSet.append(pid)
                        }
                        p = dom[pid].parent
                    }
                }
            case .adjacent:
                for cur in curSet {
                    if let prev = cssPrevSibling(dom, cur), visited.insert(prev).inserted,
                       cssStepMatchesDom(prevStep, dom, prev, cache, scopeRoot) {
                        nextSet.append(prev)
                    }
                }
            case .generalSibling:
                for cur in curSet {
                    var prev = cssPrevSibling(dom, cur)
                    while let sid = prev {
                        if !visited.insert(sid).inserted { break }
                        if cssStepMatchesDom(prevStep, dom, sid, cache, scopeRoot) {
                            nextSet.append(sid)
                        }
                        prev = cssPrevSibling(dom, sid)
                    }
                }
            }
            if nextSet.isEmpty { return false }
            curSet = nextSet
        }
    }
    guard let (lead, aNid) = anchor else { return true }
    switch lead {
    case .child:
        return curSet.contains { dom[$0].parent == aNid }
    case .descendant:
        var visited: Set<Int> = []
        for cur in curSet {
            var p = dom[cur].parent
            while let pid = p {
                if pid == aNid { return true }
                if !visited.insert(pid).inserted { break }
                p = dom[pid].parent
            }
        }
        return false
    case .adjacent:
        return curSet.contains { cssPrevSibling(dom, $0) == aNid }
    case .generalSibling:
        var visited: Set<Int> = []
        for cur in curSet {
            var prev = cssPrevSibling(dom, cur)
            while let sid = prev {
                if sid == aNid { return true }
                if !visited.insert(sid).inserted { break }
                prev = cssPrevSibling(dom, sid)
            }
        }
        return false
    }
}

private func cssHasMatchesDom(
    _ pseudoId: Int,
    _ relList: [(CssComb, [CssStep])],
    _ dom: [CssNode],
    _ anchorNid: Int,
    _ cache: CssMatchCache,
    _ scopeRoot: Int? = nil
) -> Bool {
    for (armIdx, (lead, steps)) in relList.enumerated() {
        if steps.isEmpty { continue }
        switch lead {
        case .child where steps.count == 1:
            if dom[anchorNid].children.contains(where: { cssSelectsDom(steps, dom, $0, (lead, anchorNid), cache, scopeRoot) }) {
                return true
            }
        case .descendant, .child:
            var stk = Array(dom[anchorNid].children.reversed())
            while let cand = stk.popLast() {
                if cssSelectsDom(steps, dom, cand, (lead, anchorNid), cache, scopeRoot) { return true }
                stk.append(contentsOf: dom[cand].children.reversed())
            }
        case .adjacent, .generalSibling:
            guard let p = dom[anchorNid].parent else { continue }
            let sibs = dom[p].children
            let idx = dom[anchorNid].childIndex
            if idx + 1 >= sibs.count { continue }
            if steps.count == 1 {
                if lead == .adjacent {
                    if cssSelectsDom(steps, dom, sibs[idx + 1], (lead, anchorNid), cache, scopeRoot) { return true }
                } else {
                    let ck = CssHasCacheKey(parent: p, pseudoId: pseudoId, armIdx: armIdx, scopeRoot: scopeRoot ?? -1)
                    let maxIdx: Int
                    if let cached = cache.hasTilde[ck] {
                        maxIdx = cached
                    } else {
                        var found = -1
                        for si in stride(from: sibs.count - 1, through: 0, by: -1) {
                            if cssStepMatchesDom(steps[0], dom, sibs[si], cache, scopeRoot) {
                                found = si
                                break
                            }
                        }
                        cache.hasTilde[ck] = found
                        maxIdx = found
                    }
                    if idx < maxIdx { return true }
                }
            } else {
                var stk = Array(sibs[(idx + 1)...].reversed())
                while let cand = stk.popLast() {
                    if cssSelectsDom(steps, dom, cand, (lead, anchorNid), cache, scopeRoot) { return true }
                    stk.append(contentsOf: dom[cand].children.reversed())
                }
            }
        }
    }
    return false
}

private func buildCssDom(_ root: XMLElement) -> [CssNode] {
    var dom: [CssNode] = []
    var stack: [(XMLElement, Int?, [String: String], String?)] = [(root, nil, ["": ""], nil)]
    while let (node, parentId, prevNs, inhLang) = stack.popLast() {
        var nsMap = prevNs
        for nsNode in node.namespaces ?? [] {
            let pfx = nsNode.name ?? ""
            let uri = nsNode.stringValue ?? ""
            nsMap[pfx] = uri
        }
        for attr in node.attributes ?? [] {
            guard let rawName = attr.name, let val = attr.stringValue else { continue }
            if rawName == "xmlns" {
                nsMap[""] = val
            } else if rawName.hasPrefix("xmlns:") {
                nsMap[String(rawName.dropFirst(6))] = val
            }
        }
        var attrs: [CssAttrKey: String] = [:]
        var ownLang: String? = nil
        for attr in node.attributes ?? [] {
            guard let rawName = attr.name, let val = attr.stringValue else { continue }
            if rawName == "xmlns" || rawName.hasPrefix("xmlns:") || cssSame(rawName, svgXlinkHrefAttr) { continue }
            let aNs: String
            let aLoc: String
            if let colon = rawName.firstIndex(of: ":") {
                let pfx = String(rawName[..<colon])
                aLoc = String(rawName[rawName.index(after: colon)...])
                if pfx == "xml" {
                    aNs = "http://www.w3.org/XML/1998/namespace"
                } else if let u = attr.uri, !u.isEmpty {
                    aNs = u
                } else {
                    aNs = nsMap[pfx] ?? ""
                }
            } else {
                aNs = ""
                aLoc = rawName
            }
            attrs[CssAttrKey(ns: aNs, name: aLoc)] = val
            if aNs == "http://www.w3.org/XML/1998/namespace" && aLoc == "lang" {
                ownLang = val
            } else if aNs.isEmpty && aLoc == "lang" && ownLang == nil {
                ownLang = val
            }
        }
        let local = node.localName ?? node.name ?? ""
        let ns: String
        if let u = node.uri, !u.isEmpty {
            ns = u
        } else if let name = node.name, let colon = name.firstIndex(of: ":") {
            let pfx = String(name[..<colon])
            ns = nsMap[pfx] ?? ""
        } else {
            ns = nsMap[""] ?? ""
        }
        let lang = ownLang ?? inhLang
        var hasText = false
        var elemKids: [XMLElement] = []
        for ch in node.children ?? [] {
            if let e = ch as? XMLElement {
                elemKids.append(e)
            } else if ch.kind == .text, let s = ch.stringValue, !s.isEmpty {
                hasText = true
            }
        }
        let nid = dom.count
        let childIndex: Int
        if let pid = parentId {
            childIndex = dom[pid].children.count
            dom[pid].children.append(nid)
        } else {
            childIndex = 0
        }
        let id = attrs[CssAttrKey(ns: "", name: "id")]
        let classes = Set(splitSvgWs(attrs[CssAttrKey(ns: "", name: "class")] ?? "").map { CssWord(text: $0) })
        dom.append(CssNode(
            tag: local, ns: ns, id: id, classes: classes, attrs: attrs,
            parent: parentId, childIndex: childIndex, hasNonEmptyText: hasText, lang: lang
        ))
        for ch in elemKids.reversed() {
            stack.append((ch, nid, nsMap, lang))
        }
    }
    for entry in dom where !entry.children.isEmpty {
        var counts: [CssAttrKey: Int] = [:]
        for cid in entry.children {
            let key = CssAttrKey(ns: dom[cid].ns, name: dom[cid].tag)
            let idxT = counts[key] ?? 0
            dom[cid].typeIndex = idxT
            counts[key] = idxT + 1
        }
        for cid in entry.children {
            let key = CssAttrKey(ns: dom[cid].ns, name: dom[cid].tag)
            dom[cid].typeCount = counts[key] ?? 1
        }
    }
    return dom
}

/// Scalar index just past a CSS quoted string starting at `scalars[start]` (`'` or `"`).
/// Follows CSS Syntax 3 §4.3.5: backslash escapes the next scalar (or CRLF);
/// an unescaped line end terminates a `<bad-string-token>` before the line end;
/// EOF closes the string.
private func cssStringEnd(_ scalars: [Unicode.Scalar], _ start: Int) -> Int {
    let quote = scalars[start]
    var i = start + 1
    let n = scalars.count
    while i < n {
        let c = scalars[i]
        if c == "\\" {
            if i + 1 < n {
                if scalars[i + 1] == "\r" && i + 2 < n && scalars[i + 2] == "\n" {
                    i += 3
                } else {
                    i += 2
                }
            } else {
                i += 1
            }
        } else if c == quote {
            return i + 1
        } else if c == "\n" || c == "\r" || c == "\u{0C}" {
            return i
        } else {
            i += 1
        }
    }
    return n
}

private func isAsciiAlnumOrUs(_ c: Unicode.Scalar) -> Bool {
    let v = c.value
    return (v >= 48 && v <= 57) || (v >= 65 && v <= 90) || (v >= 97 && v <= 122) || v == 95
}

private func isCssTokSepScalar(_ c: Unicode.Scalar) -> Bool {
    isSvgWsScalar(c) || c == "\u{01}"
}

private func trimCssTokSep(_ s: String) -> String {
    let scalars = Array(s.unicodeScalars)
    var lo = 0
    var hi = scalars.count
    while lo < hi && isCssTokSepScalar(scalars[lo]) { lo += 1 }
    while hi > lo && isCssTokSepScalar(scalars[hi - 1]) { hi -= 1 }
    return String(String.UnicodeScalarView(scalars[lo..<hi]))
}

private func hasCssCommentOpen(_ s: String) -> Bool {
    var prevSlash = false
    for b in s.utf8 {
        if prevSlash && b == 42 { return true }
        prevSlash = (b == 47)
    }
    return false
}

private func stripCssComments(_ s: String) -> String {
    guard hasCssCommentOpen(s) else { return s }
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var out = String.UnicodeScalarView()
    out.reserveCapacity(n)
    var i = 0
    while i < n {
        let c = scalars[i]
        if c == "'" || c == "\"" {
            let end = cssStringEnd(scalars, i)
            out.append(contentsOf: scalars[i..<end])
            i = end
        } else if (c == "u" || c == "U"), let uEnd = cssUnquotedUrlEnd(scalars, i) {
            out.append(contentsOf: scalars[i..<uEnd])
            i = uEnd
        } else if c == "/" && i + 1 < n && scalars[i + 1] == "*" {
            let prevOk = i > 0 && (isAsciiAlnumOrUs(scalars[i - 1]) || scalars[i - 1] == "-" || scalars[i - 1].value >= 0x80)
            i += 2
            var closed = false
            while i + 1 < n {
                if scalars[i] == "*" && scalars[i + 1] == "/" {
                    i += 2
                    closed = true
                    break
                }
                i += 1
            }
            if !closed { break }
            if prevOk && i < n && (isAsciiAlnumOrUs(scalars[i]) || scalars[i] == "-" || scalars[i] == "\\" || scalars[i] == "(" || scalars[i] == "%" || scalars[i].value >= 0x80) {
                out.append("\u{01}")
            }
        } else {
            out.append(c)
            i += 1
        }
    }
    return String(out)
}

/// The place after the CSS escape that starts at `i`; CR LF counts as one.
private func skipCssEscapeScalars(_ scalars: [Unicode.Scalar], _ i: Int) -> Int {
    let n = scalars.count
    if i + 2 < n && scalars[i + 1] == "\r" && scalars[i + 2] == "\n" {
        return i + 3
    }
    return min(i + 2, n)
}

/// CSS Syntax Level 3 EOF auto-closing of unclosed strings, unquoted `url(...)`,
/// and open `(`, `[`, `{` delimiters on a comment-stripped CSS string.
private func cssCloseOpenEof(_ s: String) -> String {
    guard s.utf8.last == 92 || s.utf8.contains(where: { $0 == 40 || $0 == 91 || $0 == 123 || $0 == 39 || $0 == 34 }) else {
        return s
    }
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var stack: [Unicode.Scalar] = []
    var unclosedQuote: Unicode.Scalar? = nil
    var dropTrailingBs = false
    var replaceTrailingBs = false
    var unclosedUrl = false
    var i = 0
    // Swift's plain `break` in a `switch` leaves the `switch` alone.
    scan: while i < n {
        let c = sc[i]
        if c == "\\" {
            if i + 1 >= n {
                replaceTrailingBs = true
                break
            }
            i = skipCssEscapeScalars(sc, i)
            continue
        }
        if c == "'" || c == "\"" {
            let q = c
            var j = i + 1
            var closed = false
            while j < n {
                let ch = sc[j]
                if ch == "\\" {
                    if j + 1 >= n {
                        dropTrailingBs = true
                        j = n
                        break
                    }
                    if sc[j + 1] == "\n" || sc[j + 1] == "\r" || sc[j + 1] == "\u{0C}" {
                        if sc[j + 1] == "\r" && j + 2 < n && sc[j + 2] == "\n" {
                            j += 3
                        } else {
                            j += 2
                        }
                    } else if cssHexValue(sc[j + 1]) != nil {
                        var k = j + 1
                        let lim = min(n, j + 7)
                        while k < lim && cssHexValue(sc[k]) != nil {
                            k += 1
                        }
                        if k < n && isSvgWsScalar(sc[k]) {
                            if sc[k] == "\r" && k + 1 < n && sc[k + 1] == "\n" {
                                k += 2
                            } else {
                                k += 1
                            }
                        }
                        j = k
                    } else {
                        j = skipCssEscapeScalars(sc, j)
                    }
                } else if ch == q {
                    j += 1
                    closed = true
                    break
                } else if ch == "\n" || ch == "\r" || ch == "\u{0C}" {
                    closed = true
                    break
                } else {
                    j += 1
                }
            }
            if !closed {
                unclosedQuote = q
                break
            }
            i = j
            continue
        }
        if (c == "u" || c == "U") && i + 4 <= n && sc[i + 3] == "("
            && (sc[i + 1] == "r" || sc[i + 1] == "R")
            && (sc[i + 2] == "l" || sc[i + 2] == "L") {
            let prevOk = i == 0 || (!isCssIdentScalar(sc[i - 1]) && sc[i - 1] != "\\" && sc[i - 1] != "#" && sc[i - 1] != "@")
            if prevOk {
                switch cssScanUnquotedUrl(sc, i + 3) {
                case .bad:
                    var j = i + 4
                    while j < n {
                        if sc[j] == "\\" {
                            j = skipCssEscapeScalars(sc, j)
                        } else if sc[j] == ")" {
                            j += 1
                            break
                        } else {
                            j += 1
                        }
                    }
                    i = j
                    continue
                case .valid(let ue):
                    if ue == n && sc[n - 1] != ")" {
                        unclosedUrl = true
                        break scan
                    }
                    i = ue
                    continue
                case .quoted:
                    break
                }
            }
            stack.append(")")
            i += 4
            continue
        }
        if c == "(" {
            stack.append(")")
        } else if c == "[" {
            stack.append("]")
        } else if c == "{" {
            stack.append("}")
        } else if c == ")" || c == "]" || c == "}" {
            if stack.last == c {
                _ = stack.popLast()
            }
        }
        i += 1
    }
    if unclosedQuote == nil && !unclosedUrl && stack.isEmpty && !replaceTrailingBs {
        return s
    }
    var out: String
    if dropTrailingBs {
        out = String(String.UnicodeScalarView(sc[0..<(n - 1)]))
    } else if replaceTrailingBs {
        out = String(String.UnicodeScalarView(sc[0..<(n - 1)])) + "\u{FFFD}"
    } else {
        out = s
    }
    if let q = unclosedQuote { out.unicodeScalars.append(q) }
    if unclosedUrl { out.unicodeScalars.append(")") }
    for ch in stack.reversed() { out.unicodeScalars.append(ch) }
    return out
}

/// Split a CSS declaration list on `;` outside quoted strings, escapes, unquoted `url()`,
/// and balanced delimiters (`()`, `[]`, `{}`).
private func splitCssDeclarations(_ body: String) -> [String] {
    let clean = stripCssComments(body)
    let scalars = Array(clean.unicodeScalars)
    let n = scalars.count
    var items: [String] = []
    var start = 0
    var i = 0
    var stack: [Unicode.Scalar] = []
    while i < n {
        let c = scalars[i]
        if (c == "u" || c == "U"), let uEnd = cssUnquotedUrlEnd(scalars, i) {
            i = uEnd
            continue
        }
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            stack.append(")"); i += 1
        } else if c == "[" {
            stack.append("]"); i += 1
        } else if c == "{" {
            stack.append("}"); i += 1
        } else if c == ")" || c == "]" || c == "}" {
            if stack.last == c { _ = stack.popLast() }
            i += 1
        } else if c == ";" && stack.isEmpty {
            items.append(String(String.UnicodeScalarView(scalars[start..<i])))
            start = i + 1
            i += 1
        } else {
            i += 1
        }
    }
    items.append(String(String.UnicodeScalarView(scalars[start..<n])))
    return items
}

/// Take off a closing `!important` that stands outside quotes, escapes, CDO tokens,
/// unquoted `url()`, and balanced delimiters.
private func stripTopLevelImportant(_ value: String) -> (String, Bool) {
    guard value.utf8.contains(UInt8(ascii: "!")) else { return (value, false) }
    let scalars = Array(value.unicodeScalars)
    let n = scalars.count
    var i = 0
    var paren = 0
    var bracket = 0
    var brace = 0
    var lastBang: Int? = nil
    while i < n {
        let c = scalars[i]
        if (c == "u" || c == "U"), let uEnd = cssUnquotedUrlEnd(scalars, i) {
            i = uEnd
            continue
        }
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "<" && i + 4 <= n && scalars[i + 1] == "!" && scalars[i + 2] == "-" && scalars[i + 3] == "-" {
            i += 4
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if c == "{" {
            brace += 1; i += 1
        } else if c == "}" {
            if brace > 0 { brace -= 1 }; i += 1
        } else if c == "!" && paren == 0 && bracket == 0 && brace == 0 {
            lastBang = i
            i += 1
        } else {
            i += 1
        }
    }
    if let bang = lastBang {
        let tail = String(String.UnicodeScalarView(scalars[(bang + 1)..<n]))
        if cssAsciiLower(trimSvgWs(tail)) == "important" {
            let head = String(String.UnicodeScalarView(scalars[0..<bang]))
            return (trimSvgWs(head), true)
        }
    }
    return (value, false)
}

private func cssTrim(_ s: Substring) -> String {
    trimSvgWs(String(s))
}

private func cssHexValue(_ c: Unicode.Scalar) -> UInt32? {
    let v = c.value
    if v >= 48 && v <= 57 { return v - 48 }
    if v >= 65 && v <= 70 { return v - 55 }
    if v >= 97 && v <= 102 { return v - 87 }
    return nil
}

private func cssDecodeEscape(_ scalars: [Unicode.Scalar], _ pos: Int) -> (Unicode.Scalar, Int)? {
    let n = scalars.count
    let i = pos + 1
    if i >= n { return ("\u{FFFD}", n) }
    let c = scalars[i]
    if c == "\n" || c == "\r" || c == "\u{0C}" { return nil }
    if cssHexValue(c) != nil {
        let end = min(n, i + 6)
        var j = i
        var code: UInt32 = 0
        while j < end, let hv = cssHexValue(scalars[j]) {
            code = code * 16 + hv
            j += 1
        }
        if j < n {
            if scalars[j] == "\r" && j + 1 < n && scalars[j + 1] == "\n" {
                j += 2
            } else if isSvgWsScalar(scalars[j]) {
                j += 1
            }
        }
        let sc: Unicode.Scalar
        if code == 0 || code > 0x10_FFFF {
            sc = "\u{FFFD}"
        } else {
            sc = Unicode.Scalar(code) ?? "\u{FFFD}"
        }
        return (sc, j)
    }
    return (c, i + 1)
}

private func cssIsIdentStartScalar(_ c: Unicode.Scalar) -> Bool {
    let v = c.value
    return (v >= 65 && v <= 90) || (v >= 97 && v <= 122) || v == 95 || v >= 0x80
}

private func cssIsIdentContScalar(_ c: Unicode.Scalar) -> Bool {
    let v = c.value
    return cssIsIdentStartScalar(c) || (v >= 48 && v <= 57) || v == 45
}

private func cssParseIdentAt(_ scalars: [Unicode.Scalar], _ pos: Int) -> (String, Int)? {
    let n = scalars.count
    var i = pos
    if i >= n { return nil }
    var out = String.UnicodeScalarView()
    if scalars[i] == "-" {
        out.append("-")
        i += 1
        if i >= n { return nil }
        if scalars[i] == "-" {
            out.append("-")
            i += 1
        } else if scalars[i] == "\\" {
            guard let (ch, nxt) = cssDecodeEscape(scalars, i) else { return nil }
            out.append(ch)
            i = nxt
        } else if cssIsIdentStartScalar(scalars[i]) {
            out.append(scalars[i])
            i += 1
        } else {
            return nil
        }
    } else if scalars[i] == "\\" {
        guard let (ch, nxt) = cssDecodeEscape(scalars, i) else { return nil }
        out.append(ch)
        i = nxt
    } else if cssIsIdentStartScalar(scalars[i]) {
        out.append(scalars[i])
        i += 1
    } else {
        return nil
    }
    while i < n {
        if scalars[i] == "\\" {
            guard let (ch, nxt) = cssDecodeEscape(scalars, i) else { return nil }
            out.append(ch)
            i = nxt
        } else if cssIsIdentContScalar(scalars[i]) {
            out.append(scalars[i])
            i += 1
        } else {
            break
        }
    }
    return (String(out), i)
}

private func cssParseStringAt(_ scalars: [Unicode.Scalar], _ pos: Int) -> (String, Int)? {
    let n = scalars.count
    guard pos < n, scalars[pos] == "'" || scalars[pos] == "\"" else { return nil }
    let quote = scalars[pos]
    var i = pos + 1
    var out = String.UnicodeScalarView()
    while i < n {
        let c = scalars[i]
        if c == quote { return (String(out), i + 1) }
        if c == "\n" || c == "\r" || c == "\u{0C}" { return nil }
        if c == "\\" {
            if i + 1 < n && (scalars[i + 1] == "\n" || scalars[i + 1] == "\r" || scalars[i + 1] == "\u{0C}") {
                if scalars[i + 1] == "\r" && i + 2 < n && scalars[i + 2] == "\n" {
                    i += 3
                } else {
                    i += 2
                }
                continue
            }
            guard let (ch, nxt) = cssDecodeEscape(scalars, i) else { return nil }
            out.append(ch)
            i = nxt
        } else {
            out.append(c)
            i += 1
        }
    }
    return (String(out), n)
}

private func cssUnescapePropName(_ raw: String) -> String {
    let s = trimSvgWs(raw)
    if !s.unicodeScalars.contains("\\") { return cssAsciiLower(s) }
    let sc = Array(s.unicodeScalars)
    if let (ident, end) = cssParseIdentAt(sc, 0), end == sc.count {
        return cssAsciiLower(ident)
    }
    return cssAsciiLower(s)
}

/// Validate an unquoted `url(...)` token starting at `lparen` (`'('`).
/// Returns `.valid(end)` for valid unquoted URL, `.quoted` for quoted `url('...')`,
/// or `.bad` for `<bad-url-token>`.
private enum CssUnquotedUrlScan {
    case valid(Int)
    case quoted
    case bad
}

private func cssScanUnquotedUrl(_ scalars: [Unicode.Scalar], _ lparen: Int) -> CssUnquotedUrlScan {
    let n = scalars.count
    var j = lparen + 1
    while j < n && isSvgWsScalar(scalars[j]) { j += 1 }
    if j < n && (scalars[j] == "'" || scalars[j] == "\"") { return .quoted }
    while j < n && scalars[j] != ")" && !isSvgWsScalar(scalars[j]) {
        let c = scalars[j]
        let v = c.value
        if c == "'" || c == "\"" || c == "(" || v <= 0x08 || v == 0x0B || (v >= 0x0E && v <= 0x1F) || v == 0x7F {
            return .bad
        }
        if c == "\\" {
            if j + 1 >= n || scalars[j + 1] == "\n" || scalars[j + 1] == "\r" || scalars[j + 1] == "\u{0C}" {
                return .bad
            }
            j = skipCssEscapeScalars(scalars, j)
        } else {
            j += 1
        }
    }
    while j < n && isSvgWsScalar(scalars[j]) { j += 1 }
    if j < n && scalars[j] != ")" { return .bad }
    return .valid(j < n ? j + 1 : n)
}

private func cssCustomPropValueValid(_ val: String) -> Bool {
    cssValidateVarSyntax(val)
}

private func cssIsValidCustomPropName(_ raw: String) -> String? {
    let s = trimCssTokSep(raw)
    if s.utf8.count <= 2 { return nil }
    if !s.utf8.contains(UInt8(ascii: "\\")) && s.utf8.starts(with: "--".utf8) {
        let rest = s.utf8.dropFirst(2)
        if rest.allSatisfy({ ($0 >= 48 && $0 <= 57) || ($0 >= 65 && $0 <= 90) || ($0 >= 97 && $0 <= 122) || $0 == 95 || $0 == 45 }) {
            return s
        }
    }
    let sc = Array(s.unicodeScalars)
    guard let (ident, end) = cssParseIdentAt(sc, 0), end == sc.count else { return nil }
    if ident.utf8.count > 2 && ident.utf8.starts(with: "--".utf8) { return ident }
    return nil
}

/// `prop: value; ...`: a rule body or an inline `style`. Presentation,
/// geometry, and custom (`--*`) properties.
private func parseCssDeclarations(_ body: String, includeUnreadCss: Bool = false) -> [CssDecl] {
    var out: [CssDecl] = []
    for item in splitCssDeclarations(body) {
        guard let colon = item.firstIndex(of: ":") else { continue }
        let rawProp = String(item[..<colon])
        let rawVal = String(item[item.index(after: colon)...])
        if let cname = cssIsValidCustomPropName(rawProp) {
            let (value, important) = stripTopLevelImportant(trimSvgWs(rawVal))
            if cssValidateVarSyntax(value) {
                out.append(CssDecl(prop: cname, value: value, important: important))
            }
            continue
        }
        let prop = cssUnescapePropName(rawProp)
        let (value, important) = stripTopLevelImportant(trimSvgWs(rawVal))
        if value.isEmpty
            || (!cssSame(prop, "font")
                && !presentationProperties.contains(prop)
                && !geometryProperties.contains(prop)
                && !(includeUnreadCss && unreadBrowserCssOnlyProps.contains(prop)))
        { continue }
        out.append(CssDecl(prop: prop, value: value, important: important))
    }
    return out
}

private func splitCssSelectorList(_ s: String) -> [String] {
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var out: [String] = []
    var start = 0
    var i = 0
    var paren = 0
    var bracket = 0
    while i < n {
        let c = scalars[i]
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if c == "," && paren == 0 && bracket == 0 {
            out.append(String(String.UnicodeScalarView(scalars[start..<i])))
            start = i + 1; i += 1
        } else {
            i += 1
        }
    }
    out.append(String(String.UnicodeScalarView(scalars[start..<n])))
    return out
}

private func findCssMatchingParen(_ scalars: [Unicode.Scalar], _ open: Int) -> Int? {
    let n = scalars.count
    var depth = 1
    var i = open + 1
    while i < n {
        let c = scalars[i]
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            depth += 1; i += 1
        } else if c == ")" {
            depth -= 1
            if depth == 0 { return i }
            i += 1
        } else {
            i += 1
        }
    }
    return nil
}

private func cssDecodeEscapesInText(_ s: String) -> String? {
    if !s.unicodeScalars.contains("\\") { return s }
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var out = String.UnicodeScalarView()
    var i = 0
    while i < n {
        if sc[i] == "\\" {
            guard let (ch, nxt) = cssDecodeEscape(sc, i) else { return nil }
            out.append(ch)
            i = nxt
        } else {
            out.append(sc[i])
            i += 1
        }
    }
    return String(out)
}

private func parseClampedCssInt32(_ t: String) -> Int? {
    if t.isEmpty { return nil }
    let sc = Array(t.unicodeScalars)
    let neg = sc[0] == "-"
    let start = (sc[0] == "+" || sc[0] == "-") ? 1 : 0
    guard start < sc.count, sc[start...].allSatisfy({ $0.value >= 48 && $0.value <= 57 }) else { return nil }
    var acc: Int64 = 0
    for u in sc[start...] {
        acc = min(2_147_483_648, acc * 10 + Int64(u.value - 48))
    }
    if neg {
        return Int(max(Int64(Int32.min), -acc))
    }
    return Int(min(Int64(Int32.max), acc))
}

private func parseAnPlusB(_ raw: String) -> (Int, Int)? {
    guard let dec = cssDecodeEscapesInText(trimSvgWs(raw)) else { return nil }
    let s = cssAsciiLower(trimSvgWs(dec))
    if s.isEmpty { return nil }
    if s == "odd" { return (2, 1) }
    if s == "even" { return (2, 0) }
    guard let ni = s.firstIndex(of: "n") else {
        guard let b = parseClampedCssInt32(s) else { return nil }
        return (0, b)
    }
    let aStr = String(s[..<ni])
    let a: Int
    if aStr.isEmpty || aStr == "+" { a = 1 }
    else if aStr == "-" { a = -1 }
    else if let av = parseClampedCssInt32(aStr) { a = av }
    else { return nil }
    let afterN = String(s[s.index(after: ni)...])
    let bStr = trimSvgWs(afterN)
    if bStr.isEmpty { return (a, 0) }
    let bSc = Array(bStr.unicodeScalars)
    guard bSc[0] == "+" || bSc[0] == "-" else { return nil }
    let neg = bSc[0] == "-"
    let rest = trimSvgWs(String(String.UnicodeScalarView(bSc.dropFirst())))
    guard !rest.isEmpty, rest.unicodeScalars.allSatisfy({ $0.value >= 48 && $0.value <= 57 }) else { return nil }
    if neg && afterN.hasPrefix("-") && !afterN.unicodeScalars.contains(where: isSvgWsScalar) {
        guard Int32(rest) != nil else { return nil }
    }
    guard let bVal = parseClampedCssInt32(neg ? "-\(rest)" : rest) else { return nil }
    return (a, bVal)
}

private func splitNthOfClause(_ arg: String) -> (String, String?) {
    let scalars = Array(arg.unicodeScalars)
    let n = scalars.count
    var i = 0
    var paren = 0
    var bracket = 0
    while i < n {
        let c = scalars[i]
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if paren == 0 && bracket == 0 && i > 0 && isSvgWsScalar(scalars[i - 1])
            && i + 2 < n && scalars[i] == "o" && scalars[i + 1] == "f"
            && !isCssIdentScalar(scalars[i + 2]) {
            return (
                String(String.UnicodeScalarView(scalars[0..<i])),
                String(String.UnicodeScalarView(scalars[(i + 2)..<n]))
            )
        } else {
            i += 1
        }
    }
    return (arg, nil)
}

private func parseCssAttrMatcher(
    _ scalars: [Unicode.Scalar],
    _ pos: Int,
    namespaces: [String: String]
) -> (CssAttrMatcher, Int)? {
    let n = scalars.count
    var i = pos + 1
    while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
    let ns: CssNsFilter
    let name: String
    if i + 1 < n && scalars[i] == "*" && scalars[i + 1] == "|" {
        guard let (nm, nxt) = cssParseIdentAt(scalars, i + 2) else { return nil }
        ns = .any; name = nm; i = nxt
    } else if i < n && scalars[i] == "|" {
        guard let (nm, nxt) = cssParseIdentAt(scalars, i + 1) else { return nil }
        ns = .none; name = nm; i = nxt
    } else {
        guard let (first, nxt) = cssParseIdentAt(scalars, i) else { return nil }
        if nxt < n && scalars[nxt] == "|" && (nxt + 1 >= n || scalars[nxt + 1] != "=") {
            guard let uri = namespaces[first],
                  let (nm, nxt2) = cssParseIdentAt(scalars, nxt + 1) else { return nil }
            ns = .uri(uri); name = nm; i = nxt2
        } else {
            ns = .none; name = first; i = nxt
        }
    }
    while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
    if i < n && scalars[i] == "]" {
        return (CssAttrMatcher(ns: ns, name: name, op: .exists, value: "", ci: false), i + 1)
    }
    if i >= n { return nil }
    let op: CssAttrOp
    if scalars[i] == "=" {
        op = .eq; i += 1
    } else if i + 1 < n && scalars[i + 1] == "=" {
        switch scalars[i] {
        case "~": op = .includes
        case "|": op = .dashMatch
        case "^": op = .prefix
        case "$": op = .suffix
        case "*": op = .substring
        default: return nil
        }
        i += 2
    } else {
        return nil
    }
    while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
    if i >= n { return nil }
    let val: String
    if scalars[i] == "'" || scalars[i] == "\"" {
        guard let (v, nxt) = cssParseStringAt(scalars, i) else { return nil }
        val = v; i = nxt
    } else {
        guard let (v, nxt) = cssParseIdentAt(scalars, i) else { return nil }
        val = v; i = nxt
    }
    while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
    var ci = false
    if i < n && (scalars[i] == "i" || scalars[i] == "I") {
        ci = true
        i += 1
        while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
    }
    guard i < n && scalars[i] == "]" else { return nil }
    return (CssAttrMatcher(ns: ns, name: name, op: op, value: val, ci: ci), i + 1)
}

private func isStdCssPseudoElement(_ s: String) -> Bool {
    if s.hasPrefix("-webkit-") { return true }
    switch s {
    case "before", "after", "first-line", "first-letter", "selection",
         "marker", "placeholder", "backdrop", "file-selector-button",
         "target-text", "spelling-error", "grammar-error",
         "view-transition", "cue", "search-text", "scroll-marker",
         "details-content", "picker-icon", "checkmark", "column",
         "scroll-marker-group":
        return true
    default:
        return false
    }
}

private func isFuncCssPseudoElement(_ s: String) -> Bool {
    switch s {
    case "part", "slotted", "highlight", "view-transition-group",
         "view-transition-old", "view-transition-new", "view-transition-image-pair",
         "picker", "scroll-button", "cue":
        return true
    default:
        return false
    }
}

private func isLegacySingleColonPseudoElement(_ s: String) -> Bool {
    s == "before" || s == "after" || s == "first-line" || s == "first-letter"
}

private func isStaticFalseCssPseudoClass(_ s: String) -> Bool {
    switch s {
    case "hover", "active", "focus", "focus-visible", "focus-within",
         "visited", "target", "checked", "disabled", "enabled", "link",
         "any-link", "indeterminate", "placeholder-shown", "default",
         "valid", "invalid", "in-range", "out-of-range", "required",
         "optional", "autofill", "fullscreen", "modal",
         "read-only", "read-write", "target-current", "user-valid", "user-invalid",
         "popover-open", "open", "playing", "paused", "muted", "seeking",
         "buffering", "stalled", "volume-locked", "picture-in-picture",
         "host", "past", "current", "future",
         "-webkit-any-link", "-webkit-autofill", "-webkit-full-screen", "-webkit-drag",
         "window-inactive", "horizontal", "vertical",
         "active-view-transition", "corner-present":
        return true
    default:
        return false
    }
}

private final class CssSelectorFlags {
    var hasAmp: Bool = false
    var hasScope: Bool = false
    var hasExplicitLead: Bool = false
}

/// A selector's steps, its specificity weight, and its leading combinator (for `:has()`).
/// Mirrors Rust `parse_selector_ext`.
private func parseSelectorExt(
    _ sel: String,
    namespaces: [String: String],
    nextPseudoId: inout Int,
    allowLeadingCombinator: Bool = false,
    depth: Int = 0,
    inHas: Bool = false,
    inIsOrHas: Bool = false,
    forbidPseudoElem: Bool = false,
    parentSteps: CssSelectorListBox? = nil,
    parentWeight: Int = 0,
    flags: CssSelectorFlags? = nil,
    forgiving: Bool = true
) -> (steps: [CssStep], weight: Int, lead: CssComb)? {
    if depth > 16 { return nil }
    let s = trimSvgWs(sel)
    if s.isEmpty { return nil }
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var i = 0
    var leadComb: CssComb = .descendant
    if allowLeadingCombinator && (scalars[i] == ">" || scalars[i] == "+" || scalars[i] == "~") {
        leadComb = scalars[i] == ">" ? .child : (scalars[i] == "+" ? .adjacent : .generalSibling)
        flags?.hasExplicitLead = true
        i += 1
        while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
        if i >= n { return nil }
    }
    var steps: [CssStep] = []
    var weight = 0
    while true {
        var step = CssStep()
        if !inIsOrHas, let u = namespaces[""] { step.ns = .uri(u) }
        var explicitTypeOrNs = false
        if !steps.isEmpty && (scalars[i] == ">" || scalars[i] == "+" || scalars[i] == "~") {
            step.comb = scalars[i] == ">" ? .child : (scalars[i] == "+" ? .adjacent : .generalSibling)
            i += 1
            while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
            if i >= n { return nil }
        }
        let startI = i
        if i < n && scalars[i] == "|" {
            step.ns = .none
            explicitTypeOrNs = true
            i += 1
            if i < n && scalars[i] == "*" {
                i += 1
            } else {
                guard let (tag, nxt) = cssParseIdentAt(scalars, i) else { return nil }
                step.tag = tag; weight += 1; i = nxt
            }
        } else if i + 1 < n && scalars[i] == "*" && scalars[i + 1] == "|" {
            step.ns = .any
            explicitTypeOrNs = true
            i += 2
            if i < n && scalars[i] == "*" {
                i += 1
            } else {
                guard let (tag, nxt) = cssParseIdentAt(scalars, i) else { return nil }
                step.tag = tag; weight += 1; i = nxt
            }
        } else if i < n && scalars[i] == "*" {
            if let u = namespaces[""] { step.ns = .uri(u) }
            explicitTypeOrNs = true
            i += 1
        } else if let (ident, nxt) = cssParseIdentAt(scalars, i) {
            explicitTypeOrNs = true
            if nxt < n && scalars[nxt] == "|" {
                guard let uri = namespaces[ident] else { return nil }
                step.ns = .uri(uri)
                i = nxt + 1
                if i < n && scalars[i] == "*" {
                    i += 1
                } else {
                    guard let (tag, nxt2) = cssParseIdentAt(scalars, i) else { return nil }
                    step.tag = tag; weight += 1; i = nxt2
                }
            } else {
                if let u = namespaces[""] { step.ns = .uri(u) }
                step.tag = ident; weight += 1; i = nxt
            }
        }
        var sawPseudoElem = false
        while i < n {
            let c = scalars[i]
            if sawPseudoElem {
                if c == ":" && i + 1 < n && scalars[i + 1] == ":" {
                    if let (pn, nxt) = cssParseIdentAt(scalars, i + 2),
                       cssAsciiLower(pn) == "marker",
                       !(nxt < n && scalars[nxt] == "(") {
                        i = nxt; weight += 1; continue
                    }
                } else if c == ":" {
                    if let (pn, nxt) = cssParseIdentAt(scalars, i + 1) {
                        let pl = cssAsciiLower(pn)
                        if (pl == "is" || pl == "where") && nxt < n && scalars[nxt] == "(" {
                            guard let closeP = findCssMatchingParen(scalars, nxt) else { return nil }
                            i = closeP + 1; continue
                        }
                    }
                }
                return nil
            }
            if c == "&" {
                if !explicitTypeOrNs { step.ns = .any }
                i += 1
                flags?.hasAmp = true
                if let pSteps = parentSteps {
                    step.pseudos.append(.isAny(pSteps))
                    weight += parentWeight
                } else {
                    step.pseudos.append(.whereScope)
                }
            } else if c == "." {
                guard let (cls, nxt) = cssParseIdentAt(scalars, i + 1) else { return nil }
                step.classes.append(cls); weight += 1_000; i = nxt
            } else if c == "#" {
                guard let (nid, nxt) = cssParseIdentAt(scalars, i + 1) else { return nil }
                step.ids.append(nid); weight += 1_000_000; i = nxt
            } else if c == "[" {
                guard let (am, nxt) = parseCssAttrMatcher(scalars, i, namespaces: namespaces) else { return nil }
                step.attrs.append(am); weight += 1_000; i = nxt
            } else if c == ":" {
                if i + 1 < n && scalars[i + 1] == ":" {
                    if forbidPseudoElem { return nil }
                    guard let (pname, nxt) = cssParseIdentAt(scalars, i + 2) else { return nil }
                    let plowPe = cssAsciiLower(pname)
                    if nxt < n && scalars[nxt] == "(" {
                        if !isFuncCssPseudoElement(plowPe) { return nil }
                        guard let closeP = findCssMatchingParen(scalars, nxt) else { return nil }
                        let argStr = trimSvgWs(String(String.UnicodeScalarView(scalars[(nxt + 1)..<closeP])))
                        if argStr.isEmpty { return nil }
                        i = closeP + 1
                    } else {
                        if !isStdCssPseudoElement(plowPe) { return nil }
                        i = nxt
                    }
                    step.pseudos.append(.neverMatch)
                    weight += 1
                    sawPseudoElem = true
                    continue
                }
                guard let (pname, nxt) = cssParseIdentAt(scalars, i + 1) else { return nil }
                let plow = cssAsciiLower(pname)
                if nxt < n && scalars[nxt] == "(" {
                    guard let closeP = findCssMatchingParen(scalars, nxt) else { return nil }
                    let arg = String(String.UnicodeScalarView(scalars[(nxt + 1)..<closeP]))
                    i = closeP + 1
                    switch plow {
                    case "not":
                        var arms: [[CssStep]] = []
                        var maxW = 0
                        for arm in splitCssSelectorList(arg) {
                            guard let p = parseSelectorExt(arm, namespaces: namespaces, nextPseudoId: &nextPseudoId, depth: depth + 1, inHas: inHas, inIsOrHas: inIsOrHas, forbidPseudoElem: true, parentSteps: parentSteps, parentWeight: parentWeight, flags: flags, forgiving: forgiving) else { return nil }
                            arms.append(p.steps)
                            if p.weight > maxW { maxW = p.weight }
                        }
                        if arms.isEmpty { return nil }
                        step.pseudos.append(.not(CssSelectorListBox(arms)))
                        weight += maxW
                    case "is", "where":
                        var arms: [[CssStep]] = []
                        var maxW = 0
                        for arm in splitCssSelectorList(arg) {
                            if let p = parseSelectorExt(arm, namespaces: namespaces, nextPseudoId: &nextPseudoId, depth: depth + 1, inHas: inHas, inIsOrHas: true, forbidPseudoElem: true, parentSteps: parentSteps, parentWeight: parentWeight, flags: flags, forgiving: forgiving) {
                                arms.append(p.steps)
                                if p.weight > maxW { maxW = p.weight }
                            } else if !forgiving {
                                return nil
                            }
                        }
                        if !forgiving && arms.isEmpty { return nil }
                        step.pseudos.append(.isAny(CssSelectorListBox(arms)))
                        if plow == "is" { weight += maxW }
                    case "-webkit-any":
                        var arms: [[CssStep]] = []
                        for arm in splitCssSelectorList(arg) {
                            guard let p = parseSelectorExt(arm, namespaces: namespaces, nextPseudoId: &nextPseudoId, depth: depth + 1, inHas: true, inIsOrHas: inIsOrHas, forbidPseudoElem: true, parentSteps: parentSteps, parentWeight: parentWeight, flags: flags, forgiving: forgiving),
                                  p.steps.count == 1 else { return nil }
                            arms.append(p.steps)
                        }
                        if arms.isEmpty { return nil }
                        step.pseudos.append(.isAny(CssSelectorListBox(arms)))
                        weight += 1_000
                    case "has":
                        if inHas { return nil }
                        var rel: [(CssComb, [CssStep])] = []
                        var maxW = 0
                        for arm in splitCssSelectorList(arg) {
                            let inFl: CssSelectorFlags? = flags != nil ? CssSelectorFlags() : nil
                            guard let p = parseSelectorExt(arm, namespaces: namespaces, nextPseudoId: &nextPseudoId, allowLeadingCombinator: true, depth: depth + 1, inHas: true, inIsOrHas: true, forbidPseudoElem: true, parentSteps: parentSteps, parentWeight: parentWeight, flags: inFl, forgiving: forgiving) else { return nil }
                            if let f = flags, let inf = inFl {
                                f.hasAmp = f.hasAmp || inf.hasAmp
                                f.hasScope = f.hasScope || inf.hasScope
                            }
                            rel.append((p.lead, p.steps))
                            if p.weight > maxW { maxW = p.weight }
                        }
                        if rel.isEmpty { return nil }
                        let pid = nextPseudoId; nextPseudoId += 1
                        step.pseudos.append(.has(pid, rel))
                        weight += maxW
                    case "nth-child", "nth-last-child":
                        let (abRaw, ofRaw) = splitNthOfClause(arg)
                        guard let (a, bVal) = parseAnPlusB(abRaw) else { return nil }
                        var ofW = 0
                        var ofSels: [[CssStep]]? = nil
                        if let ofS = ofRaw {
                            var list: [[CssStep]] = []
                            for arm in splitCssSelectorList(ofS) {
                                guard let p = parseSelectorExt(arm, namespaces: namespaces, nextPseudoId: &nextPseudoId, depth: depth + 1, inHas: inHas, inIsOrHas: inIsOrHas, forbidPseudoElem: forbidPseudoElem, parentSteps: parentSteps, parentWeight: parentWeight, flags: flags, forgiving: forgiving) else { return nil }
                                list.append(p.steps)
                                if p.weight > ofW { ofW = p.weight }
                            }
                            if list.isEmpty { return nil }
                            ofSels = list
                        }
                        let pid = nextPseudoId; nextPseudoId += 1
                        step.pseudos.append(plow == "nth-child" ? .nthChild(a, bVal, pid, ofSels) : .nthLastChild(a, bVal, pid, ofSels))
                        weight += 1_000 + ofW
                    case "nth-of-type":
                        guard let (a, bVal) = parseAnPlusB(arg) else { return nil }
                        step.pseudos.append(.nthOfType(a, bVal))
                        weight += 1_000
                    case "nth-last-of-type":
                        guard let (a, bVal) = parseAnPlusB(arg) else { return nil }
                        step.pseudos.append(.nthLastOfType(a, bVal))
                        weight += 1_000
                    case "lang":
                        let t = trimSvgWs(arg)
                        if t.isEmpty { return nil }
                        let sc = Array(t.unicodeScalars)
                        guard let (val, end) = cssParseIdentAt(sc, 0), end == sc.count else { return nil }
                        step.pseudos.append(.lang([cssAsciiLower(val)]))
                        weight += 1_000
                    case "dir":
                        let t = trimSvgWs(arg)
                        if t.isEmpty { return nil }
                        let sc = Array(t.unicodeScalars)
                        guard let (val, end) = cssParseIdentAt(sc, 0), end == sc.count else { return nil }
                        if cssAsciiLower(val) != "ltr" {
                            step.pseudos.append(.neverMatch)
                        }
                        weight += 1_000
                    case "host", "host-context":
                        guard let p = parseSelectorExt(arg, namespaces: namespaces, nextPseudoId: &nextPseudoId, depth: depth + 1, inHas: true, inIsOrHas: inIsOrHas, forbidPseudoElem: true, parentSteps: parentSteps, parentWeight: parentWeight, flags: flags, forgiving: forgiving),
                              p.steps.count == 1 else { return nil }
                        step.pseudos.append(.neverMatch)
                        weight += 1_000 + p.weight
                    case "state", "active-view-transition-type":
                        let t = trimSvgWs(arg)
                        if t.isEmpty { return nil }
                        let sc = Array(t.unicodeScalars)
                        guard let (_, end) = cssParseIdentAt(sc, 0), end == sc.count else { return nil }
                        step.pseudos.append(.neverMatch)
                        weight += 1_000
                    default:
                        return nil
                    }
                } else {
                    i = nxt
                    switch plow {
                    case "root":
                        step.pseudos.append(.root); weight += 1_000
                    case "scope":
                        step.pseudos.append(.scope); weight += 1_000
                        flags?.hasScope = true
                    case "defined":
                        weight += 1_000
                    case "empty": step.pseudos.append(.empty); weight += 1_000
                    case "first-child": step.pseudos.append(.firstChild); weight += 1_000
                    case "last-child": step.pseudos.append(.lastChild); weight += 1_000
                    case "only-child": step.pseudos.append(.onlyChild); weight += 1_000
                    case "first-of-type": step.pseudos.append(.firstOfType); weight += 1_000
                    case "last-of-type": step.pseudos.append(.lastOfType); weight += 1_000
                    case "only-of-type": step.pseudos.append(.onlyOfType); weight += 1_000
                    default:
                        if isStaticFalseCssPseudoClass(plow) {
                            step.pseudos.append(.neverMatch); weight += 1_000
                        } else if !forbidPseudoElem && isLegacySingleColonPseudoElement(plow) {
                            step.pseudos.append(.neverMatch)
                            weight += 1
                            sawPseudoElem = true
                        } else {
                            return nil
                        }
                    }
                }
            } else {
                break
            }
        }
        if i == startI { return nil }
        steps.append(step)
        let wsStart = i
        while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
        if i >= n { return (steps, weight, leadComb) }
        if sawPseudoElem { return nil }
        if i == wsStart && scalars[i] != ">" && scalars[i] != "+" && scalars[i] != "~" { return nil }
    }
}

private func parseNamespaceAtRule(_ scalars: [Unicode.Scalar], _ start: Int) -> ((String, String)?, Int) {
    let n = scalars.count
    var i = start + 10
    while i < n && isCssTokSepScalar(scalars[i]) { i += 1 }
    func isUrl(_ p: Int) -> Bool {
        p + 4 <= n && cssAsciiLower(String(String.UnicodeScalarView(scalars[p..<(p + 4)]))) == "url("
    }
    var prefix = ""
    if i < n && scalars[i] != "'" && scalars[i] != "\"" && !isUrl(i) {
        guard let (pfx, nxt) = cssParseIdentAt(scalars, i) else {
            return (nil, skipAtRule(scalars, start).0)
        }
        prefix = pfx
        i = nxt
        while i < n && isCssTokSepScalar(scalars[i]) { i += 1 }
    }
    var uri: String? = nil
    if i < n && (scalars[i] == "'" || scalars[i] == "\"") {
        if let (u, nxt) = cssParseStringAt(scalars, i) {
            uri = u; i = nxt
        }
    } else if isUrl(i) {
        if let closeP = findCssMatchingParen(scalars, i + 3) {
            let inner = trimCssTokSep(String(String.UnicodeScalarView(scalars[(i + 4)..<closeP])))
            let isc = Array(inner.unicodeScalars)
            if !isc.isEmpty && (isc[0] == "'" || isc[0] == "\"") {
                if let (u, end) = cssParseStringAt(isc, 0), end == isc.count { uri = u }
            } else {
                uri = cssDecodeEscapesInText(inner)
            }
            i = closeP + 1
        }
    }
    while i < n && isCssTokSepScalar(scalars[i]) { i += 1 }
    if let u = uri, i < n && scalars[i] == ";" {
        return ((prefix, u), i + 1)
    }
    return (nil, skipAtRule(scalars, start).0)
}

/// If `scalars[i...]` starts an unquoted CSS `url(...)` token (not preceded by
/// an ident scalar and not immediately followed by a quote), consume through the
/// first unescaped `)` (or EOF) per CSS Syntax 3 `<url-token>`/`<bad-url-token>`.
private func cssUnquotedUrlEnd(_ scalars: [Unicode.Scalar], _ i: Int) -> Int? {
    let n = scalars.count
    guard i + 4 <= n,
          cssAsciiLower(String(String.UnicodeScalarView(scalars[i..<(i + 4)]))) == "url(" else {
        return nil
    }
    if i > 0 && (isCssIdentScalar(scalars[i - 1]) || scalars[i - 1] == "\\" || scalars[i - 1] == "#" || scalars[i - 1] == "@") {
        return nil
    }
    var j = i + 4
    while j < n && isSvgWsScalar(scalars[j]) { j += 1 }
    if j < n && (scalars[j] == "'" || scalars[j] == "\"") { return nil }
    while j < n {
        let c = scalars[j]
        if c == "\\" {
            j = skipCssEscapeScalars(scalars, j)
        } else if c == ")" {
            return j + 1
        } else {
            j += 1
        }
    }
    return n
}

/// Find matching `}` for `scalars[open] == '{'`, skipping quoted strings, escapes,
/// and nested `{...}` / `(...)` / `[...]` blocks per CSS Syntax Level 3.
/// Returns `(bodyEnd, nextStart)`. Unclosed blocks auto-close at EOF.
private func findCssBlockEnd(_ scalars: [Unicode.Scalar], _ open: Int) -> (Int, Int) {
    let n = scalars.count
    var stack: [Unicode.Scalar] = ["}"]
    var i = open + 1
    while i < n {
        let c = scalars[i]
        if (c == "u" || c == "U"), let uEnd = cssUnquotedUrlEnd(scalars, i) {
            i = uEnd
            continue
        }
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            stack.append(")"); i += 1
        } else if c == "[" {
            stack.append("]"); i += 1
        } else if c == "{" {
            stack.append("}"); i += 1
        } else if c == ")" || c == "]" || c == "}" {
            if stack.last == c {
                _ = stack.popLast()
                if stack.isEmpty { return (i, i + 1) }
            }
            i += 1
        } else {
            i += 1
        }
    }
    return (n, n)
}

/// Skip one at-rule starting at `scalars[start] == '@'`: through top-level `;` or balanced `{...}`.
/// Returns `(nextIndex, hadBlock)`.
private func skipAtRule(_ scalars: [Unicode.Scalar], _ start: Int) -> (Int, Bool) {
    let n = scalars.count
    var i = start + 1
    var paren = 0
    var bracket = 0
    while i < n {
        if let uEnd = cssUnquotedUrlEnd(scalars, i) {
            i = uEnd
            continue
        }
        let c = scalars[i]
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if c == ";" && paren == 0 && bracket == 0 {
            return (i + 1, false)
        } else if c == "{" && paren == 0 && bracket == 0 {
            return (findCssBlockEnd(scalars, i).1, true)
        } else {
            i += 1
        }
    }
    return (n, false)
}

private func isBlockAtRuleForbiddingLateNs(_ name: String) -> Bool {
    switch name {
    case "media", "supports", "font-face", "keyframes", "-webkit-keyframes",
         "page", "container", "scope", "starting-style", "property",
         "counter-style", "font-feature-values", "font-palette-values", "layer":
        return true
    default:
        return false
    }
}

private struct CssPropertyDef {
    let syntax: String
    let inherits: Bool
    let initialValue: String?
}

private let cssVarMaxBytes = 65536

private let cssRelLenUnits: Set<String> = [
    "em", "rem", "ex", "rex", "cap", "rcap", "ch", "rch", "ic", "ric", "lh", "rlh",
    "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
]

private let cssPropertyTypes: Set<String> = [
    "<length>", "<number>", "<percentage>", "<length-percentage>",
    "<color>", "<image>", "<url>", "<integer>", "<angle>", "<time>",
    "<resolution>", "<transform-list>", "<transform-function>", "<custom-ident>",
]

private func cssWideKeyword(_ val: String) -> String? {
    // The bound is the word's, however many spaces stand about it.
    let s = trimSvgWs(val)
    if s.isEmpty || s.utf8.count > 128 { return nil }
    func canon(_ raw: String) -> String? {
        let low = cssAsciiLower(raw)
        switch low {
        case "initial", "inherit", "unset", "revert", "revert-layer": return low
        default: return nil
        }
    }
    if !s.utf8.contains(UInt8(ascii: "\\")) {
        return s.utf8.count <= 12 ? canon(s) : nil
    }
    let sc = Array(s.unicodeScalars)
    guard let (ident, end) = cssParseIdentAt(sc, 0), end == sc.count else { return nil }
    return canon(ident)
}

private enum SubstFnKind {
    case `var`
    case env
    case attr
}

private func cssHasRelativeLengthUnit(_ s: String) -> Bool { cssHasUnit(s, cssRelLenUnits) }

/// Whether `s` holds a number whose unit, in small letters, is one of `units`.
func cssHasUnit(_ s: String, _ units: Set<String>) -> Bool {
    let b = Array(s.utf8)
    let n = b.count
    var i = 0
    while i < n {
        if (b[i] >= 48 && b[i] <= 57) || (b[i] == 46 && i + 1 < n && b[i + 1] >= 48 && b[i + 1] <= 57) {
            while i < n && ((b[i] >= 48 && b[i] <= 57) || b[i] == 46) { i += 1 }
            if i < n && (b[i] == 101 || b[i] == 69) {
                var j = i + 1
                if j < n && (b[j] == 43 || b[j] == 45) { j += 1 }
                if j < n && b[j] >= 48 && b[j] <= 57 {
                    i = j
                    while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
                }
            }
            let uStart = i
            while i < n && ((b[i] >= 65 && b[i] <= 90) || (b[i] >= 97 && b[i] <= 122)) { i += 1 }
            if i > uStart {
                let u = cssAsciiLower(String(decoding: b[uStart..<i], as: UTF8.self))
                if units.contains(u) { return true }
            }
        } else {
            i += 1
        }
    }
    return false
}

private enum CssTri {
    case yes
    case no
    case unknown
}

private func triNot(_ v: CssTri) -> CssTri {
    switch v {
    case .yes: return .no
    case .no: return .yes
    case .unknown: return .unknown
    }
}

private func triAnd(_ a: CssTri, _ b: CssTri) -> CssTri {
    if a == .no || b == .no { return .no }
    if a == .yes && b == .yes { return .yes }
    return .unknown
}

private func triOr(_ a: CssTri, _ b: CssTri) -> CssTri {
    if a == .yes || b == .yes { return .yes }
    if a == .no && b == .no { return .no }
    return .unknown
}

private func splitCssTopLevel(_ s: String, sep: Unicode.Scalar) -> [String] {
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var out: [String] = []
    var start = 0
    var i = 0
    var paren = 0
    var bracket = 0
    while i < n {
        let c = sc[i]
        if c == "\\" {
            i = skipCssEscapeScalars(sc, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(sc, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if c == sep && paren == 0 && bracket == 0 {
            out.append(String(String.UnicodeScalarView(sc[start..<i])))
            start = i + 1; i += 1
        } else {
            i += 1
        }
    }
    out.append(String(String.UnicodeScalarView(sc[start..<n])))
    return out
}

private func cssMediaParseLength(_ raw: String, _ rootVw: Double, _ rootVh: Double) -> Double? {
    let s = trimCssTokSep(raw)
    if s.isEmpty { return nil }
    if let bare = parseSvgNumberStrict(s) {
        return bare == 0.0 ? 0.0 : nil
    }
    if s.unicodeScalars.contains("%") { return nil }
    return lengthVp(s, .nan, 16.0, 16.0, rootVw, rootVh, clampNonNeg: false)
}

private func cssMediaParseRatio(_ raw: String) -> Double? {
    let s = trimCssTokSep(raw)
    if s.isEmpty { return nil }
    let parts = splitCssTopLevel(s, sep: "/")
    if parts.count == 1 {
        guard let v = parseSvgNumberStrict(trimCssTokSep(parts[0])), v >= 0.0 else { return nil }
        return v
    }
    if parts.count == 2 {
        guard let a = parseSvgNumberStrict(trimCssTokSep(parts[0])),
              let b = parseSvgNumberStrict(trimCssTokSep(parts[1])),
              a >= 0.0, b >= 0.0 else { return nil }
        if b == 0.0 {
            return a > 0.0 ? Double.infinity : nil
        }
        return a / b
    }
    return nil
}

private func cssMediaParseResolutionDpi(_ raw: String) -> Double? {
    let s = cssAsciiLower(trimCssTokSep(raw))
    for (unit, scale) in [("dppx", 96.0), ("dpcm", 2.54), ("dpi", 1.0), ("x", 96.0)] {
        if s.hasSuffix(unit) {
            let numS = String(s.dropLast(unit.count))
            guard let num = parseSvgNumberStrict(numS), num >= 0.0 else { return nil }
            return num * scale
        }
    }
    return nil
}

private func cssMediaParseInt(_ raw: String) -> Double? {
    var s = trimCssTokSep(raw)
    if s.isEmpty { return nil }
    var sign = 1.0
    if s.hasPrefix("+") {
        s = String(s.dropFirst())
    } else if s.hasPrefix("-") {
        sign = -1.0
        s = String(s.dropFirst())
    }
    if s.isEmpty || !s.unicodeScalars.allSatisfy({ $0.value >= 48 && $0.value <= 57 }) { return nil }
    return UInt64(s).map { sign * Double($0) }
}

private func cssMediaParseBoolInt(_ raw: String) -> Double? {
    guard let v = cssMediaParseInt(raw) else { return nil }
    if v == 0.0 { return 0.0 }
    if v == 1.0 { return 1.0 }
    return nil
}

private func cssMediaParseNonnegNum(_ raw: String) -> Double? {
    guard let v = parseSvgNumberStrict(trimCssTokSep(raw)), v >= 0.0 else { return nil }
    return v
}

private func cssMediaCompare(_ lhs: Double, _ op: String, _ rhs: Double) -> Bool {
    if lhs.isInfinite || rhs.isInfinite {
        switch op {
        case "=": return lhs == rhs
        case "<": return lhs < rhs
        case "<=": return lhs <= rhs
        case ">": return lhs > rhs
        case ">=": return lhs >= rhs
        default: return false
        }
    }
    let eps = 1e-9
    switch op {
    case "=": return abs(lhs - rhs) <= eps
    case "<": return lhs < rhs - eps
    case "<=": return lhs <= rhs + eps
    case ">": return lhs > rhs + eps
    case ">=": return lhs >= rhs - eps
    default: return false
    }
}

private func cssMediaFeatureValue(_ fname: String, _ rootVw: Double, _ rootVh: Double) -> (Double, Int)? {
    switch fname {
    case "width", "device-width": return (rootVw, 0)
    case "height", "device-height": return (rootVh, 0)
    case "aspect-ratio", "device-aspect-ratio": return (rootVh > 0.0 ? (rootVw / rootVh) : Double.infinity, 1)
    case "resolution": return (96.0, 2)
    case "color": return (8.0, 3)
    case "monochrome", "color-index": return (0.0, 3)
    case "horizontal-viewport-segments", "vertical-viewport-segments": return (1.0, 3)
    default: return nil
    }
}

private func cssMediaParseFeatRhs(_ kind: Int, _ raw: String, _ rootVw: Double, _ rootVh: Double) -> Double? {
    switch kind {
    case 0: return cssMediaParseLength(raw, rootVw, rootVh)
    case 1: return cssMediaParseRatio(raw)
    case 2: return cssMediaParseResolutionDpi(raw)
    case 3: return cssMediaParseInt(raw)
    default: return nil
    }
}

private func cssMediaEvalFeature(_ inner: String, _ rootVw: Double, _ rootVh: Double) -> CssTri {
    let s = trimCssTokSep(inner)
    if s.isEmpty { return .no }
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    // 1. Plain `name : value`
    var colon: Int? = nil
    var i = 0
    var paren = 0
    while i < n {
        let c = sc[i]
        if c == "\\" {
            i = skipCssEscapeScalars(sc, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(sc, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == ":" && paren == 0 {
            colon = i; break
        } else {
            i += 1
        }
    }
    if let cidx = colon {
        let rawName = trimCssTokSep(String(String.UnicodeScalarView(sc[0..<cidx])))
        let rawVal = trimCssTokSep(String(String.UnicodeScalarView(sc[(cidx + 1)..<n])))
        let nsc = Array(rawName.unicodeScalars)
        guard let (ident, end) = cssParseIdentAt(nsc, 0), end == nsc.count, !rawVal.isEmpty else { return .no }
        let fname = cssAsciiLower(ident)
        if fname == "-webkit-device-pixel-ratio" || fname == "-webkit-min-device-pixel-ratio" || fname == "-webkit-max-device-pixel-ratio" {
            let op = fname == "-webkit-min-device-pixel-ratio" ? ">=" : (fname == "-webkit-max-device-pixel-ratio" ? "<=" : "=")
            guard let rhs = cssMediaParseNonnegNum(rawVal) else { return .no }
            return cssMediaCompare(1.0, op, rhs) ? .yes : .no
        }
        let op: String
        let base: String
        if fname.hasPrefix("min-") {
            op = ">="; base = String(fname.dropFirst(4))
        } else if fname.hasPrefix("max-") {
            op = "<="; base = String(fname.dropFirst(4))
        } else {
            op = "="; base = fname
        }
        if let (actual, kind) = cssMediaFeatureValue(base, rootVw, rootVh) {
            guard let rhs = cssMediaParseFeatRhs(kind, rawVal, rootVw, rootVh) else { return .no }
            return cssMediaCompare(actual, op, rhs) ? .yes : .no
        }
        if op != "=" { return .unknown }
        if fname == "grid" {
            return cssMediaParseBoolInt(rawVal) == 0.0 ? .yes : .no
        }
        if fname == "-webkit-transform-3d" {
            return cssMediaParseBoolInt(rawVal) == 1.0 ? .yes : .no
        }
        let vlow = cssAsciiLower(rawVal)
        switch fname {
        case "orientation":
            if vlow == "portrait" { return rootVh >= rootVw ? .yes : .no }
            if vlow == "landscape" { return rootVw > rootVh ? .yes : .no }
            return .no
        case "prefers-color-scheme": return vlow == "light" ? .yes : .no
        case "prefers-reduced-motion", "prefers-contrast", "prefers-reduced-transparency":
            return vlow == "no-preference" ? .yes : .no
        case "forced-colors": return vlow == "none" ? .yes : .no
        case "color-gamut": return vlow == "srgb" ? .yes : .no
        case "dynamic-range": return vlow == "standard" ? .yes : .no
        case "scripting": return vlow == "enabled" ? .yes : .no
        case "update": return vlow == "fast" ? .yes : .no
        case "overflow-block", "overflow-inline": return vlow == "scroll" ? .yes : .no
        case "display-mode": return vlow == "browser" ? .yes : .no
        case "device-posture": return vlow == "continuous" ? .yes : .no
        default:
            return .unknown
        }
    }

    // 2. Range `a op b` or `a op1 b op2 c`
    var ops: [(Int, Int, String)] = []
    i = 0
    paren = 0
    while i < n {
        let c = sc[i]
        if c == "\\" {
            i = skipCssEscapeScalars(sc, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(sc, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if paren == 0 && (c == "<" || c == ">" || c == "=") {
            if (c == "<" || c == ">") && i + 1 < n && sc[i + 1] == "=" {
                ops.append((i, i + 2, String(String.UnicodeScalarView(sc[i..<(i + 2)]))))
                i += 2
            } else {
                ops.append((i, i + 1, String(c)))
                i += 1
            }
        } else {
            i += 1
        }
    }
    if !ops.isEmpty {
        if ops.count == 1 {
            let (o0, o1, op) = ops[0]
            let lhsS = trimCssTokSep(String(String.UnicodeScalarView(sc[0..<o0])))
            let rhsS = trimCssTokSep(String(String.UnicodeScalarView(sc[o1..<n])))
            if lhsS.isEmpty || rhsS.isEmpty { return .no }
            let lsc = Array(lhsS.unicodeScalars)
            if let (ident, end) = cssParseIdentAt(lsc, 0), end == lsc.count {
                guard let (actual, kind) = cssMediaFeatureValue(cssAsciiLower(ident), rootVw, rootVh) else { return .unknown }
                guard let rhs = cssMediaParseFeatRhs(kind, rhsS, rootVw, rootVh) else { return .no }
                return cssMediaCompare(actual, op, rhs) ? .yes : .no
            }
            let rsc = Array(rhsS.unicodeScalars)
            if let (ident, end) = cssParseIdentAt(rsc, 0), end == rsc.count {
                guard let (actual, kind) = cssMediaFeatureValue(cssAsciiLower(ident), rootVw, rootVh) else { return .unknown }
                guard let lhs = cssMediaParseFeatRhs(kind, lhsS, rootVw, rootVh) else { return .no }
                return cssMediaCompare(lhs, op, actual) ? .yes : .no
            }
            return .no
        }
        if ops.count == 2 {
            let (a0, a1, op1) = ops[0]
            let (b0, b1, op2) = ops[1]
            let dirOk = ((op1 == "<" || op1 == "<=") && (op2 == "<" || op2 == "<="))
                || ((op1 == ">" || op1 == ">=") && (op2 == ">" || op2 == ">="))
            if !dirOk { return .no }
            let v1S = trimCssTokSep(String(String.UnicodeScalarView(sc[0..<a0])))
            let midS = trimCssTokSep(String(String.UnicodeScalarView(sc[a1..<b0])))
            let v2S = trimCssTokSep(String(String.UnicodeScalarView(sc[b1..<n])))
            let msc = Array(midS.unicodeScalars)
            guard let (ident, end) = cssParseIdentAt(msc, 0), end == msc.count else { return .no }
            guard let (actual, kind) = cssMediaFeatureValue(cssAsciiLower(ident), rootVw, rootVh) else { return .unknown }
            guard let v1 = cssMediaParseFeatRhs(kind, v1S, rootVw, rootVh),
                  let v2 = cssMediaParseFeatRhs(kind, v2S, rootVw, rootVh) else { return .no }
            return (cssMediaCompare(v1, op1, actual) && cssMediaCompare(actual, op2, v2)) ? .yes : .no
        }
        return .no
    }

    // 3. Boolean feature
    guard let (ident, end) = cssParseIdentAt(sc, 0), end == n else { return .no }
    switch cssAsciiLower(ident) {
    case "width", "device-width": return rootVw > 0.0 ? .yes : .no
    case "height", "device-height": return rootVh > 0.0 ? .yes : .no
    case "aspect-ratio", "device-aspect-ratio": return (rootVw > 0.0 && rootVh > 0.0) ? .yes : .no
    case "orientation", "resolution", "prefers-color-scheme",
         "color", "-webkit-device-pixel-ratio", "-webkit-transform-3d",
         "color-gamut", "dynamic-range", "scripting", "update",
         "overflow-block", "overflow-inline", "display-mode",
         "horizontal-viewport-segments", "vertical-viewport-segments", "device-posture":
        return .yes
    case "monochrome", "prefers-reduced-motion", "color-index", "grid",
         "prefers-contrast", "prefers-reduced-transparency", "forced-colors":
        return .no
    default: return .unknown
    }
}

private func cssHasTopLevelLogicKw(_ s: String) -> Bool {
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var i = 0
    var paren = 0
    while i < n {
        let c = sc[i]
        if c == "\\" {
            i = skipCssEscapeScalars(sc, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(sc, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if paren == 0 && !isCssTokSepScalar(c) {
            if let (kw, nxt) = cssParseIdentAt(sc, i) {
                let kl = cssAsciiLower(kw)
                if kl == "and" || kl == "or" {
                    let beforeOk = i == 0 || isCssTokSepScalar(sc[i - 1]) || sc[i - 1] == ")"
                    let afterOk = nxt < n && isCssTokSepScalar(sc[nxt])
                    if beforeOk && afterOk { return true }
                }
                i = nxt
            } else {
                i += 1
            }
        } else {
            i += 1
        }
    }
    return false
}

private func cssTokenGlueScalar(_ c: Unicode.Scalar) -> Bool {
    let v = c.value
    return (v >= 48 && v <= 57) || (v >= 65 && v <= 90) || (v >= 97 && v <= 122)
        || c == "_" || c == "-" || c == "#" || c == "." || c == "+" || c == "%" || v >= 0x80
}

private func cssFindSubstOpen(_ scalars: [Unicode.Scalar], _ start: Int, _ end: Int) -> (Int, Int, SubstFnKind)? {
    let n = min(end, scalars.count)
    var i = start
    while i < n {
        let c = scalars[i]
        if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
            continue
        }
        let prevOk = (i == start)
            || (!cssIsIdentContScalar(scalars[i - 1]) && scalars[i - 1] != "\\" && scalars[i - 1] != "#" && scalars[i - 1] != "@")
        if prevOk {
            if (c == "v" || c == "V") && i + 4 <= n
                && (scalars[i + 1] == "a" || scalars[i + 1] == "A")
                && (scalars[i + 2] == "r" || scalars[i + 2] == "R")
                && scalars[i + 3] == "(" {
                return (i, i + 3, .var)
            }
            if (c == "e" || c == "E") && i + 4 <= n
                && (scalars[i + 1] == "n" || scalars[i + 1] == "N")
                && (scalars[i + 2] == "v" || scalars[i + 2] == "V")
                && scalars[i + 3] == "(" {
                return (i, i + 3, .env)
            }
            if (c == "a" || c == "A") && i + 5 <= n
                && (scalars[i + 1] == "t" || scalars[i + 1] == "T")
                && (scalars[i + 2] == "t" || scalars[i + 2] == "T")
                && (scalars[i + 3] == "r" || scalars[i + 3] == "R")
                && scalars[i + 4] == "(" {
                return (i, i + 4, .attr)
            }
            if (c == "u" || c == "U") && i + 4 <= n
                && (scalars[i + 1] == "r" || scalars[i + 1] == "R")
                && (scalars[i + 2] == "l" || scalars[i + 2] == "L")
                && scalars[i + 3] == "(" {
                var j = i + 4
                while j < n && isSvgWsScalar(scalars[j]) { j += 1 }
                if j < n && scalars[j] != "'" && scalars[j] != "\"" {
                    i = min(cssUnquotedUrlEnd(scalars, i) ?? n, n)
                    continue
                }
                i += 4
                continue
            }
            if (c == "\\" && i + 1 < n && scalars[i + 1] != "\n" && scalars[i + 1] != "\r" && scalars[i + 1] != "\u{0C}")
                || (c != "\\" && cssIsIdentStartScalar(c)) {
                var j = i
                var hasEsc = false
                while j < n {
                    if scalars[j] == "\\" {
                        if j + 1 < n && (scalars[j + 1] == "\n" || scalars[j + 1] == "\r" || scalars[j + 1] == "\u{0C}") {
                            break
                        }
                        hasEsc = true
                        j = skipCssEscapeScalars(scalars, j)
                    } else if cssIsIdentContScalar(scalars[j]) {
                        j += 1
                    } else {
                        break
                    }
                }
                if hasEsc && j < n && scalars[j] == "(",
                   let (ident, iend) = cssParseIdentAt(scalars, i), iend == j {
                    let fn = cssAsciiLower(ident)
                    if fn == "var" { return (i, j, .var) }
                    if fn == "env" { return (i, j, .env) }
                    if fn == "attr" { return (i, j, .attr) }
                    if fn == "url" {
                        var k = j + 1
                        while k < n && isSvgWsScalar(scalars[k]) { k += 1 }
                        if k < n && scalars[k] != "'" && scalars[k] != "\"" {
                            i = min(findCssMatchingParen(scalars, j).map { $0 + 1 } ?? n, n)
                            continue
                        }
                    }
                }
                i = max(j, i + 1)
                continue
            }
        }
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else {
            i += 1
        }
    }
    return nil
}

private func cssHasVar(_ s: String) -> Bool {
    let sc = Array(s.unicodeScalars)
    return cssFindSubstOpen(sc, 0, sc.count) != nil
}

private func cssFindTopLevelComma(_ scalars: [Unicode.Scalar], _ lo: Int, _ hi: Int) -> Int? {
    var i = lo
    var paren = 0
    var bracket = 0
    var brace = 0
    while i < hi {
        let c = scalars[i]
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if c == "{" {
            brace += 1; i += 1
        } else if c == "}" {
            if brace > 0 { brace -= 1 }; i += 1
        } else if c == "," && paren == 0 && bracket == 0 && brace == 0 {
            return i
        } else {
            i += 1
        }
    }
    return nil
}

private func cssMediaEvalInParens(_ sc: [Unicode.Scalar], _ open: Int, _ rootVw: Double, _ rootVh: Double, _ depth: Int) -> (CssTri, Int)? {
    let n = sc.count
    if open >= n { return nil }
    if sc[open] == "(" {
        guard let close = findCssMatchingParen(sc, open) else { return nil }
        let inner = trimCssTokSep(String(String.UnicodeScalarView(sc[(open + 1)..<close])))
        if inner.isEmpty { return (.no, close + 1) }
        let isc = Array(inner.unicodeScalars)
        var isCond = isc[0] == "(" || cssHasTopLevelLogicKw(inner)
        if !isCond, let (kw, nxt) = cssParseIdentAt(isc, 0), nxt < isc.count {
            if cssAsciiLower(kw) == "not" && isCssTokSepScalar(isc[nxt]) {
                isCond = true
            } else if isc[nxt] == "(" {
                isCond = true
            }
        }
        let val = isCond
            ? cssMediaEvalCondition(inner, rootVw, rootVh, allowOr: true, depth: depth + 1)
            : cssMediaEvalFeature(inner, rootVw, rootVh)
        return (val, close + 1)
    }
    if let (_, nxt) = cssParseIdentAt(sc, open), nxt < n, sc[nxt] == "(" {
        guard let close = findCssMatchingParen(sc, nxt) else { return nil }
        return (.unknown, close + 1)
    }
    return nil
}

private func cssMediaEvalCondition(_ s: String, _ rootVw: Double, _ rootVh: Double, allowOr: Bool, depth: Int = 0) -> CssTri {
    if depth > 32 { return .no }
    let t = trimCssTokSep(s)
    if t.isEmpty { return .no }
    let sc = Array(t.unicodeScalars)
    let n = sc.count
    if let (kw, nxt) = cssParseIdentAt(sc, 0), cssAsciiLower(kw) == "not", nxt < n, isCssTokSepScalar(sc[nxt]) {
        var j = nxt
        while j < n && isCssTokSepScalar(sc[j]) { j += 1 }
        guard let (val, end) = cssMediaEvalInParens(sc, j, rootVw, rootVh, depth) else { return .no }
        if !trimCssTokSep(String(String.UnicodeScalarView(sc[end..<n]))).isEmpty { return .no }
        return triNot(val)
    }
    guard let (firstVal, firstPos) = cssMediaEvalInParens(sc, 0, rootVw, rootVh, depth) else { return .no }
    var acc = firstVal
    var pos = firstPos
    var opKind: Bool? = nil
    while true {
        while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
        if pos >= n { return acc }
        guard let (kw, nxt) = cssParseIdentAt(sc, pos) else { return .no }
        let kl = cssAsciiLower(kw)
        let isAnd: Bool
        if kl == "and" {
            isAnd = true
        } else if kl == "or" {
            if !allowOr { return .no }
            isAnd = false
        } else {
            return .no
        }
        if let prev = opKind, prev != isAnd { return .no }
        opKind = isAnd
        pos = nxt
        if pos >= n || !isCssTokSepScalar(sc[pos]) { return .no }
        while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
        guard let (v2, end) = cssMediaEvalInParens(sc, pos, rootVw, rootVh, depth) else { return .no }
        pos = end
        acc = isAnd ? triAnd(acc, v2) : triOr(acc, v2)
    }
}

private func cssMediaEvalSingleQuery(_ q: String, _ rootVw: Double, _ rootVh: Double) -> CssTri {
    let t = trimCssTokSep(q)
    if t.isEmpty { return .no }
    let sc = Array(t.unicodeScalars)
    let n = sc.count
    if sc[0] == "(" { return cssMediaEvalCondition(t, rootVw, rootVh, allowOr: true, depth: 0) }
    guard let (w1, p1) = cssParseIdentAt(sc, 0) else { return .no }
    if p1 < n && sc[p1] == "(" { return cssMediaEvalCondition(t, rootVw, rootVh, allowOr: true, depth: 0) }
    let w1Low = cssAsciiLower(w1)
    var pos = p1
    var isNot = false
    let mtype: String
    if w1Low == "not" {
        var j = pos
        while j < n && isCssTokSepScalar(sc[j]) { j += 1 }
        if j == pos || j >= n { return .no }
        if sc[j] == "(" {
            return cssMediaEvalCondition(t, rootVw, rootVh, allowOr: true, depth: 0)
        }
        guard let (w2, nxt) = cssParseIdentAt(sc, j) else { return .no }
        if nxt < n && sc[nxt] == "(" {
            return cssMediaEvalCondition(t, rootVw, rootVh, allowOr: true, depth: 0)
        }
        isNot = true
        pos = nxt; mtype = cssAsciiLower(w2)
    } else if w1Low == "only" {
        var j = pos
        while j < n && isCssTokSepScalar(sc[j]) { j += 1 }
        if j == pos || j >= n { return .no }
        guard let (w2, nxt) = cssParseIdentAt(sc, j) else { return .no }
        pos = nxt; mtype = cssAsciiLower(w2)
    } else {
        mtype = w1Low
    }
    if mtype == "only" || mtype == "not" || mtype == "and" || mtype == "or" || mtype == "layer" { return .no }
    var res: CssTri = (mtype == "all" || mtype == "screen") ? .yes : .no
    let sepStart = pos
    while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
    if pos < n {
        if pos == sepStart { return .no }
        guard let (kw, nxt) = cssParseIdentAt(sc, pos), cssAsciiLower(kw) == "and" else { return .no }
        var j = nxt
        if j >= n || !isCssTokSepScalar(sc[j]) { return .no }
        while j < n && isCssTokSepScalar(sc[j]) { j += 1 }
        if j >= n { return .no }
        let cond = cssMediaEvalCondition(String(String.UnicodeScalarView(sc[j..<n])), rootVw, rootVh, allowOr: false, depth: 0)
        res = triAnd(res, cond)
    }
    return isNot ? triNot(res) : res
}

private func evalCssMediaQueryList(_ text: String, _ rootVw: Double, _ rootVh: Double) -> Bool {
    let s = trimCssTokSep(cssCloseOpenEof(stripCssComments(text)))
    if s.isEmpty { return true }
    return splitCssTopLevel(s, sep: ",").contains { cssMediaEvalSingleQuery($0, rootVw, rootVh) == .yes }
}

private let cssSupportsUnitRequiredLengthProps: Set<String> = [
    "width", "height", "font-size", "letter-spacing", "word-spacing",
]

private let cssSupportsExtraProperties: Set<String> = [
    "margin", "margin-top", "margin-right", "margin-bottom", "margin-left",
    "padding", "padding-top", "padding-right", "padding-bottom", "padding-left",
    "border", "border-width", "border-style", "border-color", "border-radius",
    "background", "background-color", "background-image", "background-position", "background-size",
    "position", "top", "right", "bottom", "left", "inset", "z-index",
    "gap", "row-gap", "column-gap", "grid", "grid-template-columns", "grid-template-rows",
    "flex", "flex-direction", "flex-wrap", "align-items", "justify-content",
    "overflow", "overflow-x", "overflow-y", "box-sizing", "box-shadow", "outline",
    "animation", "animation-name", "animation-duration", "transition",
    "font", "line-height", "text-align", "white-space", "cursor", "pointer-events", "user-select",
    "vector-effect", "shape-rendering", "text-rendering", "image-rendering",
    "color-interpolation", "color-interpolation-filters",
    "mask", "clip-path", "filter", "backdrop-filter", "isolation", "will-change", "contain",
    "aspect-ratio", "container", "container-type", "container-name", "content",
    "appearance", "accent-color", "color-scheme",
    "-webkit-transform", "-webkit-filter", "-webkit-clip-path", "-webkit-mask", "-webkit-appearance",
]

private let cssSupportsFontTechs: Set<String> = [
    "features-opentype", "features-aat", "features-graphite",
    "color-colrv0", "color-colrv1", "color-svg", "color-sbix", "color-cbdt",
    "variations", "palettes", "incremental",
]

private let cssSupportsFontFormats: Set<String> = [
    "collection", "opentype", "truetype", "woff", "woff2",
]

private let cssSupportsAtRules: Set<String> = [
    "media", "supports", "layer", "scope", "namespace", "keyframes", "-webkit-keyframes",
    "font-face", "page", "container", "property", "counter-style", "starting-style",
    "font-palette-values", "font-feature-values", "view-transition", "position-try",
    "import", "charset",
]

private func cssValueHasValidVar(_ val: String) -> Bool {
    if !cssCustomPropValueValid(val) { return false }
    let sc = Array(val.unicodeScalars)
    let n = sc.count
    var i = 0
    var found = false
    while i < n {
        let c = sc[i]
        if c == "\\" {
            i = skipCssEscapeScalars(sc, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(sc, i)
        } else if i + 4 <= n,
                  cssAsciiLower(String(String.UnicodeScalarView(sc[i..<(i + 4)]))) == "var(",
                  (i == 0 || (!isCssIdentScalar(sc[i - 1]) && sc[i - 1] != "\\")) {
            guard let closeP = findCssMatchingParen(sc, i + 3) else { return false }
            let inner = Array(sc[(i + 4)..<closeP])
            let m = inner.count
            var j = 0
            while j < m && isCssTokSepScalar(inner[j]) { j += 1 }
            guard let (ident, nxt) = cssParseIdentAt(inner, j),
                  ident.hasPrefix("--"), ident.unicodeScalars.count > 2 else { return false }
            var k = nxt
            while k < m && isCssTokSepScalar(inner[k]) { k += 1 }
            if k < m && inner[k] != "," { return false }
            found = true
            i = closeP + 1
        } else {
            i += 1
        }
    }
    return found
}

private func evalCssSupportsDecl(_ inner: String) -> Bool {
    let sc = Array(inner.unicodeScalars)
    let n = sc.count
    var colon: Int? = nil
    var i = 0
    var paren = 0, bracket = 0
    while i < n {
        let c = sc[i]
        if c == "\\" {
            i = skipCssEscapeScalars(sc, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(sc, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if c == ":" && paren == 0 && bracket == 0 {
            colon = i; break
        } else {
            i += 1
        }
    }
    guard let cidx = colon else { return false }
    let rawProp = trimCssTokSep(String(String.UnicodeScalarView(sc[0..<cidx])))
    if rawProp.isEmpty { return false }
    let psc = Array(rawProp.unicodeScalars)
    guard let (propIdent, end) = cssParseIdentAt(psc, 0), end == psc.count else { return false }
    let rawVal = String(String.UnicodeScalarView(sc[(cidx + 1)..<n]))
    let (val, _) = stripTopLevelImportant(trimCssTokSep(rawVal))
    if propIdent.hasPrefix("--") {
        return propIdent.unicodeScalars.count > 2 && cssCustomPropValueValid(val)
    }
    if val.isEmpty { return false }
    let prop = cssAsciiLower(propIdent)
    let vlow = cssAsciiLower(val)
    let isWide = vlow == "inherit" || vlow == "initial" || vlow == "unset" || vlow == "revert" || vlow == "revert-layer"
    if prop == "all" { return isWide || cssValueHasValidVar(val) }
    let isGeom = geometryProperties.contains(prop)
    let isPres = presentationProperties.contains(prop)
    let isExtra = cssSupportsExtraProperties.contains(prop)
    if !isGeom && !isPres && !isExtra { return false }
    if isWide || cssValueHasValidVar(val) { return true }
    if cssSupportsUnitRequiredLengthProps.contains(prop),
       let bare = parseSvgNumberStrict(val), bare != 0.0 {
        return false
    }
    if isGeom {
        return resolveCssGeometryValue(prop, val, [:]) != nil
    }
    if isExtra {
        if prop == "-webkit-transform" { return isValidCssTransform(val) }
        return cssCustomPropValueValid(val)
    }
    switch prop {
    case "transform": return isValidCssTransform(val)
    case "transform-origin": return isValidCssTransformOrigin(val)
    case "transform-box": return isValidCssTransformBox(val)
    case "translate": return isValidCssTranslate(val)
    case "rotate": return isValidCssRotate(val)
    case "scale": return isValidCssScale(val)
    default: return normalizeCssPresentationValue(prop, val, allowCssWide: true, isCss: true) != nil
    }
}

private func cssSupportsEvalInParens(_ sc: [Unicode.Scalar], _ pos: Int, _ namespaces: [String: String], _ depth: Int) -> (Bool, Int)? {
    let n = sc.count
    if pos >= n { return nil }
    if sc[pos] == "(" {
        guard let close = findCssMatchingParen(sc, pos) else { return nil }
        let inner = trimCssTokSep(String(String.UnicodeScalarView(sc[(pos + 1)..<close])))
        if inner.isEmpty { return (false, close + 1) }
        let isc = Array(inner.unicodeScalars)
        var isCond = isc[0] == "(" || cssHasTopLevelLogicKw(inner)
        if !isCond, let (kw, nxt) = cssParseIdentAt(isc, 0), nxt < isc.count {
            let kl = cssAsciiLower(kw)
            if kl == "not" && isCssTokSepScalar(isc[nxt]) {
                isCond = true
            } else if isc[nxt] == "(" {
                isCond = true
            }
        }
        let val = isCond
            ? evalCssSupportsCondition(inner, namespaces, depth: depth + 1)
            : evalCssSupportsDecl(inner)
        return (val, close + 1)
    }
    if let (kw, nxt) = cssParseIdentAt(sc, pos), nxt < n, sc[nxt] == "(" {
        guard let close = findCssMatchingParen(sc, nxt) else { return nil }
        let rawArg = String(String.UnicodeScalarView(sc[(nxt + 1)..<close]))
        let arg = trimCssTokSep(rawArg)
        let fnLow = cssAsciiLower(kw)
        let ok: Bool
        switch fnLow {
        case "selector":
            var dummyId = 0
            ok = parseSelectorExt(rawArg, namespaces: namespaces, nextPseudoId: &dummyId, forgiving: false) != nil
        case "font-tech":
            ok = cssSupportsFontTechs.contains(cssAsciiLower(arg))
        case "font-format":
            let asc = Array(arg.unicodeScalars)
            if !asc.isEmpty && (asc[0] == "'" || asc[0] == "\"") {
                if let (fmt, end) = cssParseStringAt(asc, 0),
                   trimCssTokSep(String(String.UnicodeScalarView(asc[end..<asc.count]))).isEmpty {
                    ok = cssSupportsFontFormats.contains(cssAsciiLower(fmt))
                } else {
                    ok = false
                }
            } else {
                ok = cssSupportsFontFormats.contains(cssAsciiLower(arg))
            }
        case "at-rule":
            let asc = Array(arg.unicodeScalars)
            if !asc.isEmpty && asc[0] == "@",
               let (nm, end) = cssParseIdentAt(asc, 1), end == asc.count {
                ok = cssSupportsAtRules.contains(cssAsciiLower(nm))
            } else {
                ok = false
            }
        default:
            ok = false
        }
        return (ok, close + 1)
    }
    return nil
}

private func evalCssSupportsCondition(_ text: String, _ namespaces: [String: String], depth: Int = 0) -> Bool {
    if depth > 32 { return false }
    let t = trimCssTokSep(text)
    if t.isEmpty { return false }
    let sc = Array(t.unicodeScalars)
    let n = sc.count
    if let (kw, nxt) = cssParseIdentAt(sc, 0), cssAsciiLower(kw) == "not", nxt < n, isCssTokSepScalar(sc[nxt]) {
        var j = nxt
        while j < n && isCssTokSepScalar(sc[j]) { j += 1 }
        guard let (val, end) = cssSupportsEvalInParens(sc, j, namespaces, depth) else { return false }
        if !trimCssTokSep(String(String.UnicodeScalarView(sc[end..<n]))).isEmpty { return false }
        return !val
    }
    guard let (firstVal, firstPos) = cssSupportsEvalInParens(sc, 0, namespaces, depth) else { return false }
    var acc = firstVal
    var pos = firstPos
    var opKind: Bool? = nil
    while true {
        while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
        if pos >= n { return acc }
        guard let (kw, nxt) = cssParseIdentAt(sc, pos) else { return false }
        let kl = cssAsciiLower(kw)
        let isAnd: Bool
        if kl == "and" { isAnd = true }
        else if kl == "or" { isAnd = false }
        else { return false }
        if let prev = opKind, prev != isAnd { return false }
        opKind = isAnd
        pos = nxt
        if pos >= n || !isCssTokSepScalar(sc[pos]) { return false }
        while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
        guard let (v2, end) = cssSupportsEvalInParens(sc, pos, namespaces, depth) else { return false }
        pos = end
        acc = isAnd ? (acc && v2) : (acc || v2)
    }
}

private final class CssLayerTree {
    var children: [[Int]] = [[]]
    var named: [[CssWord: Int]] = [[:]]

    func ensurePath(_ parentId: Int, _ parts: [String]) -> Int {
        var cur = parentId
        for p in parts {
            let key = CssWord(text: p)
            if let nxt = named[cur][key] {
                cur = nxt
            } else {
                let nxt = children.count
                children.append([])
                named.append([:])
                children[cur].append(nxt)
                named[cur][key] = nxt
                cur = nxt
            }
        }
        return cur
    }

    func newAnon(_ parentId: Int) -> Int {
        let nid = children.count
        children.append([])
        named.append([:])
        children[parentId].append(nid)
        return nid
    }

    func computeRanks() -> [Int] {
        var ranks = Array(repeating: 0, count: children.count)
        var nextRank = 0
        var stack: [(Int, Bool)] = [(0, false)]
        while let (node, expanded) = stack.popLast() {
            if expanded {
                ranks[node] = nextRank
                nextRank += 1
            } else {
                stack.append((node, true))
                for ch in children[node].reversed() {
                    stack.append((ch, false))
                }
            }
        }
        return ranks
    }
}

private func parseCssLayerName(_ raw: String) -> [String]? {
    let s = trimCssTokSep(raw)
    if s.isEmpty { return nil }
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var parts: [String] = []
    var i = 0
    while true {
        guard let (ident, nxt) = cssParseIdentAt(sc, i) else { return nil }
        parts.append(ident)
        i = nxt
        if i >= n { return parts }
        if sc[i] != "." { return nil }
        i += 1
    }
}

private func makeCssWhereScopeStep(_ comb: CssComb = .descendant) -> CssStep {
    CssStep(comb: comb, ns: .any, tag: nil, ids: [], classes: [], attrs: [], pseudos: [.whereScope])
}

private func makeCssIsParentStep(_ parentSteps: CssSelectorListBox, _ comb: CssComb = .descendant) -> CssStep {
    CssStep(comb: comb, ns: .any, tag: nil, ids: [], classes: [], attrs: [], pseudos: [.isAny(parentSteps)])
}

private func parseCssScopePrelude(
    _ prelude: String,
    namespaces: [String: String],
    nextPseudoId: inout Int,
    parentArms: [([CssStep], Int)]?,
    inScopeCtx: Bool,
    styleParentNid: Int?
) -> CssScope? {
    let s = trimCssTokSep(prelude)
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var i = 0
    var implicitNid: Int? = nil
    var startArms: [[CssStep]]? = nil
    if i < n && sc[i] == "(" {
        guard let closeP = findCssMatchingParen(sc, i) else { return nil }
        let startRaw = String(String.UnicodeScalarView(sc[(i + 1)..<closeP]))
        guard let parsedStart = parseCssSelectorListInCtx(
            startRaw, namespaces: namespaces, nextPseudoId: &nextPseudoId,
            parentArms: parentArms, inScopeCtx: inScopeCtx
        ) else { return nil }
        startArms = parsedStart.map { $0.0 }
        i = closeP + 1
        while i < n && isCssTokSepScalar(sc[i]) { i += 1 }
    } else {
        implicitNid = styleParentNid ?? 0
    }

    var endArms: [[CssStep]]? = nil
    if i < n {
        guard let (kw, nxt) = cssParseIdentAt(sc, i), cssAsciiLower(kw) == "to" else { return nil }
        i = nxt
        if i >= n || !isCssTokSepScalar(sc[i]) { return nil }
        while i < n && isCssTokSepScalar(sc[i]) { i += 1 }
        if i >= n || sc[i] != "(" { return nil }
        guard let closeP = findCssMatchingParen(sc, i) else { return nil }
        let endRaw = String(String.UnicodeScalarView(sc[(i + 1)..<closeP]))
        i = closeP + 1
        if !trimCssTokSep(String(String.UnicodeScalarView(sc[i..<n]))).isEmpty { return nil }
        var eArms: [[CssStep]] = []
        for arm in splitCssSelectorList(endRaw) {
            let fl = CssSelectorFlags()
            guard let p = parseSelectorExt(arm, namespaces: namespaces, nextPseudoId: &nextPseudoId, allowLeadingCombinator: true, flags: fl) else { return nil }
            var st = p.steps
            if fl.hasExplicitLead {
                st[0].comb = p.lead
                st.insert(makeCssWhereScopeStep(.descendant), at: 0)
            } else if !fl.hasAmp && !fl.hasScope {
                st[0].comb = .descendant
                st.insert(makeCssWhereScopeStep(.descendant), at: 0)
            }
            eArms.append(st)
        }
        if eArms.isEmpty { return nil }
        endArms = eArms
    }
    return CssScope(implicitNid: implicitNid, startArms: startArms, endArms: endArms)
}

private func cssScopeRootMatchesStart(
    _ scope: CssScope,
    _ dom: [CssNode],
    _ rootNid: Int,
    _ outerScopeRoot: Int?,
    _ cache: CssMatchCache
) -> Bool {
    if let startArms = scope.startArms {
        return startArms.contains(where: { cssSelectsDom($0, dom, rootNid, nil, cache, outerScopeRoot) })
    }
    return !dom[rootNid].isShadow && scope.implicitNid == rootNid
}

private func cssScopeNotLimited(
    _ scope: CssScope,
    _ dom: [CssNode],
    _ targetNid: Int,
    _ rootNid: Int,
    _ cache: CssMatchCache
) -> Bool {
    guard let endArms = scope.endArms else { return true }
    var cur: Int? = targetNid
    while let c = cur {
        for eArm in endArms {
            if cssSelectsDom(eArm, dom, c, nil, cache, rootNid) { return false }
        }
        if c == rootNid { break }
        cur = dom[c].parent
    }
    return true
}

private func cssInScopeChainAt(
    _ chain: CssScopeChainBox,
    _ idx: Int,
    _ dom: [CssNode],
    _ target: Int,
    _ r: Int,
    _ cache: CssMatchCache
) -> Bool {
    let tKey = chain.hasEndPrefix[idx] ? target : -1
    let ck = CssScopeInCacheKey(chainId: ObjectIdentifier(chain), idx: idx, r: r, target: tKey)
    if let cached = cache.scopeIn[ck] { return cached }
    let sc = chain.scopes[idx]
    var ok = false
    if cssScopeNotLimited(sc, dom, target, r, cache) {
        if idx == 0 {
            ok = cssScopeRootMatchesStart(sc, dom, r, nil, cache)
        } else {
            var outerR: Int? = r
            while let orNid = outerR {
                if cssScopeRootMatchesStart(sc, dom, r, orNid, cache)
                    && cssInScopeChainAt(chain, idx - 1, dom, target, orNid, cache) {
                    ok = true
                    break
                }
                outerR = dom[orNid].parent
            }
        }
    }
    cache.scopeIn[ck] = ok
    return ok
}

private func cssMatchScopedRule(
    _ steps: [CssStep],
    _ scopeChain: CssScopeChainBox,
    _ dom: [CssNode],
    _ nid: Int,
    _ cache: CssMatchCache
) -> Int? {
    let lastIdx = scopeChain.scopes.count - 1
    var r: Int? = nid
    var dist = 0
    while let rn = r {
        if cssInScopeChainAt(scopeChain, lastIdx, dom, nid, rn, cache),
           cssSelectsDom(steps, dom, nid, nil, cache, rn) {
            return dist
        }
        r = dom[rn].parent
        dist += 1
    }
    return nil
}

private func parseCssSelectorListInCtx(
    _ selectors: String,
    namespaces: [String: String],
    nextPseudoId: inout Int,
    parentArms: [([CssStep], Int)]?,
    inScopeCtx: Bool
) -> [([CssStep], Int)]? {
    let pBox = parentArms.map { CssSelectorListBox($0.map { $0.0 }) }
    let pWeight = parentArms?.map { $0.1 }.max() ?? 0
    let allowLead = (parentArms != nil) || inScopeCtx
    var parsedArms: [([CssStep], Int)] = []
    for sel in splitCssSelectorList(selectors) {
        let fl = CssSelectorFlags()
        guard let p = parseSelectorExt(
            sel, namespaces: namespaces, nextPseudoId: &nextPseudoId,
            allowLeadingCombinator: allowLead, parentSteps: pBox, parentWeight: pWeight, flags: fl
        ) else { return nil }
        var steps = p.steps
        var weight = p.weight
        if let pSt = pBox {
            if fl.hasExplicitLead {
                steps[0].comb = p.lead
                steps.insert(makeCssIsParentStep(pSt, .descendant), at: 0)
                weight += pWeight
            } else if !fl.hasAmp {
                steps[0].comb = .descendant
                steps.insert(makeCssIsParentStep(pSt, .descendant), at: 0)
                weight += pWeight
            }
        } else if inScopeCtx {
            if fl.hasExplicitLead {
                steps[0].comb = p.lead
                steps.insert(makeCssWhereScopeStep(.descendant), at: 0)
            } else if !fl.hasAmp && !fl.hasScope {
                steps[0].comb = .descendant
                steps.insert(makeCssWhereScopeStep(.descendant), at: 0)
            }
        }
        parsedArms.append((steps, weight))
    }
    return parsedArms.isEmpty ? nil : parsedArms
}

private func scanCssAtRule(_ scalars: [Unicode.Scalar], _ start: Int) -> (String, Int, String, (Int, Int)?, Bool) {
    let n = scalars.count
    guard let (atId, p0) = cssParseIdentAt(scalars, start + 1) else {
        return ("", n, "", nil, false)
    }
    let atName = cssAsciiLower(atId)
    var i = p0
    let preludeStart = i
    var paren = 0, bracket = 0
    while i < n {
        if let uEnd = cssUnquotedUrlEnd(scalars, i) { i = uEnd; continue }
        let c = scalars[i]
        if c == "\\" {
            i = skipCssEscapeScalars(scalars, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(scalars, i)
        } else if c == "(" {
            paren += 1; i += 1
        } else if c == ")" {
            if paren > 0 { paren -= 1 }; i += 1
        } else if c == "[" {
            bracket += 1; i += 1
        } else if c == "]" {
            if bracket > 0 { bracket -= 1 }; i += 1
        } else if c == ";" && paren == 0 && bracket == 0 {
            let prel = String(String.UnicodeScalarView(scalars[preludeStart..<i]))
            return (atName, i + 1, prel, nil, false)
        } else if c == "{" && paren == 0 && bracket == 0 {
            let prel = String(String.UnicodeScalarView(scalars[preludeStart..<i]))
            let (closeIdx, nxt) = findCssBlockEnd(scalars, i)
            return (atName, nxt, prel, (i, closeIdx), true)
        } else {
            i += 1
        }
    }
    let prel = String(String.UnicodeScalarView(scalars[preludeStart..<n]))
    return (atName, n, prel, nil, false)
}

private func cssSplitVarArgs(_ inner: String) -> (String, String?) {
    let scalars = Array(inner.unicodeScalars)
    let n = scalars.count
    if let c = cssFindTopLevelComma(scalars, 0, n) {
        let head = String(String.UnicodeScalarView(scalars[0..<c]))
        let tail = String(String.UnicodeScalarView(scalars[(c + 1)..<n]))
        return (head, tail)
    }
    return (inner, nil)
}

/// Single-pass O(n) iterative validator for CSS custom property values and
/// every nested `var(...)`/`env(...)`/`attr(...)` call (rejecting top-level
/// `;`/`!` inside the value and inside any fallback, bad strings, bad unquoted
/// URLs, and unbalanced delimiters).
private func cssValidateVarSyntax(_ s: String) -> Bool {
    enum Ctx: Equatable {
        case paren
        case bracket
        case brace
        case varName(Int)
        case envName(Int)
        case attr(Int)
        case fb
    }
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var ctx: [Ctx] = []
    var i = 0
    while i < n {
        let c = scalars[i]
        let top = ctx.last
        let inFnName: Bool
        if case .varName = top { inFnName = true }
        else if case .envName = top { inFnName = true }
        else { inFnName = false }

        if c == "," {
            if case .varName(let st) = top {
                let rawName = String(String.UnicodeScalarView(scalars[st..<i]))
                if cssIsValidCustomPropName(rawName) == nil { return false }
                ctx[ctx.count - 1] = .fb
                i += 1
                continue
            }
            if case .envName(let st) = top {
                let t = trimSvgWs(String(String.UnicodeScalarView(scalars[st..<i])))
                let tsc = Array(t.unicodeScalars)
                if tsc.isEmpty || cssParseIdentAt(tsc, 0).map({ $0.1 == tsc.count }) != true { return false }
                ctx[ctx.count - 1] = .fb
                i += 1
                continue
            }
        }
        if c == "\\" {
            let prevOk = (i == 0)
                || (!cssIsIdentContScalar(scalars[i - 1]) && scalars[i - 1] != "\\" && scalars[i - 1] != "#" && scalars[i - 1] != "@")
            if prevOk && i + 1 < n && scalars[i + 1] != "\n" && scalars[i + 1] != "\r" && scalars[i + 1] != "\u{0C}",
               let (ident, lp) = cssParseIdentAt(scalars, i), lp < n && scalars[lp] == "(" {
                let fn = cssAsciiLower(ident)
                if fn == "url" {
                    switch cssScanUnquotedUrl(scalars, lp) {
                    case .bad: return false
                    case .valid(let uEnd): i = uEnd; continue
                    case .quoted: break
                    }
                } else if !inFnName {
                    if fn == "var" { ctx.append(.varName(lp + 1)); i = lp + 1; continue }
                    if fn == "env" { ctx.append(.envName(lp + 1)); i = lp + 1; continue }
                    if fn == "attr" { ctx.append(.attr(lp + 1)); i = lp + 1; continue }
                }
            }
            i = skipCssEscapeScalars(scalars, i)
            continue
        }
        if c == "'" || c == "\"" {
            let q = c
            var j = i + 1
            while j < n {
                if scalars[j] == "\\" { j = skipCssEscapeScalars(scalars, j) }
                else if scalars[j] == q { j += 1; break }
                else if scalars[j] == "\n" || scalars[j] == "\r" || scalars[j] == "\u{0C}" { return false }
                else { j += 1 }
            }
            i = j
            continue
        }
        if c == "<" && i + 4 <= n && scalars[i + 1] == "!" && scalars[i + 2] == "-" && scalars[i + 3] == "-" {
            i += 4
            continue
        }
        if (c == "u" || c == "U") && i + 4 <= n
            && (scalars[i + 1] == "r" || scalars[i + 1] == "R")
            && (scalars[i + 2] == "l" || scalars[i + 2] == "L")
            && scalars[i + 3] == "(" {
            let prevOk = (i == 0)
                || (!cssIsIdentContScalar(scalars[i - 1]) && scalars[i - 1] != "\\" && scalars[i - 1] != "#" && scalars[i - 1] != "@")
            if prevOk {
                switch cssScanUnquotedUrl(scalars, i + 3) {
                case .bad: return false
                case .valid(let uEnd): i = uEnd; continue
                case .quoted: break
                }
            }
            ctx.append(.paren)
            i += 4
            continue
        }
        if !inFnName {
            let prevOk = (i == 0)
                || (!cssIsIdentContScalar(scalars[i - 1]) && scalars[i - 1] != "\\" && scalars[i - 1] != "#" && scalars[i - 1] != "@")
            if prevOk {
                if (c == "v" || c == "V") && i + 4 <= n
                    && (scalars[i + 1] == "a" || scalars[i + 1] == "A")
                    && (scalars[i + 2] == "r" || scalars[i + 2] == "R")
                    && scalars[i + 3] == "(" {
                    ctx.append(.varName(i + 4)); i += 4; continue
                }
                if (c == "e" || c == "E") && i + 4 <= n
                    && (scalars[i + 1] == "n" || scalars[i + 1] == "N")
                    && (scalars[i + 2] == "v" || scalars[i + 2] == "V")
                    && scalars[i + 3] == "(" {
                    ctx.append(.envName(i + 4)); i += 4; continue
                }
                if (c == "a" || c == "A") && i + 5 <= n
                    && (scalars[i + 1] == "t" || scalars[i + 1] == "T")
                    && (scalars[i + 2] == "t" || scalars[i + 2] == "T")
                    && (scalars[i + 3] == "r" || scalars[i + 3] == "R")
                    && scalars[i + 4] == "(" {
                    ctx.append(.attr(i + 5)); i += 5; continue
                }
                if cssIsIdentStartScalar(c) {
                    var j = i + 1
                    var hasEsc = false
                    while j < n {
                        if scalars[j] == "\\" {
                            if j + 1 < n && (scalars[j + 1] == "\n" || scalars[j + 1] == "\r" || scalars[j + 1] == "\u{0C}") { break }
                            hasEsc = true
                            j = skipCssEscapeScalars(scalars, j)
                        }
                        else if cssIsIdentContScalar(scalars[j]) { j += 1 }
                        else { break }
                    }
                    if hasEsc && j < n && scalars[j] == "(",
                       let (ident, iend) = cssParseIdentAt(scalars, i), iend == j {
                        let fn = cssAsciiLower(ident)
                        if fn == "url" {
                            switch cssScanUnquotedUrl(scalars, j) {
                            case .bad: return false
                            case .valid(let uEnd): i = uEnd; continue
                            case .quoted: break
                            }
                        } else if fn == "var" {
                            ctx.append(.varName(j + 1)); i = j + 1; continue
                        } else if fn == "env" {
                            ctx.append(.envName(j + 1)); i = j + 1; continue
                        } else if fn == "attr" {
                            ctx.append(.attr(j + 1)); i = j + 1; continue
                        }
                    }
                    i = j
                    continue
                }
            }
        }
        if c == "(" {
            ctx.append(.paren); i += 1
        } else if c == ")" {
            guard let popped = ctx.popLast() else { return false }
            switch popped {
            case .bracket, .brace: return false
            case .varName(let st):
                let rawName = String(String.UnicodeScalarView(scalars[st..<i]))
                if cssIsValidCustomPropName(rawName) == nil { return false }
            case .envName(let st):
                let t = trimSvgWs(String(String.UnicodeScalarView(scalars[st..<i])))
                let tsc = Array(t.unicodeScalars)
                if tsc.isEmpty || cssParseIdentAt(tsc, 0).map({ $0.1 == tsc.count }) != true { return false }
            case .attr(let st):
                if trimSvgWs(String(String.UnicodeScalarView(scalars[st..<i]))).isEmpty { return false }
            case .paren, .fb:
                break
            }
            i += 1
        } else if c == "[" {
            ctx.append(.bracket); i += 1
        } else if c == "]" {
            guard ctx.popLast() == .bracket else { return false }
            i += 1
        } else if c == "{" {
            ctx.append(.brace); i += 1
        } else if c == "}" {
            guard ctx.popLast() == .brace else { return false }
            i += 1
        } else if (c == ";" || c == "!") && (top == nil || top == .fb) {
            return false
        } else {
            i += 1
        }
    }
    return ctx.isEmpty
}

private func cssIsValidPropertySyntax(_ syntax: String) -> Bool {
    let syn = trimSvgWs(syntax)
    if syn.isEmpty { return false }
    if cssSame(syn, "*") { return true }
    for altRaw in syn.split(separator: "|", omittingEmptySubsequences: false) {
        let alt = trimSvgWs(String(altRaw))
        if alt.isEmpty { return false }
        let base: String
        if let last = alt.utf8.last, last == UInt8(ascii: "+") || last == UInt8(ascii: "#") {
            let b = String(alt.dropLast())
            if b.isEmpty { return false }
            if let bl = b.utf8.last, bl == UInt8(ascii: "+") || bl == UInt8(ascii: "#") { return false }
            if let ls = b.unicodeScalars.last, isSvgWsScalar(ls) { return false }
            if cssSame(b, "<transform-list>") { return false }
            base = b
        } else {
            base = alt
        }
        if base.utf8.first == UInt8(ascii: "<") && base.utf8.last == UInt8(ascii: ">") {
            if !cssPropertyTypes.contains(base) { return false }
        } else {
            let sc = Array(base.unicodeScalars)
            guard let (ident, end) = cssParseIdentAt(sc, 0), end == sc.count else { return false }
            let low = cssAsciiLower(ident)
            if low == "initial" || low == "inherit" || low == "unset"
                || low == "revert" || low == "revert-layer" || low == "default" {
                return false
            }
        }
    }
    return true
}

func parseCssNumber(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    if isCssCalc(s) {
        return evalCssCalc(
            s, mode: .number, whole: 0.0, font: 16.0, rootFont: 16.0,
            rootVw: 300.0, rootVh: 150.0, allowUnitless: false, allowPct: false, pctAsNumber: false
        )
    }
    return parseSvgNumberStrict(s)
}

private func parseCssPercentage(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    if isCssCalc(s) {
        guard let (v, isPct) = evalCssCalcColor(s, pctScale: 100.0, allowAngle: false, env: nil), isPct else {
            return nil
        }
        return v
    }
    guard s.utf8.last == UInt8(ascii: "%") else { return nil }
    return parseSvgNumberStrict(String(s.dropLast()))
}

private func cssWouldStartNumber(_ sc: [Unicode.Scalar], _ i: Int) -> Bool {
    let n = sc.count
    if i >= n { return false }
    let c = sc[i]
    if c >= "0" && c <= "9" { return true }
    if c == "." { return i + 1 < n && sc[i + 1] >= "0" && sc[i + 1] <= "9" }
    if c == "+" || c == "-" {
        if i + 1 < n && sc[i + 1] >= "0" && sc[i + 1] <= "9" { return true }
        return i + 2 < n && sc[i + 1] == "." && sc[i + 2] >= "0" && sc[i + 2] <= "9"
    }
    return false
}

private func cssScanNumberEnd(_ sc: [Unicode.Scalar], _ start: Int) -> Int {
    let n = sc.count
    var i = start
    if i < n && (sc[i] == "+" || sc[i] == "-") { i += 1 }
    while i < n && sc[i] >= "0" && sc[i] <= "9" { i += 1 }
    if i + 1 < n && sc[i] == "." && sc[i + 1] >= "0" && sc[i + 1] <= "9" {
        i += 2
        while i < n && sc[i] >= "0" && sc[i] <= "9" { i += 1 }
    }
    if i < n && (sc[i] == "e" || sc[i] == "E") {
        var j = i + 1
        if j < n && (sc[j] == "+" || sc[j] == "-") { j += 1 }
        if j < n && sc[j] >= "0" && sc[j] <= "9" {
            i = j + 1
            while i < n && sc[i] >= "0" && sc[i] <= "9" { i += 1 }
        }
    }
    return i
}

private func cssScanBracketBlockEnd(
    _ sc: [Unicode.Scalar], _ open: Int, _ openCh: Unicode.Scalar, _ closeCh: Unicode.Scalar
) -> Int {
    let n = sc.count
    var depth = 1
    var i = open + 1
    while i < n {
        let c = sc[i]
        if c == "\\" {
            i = skipCssEscapeScalars(sc, i)
        } else if c == "'" || c == "\"" {
            i = cssStringEnd(sc, i)
        } else if c == openCh {
            depth += 1
            i += 1
        } else if c == closeCh {
            depth -= 1
            i += 1
            if depth == 0 { return i }
        } else {
            i += 1
        }
    }
    return n
}

private func splitCssTopLevelWs(_ s: String) -> [String] {
    var out: [String] = []
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var i = 0
    while i < n {
        while i < n && isCssTokSepScalar(sc[i]) {
            i += 1
        }
        if i >= n { break }
        let start = i
        let ch = sc[i]
        if ch == "'" || ch == "\"" {
            i = cssStringEnd(sc, i)
            out.append(String(String.UnicodeScalarView(sc[start..<i])))
            continue
        }
        if ch == "#" {
            var j = i + 1
            while j < n {
                let c = sc[j]
                if c == "\\" {
                    guard let (_, nxt) = cssDecodeEscape(sc, j) else { break }
                    j = nxt
                } else if isCssIdentScalar(c) {
                    j += 1
                } else {
                    break
                }
            }
            out.append(String(String.UnicodeScalarView(sc[start..<j])))
            i = j
            continue
        }
        if cssWouldStartNumber(sc, i) {
            var j = cssScanNumberEnd(sc, i)
            if j < n && sc[j] == "%" {
                j += 1
            } else if j < n, let (_, end) = cssParseIdentAt(sc, j) {
                j = end
            }
            out.append(String(String.UnicodeScalarView(sc[start..<j])))
            i = j
            continue
        }
        if let (name, end) = cssParseIdentAt(sc, i) {
            if end < n && sc[end] == "(" {
                if cssAsciiLower(name) == "url", let uEnd = cssUnquotedUrlEnd(sc, start) {
                    out.append(String(String.UnicodeScalarView(sc[start..<uEnd])))
                    i = uEnd
                    continue
                }
                let tokEnd = findCssMatchingParen(sc, end).map { $0 + 1 } ?? n
                out.append(String(String.UnicodeScalarView(sc[start..<tokEnd])))
                i = tokEnd
                continue
            }
            out.append(String(String.UnicodeScalarView(sc[start..<end])))
            i = end
            continue
        }
        if ch == "(" {
            let tokEnd = findCssMatchingParen(sc, i).map { $0 + 1 } ?? n
            out.append(String(String.UnicodeScalarView(sc[start..<tokEnd])))
            i = tokEnd
            continue
        }
        if ch == "[" {
            let tokEnd = cssScanBracketBlockEnd(sc, i, "[", "]")
            out.append(String(String.UnicodeScalarView(sc[start..<tokEnd])))
            i = tokEnd
            continue
        }
        if ch == "{" {
            let tokEnd = cssScanBracketBlockEnd(sc, i, "{", "}")
            out.append(String(String.UnicodeScalarView(sc[start..<tokEnd])))
            i = tokEnd
            continue
        }
        out.append(String(String.UnicodeScalarView(sc[start..<(i + 1)])))
        i += 1
    }
    return out
}

private func cssCanonicalizeInt(_ s: String) -> String? {
    guard isCssCalc(s), let v = parseCssNumber(s), v.isFinite else { return nil }
    let r = (v + 0.5).rounded(.down)
    if r > 2_147_483_647.0 { return "2147483647" }
    if r < -2_147_483_648.0 { return "-2147483648" }
    return String(Int64(r))
}

private func cssCanonicalizeIntForAlt(_ s: String, _ matchedAlt: String) -> String? {
    switch matchedAlt {
    case "<integer>":
        return cssCanonicalizeInt(s)
    case "<integer>+":
        let parts = splitCssTopLevelWs(s)
        var changed = false
        var out: [String] = []
        out.reserveCapacity(parts.count)
        for p in parts {
            if let ci = cssCanonicalizeInt(p) {
                out.append(ci)
                changed = true
            } else {
                out.append(p)
            }
        }
        return changed ? out.joined(separator: " ") : nil
    case "<integer>#":
        let parts = splitCssSelectorList(s)
        var changed = false
        var out: [String] = []
        out.reserveCapacity(parts.count)
        for p in parts {
            let tp = trimSvgWs(p)
            if let ci = cssCanonicalizeInt(tp) {
                out.append(ci)
                changed = true
            } else {
                out.append(tp)
            }
        }
        return changed ? out.joined(separator: ", ") : nil
    default:
        return nil
    }
}

private func cssAbsolutizeRelUnitsInExpr(_ s: String, myFont: Double, rootFont: Double) -> String {
    let b = Array(s.utf8)
    let n = b.count
    var out: [UInt8] = []
    out.reserveCapacity(n)
    var i = 0
    while i < n {
        if (b[i] >= 48 && b[i] <= 57) || (b[i] == 46 && i + 1 < n && b[i + 1] >= 48 && b[i + 1] <= 57) {
            let numStart = i
            while i < n && ((b[i] >= 48 && b[i] <= 57) || b[i] == 46) { i += 1 }
            if i < n && (b[i] == 101 || b[i] == 69) {
                var j = i + 1
                if j < n && (b[j] == 43 || b[j] == 45) { j += 1 }
                if j < n && b[j] >= 48 && b[j] <= 57 {
                    i = j
                    while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
                }
            }
            let uStart = i
            while i < n && ((b[i] >= 65 && b[i] <= 90) || (b[i] >= 97 && b[i] <= 122)) { i += 1 }
            let unit = cssAsciiLower(String(decoding: b[uStart..<i], as: UTF8.self))
            let mult: Double?
            switch unit {
            case "em": mult = myFont
            case "rem": mult = rootFont
            case "ex", "ch": mult = 0.5 * myFont
            default: mult = nil
            }
            if let m = mult,
               let v = parseSvgNumberStrict(String(decoding: b[numStart..<uStart], as: UTF8.self)) {
                out.append(contentsOf: "\(fmtFull(v * m))px".utf8)
            } else {
                out.append(contentsOf: b[numStart..<i])
            }
        } else {
            out.append(b[i])
            i += 1
        }
    }
    return String(decoding: out, as: UTF8.self)
}

private func cssPropertyAtomMatches(_ item: String, _ comp: String, initial: Bool = false) -> Bool {
    let s = trimSvgWs(item)
    if s.isEmpty || cssWideKeyword(s) != nil { return false }
    let low = cssAsciiLower(s)
    switch comp {
    case "<color>":
        return isValidSvgColorValue(s)
    case "<length>":
        if (initial && cssHasRelativeLengthUnit(s)) || s.utf8.contains(UInt8(ascii: "%")) { return false }
        if !isCssCalc(s) {
            guard let (v, unit) = splitCssNumberAndUnit(s) else { return false }
            if unit.isEmpty && v != 0.0 { return false }
        }
        return isValidCssGeometryLength(s, nonNegative: false, calcAllowUnitless: false)
    case "<length-percentage>":
        if initial && cssHasRelativeLengthUnit(s) { return false }
        if !isCssCalc(s) {
            guard let (v, unit) = splitCssNumberAndUnit(s) else { return false }
            if unit.isEmpty && v != 0.0 { return false }
        }
        return isValidCssGeometryLength(s, nonNegative: false, calcAllowUnitless: false)
    case "<percentage>":
        return parseCssPercentage(s) != nil
    case "<number>":
        return parseCssNumber(s) != nil
    case "<integer>":
        if isCssCalc(s) {
            return parseCssNumber(s) != nil
        }
        let bytes = Array(s.utf8)
        var start = 0
        if !bytes.isEmpty && (bytes[0] == UInt8(ascii: "+") || bytes[0] == UInt8(ascii: "-")) { start = 1 }
        return start < bytes.count && bytes[start...].allSatisfy { $0 >= 48 && $0 <= 57 }
    case "<angle>":
        if !isCssCalc(s) {
            guard let (_, unit) = splitCssNumberAndUnit(s), !unit.isEmpty else { return false }
        }
        return parseCssAngleDeg(s) != nil
    case "<string>":
        let sc = Array(s.unicodeScalars)
        return sc.count >= 2 && (sc[0] == "'" || sc[0] == "\"") && cssStringEnd(sc, 0) == sc.count
    case "<url>":
        let sc = Array(s.unicodeScalars)
        guard sc.count >= 4, cssAsciiLower(String(String.UnicodeScalarView(sc[0..<4]))) == "url(" else { return false }
        return findCssMatchingParen(sc, 3) == sc.count - 1
    case "<transform-list>":
        return low != "none" && isValidCssTransform(s)
    case "<transform-function>":
        if low == "none" || !isValidCssTransform(s) { return false }
        let sc = Array(s.unicodeScalars)
        guard let op = sc.firstIndex(of: "("), op > 0 else { return false }
        return findCssMatchingParen(sc, op) == sc.count - 1
    case "<custom-ident>":
        let sc = Array(s.unicodeScalars)
        guard let (_, end) = cssParseIdentAt(sc, 0), end == sc.count else { return false }
        return low != "default"
    default:
        return cssSame(s, comp)
    }
}

private func cssPropertyMatchingAlt(_ val: String, _ syntax: String, initial: Bool = false) -> String? {
    let syn = trimSvgWs(syntax)
    if syn.isEmpty { return nil }
    if cssSame(syn, "*") { return "*" }
    let s = trimSvgWs(val)
    if s.isEmpty { return nil }
    for altRaw in syn.split(separator: "|", omittingEmptySubsequences: false) {
        let alt = trimSvgWs(String(altRaw))
        if alt.isEmpty { continue }
        if alt.utf8.last == UInt8(ascii: "+") {
            let base = String(alt.dropLast())
            let parts = splitCssTopLevelWs(s)
            if !parts.isEmpty && parts.allSatisfy({ cssPropertyAtomMatches($0, base, initial: initial) }) { return alt }
        } else if alt.utf8.last == UInt8(ascii: "#") {
            let base = String(alt.dropLast())
            let parts = splitCssSelectorList(s)
            if !parts.isEmpty && parts.allSatisfy({ cssPropertyAtomMatches($0, base, initial: initial) }) { return alt }
        } else if cssPropertyAtomMatches(s, alt, initial: initial) {
            return alt
        }
    }
    return nil
}

private func cssPropertyValueMatchesSyntax(_ val: String, _ syntax: String, initial: Bool = false) -> Bool {
    return cssPropertyMatchingAlt(val, syntax, initial: initial) != nil
}

private func cssAbsolutizeSingleLength(
    _ s: String,
    isLenPct: Bool,
    myFont: Double,
    rootFont: Double,
    rootVw: Double,
    rootVh: Double
) -> String? {
    if !cssHasRelativeLengthUnit(s) { return nil }
    if cssPropertyAtomMatches(s, "<length>", initial: false),
       let px = lengthVp(s, .nan, myFont, rootFont, rootVw, rootVh, clampNonNeg: false) {
        return "\(fmtFull(px))px"
    }
    if isLenPct && cssPropertyAtomMatches(s, "<length-percentage>", initial: false) {
        return cssAbsolutizeRelUnitsInExpr(s, myFont: myFont, rootFont: rootFont)
    }
    return nil
}

private func cssAbsolutizeRegisteredLength(
    _ val: String,
    _ syntax: String,
    myFont: Double,
    rootFont: Double,
    rootVw: Double,
    rootVh: Double
) -> String? {
    let s = trimSvgWs(val)
    if s.isEmpty { return nil }
    guard let matched = cssPropertyMatchingAlt(s, syntax, initial: false) else { return nil }
    switch matched {
    case "<length>", "<length-percentage>":
        return cssAbsolutizeSingleLength(
            s, isLenPct: matched == "<length-percentage>",
            myFont: myFont, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh
        )
    case "<length>+", "<length-percentage>+":
        if !cssHasRelativeLengthUnit(s) { return nil }
        let isLp = matched == "<length-percentage>+"
        let parts = splitCssTopLevelWs(s)
        var changed = false
        var out: [String] = []
        out.reserveCapacity(parts.count)
        for p in parts {
            if let rep = cssAbsolutizeSingleLength(
                p, isLenPct: isLp, myFont: myFont, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh
            ) {
                out.append(rep)
                changed = true
            } else {
                out.append(p)
            }
        }
        return changed ? out.joined(separator: " ") : nil
    case "<length>#", "<length-percentage>#":
        if !cssHasRelativeLengthUnit(s) { return nil }
        let isLp = matched == "<length-percentage>#"
        let parts = splitCssSelectorList(s)
        var changed = false
        var out: [String] = []
        out.reserveCapacity(parts.count)
        for p in parts {
            let tp = trimSvgWs(p)
            if let rep = cssAbsolutizeSingleLength(
                tp, isLenPct: isLp, myFont: myFont, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh
            ) {
                out.append(rep)
                changed = true
            } else {
                out.append(tp)
            }
        }
        return changed ? out.joined(separator: ", ") : nil
    default:
        return cssCanonicalizeIntForAlt(s, matched)
    }
}

private func parsePropertyRuleBody(_ prelude: String, _ body: String) -> (CssWord, CssPropertyDef)? {
    guard let propName = cssIsValidCustomPropName(prelude) else { return nil }
    var syntax: String? = nil
    var inherits: Bool? = nil
    var initialValue: String? = nil
    for item in splitCssDeclarations(body) {
        guard let colon = item.firstIndex(of: ":") else { continue }
        let dname = cssUnescapePropName(String(item[..<colon]))
        let (dval, imp) = stripTopLevelImportant(trimSvgWs(String(item[item.index(after: colon)...])))
        if imp { continue }
        switch dname {
        case "syntax":
            let sc = Array(dval.unicodeScalars)
            if !sc.isEmpty && (sc[0] == "'" || sc[0] == "\""),
               let (sv, end) = cssParseStringAt(sc, 0), end == sc.count, cssIsValidPropertySyntax(trimSvgWs(sv)) {
                syntax = trimSvgWs(sv)
            }
        case "inherits":
            let low = cssAsciiLower(dval)
            if cssSame(low, "true") { inherits = true }
            else if cssSame(low, "false") { inherits = false }
        case "initial-value":
            // A value that breaks the grammar is no declaration, so an earlier one stands;
            // a good one that holds a `var()` stands and undoes the rule.
            if cssCustomPropValueValid(dval) && (!cssHasVar(dval) || cssValidateVarSyntax(dval)) {
                initialValue = dval
            }
        default:
            break
        }
    }
    guard let syn = syntax, let inh = inherits else { return nil }
    if let iv = initialValue, cssHasVar(iv) || cssWideKeyword(iv) != nil { return nil }
    if !cssSame(syn, "*") {
        guard let iv = initialValue, let matchedAlt = cssPropertyMatchingAlt(iv, syn, initial: true) else { return nil }
        if let ci = cssCanonicalizeIntForAlt(trimSvgWs(iv), matchedAlt) {
            initialValue = ci
        }
    }
    return (CssWord(text: propName), CssPropertyDef(syntax: syn, inherits: inh, initialValue: initialValue))
}

private func cssSubstituteVars(
    _ raw: String,
    lookup: (CssWord) -> String?,
    depth: Int,
    budget: inout Int
) -> String? {
    if depth > 64 { return nil }
    let scalars = Array(raw.unicodeScalars)
    let n = scalars.count
    var out = ""
    var afterVar = false
    func appendPiece(_ piece: String, separate: Bool) -> Bool {
        if piece.isEmpty { return true }
        if separate,
           let lc = out.unicodeScalars.last,
           let fc = piece.unicodeScalars.first,
           cssTokenGlueScalar(lc),
           cssTokenGlueScalar(fc) {
            if budget == 0 { return false }
            budget -= 1
            out += " "
        }
        if piece.utf8.count > budget { return false }
        budget -= piece.utf8.count
        out += piece
        return true
    }
    var pos = 0
    while pos < n {
        guard let (vIdx, lparen, kind) = cssFindSubstOpen(scalars, pos, n) else {
            let seg = String(String.UnicodeScalarView(scalars[pos..<n]))
            if !appendPiece(seg, separate: afterVar) { return nil }
            break
        }
        if vIdx > pos {
            let seg = String(String.UnicodeScalarView(scalars[pos..<vIdx]))
            if !appendPiece(seg, separate: afterVar) { return nil }
        }
        guard let closeP = findCssMatchingParen(scalars, lparen) else { return nil }
        let inner = String(String.UnicodeScalarView(scalars[(lparen + 1)..<closeP]))
        switch kind {
        case .attr:
            return nil
        case .env:
            let (_, fallback) = cssSplitVarArgs(inner)
            guard let fb = fallback else { return nil }
            guard let sub = cssSubstituteVars(fb, lookup: lookup, depth: depth + 1, budget: &budget) else { return nil }
            if !appendPiece(sub, separate: true) { return nil }
        case .var:
            let (rawName, fallback) = cssSplitVarArgs(inner)
            guard let cname = cssIsValidCustomPropName(rawName) else { return nil }
            if let val = lookup(CssWord(text: cname)) {
                if !appendPiece(val, separate: true) { return nil }
            } else {
                guard let fb = fallback else { return nil }
                guard let sub = cssSubstituteVars(fb, lookup: lookup, depth: depth + 1, budget: &budget) else { return nil }
                if !appendPiece(sub, separate: true) { return nil }
            }
        }
        afterVar = true
        pos = closeP + 1
    }
    return out
}

private let cssImportMaxDepth = 16
private let cssImportMaxCount = 64
private let cssImportMaxBytes = 262_144

private final class CssImportState {
    var depth: Int = 0
    var count: Int = 0
    var bytes: Int = 0
    var hasExternal: Bool = false
}

private enum CssImportLayer {
    case none
    case anon
    case named([String])
}

private func cssHexNibble(_ b: UInt8) -> UInt8? {
    if b >= 48 && b <= 57 { return b - 48 }
    if b >= 65 && b <= 70 { return b - 55 }
    if b >= 97 && b <= 102 { return b - 87 }
    return nil
}

private func cssForgivingBase64Decode(_ data: [UInt8]) -> [UInt8]? {
    var cleaned: [UInt8] = []
    cleaned.reserveCapacity(data.count)
    for b in data {
        if b != 9 && b != 10 && b != 12 && b != 13 && b != 32 {
            cleaned.append(b)
        }
    }
    if cleaned.count % 4 == 0 {
        if cleaned.last == 61 {
            cleaned.removeLast()
            if cleaned.last == 61 {
                cleaned.removeLast()
            }
        }
    }
    let n = cleaned.count
    if n % 4 == 1 { return nil }
    var sextets: [UInt8] = []
    sextets.reserveCapacity(n)
    for b in cleaned {
        if b >= 65 && b <= 90 { sextets.append(b - 65) }
        else if b >= 97 && b <= 122 { sextets.append(b - 71) }
        else if b >= 48 && b <= 57 { sextets.append(b + 4) }
        else if b == 43 { sextets.append(62) }
        else if b == 47 { sextets.append(63) }
        else { return nil }
    }
    var out: [UInt8] = []
    out.reserveCapacity((n * 3) / 4)
    var i = 0
    while i + 4 <= n {
        let v = (UInt32(sextets[i]) << 18)
            | (UInt32(sextets[i + 1]) << 12)
            | (UInt32(sextets[i + 2]) << 6)
            | UInt32(sextets[i + 3])
        out.append(UInt8((v >> 16) & 0xFF))
        out.append(UInt8((v >> 8) & 0xFF))
        out.append(UInt8(v & 0xFF))
        i += 4
    }
    let rem = n - i
    if rem == 2 {
        out.append((sextets[i] << 2) | (sextets[i + 1] >> 4))
    } else if rem == 3 {
        out.append((sextets[i] << 2) | (sextets[i + 1] >> 4))
        out.append(((sextets[i + 1] & 0x0F) << 4) | (sextets[i + 2] >> 2))
    }
    return out
}

private func cssHasDataScheme(_ trimmed: String) -> Bool {
    let bytes = Array(trimmed.utf8)
    guard bytes.count >= 5 else { return false }
    let d: [UInt8] = [100, 97, 116, 97, 58] // "data:"
    for i in 0..<5 {
        var b = bytes[i]
        if b >= 65 && b <= 90 { b += 32 }
        if b != d[i] { return false }
    }
    return true
}

private func decodeCssDataUrl(_ url: String) -> String? {
    let trimmed = trimSvgWs(url)
    guard cssHasDataScheme(trimmed) else { return nil }
    var uBytes = Array(trimmed.utf8)
    if let hashIdx = uBytes.firstIndex(of: 35) { // '#'
        uBytes = Array(uBytes[..<hashIdx])
    }
    let restBytes = Array(uBytes[5...])
    guard let commaIdx = restBytes.firstIndex(of: 44) else { return nil } // ','
    let metaStr = String(decoding: restBytes[..<commaIdx], as: UTF8.self)
    let payloadBytes = Array(restBytes[(commaIdx + 1)...])
    let parts = metaStr.split(separator: ";", omittingEmptySubsequences: false).map { String($0) }
    guard cssSame(cssAsciiLower(trimSvgWs(parts[0])), "text/css") else { return nil }
    let isBase64 = parts.count > 1 && cssSame(cssAsciiLower(trimSvgWs(parts[parts.count - 1])), "base64")
    var raw: [UInt8] = []
    raw.reserveCapacity(payloadBytes.count)
    var i = 0
    while i < payloadBytes.count {
        if payloadBytes[i] == 37, i + 2 < payloadBytes.count,
           let hi = cssHexNibble(payloadBytes[i + 1]),
           let lo = cssHexNibble(payloadBytes[i + 2]) {
            raw.append((hi << 4) | lo)
            i += 3
            continue
        }
        raw.append(payloadBytes[i])
        i += 1
    }
    if isBase64 {
        guard let decoded = cssForgivingBase64Decode(raw) else { return nil }
        raw = decoded
    }
    // A byte order mark says how the sheet is encoded and is no part of it.
    let mark: [UInt8] = [0xEF, 0xBB, 0xBF]
    return String(decoding: raw.starts(with: mark) ? raw[mark.count...] : raw[...], as: UTF8.self)
}

private func parseCssImportUrl(_ sc: [Unicode.Scalar], _ startPos: Int) -> (String, Int)? {
    let n = sc.count
    var pos = startPos
    while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
    guard pos < n else { return nil }
    if sc[pos] == "'" || sc[pos] == "\"" {
        return cssParseStringAt(sc, pos)
    }
    guard let (ident, idEnd) = cssParseIdentAt(sc, pos),
          cssSame(cssAsciiLower(ident), "url"),
          idEnd < n, sc[idEnd] == "(" else {
        return nil
    }
    var j = idEnd + 1
    while j < n && isCssTokSepScalar(sc[j]) { j += 1 }
    if j < n && (sc[j] == "'" || sc[j] == "\"") {
        guard let (urlStr, afterStr) = cssParseStringAt(sc, j) else { return nil }
        var k = afterStr
        while k < n && isCssTokSepScalar(sc[k]) { k += 1 }
        guard k < n && sc[k] == ")" else { return nil }
        return (urlStr, k + 1)
    }
    var k = j
    while k < n {
        let c = sc[k]
        if c == "\\" {
            if k + 1 < n && (sc[k + 1] == "\n" || sc[k + 1] == "\r" || sc[k + 1] == "\u{0C}") {
                return nil
            }
            k = skipCssEscapeScalars(sc, k)
        } else if c == "'" || c == "\"" || c == "(" {
            return nil
        } else if c == ")" || isCssTokSepScalar(c) {
            break
        } else {
            k += 1
        }
    }
    let rawUrl = String(String.UnicodeScalarView(sc[j..<k]))
    while k < n && isCssTokSepScalar(sc[k]) { k += 1 }
    guard k < n && sc[k] == ")" else { return nil }
    guard let dec = cssDecodeEscapesInText(rawUrl) else { return nil }
    return (dec, k + 1)
}

private func parseCssImportPrelude(
    _ prelude: String,
    _ namespaces: [String: String],
    _ rootVw: Double,
    _ rootVh: Double
) -> (String, CssImportLayer, Bool)? {
    let sc = Array(prelude.unicodeScalars)
    let n = sc.count
    guard let (urlStr, afterUrl) = parseCssImportUrl(sc, 0) else { return nil }
    var pos = afterUrl
    while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
    var layerSpec: CssImportLayer = .none
    if pos < n, let (ident, idEnd) = cssParseIdentAt(sc, pos), cssSame(cssAsciiLower(ident), "layer") {
        if idEnd < n && sc[idEnd] == "(" {
            guard let closeP = findCssMatchingParen(sc, idEnd) else { return nil }
            let inner = trimCssTokSep(String(String.UnicodeScalarView(sc[(idEnd + 1)..<closeP])))
            if inner.isEmpty || inner.unicodeScalars.contains(",") { return nil }
            guard let pn = parseCssLayerName(inner) else { return nil }
            layerSpec = .named(pn)
            pos = closeP + 1
        } else {
            layerSpec = .anon
            pos = idEnd
        }
        while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
    }
    var supportsOk = true
    if pos < n, let (ident, idEnd) = cssParseIdentAt(sc, pos),
       cssSame(cssAsciiLower(ident), "supports"), idEnd < n, sc[idEnd] == "(" {
        guard let (ok, nxt) = cssSupportsEvalInParens(sc, idEnd, namespaces, 0) else { return nil }
        supportsOk = ok
        pos = nxt
        while pos < n && isCssTokSepScalar(sc[pos]) { pos += 1 }
    }
    let mediaStr = trimCssTokSep(String(String.UnicodeScalarView(sc[pos..<n])))
    let mediaOk = mediaStr.isEmpty ? true : evalCssMediaQueryList(mediaStr, rootVw, rootVh)
    return (urlStr, layerSpec, supportsOk && mediaOk)
}

private func cssParseKeyframesName(_ prelude: String) -> String? {
    let tp = trimCssTokSep(prelude)
    if tp.isEmpty { return nil }
    let b = Array(tp.utf8)
    if b.count >= 2 && (b[0] == 39 || b[0] == 34) && b[b.count - 1] == b[0] {
        let inner = String(tp.dropFirst().dropLast())
        return inner.isEmpty ? nil : inner
    }
    let scalars = Array(tp.unicodeScalars)
    if let (ident, end) = cssParseIdentAt(scalars, 0), end == scalars.count {
        let low = cssAsciiLower(ident)
        switch low {
        case "none", "initial", "inherit", "unset", "revert", "revert-layer": return nil
        default: return ident
        }
    }
    return nil
}

private func parseCssBlock(
    _ scalars: [Unicode.Scalar],
    rules: inout [CssRule],
    order: inout Int,
    nextPseudoId: inout Int,
    layers: CssLayerTree,
    namespaces: inout [String: String],
    propDefsRaw: inout [(CssWord, CssPropertyDef, Int, Int)],
    rootVw: Double,
    rootVh: Double,
    styleParentNid: Int?,
    isTopLevel: Bool,
    parentArms: [([CssStep], Int)]?,
    inScopeCtx: Bool,
    allowDecls: Bool,
    layerId: Int,
    scopeChain: CssScopeChainBox,
    depth: Int,
    importState: CssImportState,
    includeUnreadCss: Bool = false,
    keyframesOut: UnsafeMutablePointer<Set<String>>? = nil
) {
    if depth > 32 { return }
    let n = scalars.count
    var pos = 0
    var sawValidRule = false
    var sawNamespace = false
    var pendingDecls: [CssDecl] = []
    let inDeclBlock = allowDecls

    func flushPending() {
        if pendingDecls.isEmpty { return }
        let decls = pendingDecls
        pendingDecls = []
        if let pArms = parentArms {
            for (steps, weight) in pArms {
                rules.append(CssRule(steps: steps, weight: weight, decls: decls, order: order, layerId: layerId, scopeChain: scopeChain))
            }
        } else if inScopeCtx {
            rules.append(CssRule(steps: [makeCssWhereScopeStep(.descendant)], weight: 0, decls: decls, order: order, layerId: layerId, scopeChain: scopeChain))
        }
        order += 1
    }

    while pos < n {
        while pos < n {
            while pos < n && isCssTokSepScalar(scalars[pos]) { pos += 1 }
            if isTopLevel && pos + 4 <= n && scalars[pos] == "<" && scalars[pos + 1] == "!" && scalars[pos + 2] == "-" && scalars[pos + 3] == "-" {
                pos += 4
            } else if isTopLevel && pos + 3 <= n && scalars[pos] == "-" && scalars[pos + 1] == "-" && scalars[pos + 2] == ">" {
                pos += 3
            } else if inDeclBlock && pos < n && scalars[pos] == ";" {
                pos += 1
            } else {
                break
            }
        }
        if pos >= n { break }
        if scalars[pos] == "@", let (atId, _) = cssParseIdentAt(scalars, pos + 1) {
            let atNamePeek = cssAsciiLower(atId)
            if isTopLevel
                && atNamePeek == "namespace"
                && pos + 10 <= n
                && cssAsciiLower(String(String.UnicodeScalarView(scalars[pos..<(pos + 10)]))) == "@namespace"
                && (pos + 10 == n || isCssTokSepScalar(scalars[pos + 10]) || scalars[pos + 10] == "'" || scalars[pos + 10] == "\"") {
                let (entry, nextPos) = parseNamespaceAtRule(scalars, pos)
                if let (pfx, uri) = entry, !sawValidRule {
                    namespaces[pfx] = uri
                    sawNamespace = true
                }
                pos = nextPos
                continue
            }
            let (atName, nextPos, prelude, spanOpt, hadBlock) = scanCssAtRule(scalars, pos)
            if !hadBlock {
                if atName == "layer" {
                    let rawNames = splitCssTopLevel(prelude, sep: ",")
                    var parsed: [[String]] = []
                    var allOk = !rawNames.isEmpty
                    for rn in rawNames {
                        if let pn = parseCssLayerName(rn) { parsed.append(pn) }
                        else { allOk = false; break }
                    }
                    if allOk {
                        for pn in parsed { _ = layers.ensurePath(layerId, pn) }
                    }
                } else if atName == "import" && isTopLevel && !sawValidRule && !sawNamespace {
                    if let (urlStr, layerSpec, active) = parseCssImportPrelude(prelude, namespaces, rootVw, rootVh),
                       active {
                        let impLayer: Int
                        switch layerSpec {
                        case .none: impLayer = layerId
                        case .anon: impLayer = layers.newAnon(layerId)
                        case .named(let pn): impLayer = layers.ensurePath(layerId, pn)
                        }
                        let uTrim = trimSvgWs(urlStr)
                        if cssHasDataScheme(uTrim) {
                            if let decoded = decodeCssDataUrl(uTrim) {
                                let dBytes = decoded.utf8.count
                                if importState.depth < cssImportMaxDepth
                                    && importState.count < cssImportMaxCount
                                    && importState.bytes + dBytes <= cssImportMaxBytes {
                                    importState.depth += 1
                                    importState.count += 1
                                    importState.bytes += dBytes
                                    let innerStripped = cssCloseOpenEof(stripCssComments(decoded))
                                    let innerScalars = Array(innerStripped.unicodeScalars)
                                    var innerNs: [String: String] = [:]
                                    parseCssBlock(
                                        innerScalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
                                        layers: layers, namespaces: &innerNs, propDefsRaw: &propDefsRaw,
                                        rootVw: rootVw, rootVh: rootVh, styleParentNid: styleParentNid,
                                        isTopLevel: true, parentArms: nil, inScopeCtx: false,
                                        allowDecls: false, layerId: impLayer, scopeChain: CssScopeChainBox([]),
                                        depth: depth + 1, importState: importState,
                                        includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
                                    )
                                    importState.depth -= 1
                                }
                            }
                        } else if !uTrim.isEmpty {
                            importState.hasExternal = true
                        }
                    }
                }
                pos = nextPos
                continue
            }
            flushPending()
            if isTopLevel && isBlockAtRuleForbiddingLateNs(atName) {
                sawValidRule = true
            }
            let (openIdx, closeIdx) = spanOpt!
            let innerScalars = Array(scalars[(openIdx + 1)..<closeIdx])
            switch atName {
            case "property":
                if parentArms == nil {
                    let bodyStr = String(String.UnicodeScalarView(innerScalars))
                    if let (pname, pdef) = parsePropertyRuleBody(prelude, bodyStr) {
                        propDefsRaw.append((pname, pdef, layerId, order))
                        order += 1
                    }
                }
            case "media":
                if evalCssMediaQueryList(prelude, rootVw, rootVh) {
                    parseCssBlock(
                        innerScalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
                        layers: layers, namespaces: &namespaces, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
                        styleParentNid: styleParentNid, isTopLevel: false,
                        parentArms: parentArms, inScopeCtx: inScopeCtx, allowDecls: parentArms != nil,
                        layerId: layerId, scopeChain: scopeChain, depth: depth + 1, importState: importState,
                        includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
                    )
                }
            case "supports":
                if evalCssSupportsCondition(prelude, namespaces, depth: 0) {
                    parseCssBlock(
                        innerScalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
                        layers: layers, namespaces: &namespaces, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
                        styleParentNid: styleParentNid, isTopLevel: false,
                        parentArms: parentArms, inScopeCtx: inScopeCtx, allowDecls: parentArms != nil,
                        layerId: layerId, scopeChain: scopeChain, depth: depth + 1, importState: importState,
                        includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
                    )
                }
            case "layer":
                let tp = trimCssTokSep(prelude)
                var subLayer: Int? = nil
                if tp.isEmpty {
                    subLayer = layers.newAnon(layerId)
                } else if !tp.unicodeScalars.contains(",") {
                    if let pn = parseCssLayerName(tp) { subLayer = layers.ensurePath(layerId, pn) }
                }
                if let sl = subLayer {
                    parseCssBlock(
                        innerScalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
                        layers: layers, namespaces: &namespaces, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
                        styleParentNid: styleParentNid, isTopLevel: false,
                        parentArms: parentArms, inScopeCtx: inScopeCtx, allowDecls: parentArms != nil,
                        layerId: sl, scopeChain: scopeChain, depth: depth + 1, importState: importState,
                        includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
                    )
                }
            case "scope":
                let scParentArms = scopeChain.scopes.isEmpty ? parentArms : nil
                let scInScope = !scopeChain.scopes.isEmpty || inScopeCtx
                if let sc = parseCssScopePrelude(prelude, namespaces: namespaces, nextPseudoId: &nextPseudoId, parentArms: scParentArms, inScopeCtx: scInScope, styleParentNid: styleParentNid) {
                    parseCssBlock(
                        innerScalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
                        layers: layers, namespaces: &namespaces, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
                        styleParentNid: styleParentNid, isTopLevel: false,
                        parentArms: nil, inScopeCtx: true, allowDecls: true,
                        layerId: layerId, scopeChain: CssScopeChainBox(scopeChain.scopes + [sc]), depth: depth + 1, importState: importState,
                        includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
                    )
                }
            case "keyframes", "-webkit-keyframes":
                if let kfPtr = keyframesOut, let kfName = cssParseKeyframesName(prelude) {
                    kfPtr.pointee.insert(kfName)
                }
            default:
                break
            }
            pos = nextPos
            continue
        }

        if inDeclBlock {
            if ((pos + 2 <= n && scalars[pos] == "-" && scalars[pos + 1] == "-") || scalars[pos] == "\\"),
               let (ident, p1) = cssParseIdentAt(scalars, pos),
               ident.utf8.starts(with: "--".utf8), ident.utf8.count > 2 {
                var j = p1
                while j < n && isCssTokSepScalar(scalars[j]) { j += 1 }
                if j < n && scalars[j] == ":" {
                    var i = j + 1
                    var paren = 0, bracket = 0, brace = 0
                    var declEnd = n
                    while i < n {
                        if let uEnd = cssUnquotedUrlEnd(scalars, i) { i = uEnd; continue }
                        let c = scalars[i]
                        if c == "\\" { i = skipCssEscapeScalars(scalars, i) }
                        else if c == "'" || c == "\"" { i = cssStringEnd(scalars, i) }
                        else if c == "(" { paren += 1; i += 1 }
                        else if c == ")" { if paren > 0 { paren -= 1 }; i += 1 }
                        else if c == "[" { bracket += 1; i += 1 }
                        else if c == "]" { if bracket > 0 { bracket -= 1 }; i += 1 }
                        else if c == "{" { brace += 1; i += 1 }
                        else if c == "}" { if brace > 0 { brace -= 1 }; i += 1 }
                        else if c == ";" && paren == 0 && bracket == 0 && brace == 0 { declEnd = i; i += 1; break }
                        else { i += 1 }
                    }
                    let rawDecl = String(String.UnicodeScalarView(scalars[pos..<declEnd]))
                    pendingDecls.append(contentsOf: parseCssDeclarations(rawDecl, includeUnreadCss: includeUnreadCss))
                    pos = i
                    continue
                }
            }
            var i = pos
            var paren = 0, bracket = 0
            var hitOpen: Int? = nil
            var hitSemi: Int? = nil
            while i < n {
                if let uEnd = cssUnquotedUrlEnd(scalars, i) { i = uEnd; continue }
                let c = scalars[i]
                if c == "\\" { i = skipCssEscapeScalars(scalars, i) }
                else if c == "'" || c == "\"" { i = cssStringEnd(scalars, i) }
                else if c == "(" { paren += 1; i += 1 }
                else if c == ")" { if paren > 0 { paren -= 1 }; i += 1 }
                else if c == "[" { bracket += 1; i += 1 }
                else if c == "]" { if bracket > 0 { bracket -= 1 }; i += 1 }
                else if c == ";" && paren == 0 && bracket == 0 { hitSemi = i; break }
                else if c == "{" && paren == 0 && bracket == 0 { hitOpen = i; break }
                else { i += 1 }
            }
            if let openIdx = hitOpen {
                flushPending()
                let (closeIdx, nextPos) = findCssBlockEnd(scalars, openIdx)
                let selStr = String(String.UnicodeScalarView(scalars[pos..<openIdx]))
                let bodyScalars = Array(scalars[(openIdx + 1)..<closeIdx])
                if let nestedArms = parseCssSelectorListInCtx(selStr, namespaces: namespaces, nextPseudoId: &nextPseudoId, parentArms: parentArms, inScopeCtx: inScopeCtx) {
                    parseCssBlock(
                        bodyScalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
                        layers: layers, namespaces: &namespaces, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
                        styleParentNid: styleParentNid, isTopLevel: false,
                        parentArms: nestedArms, inScopeCtx: false, allowDecls: true,
                        layerId: layerId, scopeChain: scopeChain, depth: depth + 1, importState: importState,
                        includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
                    )
                }
                pos = nextPos
                continue
            }
            let declEnd = hitSemi ?? n
            let rawDecl = String(String.UnicodeScalarView(scalars[pos..<declEnd]))
            pendingDecls.append(contentsOf: parseCssDeclarations(rawDecl, includeUnreadCss: includeUnreadCss))
            pos = hitSemi.map { $0 + 1 } ?? n
            continue
        }

        var open: Int? = nil
        var i = pos
        var paren = 0, bracket = 0
        while i < n {
            if let uEnd = cssUnquotedUrlEnd(scalars, i) { i = uEnd; continue }
            let c = scalars[i]
            if c == "\\" { i = skipCssEscapeScalars(scalars, i) }
            else if c == "'" || c == "\"" { i = cssStringEnd(scalars, i) }
            else if c == "(" { paren += 1; i += 1 }
            else if c == ")" { if paren > 0 { paren -= 1 }; i += 1 }
            else if c == "[" { bracket += 1; i += 1 }
            else if c == "]" { if bracket > 0 { bracket -= 1 }; i += 1 }
            else if c == "{" && paren == 0 && bracket == 0 { open = i; break }
            else { i += 1 }
        }
        guard let openIdx = open else { break }
        let (closeIdx, nextPos) = findCssBlockEnd(scalars, openIdx)
        let selStr = String(String.UnicodeScalarView(scalars[pos..<openIdx]))
        let bodyScalars = Array(scalars[(openIdx + 1)..<closeIdx])
        if let parsedArms = parseCssSelectorListInCtx(selStr, namespaces: namespaces, nextPseudoId: &nextPseudoId, parentArms: nil, inScopeCtx: inScopeCtx) {
            sawValidRule = true
            parseCssBlock(
                bodyScalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
                layers: layers, namespaces: &namespaces, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
                styleParentNid: styleParentNid, isTopLevel: false,
                parentArms: parsedArms, inScopeCtx: false, allowDecls: true,
                layerId: layerId, scopeChain: scopeChain, depth: depth + 1, importState: importState,
                includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
            )
        } else {
            order += 1
        }
        pos = nextPos
    }

    flushPending()
}

private func parseStyleSheetInto(
    _ text: String,
    rules: inout [CssRule],
    order: inout Int,
    nextPseudoId: inout Int,
    layers: CssLayerTree,
    propDefsRaw: inout [(CssWord, CssPropertyDef, Int, Int)],
    rootVw: Double,
    rootVh: Double,
    styleParentNid: Int?,
    importState: CssImportState,
    includeUnreadCss: Bool = false,
    keyframesOut: UnsafeMutablePointer<Set<String>>? = nil
) {
    let stripped = cssCloseOpenEof(stripCssComments(text))
    let scalars = Array(stripped.unicodeScalars)
    var namespaces: [String: String] = [:]
    let emptyScopes = CssScopeChainBox([])
    parseCssBlock(
        scalars, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
        layers: layers, namespaces: &namespaces, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
        styleParentNid: styleParentNid, isTopLevel: true,
        parentArms: nil, inScopeCtx: false, allowDecls: false, layerId: 0, scopeChain: emptyScopes, depth: 0,
        importState: importState, includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
    )
}

func isSvgWsScalar(_ c: Unicode.Scalar) -> Bool {
    c == " " || c == "\t" || c == "\n" || c == "\u{0C}" || c == "\r"
}

func splitSvgWs(_ s: String) -> [String] {
    var out: [String] = []
    var cur = String.UnicodeScalarView()
    for c in s.unicodeScalars {
        if isSvgWsScalar(c) {
            if !cur.isEmpty {
                out.append(String(cur))
                cur = String.UnicodeScalarView()
            }
        } else {
            cur.append(c)
        }
    }
    if !cur.isEmpty { out.append(String(cur)) }
    return out
}

func parseCssAlpha(_ raw: String) -> Double? {
    parseCssScaleArg(raw)
}

private func isValidCssDasharray(_ raw: String) -> Bool {
    let s = trimSvgWs(raw)
    if s.isEmpty { return false }
    if cssAsciiLower(s) == "none" { return true }
    guard let toks = splitCommaWsp(s), !toks.isEmpty else { return false }
    return toks.allSatisfy { isValidCssGeometryLength($0, nonNegative: true) }
}

func parseCssFontWeightNum(_ raw: String) -> String? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    if isCssCalc(s) {
        guard let v = parseCssNumber(s) else { return nil }
        return fmt(min(1000.0, max(1.0, v)))
    }
    guard let v = parseSvgNumberStrict(s), v >= 1.0 && v <= 1000.0 else { return nil }
    return s
}

private func parseCssFontAngleDeg(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    if s.isEmpty || parseSvgNumberStrict(s) != nil { return nil }
    return parseCssAngleDeg(s)
}

private func isValidCssFontStyle(_ raw: String) -> Bool {
    let s = trimSvgWs(raw)
    let low = cssAsciiLower(s)
    if cssSame(low, "normal") || cssSame(low, "italic") || cssSame(low, "oblique") { return true }
    let scalars = Array(s.unicodeScalars)
    if low.utf8.starts(with: "oblique".utf8), scalars.count > 7, isSvgWsScalar(scalars[7]) {
        let rest = String(String.UnicodeScalarView(scalars[7...]))
        guard let ang = parseCssFontAngleDeg(rest) else { return false }
        return ang >= -90.0 && ang <= 90.0
    }
    return false
}

private func isValidCssLineHeight(_ raw: String) -> Bool {
    let s = trimSvgWs(raw)
    if s.isEmpty { return false }
    if cssSame(cssAsciiLower(s), "normal") { return true }
    if isCssCalc(s) {
        if evalCssCalc(s, mode: .number, whole: 0.0, font: 16.0, rootFont: 16.0, rootVw: 300.0, rootVh: 150.0, allowUnitless: false, allowPct: false, pctAsNumber: false) != nil {
            return true
        }
        return evalCssCalc(s, mode: .length, whole: 100.0, font: 16.0, rootFont: 16.0, rootVw: 100.0, rootVh: 100.0, allowUnitless: false, allowPct: true, pctAsNumber: false) != nil
    }
    if let v = parseSvgNumberStrict(s) { return v >= 0.0 }
    return isValidCssGeometryLength(s, nonNegative: true, calcAllowUnitless: false)
}

private let cssFontLonghands: [String] = [
    "font-style", "font-variant", "font-weight", "font-size", "line-height", "font-family"
]
private let cssFontVarPrefix = "\0font:"
private let cssFvVarPrefix = "\0fv:"
private let cssFsVarPrefix = "\0fs:"
private let cssUnreadResetVarPrefix = "\0ur:"
private let cssUnreadShVarPrefix = "\0ush:"
private let cssMaskVarPrefix = "\0mask:"
private let cssTdStyleVarPrefix = "\0td-style:"
private let cssTdThickVarPrefix = "\0td-thick:"
private let cssOvxVarPrefix = "\0ovx:"
private let cssFvcVarPrefix = "\0fvc:"
private let cssWscVarPrefix = "\0wsc:"

private func isCssFontStretchWord(_ low: String) -> Bool {
    switch low {
    case "ultra-condensed", "extra-condensed", "condensed", "semi-condensed",
         "semi-expanded", "expanded", "extra-expanded", "ultra-expanded":
        return true
    default:
        return false
    }
}

private func nextCssFontToken(_ scalars: [Unicode.Scalar], _ startIdx: Int) -> (String, Int) {
    let n = scalars.count
    var i = startIdx
    while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
    let start = i
    var depth = 0
    while i < n {
        let c = scalars[i]
        if c == "(" {
            depth += 1
        } else if c == ")" && depth > 0 {
            depth -= 1
            if depth == 0 {
                i += 1
                break
            }
        } else if depth == 0 && (isSvgWsScalar(c) || c == "/" || c == "\"" || c == "'") {
            break
        }
        i += 1
    }
    return (String(String.UnicodeScalarView(scalars[start..<i])), i)
}

private func expandCssFontShorthand(_ raw: String) -> [(String, String)]? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    let lowAll = cssAsciiLower(s)
    if cssSame(lowAll, "inherit") || cssSame(lowAll, "initial") || cssSame(lowAll, "unset") || cssSame(lowAll, "revert") {
        return cssFontLonghands.map { ($0, lowAll) }
    }
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var style = "normal"
    var variant = "initial"
    var weight = "normal"
    var seenStyle = false
    var seenVariant = false
    var seenWeight = false
    var seenStretch = false
    // Before the size: a style, a variant, a weight and a width, or `normal` for one.
    var words = 0
    var i = 0
    var sizeTok = ""
    while true {
        let (tok, nextI) = nextCssFontToken(scalars, i)
        if tok.isEmpty { return nil }
        let low = cssAsciiLower(tok)
        if nextI < n && scalars[nextI] == "/" {
            sizeTok = tok
            i = nextI
            break
        }
        if cssSame(low, "normal") {
            i = nextI
        } else if cssSame(low, "italic") {
            if seenStyle { return nil }
            seenStyle = true
            style = "italic"
            i = nextI
        } else if cssSame(low, "oblique") {
            if seenStyle { return nil }
            seenStyle = true
            let (peek, peekEnd) = nextCssFontToken(scalars, nextI)
            if !peek.isEmpty,
               !(peekEnd < n && scalars[peekEnd] == "/"),
               let ang = parseCssFontAngleDeg(peek), ang >= -90.0 && ang <= 90.0 {
                style = ang == 0.0 ? "normal" : ("oblique " + cssAsciiLower(peek))
                i = peekEnd
            } else {
                style = "oblique"
                i = nextI
            }
        } else if cssSame(low, "small-caps") {
            if seenVariant { return nil }
            seenVariant = true
            variant = "small-caps"
            i = nextI
        } else if cssSame(low, "bold") || cssSame(low, "bolder") || cssSame(low, "lighter") {
            if seenWeight { return nil }
            seenWeight = true
            weight = low
            i = nextI
        } else if let wv = parseCssFontWeightNum(tok) {
            if seenWeight { return nil }
            seenWeight = true
            weight = wv
            i = nextI
        } else if isCssFontStretchWord(low) {
            if seenStretch { return nil }
            seenStretch = true
            i = nextI
        } else {
            sizeTok = tok
            i = nextI
            break
        }
        words += 1
    }
    if words > 4 { return nil }
    let sizeLow = cssAsciiLower(sizeTok)
    let sizeNorm: String
    switch sizeLow {
    case "xx-small", "x-small", "small", "medium", "large",
         "x-large", "xx-large", "xxx-large", "smaller", "larger":
        sizeNorm = sizeLow
    default:
        if let bare = parseSvgNumberStrict(sizeTok), bare != 0.0 { return nil }
        guard isValidCssGeometryLength(sizeTok, nonNegative: true, calcAllowUnitless: false) else { return nil }
        sizeNorm = sizeTok
    }
    while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
    var lineNorm = "initial"
    if i < n && scalars[i] == "/" {
        i += 1
        let (lhTok, nextI) = nextCssFontToken(scalars, i)
        i = nextI
        if lhTok.isEmpty { return nil }
        let lhLow = cssAsciiLower(lhTok)
        if cssSame(lhLow, "normal") {
            lineNorm = "initial"
        } else if isValidCssLineHeight(lhTok) {
            lineNorm = lhTok
        } else {
            return nil
        }
    }
    let family = trimSvgWs(String(String.UnicodeScalarView(scalars[i..<n])))
    if family.isEmpty || !isValidCssFontFamily(family) { return nil }
    return [
        ("font-style", style),
        ("font-variant", variant),
        ("font-weight", weight),
        ("font-size", sizeNorm),
        ("line-height", lineNorm),
        ("font-family", family),
    ]
}

/// Extract the `<font-width-css3>` keyword from a valid CSS `font` shorthand,
/// returning `"normal"` when omitted (CSS Fonts 4 §4.3).
private func cssFontShorthandStretch(_ raw: String) -> String {
    let s = trimSvgWs(raw)
    let lowAll = cssAsciiLower(s)
    if cssSame(lowAll, "inherit") || cssSame(lowAll, "initial") || cssSame(lowAll, "unset") || cssSame(lowAll, "revert") {
        return lowAll
    }
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var i = 0
    for _ in 0..<5 {
        let (tok, nextI) = nextCssFontToken(scalars, i)
        if tok.isEmpty || (nextI < n && scalars[nextI] == "/") { break }
        let low = cssAsciiLower(tok)
        if isCssFontStretchWord(low) { return low }
        if cssSame(low, "oblique") {
            let (peek, peekEnd) = nextCssFontToken(scalars, nextI)
            if !peek.isEmpty,
               !(peekEnd < n && scalars[peekEnd] == "/"),
               let ang = parseCssFontAngleDeg(peek), ang >= -90.0 && ang <= 90.0
            {
                i = peekEnd
                continue
            }
        } else if !cssSame(low, "normal") && !cssSame(low, "italic") && !cssSame(low, "small-caps")
            && !cssSame(low, "bold") && !cssSame(low, "bolder") && !cssSame(low, "lighter")
            && parseCssFontWeightNum(tok) == nil
        {
            break
        }
        i = nextI
    }
    return "normal"
}

private func splitCssWsTokens(_ s: String) -> [String] {
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var out: [String] = []
    var i = 0
    while i < n {
        while i < n && isSvgWsScalar(scalars[i]) { i += 1 }
        if i >= n { break }
        let start = i
        var depth = 0
        while i < n {
            let c = scalars[i]
            if c == "(" {
                depth += 1
            } else if c == ")" && depth > 0 {
                depth -= 1
            } else if depth == 0 && isSvgWsScalar(c) {
                break
            }
            i += 1
        }
        out.append(String(String.UnicodeScalarView(scalars[start..<i])))
    }
    return out
}

/// Every length unit CSS has, for a value that is only asked whether CSS takes it.
private let cssLengthUnits: Set<String> = [
    "px", "in", "cm", "mm", "q", "pt", "pc", "%", "em", "rem", "ex", "rex", "ch", "rch", "ic", "ric", "lh", "rlh", "cap", "rcap",
    "vw", "vh", "vi", "vb", "vmin", "vmax", "svw", "svh", "svi", "svb", "svmin", "svmax", "lvw", "lvh", "lvi", "lvb", "lvmin", "lvmax",
    "dvw", "dvh", "dvi", "dvb", "dvmin", "dvmax", "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
]

private func isValidCssDecorationThickness(_ tok: String, isCss: Bool) -> Bool {
    let low = cssAsciiLower(tok)
    if low == "auto" || low == "from-font" { return true }
    guard let (v, unit) = splitCssNumberAndUnit(tok) else { return false }
    // A bare number is a length in an SVG attribute, and in CSS only zero is.
    return cssLengthUnits.contains(cssAsciiLower(unit)) || (unit.isEmpty && (v == 0.0 || !isCss))
}

/// Parse CSS `text-decoration` shorthand (`<line> || <style> || <color> || <thickness>`),
/// returning `(linesOrNone, styleOrNil, thicknessOrNil)`.
private func parseCssTextDecorationParts(_ raw: String, isCss: Bool) -> (String, String?, String?)? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    let toks = splitCssWsTokens(s)
    if toks.isEmpty { return nil }
    var hasNone = false
    var lines: [String] = []
    var style: String? = nil
    var thickness: String? = nil
    var hasColor = false
    for tok in toks {
        let low = cssAsciiLower(tok)
        switch low {
        case "none":
            if hasNone || !lines.isEmpty { return nil }
            hasNone = true
        case "underline", "overline", "line-through", "blink":
            if hasNone || lines.contains(low) { return nil }
            lines.append(low)
        case "solid", "double", "dotted", "dashed", "wavy":
            if style != nil { return nil }
            style = low
        default:
            if isValidCssDecorationThickness(tok, isCss: isCss) {
                if thickness != nil { return nil }
                thickness = low
            } else if low == "currentcolor" || isValidSvgColorValue(tok) {
                if hasColor { return nil }
                hasColor = true
            } else {
                return nil
            }
        }
    }
    return (lines.isEmpty ? "none" : lines.joined(separator: " "), style, thickness)
}

/// Parse CSS `text-decoration` shorthand (`<line> || <style> || <color> || <thickness>`),
/// returning canonical lowercase space-joined line words or `"none"`.
private func parseCssTextDecoration(_ raw: String, isCss: Bool) -> String? {
    parseCssTextDecorationParts(raw, isCss: isCss)?.0
}

/// Parse CSS `text-decoration-line` (`none | [ underline || overline || line-through || blink ]`).
private func parseCssTextDecorationLine(_ raw: String) -> String? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    let toks = splitCssWsTokens(s)
    if toks.isEmpty { return nil }
    if toks.count == 1 && cssAsciiLower(toks[0]) == "none" {
        return "none"
    }
    var lines: [String] = []
    for tok in toks {
        let low = cssAsciiLower(tok)
        switch low {
        case "underline", "overline", "line-through", "blink":
            if lines.contains(low) { return nil }
            lines.append(low)
        default:
            return nil
        }
    }
    return lines.isEmpty ? nil : lines.joined(separator: " ")
}

private func isCssIdentStart(_ c: Unicode.Scalar) -> Bool {
    let v = c.value
    return (v >= 65 && v <= 90) || (v >= 97 && v <= 122) || v == 95 || v >= 0x80
}

private func isCssIdentScalar(_ c: Unicode.Scalar) -> Bool {
    let v = c.value
    return isCssIdentStart(c) || (v >= 48 && v <= 57) || v == 45
}

private func isValidCssIdent(_ tok: String) -> Bool {
    let s = Array(tok.unicodeScalars)
    let n = s.count
    if n == 0 { return false }
    var i = 0
    if s[0] == "-" {
        if n < 2 { return false }
        if s[1] == "-" {
            i = 2
        } else if s[1] == "\\" {
            if n < 3 || s[2] == "\n" || s[2] == "\r" || s[2] == "\u{0C}" { return false }
            i = 3
        } else if isCssIdentStart(s[1]) {
            i = 2
        } else {
            return false
        }
    } else if s[0] == "\\" {
        if n < 2 || s[1] == "\n" || s[1] == "\r" || s[1] == "\u{0C}" { return false }
        i = 2
    } else if isCssIdentStart(s[0]) {
        i = 1
    } else {
        return false
    }
    while i < n {
        if s[i] == "\\" {
            if i + 1 >= n || s[i + 1] == "\n" || s[i + 1] == "\r" || s[i + 1] == "\u{0C}" { return false }
            i += 2
        } else if isCssIdentScalar(s[i]) {
            i += 1
        } else {
            return false
        }
    }
    return true
}

/// The names of a family's list, each with the spaces around it. A comma inside a
/// name in quotes parts nothing, and a quote opens a string only where a name begins:
/// the apostrophe of a name saved bare is a letter of it.
private func familyItems(_ families: String) -> [String] {
    let s = Array(families.unicodeScalars)
    var items: [String] = [], start = 0, i = 0, fresh = true
    func item(_ end: Int) -> String { String(String.UnicodeScalarView(s[start..<end])) }
    while i < s.count {
        if fresh, s[i] == "'" || s[i] == "\"" {
            i = cssStringEnd(s, i)
            fresh = false
            continue
        }
        if s[i] == "," {
            items.append(item(i))
            start = i + 1
            fresh = true
        } else if !trimSvgWs(String(s[i])).isEmpty {
            fresh = false
        }
        i += 1
    }
    return items + [item(s.count)]
}

/// `item` with the name it holds in place of `name`, its spaces as they were.
private func renamed(_ item: String, _ name: String, _ new: String) -> String {
    guard let at = item.range(of: name, options: .literal) else { return item }
    return item.replacingCharacters(in: at, with: new)
}

/// A family as a file says it (row 707): a name that CSS cannot take bare
/// (`Source Sans 3`, `.SF NS`, `inherit`) stands in quotes, for a browser refuses the
/// whole list otherwise and draws its default face. The others stand as they are.
func familyToCss(_ families: String) -> String {
    familyItems(families).map { item in
        let name = trimSvgWs(item)
        if name.isEmpty || isValidCssFontFamily(name) { return item }
        let marks = name.unicodeScalars
        let quote: Unicode.Scalar = marks.contains("'") && !marks.contains("\"") ? "\"" : "'"
        var said = String.UnicodeScalarView([quote])
        for c in marks {
            if c == "\\" || c == quote { said.append("\\") }
            said.append(c)
        }
        said.append(quote)
        return renamed(item, name, String(said))
    }.joined(separator: ",")
}

/// The family that ``familyToCss(_:)`` said: quotes come off a name that could not
/// stand without them. They stay on any other (`'Arial'` is the file's own choice,
/// `'serif'` a face of that name), and round a comma, which would make it two.
func familyFromCss(_ families: String) -> String {
    func bare(_ said: String) -> String? {
        let s = Array(said.unicodeScalars)
        guard s.count > 1, let quote = s.first, quote == "'" || quote == "\"", s.last == quote else { return nil }
        var name = String.UnicodeScalarView(), inside = s[1..<(s.count - 1)].makeIterator()
        while let c = inside.next() {
            if c == quote { return nil }
            guard c == "\\" else { name.append(c); continue }
            guard let kept = inside.next(), kept == "\\" || kept == "'" || kept == "\"" else { return nil }
            name.append(kept)
        }
        guard let first = name.first, first != "'", first != "\"", !name.contains(",") else { return nil }
        let word = String(name)
        return word != trimSvgWs(word) || isValidCssFontFamily(word) ? nil : word
    }
    return familyItems(families).map { item in
        let said = trimSvgWs(item)
        return bare(said).map { renamed(item, said, $0) } ?? item
    }.joined(separator: ",")
}

private func isValidCssFontFamily(_ raw: String) -> Bool {
    let s = trimSvgWs(raw)
    if s.isEmpty { return false }
    let scalars = Array(s.unicodeScalars)
    let n = scalars.count
    var items: [String] = []
    var start = 0
    var i = 0
    while i < n {
        let c = scalars[i]
        if c == "'" || c == "\"" {
            let end = cssStringEnd(scalars, i)
            if end < n && (scalars[end] == "\n" || scalars[end] == "\r" || scalars[end] == "\u{0C}") {
                return false
            }
            i = end
        } else if c == "," {
            items.append(String(String.UnicodeScalarView(scalars[start..<i])))
            start = i + 1
            i += 1
        } else {
            i += 1
        }
    }
    items.append(String(String.UnicodeScalarView(scalars[start..<n])))
    for item in items {
        let t = trimSvgWs(item)
        if t.isEmpty { return false }
        let ts = Array(t.unicodeScalars)
        if ts[0] == "'" || ts[0] == "\"" {
            let end = cssStringEnd(ts, 0)
            if end < ts.count && (ts[end] == "\n" || ts[end] == "\r" || ts[end] == "\u{0C}") {
                return false
            }
            let tail = String(String.UnicodeScalarView(ts[end..<ts.count]))
            if !trimSvgWs(tail).isEmpty { return false }
        } else {
            if t.contains("'") || t.contains("\"") { return false }
            let toks = splitSvgWs(t)
            if toks.isEmpty { return false }
            let firstLow = cssAsciiLower(toks[0])
            if toks.count == 1 {
                if cssSame(firstLow, "initial") || cssSame(firstLow, "inherit") || cssSame(firstLow, "unset")
                    || cssSame(firstLow, "revert") || cssSame(firstLow, "revert-layer") || cssSame(firstLow, "default") {
                    return false
                }
            } else if cssSame(firstLow, "serif") || cssSame(firstLow, "sans-serif") || cssSame(firstLow, "monospace")
                || cssSame(firstLow, "cursive") || cssSame(firstLow, "fantasy") || cssSame(firstLow, "system-ui")
                || cssSame(firstLow, "math") || cssSame(firstLow, "-webkit-body") {
                return false
            }
            if !toks.allSatisfy(isValidCssIdent) { return false }
        }
    }
    return true
}

/// Decodes the escapes of a CSS value inside its words, so that `\72 ed` is
/// `red` and `#\66 00` is `#f00` (CSS Syntax 3 §4.3.7). A string and an
/// unquoted `url()` stay as they are, and so does an escape that would not be a
/// letter of a word: a sign, or a digit where a word can not hold one (first,
/// after a first `-`, or in a number).
private func cssUnescapeWords(_ s: String) -> String {
    func word(_ c: Unicode.Scalar) -> Bool { isAsciiAlnumOrUs(c) || c == "-" || c.value >= 0x80 }
    func digit(_ c: Unicode.Scalar?) -> Bool { c.map { $0.value >= 48 && $0.value <= 57 } ?? false }
    let scalars = Array(s.unicodeScalars)
    var out: [Unicode.Scalar] = []
    // Where the word that `out` ends with begins.
    var run = 0
    var i = 0
    while i < scalars.count {
        let c = scalars[i]
        var end = i + 1
        if c == "'" || c == "\"" {
            end = cssStringEnd(scalars, i)
        } else if let e = cssUnquotedUrlEnd(scalars, i) {
            end = e
        } else if c == "\\", let (ch, next) = cssDecodeEscape(scalars, i) {
            let said = out[run...]
            let number = digit(said.first { $0 != "-" })
            let noDigit = !(run > 0 && out[run - 1] == "#") && (said.isEmpty || said.elementsEqual(["-"]) || number)
            if word(ch) && !(digit(ch) && noDigit) {
                out.append(ch)
                i = next
                continue
            }
            end = next
        }
        out.append(contentsOf: scalars[i..<end])
        if end > i + 1 || !word(c) { run = out.count }
        i = end
    }
    var view = String.UnicodeScalarView()
    view.append(contentsOf: out)
    return String(view)
}

/// Validate and normalize one CSS/SVG presentation property value against Chrome's
/// grammar (Row 702). Lowercases accepted keywords while preserving family names,
/// URLs, and IDs. For the SVG `font-family` attribute (`isCss == false`), any
/// non-blank value is preserved so files saved by our apps with unquoted names
/// like `Source Sans 3` or `.SF NS` reopen with their font intact.
func normalizeCssPresentationValue(_ prop: String, _ raw: String, allowCssWide: Bool, isCss: Bool) -> String? {
    let sRaw = trimSvgWs(raw)
    if sRaw.isEmpty { return nil }
    let s = (prop != "font-family" && sRaw.utf8.contains(92)) ? cssUnescapeWords(sRaw) : sRaw
    let low = cssAsciiLower(s)
    if allowCssWide && isCssWideKeyword(s) { return low }
    switch prop {
    case "fill", "stroke": return isValidSvgPaintValue(s) ? s : nil
    case "color", "stop-color", "flood-color", "lighting-color": return isValidSvgColorValue(s) ? s : nil
    case "transform": return isValidCssTransform(s) ? s : nil
    case "transform-origin": return isValidCssTransformOrigin(s) ? s : nil
    case "transform-box": return isValidCssTransformBox(s) ? low : nil
    case "translate": return isValidCssTranslate(s) ? s : nil
    case "rotate": return isValidCssRotate(s) ? s : nil
    case "scale": return isValidCssScale(s) ? s : nil
    case "opacity", "fill-opacity", "stroke-opacity", "stop-opacity", "flood-opacity":
        guard let v = parseCssAlpha(s) else { return nil }
        let clamped = min(max(v, 0.0), 1.0)
        if clamped != v || parseSvgNumberStrict(s) == nil {
            return fmtFull(clamped)
        }
        return s
    case "stroke-width": return isValidCssGeometryLength(s, nonNegative: true) ? s : nil
    case "stroke-dashoffset": return isValidCssGeometryLength(s, nonNegative: false) ? s : nil
    case "stroke-miterlimit":
        if isCssCalc(s) {
            guard let v = parseCssNumber(s) else { return nil }
            return fmt(max(1.0, v))
        }
        guard let v = parseSvgNumberStrict(s), v >= 0.0 else { return nil }
        return s
    case "stroke-dasharray":
        if low == "none" { return "none" }
        return isValidCssDasharray(s) ? s : nil
    case "stroke-linecap": return (low == "butt" || low == "round" || low == "square") ? low : nil
    case "stroke-linejoin": return (low == "miter" || low == "round" || low == "bevel") ? low : nil
    case "fill-rule", "clip-rule": return (low == "nonzero" || low == "evenodd") ? low : nil
    case "font-size":
        switch low {
        case "xx-small", "x-small", "small", "medium", "large",
             "x-large", "xx-large", "xxx-large", "smaller", "larger": return low
        default: return isValidCssGeometryLength(s, nonNegative: true, calcAllowUnitless: !isCss) ? s : nil
        }
    case "font-weight":
        switch low {
        case "normal", "bold", "bolder", "lighter": return low
        default: return parseCssFontWeightNum(s)
        }
    case "font-style":
        guard isValidCssFontStyle(s) else { return nil }
        let scalars = Array(s.unicodeScalars)
        if low.utf8.starts(with: "oblique".utf8), scalars.count > 7, isSvgWsScalar(scalars[7]) {
            let rest = String(String.UnicodeScalarView(scalars[7...]))
            if parseCssFontAngleDeg(rest) == 0.0 { return "normal" }
        }
        return low
    case "line-height":
        if cssSame(low, "normal") { return "normal" }
        return isValidCssLineHeight(s) ? s : nil
    case "letter-spacing", "word-spacing":
        if low == "normal" { return "normal" }
        return isValidCssGeometryLength(s, nonNegative: false) ? s : nil
    case "text-anchor": return (low == "start" || low == "middle" || low == "end") ? low : nil
    case "direction": return (cssSame(low, "ltr") || cssSame(low, "rtl")) ? low : nil
    case "text-decoration": return parseCssTextDecoration(s, isCss: isCss)
    case "text-decoration-line": return parseCssTextDecorationLine(s)
    case "text-decoration-style":
        switch low {
        case "solid", "double", "dotted", "dashed", "wavy": return low
        default: return nil
        }
    case "text-decoration-thickness":
        return isValidCssDecorationThickness(s, isCss: isCss) ? low : nil
    case "font-variant":
        switch low {
        case "normal", "none", "small-caps", "all-small-caps",
             "petite-caps", "all-petite-caps", "unicase", "titling-caps": return low
        default: return nil
        }
    case "font-variant-caps":
        switch low {
        case "normal", "small-caps": return low
        case "all-small-caps", "petite-caps", "all-petite-caps", "unicase", "titling-caps": return "normal"
        default: return nil
        }
    case "white-space-collapse":
        switch low {
        case "collapse": return "normal"
        case "preserve", "preserve-spaces": return "pre"
        case "break-spaces": return "break-spaces"
        case "preserve-breaks": return "pre-line"
        default: return nil
        }
    case "baseline-shift":
        if low == "baseline" || low == "sub" || low == "super" { return low }
        return isValidCssGeometryLength(s, nonNegative: false) ? s : nil
    case "dominant-baseline":
        switch low {
        case "auto", "alphabetic", "ideographic", "middle", "central", "mathematical",
             "hanging", "use-script", "no-change", "reset-size",
             "text-before-edge", "text-after-edge": return low
        default: return nil
        }
    case "alignment-baseline":
        guard low.utf8.allSatisfy({ $0 < 0x80 }) else { return nil }
        switch low {
        case "auto", "baseline", "before-edge", "text-before-edge", "middle", "central",
             "after-edge", "text-after-edge", "ideographic", "alphabetic",
             "hanging", "mathematical": return low
        default: return nil
        }
    case "font-family":
        if !isCss { return s }
        return isValidCssFontFamily(s) ? s : nil
    case "display":
        switch low {
        case "inline", "block", "list-item", "inline-block", "table", "inline-table",
             "table-row-group", "table-header-group", "table-footer-group", "table-row",
             "table-column-group", "table-column", "table-cell", "table-caption",
             "none", "flex", "inline-flex", "grid", "inline-grid", "contents", "flow-root": return low
        default: return nil
        }
    case "visibility": return (low == "visible" || low == "hidden" || low == "collapse") ? low : nil
    case "white-space":
        switch low {
        case "normal", "pre", "nowrap", "pre-wrap", "pre-line", "break-spaces": return low
        default: return nil
        }
    case "mix-blend-mode":
        switch low {
        case "normal", "multiply", "screen", "overlay", "darken", "lighten",
             "color-dodge", "color-burn", "hard-light", "soft-light", "difference",
             "exclusion", "hue", "saturation", "color", "luminosity", "plus-lighter": return low
        default: return nil
        }
    case "isolation":
        return (low == "auto" || low == "isolate") ? low : nil
    case "writing-mode":
        switch low {
        case "horizontal-tb", "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr", "lr", "lr-tb", "rl", "rl-tb", "tb", "tb-rl": return low
        default: return nil
        }
    case "unicode-bidi":
        switch low {
        case "normal", "embed", "isolate", "bidi-override", "isolate-override", "plaintext": return low
        default: return nil
        }
    case "paint-order":
        return normalizeCssPaintOrder(s)
    case "mask-type":
        return (low == "luminance" || low == "alpha") ? low : nil
    case "mask-mode":
        return (low == "alpha" || low == "luminance" || low == "match-source") ? low : nil
    case "mask":
        return isValidCssMaskValue(s, allowUnitless: !isCss) ? s : nil
    case "clip-path":
        return isValidCssClipPath(s) ? s : nil
    case "overflow":
        let toks = splitSvgWs(low)
        let validOv: Set<String> = ["visible", "hidden", "clip", "scroll", "auto"]
        if (1...2).contains(toks.count) && toks.allSatisfy({ validOv.contains($0) }) {
            return toks[0]
        }
        return nil
    case "overflow-x", "overflow-inline":
        switch low {
        case "visible", "hidden", "clip", "scroll", "auto": return low
        default: return nil
        }
    case "text-transform":
        if isCss {
            let toks = splitSvgWs(low)
            if toks == ["none"] { return "none" }
            if toks.isEmpty || toks.count > 3 { return nil }
            var nCase = 0, nFw = 0, nFsk = 0
            for t in toks {
                switch t {
                case "capitalize", "uppercase", "lowercase":
                    nCase += 1
                    if nCase > 1 { return nil }
                case "full-width":
                    nFw += 1
                    if nFw > 1 { return nil }
                case "full-size-kana":
                    nFsk += 1
                    if nFsk > 1 { return nil }
                default:
                    return nil
                }
            }
            return toks.joined(separator: " ")
        }
        if cssTextTransformWords.contains(low) { return low }
        return s
    case "font-stretch":
        if isCss { return unreadIsValidFontStretch(s) ? low : nil }
        return s
    case "font-size-adjust":
        if isCss { return unreadIsValidFontSizeAdjust(s) ? low : nil }
        return s
    default: return s
    }
}

/// Validate SVG 2 `paint-order` (`normal | [ fill || stroke || markers ]`),
/// normalizing to `"stroke"` when stroke precedes fill and `"normal"` otherwise.
private func normalizeCssPaintOrder(_ raw: String) -> String? {
    let low = cssAsciiLower(raw)
    if cssSame(low, "normal") { return "normal" }
    var seen: [String] = []
    var cur = String.UnicodeScalarView()
    func flush() -> Bool {
        if cur.isEmpty { return true }
        let tok = String(cur)
        cur.removeAll(keepingCapacity: true)
        if !(cssSame(tok, "fill") || cssSame(tok, "stroke") || cssSame(tok, "markers")) { return false }
        if seen.contains(where: { cssSame($0, tok) }) { return false }
        seen.append(tok)
        return true
    }
    for u in low.unicodeScalars {
        if isSvgWsScalar(u) {
            if !flush() { return nil }
        } else {
            cur.append(u)
        }
    }
    if !flush() || seen.isEmpty { return nil }
    for k in ["fill", "stroke", "markers"] {
        if !seen.contains(where: { cssSame($0, k) }) { seen.append(k) }
    }
    guard let sPos = seen.firstIndex(where: { cssSame($0, "stroke") }),
          let fPos = seen.firstIndex(where: { cssSame($0, "fill") }) else { return nil }
    return sPos < fPos ? "stroke" : "normal"
}

private let svgNs = "http://www.w3.org/2000/svg"

private func collectStyleSheets(
    _ root: XMLElement,
    _ rootVw: Double,
    _ rootVh: Double,
    into out: inout [(String, Int?)]
) {
    // A page's own `<style>` counts in a drawing too, as in a browser.
    let read = [root.uri ?? "", svgNs, xhtmlNs]
    var stack: [(XMLElement, Int?)] = [(root, nil)]
    var nidCounter = 0
    while let (node, parentNid) = stack.popLast() {
        let curNid = nidCounter
        nidCounter += 1
        if cssSame(node.localName ?? "", "style"), read.contains(where: { cssSame(node.uri ?? "", $0) }) {
            let stType = node.said("type")
            let typeOk = (stType == nil || stType!.isEmpty || cssSame(cssAsciiLower(stType!), "text/css"))
            let stMedia = node.said("media")
            let mediaOk = (stMedia == nil || trimSvgWs(stMedia!).isEmpty || evalCssMediaQueryList(stMedia!, rootVw, rootVh))
            if typeOk && mediaOk {
                out.append((node.stringValue ?? "", parentNid))
            }
        }
        if let kids = node.children {
            for child in kids.reversed() {
                if let e = child as? XMLElement { stack.append((e, curNid)) }
            }
        }
    }
}

/// Take out of the tree what a browser does not draw: elements of another language
/// (outside SVG/jas/sodipodi/inkscape) and drawn elements whose conditions are not met.
/// A `<use>` or a text path still finds by its name what is inside one, so each is kept
/// in a holder until `settleForeignSvg` has opened the uses; a name belongs to the first
/// in the page that has it, drawn or not.
private func setAsideUndrawn(_ root: XMLElement) {
    let allowedUris = [
        root.uri ?? "",
        svgNs,
        "urn:jas:1",
        "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd",
        "http://sodipodi.sourceforge.net/DTD/sodipodi-0.0.dtd",
        "http://www.inkscape.org/namespaces/inkscape",
    ]
    // Nothing moves before all is asked: what an element's language is may be said above it.
    // The prefixes are carried, for Foundation's `uri` walks up to the root each time.
    func languages(_ el: XMLElement, _ above: [String: String]) -> [String: String] {
        guard let said = el.namespaces, !said.isEmpty else { return above }
        return said.reduce(into: above) { $0[$1.name ?? ""] = $1.stringValue ?? "" }
    }
    var names: Set<[UInt8]> = []
    var secondNames: [XMLElement] = []
    var undrawn: [(element: XMLElement, other: Bool)] = []
    var stack: [(XMLElement, [String: String], Bool)] = [(root, languages(root, [:]), false)]
    while let (node, above, aside) = stack.popLast() {
        if let id = node.said("id"), !names.insert(Array(id.utf8)).inserted, aside { secondNames.append(node) }
        var inside: [(XMLElement, [String: String], Bool)] = []
        for case let el as XMLElement in node.children ?? [] {
            if cssSame(el.tag, "namedview") { continue }
            let known = languages(el, above)
            let prefix = el.name.flatMap { n in n.firstIndex(of: ":").map { String(n[..<$0]) } } ?? ""
            let uri = known[prefix] ?? ""
            let other = !allowedUris.contains { cssSame(uri, $0) }
            let hides = other || !conditionsMet(el)
            if hides { undrawn.append((el, other)) }
            inside.append((el, known, aside || hides))
        }
        stack.append(contentsOf: inside.reversed())
    }
    if undrawn.isEmpty { return }
    for node in secondNames { node.removeAttribute(forName: "id") }
    let holder = XMLElement(name: undrawnTag)
    for (el, other) in undrawn {
        el.detach()
        if other {
            // Nothing it says is SVG but its name.
            let id = el.said("id")
            for a in el.attributes ?? [] { if let n = a.name { el.removeAttribute(forName: n) } }
            el.name = undrawnTag
            el.say("id", id)
        }
        el.say(undrawnAttr, "")
        holder.addChild(el)
    }
    root.insertChild(holder, at: 0)
}

/// (tier, layerKey, specificity, negProximity, rule order, declaration index): the largest wins.
/// `(tier, layer, …)`: tier 4 an important style, 3 an important rule, 2 a style, 1 a rule.
private typealias CssKey = (Int, Int, Int, Int, Int, Int)
/// One declaration of a property: its key, its value, and whether that holds a `var()`.
private typealias CssCand = (CssKey, String, Bool)

private func cssKeyGreater(_ a: CssKey, _ b: CssKey) -> Bool {
    if a.0 != b.0 { return a.0 > b.0 }
    if a.1 != b.1 { return a.1 > b.1 }
    if a.2 != b.2 { return a.2 > b.2 }
    if a.3 != b.3 { return a.3 > b.3 }
    if a.4 != b.4 { return a.4 > b.4 }
    return a.5 > b.5
}

private enum CssCustomVal {
    case value(String)
    case invalid
    var stringValue: String? {
        if case .value(let s) = self { return s }
        return nil
    }
    static func from(_ s: String?) -> CssCustomVal {
        s.map(CssCustomVal.value) ?? .invalid
    }
}

private final class CssCustomEnv {
    let parent: CssCustomEnv?
    let own: [CssWord: CssCustomVal]
    let depth: Int
    /// `own` holds a name that does not inherit.
    let ends: Bool
    init(parent: CssCustomEnv?, own: [CssWord: CssCustomVal], depth: Int, ends: Bool) {
        self.parent = parent
        self.own = own
        self.depth = depth
        self.ends = ends
    }
}

let cssUseDataAttr = "_css_use_id"
let cssUseEnvAttr = "_css_use_env"
let cssUseVarsAttr = "_css_use_vars"
let cssUseOrigAttr = "_css_use_orig"

private func cssRuleIsContextDependent(_ rule: CssRule) -> Bool {
    if !rule.scopeChain.scopes.isEmpty || rule.steps.count > 1 { return true }
    guard let first = rule.steps.first else { return false }
    var stack: [CssStep] = [first]
    // A nested rule holds the selector around it once for each `&`, so what is shared is read once.
    var seen: Set<ObjectIdentifier> = []
    while let st = stack.popLast() {
        for ps in st.pseudos {
            switch ps {
            case .firstChild, .lastChild, .onlyChild,
                 .firstOfType, .lastOfType, .onlyOfType,
                 .nthOfType, .nthLastOfType,
                 .nthChild, .nthLastChild,
                 .has, .lang:
                return true
            case .not(let box), .isAny(let box):
                if !seen.insert(ObjectIdentifier(box)).inserted { continue }
                for arm in box.arms {
                    if arm.count > 1 { return true }
                    if let s0 = arm.first { stack.append(s0) }
                }
            case .root, .scope, .whereScope, .empty, .neverMatch:
                break
            }
        }
    }
    return false
}

private func cssRuleHasLang(_ rule: CssRule) -> Bool {
    var stack: [CssStep] = rule.steps
    for sc in rule.scopeChain.scopes {
        if let arms = sc.startArms {
            for arm in arms { stack.append(contentsOf: arm) }
        }
        if let arms = sc.endArms {
            for arm in arms { stack.append(contentsOf: arm) }
        }
    }
    var seen: Set<ObjectIdentifier> = []  // what is shared is read once, as above
    while let st = stack.popLast() {
        for ps in st.pseudos {
            switch ps {
            case .lang:
                return true
            case .not(let box), .isAny(let box):
                if !seen.insert(ObjectIdentifier(box)).inserted { continue }
                for arm in box.arms { stack.append(contentsOf: arm) }
            case .has(_, let arms):
                for (_, arm) in arms { stack.append(contentsOf: arm) }
            case .nthChild(_, _, _, let arms?), .nthLastChild(_, _, _, let arms?):
                for arm in arms { stack.append(contentsOf: arm) }
            default:
                break
            }
        }
    }
    return false
}

fileprivate struct CssOrigSnapshot {
    let tag: String
    let ns: String
    let id: String?
    let classes: Set<CssWord>
    let cssAttrs: [CssAttrKey: String]
    let ownLang: String?
    let hasNonEmptyText: Bool
    let attrs: [(String, String)]
}

fileprivate struct CssUseNodeData {
    let customNames: [CssWord]
    let customVals: [String]
    let pendingVars: [(String, String)]
    let rlCustom: [CssWord: [CssCand]]
    let rlStd: [(String, String?, [CssCand])]
}

fileprivate struct CssUseEnv {
    let custom: CssCustomEnv?
    let font: Double
    let geom: [String: String]
    let lang: String?
}

final class CssUseContext {
    fileprivate let propDefs: [CssWord: CssPropertyDef]
    fileprivate let propInitials: [CssWord: String]
    fileprivate let nonInheriting: Set<CssWord>
    fileprivate let maxLayerRank: Int
    fileprivate let rootFont: Double
    fileprivate let rootVw: Double
    fileprivate let rootVh: Double
    fileprivate let records: [CssUseNodeData]
    fileprivate let useEnvs: [CssUseEnv]
    internal let hasCtxRules: Bool
    fileprivate let anyDocRevertLayer: Bool
    fileprivate let rules: [CssRule]
    fileprivate let layerRanks: [Int]
    fileprivate let origSnapshots: [CssOrigSnapshot]

    fileprivate init(propDefs: [CssWord: CssPropertyDef], propInitials: [CssWord: String],
                     nonInheriting: Set<CssWord>, maxLayerRank: Int, rootFont: Double, rootVw: Double, rootVh: Double,
                     records: [CssUseNodeData], useEnvs: [CssUseEnv],
                     hasCtxRules: Bool, anyDocRevertLayer: Bool,
                     rules: [CssRule], layerRanks: [Int], origSnapshots: [CssOrigSnapshot]) {
        self.propDefs = propDefs
        self.propInitials = propInitials
        self.nonInheriting = nonInheriting
        self.maxLayerRank = maxLayerRank
        self.rootFont = rootFont
        self.rootVw = rootVw
        self.rootVh = rootVh
        self.records = records
        self.useEnvs = useEnvs
        self.hasCtxRules = hasCtxRules
        self.anyDocRevertLayer = anyDocRevertLayer
        self.rules = rules
        self.layerRanks = layerRanks
        self.origSnapshots = origSnapshots
    }
}

private func cssValidateStdProp(_ prop: String, _ value: String, _ parentGeom: [String: String]) -> (String, String)? {
    if prop.hasPrefix("_u_") {
        let t = trimSvgWs(value)
        if t.isEmpty { return nil }
        if let lhIdx = unreadFvAttrIndex(prop) {
            let low = cssAsciiLower(t)
            if cssWideKeyword(low) != nil || low == "revert-layer" {
                return (prop, low)
            }
            return unreadEvalFvLonghand(lhIdx, low) != nil ? (prop, low) : nil
        }
        if !unreadIsValidCssBoxProp(String(prop.dropFirst(3)), t) {
            return nil
        }
        return (prop, t)
    }
    if geometryProperties.contains(prop) {
        guard let norm = resolveCssGeometryValue(prop, value, parentGeom) else { return nil }
        return (prop, norm)
    }
    guard let n = normalizeCssPresentationValue(prop, value, allowCssWide: true, isCss: true) else { return nil }
    return (prop, n)
}

private func cssIacvtValue(_ prop: String) -> String {
    if geometryProperties.contains(prop) {
        switch prop {
        case "d": return ""
        case "x", "y", "cx", "cy", "r": return "0"
        default: return "auto"
        }
    }
    return "unset"
}

private func cssEnvGetComputed(_ env: CssCustomEnv?, _ k: CssWord,
                               _ nonInheriting: Set<CssWord>, _ propInitials: [CssWord: String]) -> String? {
    var cur = env
    while let e = cur {
        if let v = e.own[k] { return v.stringValue }
        if nonInheriting.contains(k) { return propInitials[k] }
        cur = e.parent
    }
    return propInitials[k]
}

private func cssEnvInheritedOrInitial(_ parentEnv: CssCustomEnv?, _ k: CssWord,
                                      _ nonInheriting: Set<CssWord>, _ propInitials: [CssWord: String]) -> String? {
    if nonInheriting.contains(k) || parentEnv == nil { return propInitials[k] }
    return cssEnvGetComputed(parentEnv, k, nonInheriting, propInitials)
}

/// The layer an element hands its children. A name that does not inherit ends at the
/// next element, so one that says nothing itself still puts an empty layer over it.
private func cssPushCustomEnv(_ parentCustom: CssCustomEnv?, _ ownResolved: [CssWord: CssCustomVal]?,
                              _ nonInheriting: Set<CssWord>) -> CssCustomEnv? {
    if ownResolved == nil && parentCustom?.ends != true { return parentCustom }
    let own = ownResolved ?? [:]
    let ends = own.keys.contains(where: nonInheriting.contains)
    let pDepth = (parentCustom?.depth ?? -1) + 1
    if pDepth >= 32 {
        var chain: [CssCustomEnv] = []
        var cur = parentCustom
        while let e = cur {
            chain.append(e)
            cur = e.parent
        }
        var flat: [CssWord: CssCustomVal] = [:]
        for e in chain.reversed() {
            for (ck, cv) in e.own where !nonInheriting.contains(ck) {
                flat[ck] = cv
            }
        }
        for (ck, cv) in own { flat[ck] = cv }
        return CssCustomEnv(parent: nil, own: flat, depth: 0, ends: ends)
    }
    return CssCustomEnv(parent: parentCustom, own: own, depth: pDepth, ends: ends)
}

/// One property's declarations on one element, strongest first, and what
/// `revert-layer` has put out of them.
private struct CssDeclared {
    private let cands: [CssCand]
    private let maxLayerRank: Int
    private var at = 0
    private var tiersOut: Set<Int> = []
    private var layersFrom: Int

    init(_ cands: [CssCand], _ maxLayerRank: Int) {
        self.cands = cands.sorted { cssKeyGreater($0.0, $1.0) }
        self.maxLayerRank = maxLayerRank
        layersFrom = maxLayerRank + 1
    }

    /// The strongest declaration that is still in.
    mutating func standing() -> CssCand? {
        while at < cands.count {
            let (tier, layer) = (cands[at].0.0, cands[at].0.1)
            if !tiersOut.contains(tier) && (tier != 1 || layer < layersFrom) { return cands[at] }
            at += 1
        }
        return nil
    }

    /// Put out the layer of the standing one, its important and its plain
    /// declarations: a style is a layer of its own, above every rule.
    mutating func rollBack() {
        let (tier, layer) = (cands[at].0.0, cands[at].0.1)
        at += 1
        if tier != 1 { tiersOut.formUnion([tier, 2]) }
        if tier == 1 { layersFrom = min(layersFrom, layer) }
        if tier == 3 { layersFrom = min(layersFrom, maxLayerRank - layer) }
    }
}

/// What a value with its variables in comes to for a property.
private func cssStdValue(_ prop: String, _ substituted: String?, _ parentGeom: [String: String]) -> String {
    substituted.flatMap { cssValidateStdProp(prop, $0, parentGeom)?.1 } ?? cssIacvtValue(prop)
}

private func cssFontPartFromShorthand(_ prop: String, _ sub: String?) -> String? {
    guard let s = sub, let expanded = expandCssFontShorthand(s) else { return nil }
    for (lp, lv) in expanded where cssSame(lp, prop) {
        return lv
    }
    let wk = cssWideKeyword(s)
    if let lhIdx = unreadFvAttrIndex(prop) {
        if let w = wk { return w }
        let fvVal = expanded.first(where: { cssSame($0.0, "font-variant") })?.1 ?? "normal"
        return lhIdx == 0 ? fvVal : "normal"
    }
    switch prop {
    case "font-size-adjust", "font-stretch", "_u_font-kerning", "_u_font-feature-settings", "_u_font-variation-settings":
        if let w = wk { return w }
        switch prop {
        case "font-size-adjust": return "none"
        case "font-stretch": return cssFontShorthandStretch(s)
        case "_u_font-kerning": return "auto"
        default: return "normal"
        }
    default:
        return nil
    }
}

private func cssFsPartFromShorthand(_ prop: String, _ sub: String?) -> String? {
    guard let idx = unreadFsLonghandAttrs.firstIndex(of: prop), let s = sub else { return nil }
    if let wk = cssWideKeyword(s) { return wk }
    guard let parts = unreadParseFontSynthesis(s) else { return nil }
    return parts[idx]
}

private func cssFvPartFromShorthand(_ prop: String, _ sub: String?) -> String? {
    guard let lhIdx = unreadFvAttrIndex(prop), let s = sub else { return nil }
    if let wk = cssWideKeyword(s) { return wk }
    guard let parts = unreadParseFvShorthand(s) else { return nil }
    return parts[lhIdx]
}

/// Resolve a pending `var(...)` value for `prop`, including `font` shorthand
/// pending-substitution values tagged with `cssFontVarPrefix`.
private func cssResolveVarStd(_ prop: String, _ rawV: String, _ parentGeom: [String: String],
                              lookup: (CssWord) -> String?) -> String {
    if rawV.utf8.starts(with: cssFontVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssFontVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        return cssFontPartFromShorthand(prop, sub) ?? cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssFvVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssFvVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        return cssFvPartFromShorthand(prop, sub) ?? cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssFsVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssFsVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        return cssFsPartFromShorthand(prop, sub) ?? cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssUnreadResetVarPrefix.utf8) {
        return ""
    }
    if rawV.utf8.starts(with: cssUnreadShVarPrefix.utf8) {
        let rest = String(decoding: rawV.utf8.dropFirst(cssUnreadShVarPrefix.utf8.count), as: UTF8.self)
        if let colonIdx = rest.firstIndex(of: ":") {
            let shProp = String(rest[..<colonIdx])
            let rawExpr = String(rest[rest.index(after: colonIdx)...])
            var budget = cssVarMaxBytes
            let sub = cssSubstituteVars(rawExpr, lookup: lookup, depth: 0, budget: &budget)
            return cssUnreadShPart(shProp, prop, sub) ?? cssIacvtValue(prop)
        }
        return cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssMaskVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssMaskVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        if let n = sub.flatMap({ normalizeCssPresentationValue("mask", $0, allowCssWide: true, isCss: true) }) {
            if let wk = cssWideKeyword(n) { return wk }
            return maskShorthandMode(n) ?? "match-source"
        }
        return cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssTdStyleVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssTdStyleVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        if let s = sub {
            if let wk = cssWideKeyword(s) { return wk }
            if let parts = parseCssTextDecorationParts(s, isCss: true) {
                return parts.1 ?? "solid"
            }
        }
        return cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssTdThickVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssTdThickVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        if let s = sub {
            if let wk = cssWideKeyword(s) { return wk }
            if let parts = parseCssTextDecorationParts(s, isCss: true) {
                return parts.2 ?? "auto"
            }
        }
        return cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssOvxVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssOvxVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        return sub.flatMap({ normalizeCssPresentationValue("overflow-x", $0, allowCssWide: true, isCss: true) }) ?? cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssFvcVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssFvcVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        return sub.flatMap({ normalizeCssPresentationValue("font-variant-caps", $0, allowCssWide: true, isCss: true) }) ?? cssIacvtValue(prop)
    }
    if rawV.utf8.starts(with: cssWscVarPrefix.utf8) {
        let shorthandRaw = String(decoding: rawV.utf8.dropFirst(cssWscVarPrefix.utf8.count), as: UTF8.self)
        var budget = cssVarMaxBytes
        let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
        return sub.flatMap({ normalizeCssPresentationValue("white-space-collapse", $0, allowCssWide: true, isCss: true) }) ?? cssIacvtValue(prop)
    }
    var budget = cssVarMaxBytes
    let sub = cssSubstituteVars(rawV, lookup: lookup, depth: 0, budget: &budget)
    return cssStdValue(prop, sub, parentGeom)
}

/// The declaration of a property that wins, `revert-layer` followed down the
/// cascade; `nil` when every one is rolled back.
private func cssPickDeclared(_ prop: String, _ cands: [CssCand], _ maxLayerRank: Int, _ parentGeom: [String: String],
                             lookup: (CssWord) -> String?) -> (CssKey, String)? {
    var declared = CssDeclared(cands, maxLayerRank)
    while let (key, value, isVar) = declared.standing() {
        if isVar {
            if value.utf8.starts(with: cssFontVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssFontVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    return (key, cssFontPartFromShorthand(prop, sub) ?? cssIacvtValue(prop))
                }
            } else if value.utf8.starts(with: cssFvVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssFvVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    return (key, cssFvPartFromShorthand(prop, sub) ?? cssIacvtValue(prop))
                }
            } else if value.utf8.starts(with: cssFsVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssFsVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    return (key, cssFsPartFromShorthand(prop, sub) ?? cssIacvtValue(prop))
                }
            } else if value.utf8.starts(with: cssUnreadResetVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssUnreadResetVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    return (key, "")
                }
            } else if value.utf8.starts(with: cssUnreadShVarPrefix.utf8) {
                let rest = String(decoding: value.utf8.dropFirst(cssUnreadShVarPrefix.utf8.count), as: UTF8.self)
                if let colonIdx = rest.firstIndex(of: ":") {
                    let shProp = String(rest[..<colonIdx])
                    let rawExpr = String(rest[rest.index(after: colonIdx)...])
                    var budget = cssVarMaxBytes
                    let sub = cssSubstituteVars(rawExpr, lookup: lookup, depth: 0, budget: &budget)
                    if sub.flatMap(cssWideKeyword) != "revert-layer" {
                        return (key, cssUnreadShPart(shProp, prop, sub) ?? cssIacvtValue(prop))
                    }
                }
            } else if value.utf8.starts(with: cssMaskVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssMaskVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    if let n = sub.flatMap({ normalizeCssPresentationValue("mask", $0, allowCssWide: true, isCss: true) }) {
                        let mm = cssWideKeyword(n) ?? (maskShorthandMode(n) ?? "match-source")
                        return (key, mm)
                    }
                    return (key, cssIacvtValue(prop))
                }
            } else if value.utf8.starts(with: cssTdStyleVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssTdStyleVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    if let s = sub {
                        if let wk = cssWideKeyword(s) { return (key, wk) }
                        if let parts = parseCssTextDecorationParts(s, isCss: true) {
                            return (key, parts.1 ?? "solid")
                        }
                    }
                    return (key, cssIacvtValue(prop))
                }
            } else if value.utf8.starts(with: cssTdThickVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssTdThickVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    if let s = sub {
                        if let wk = cssWideKeyword(s) { return (key, wk) }
                        if let parts = parseCssTextDecorationParts(s, isCss: true) {
                            return (key, parts.2 ?? "auto")
                        }
                    }
                    return (key, cssIacvtValue(prop))
                }
            } else if value.utf8.starts(with: cssOvxVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssOvxVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    let v = sub.flatMap({ normalizeCssPresentationValue("overflow-x", $0, allowCssWide: true, isCss: true) }) ?? cssIacvtValue(prop)
                    return (key, v)
                }
            } else if value.utf8.starts(with: cssFvcVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssFvcVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    let v = sub.flatMap({ normalizeCssPresentationValue("font-variant-caps", $0, allowCssWide: true, isCss: true) }) ?? cssIacvtValue(prop)
                    return (key, v)
                }
            } else if value.utf8.starts(with: cssWscVarPrefix.utf8) {
                let shorthandRaw = String(decoding: value.utf8.dropFirst(cssWscVarPrefix.utf8.count), as: UTF8.self)
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(shorthandRaw, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" {
                    let v = sub.flatMap({ normalizeCssPresentationValue("white-space-collapse", $0, allowCssWide: true, isCss: true) }) ?? cssIacvtValue(prop)
                    return (key, v)
                }
            } else {
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(value, lookup: lookup, depth: 0, budget: &budget)
                if sub.flatMap(cssWideKeyword) != "revert-layer" { return (key, cssStdValue(prop, sub, parentGeom)) }
            }
        } else if !cssSame(value, "revert-layer") {
            return (key, value)
        }
        declared.rollBack()
    }
    return nil
}

/// What a copy takes for a property of which a declaration may roll back: the one that
/// wins here, or, with every one rolled back, the attribute the element was written
/// with; `nil` when it has neither, or the attribute stands as it is.
private func cssRolledInCopy(_ node: XMLElement, _ item: (String, String?, [CssCand]), _ maxLayerRank: Int,
                             _ parentGeom: [String: String], lookup: (CssWord) -> String?) -> String? {
    let (prop, ownAttr, cands) = item
    if let won = cssPickDeclared(prop, cands, maxLayerRank, parentGeom, lookup: lookup) { return won.1 }
    cssClearPropAttr(node, prop)
    guard let ownAttr else { return nil }
    let raw = cssCloseOpenEof(stripCssComments(ownAttr))
    guard cssHasVar(raw), cssValidateVarSyntax(raw) else {
        node.say(prop, ownAttr)
        return nil
    }
    var budget = cssVarMaxBytes
    let sub = cssSubstituteVars(raw, lookup: lookup, depth: 0, budget: &budget)
    return cssStdValue(prop, sub, parentGeom)
}

/// The custom properties of an element of which a declaration may roll back.
private func cssEvalRolling(
    _ cands: [CssWord: [CssCand]],
    _ maxLayerRank: Int,
    _ parentCustom: CssCustomEnv?,
    _ propDefs: [CssWord: CssPropertyDef],
    _ propInitials: [CssWord: String],
    _ nonInheriting: Set<CssWord>
) -> [CssWord: CssCustomVal] {
    let names = Array(cands.keys)
    var declared = names.map { CssDeclared(cands[$0] ?? [], maxLayerRank) }
    let rawVals = declared.indices.map { declared[$0].standing()?.1 ?? "" }
    return cssEvalCustomProps(names, rawVals, parentCustom, propDefs, propInitials, nonInheriting, declared)
}

/// An element's own custom properties, each asked after those it names (Tarjan's walk).
/// With `declared` (one for each name), a property that comes out as `revert-layer` takes
/// its next declaration down the cascade and is asked again, before any other that names it.
private func cssEvalCustomProps(
    _ names: [CssWord],
    _ rawVals: [String],
    _ parentCustom: CssCustomEnv?,
    _ propDefs: [CssWord: CssPropertyDef],
    _ propInitials: [CssWord: String],
    _ nonInheriting: Set<CssWord>,
    _ declared: [CssDeclared] = []
) -> [CssWord: CssCustomVal] {
    let vCount = names.count
    var idxOf: [CssWord: Int] = Dictionary(minimumCapacity: vCount)
    for i in 0..<vCount { idxOf[names[i]] = i }
    var declared = declared
    var rawVals = rawVals
    var rawScalars: [[Unicode.Scalar]] = rawVals.map { Array($0.unicodeScalars) }
    func substitutes(_ u: Int) -> Bool {
        cssWideKeyword(rawVals[u]) == nil && cssFindSubstOpen(rawScalars[u], 0, rawScalars[u].count) != nil
    }
    var hasSubst: [Bool] = (0..<vCount).map(substitutes)

    var resolved: [CssWord: CssCustomVal] = Dictionary(minimumCapacity: vCount)

    /// Settles one property; `false` when it rolled back and has another declaration to ask.
    func evalAcyclic(_ u: Int) -> Bool {
        let cname = names[u]
        let pdef = propDefs[cname]
        var value: String? = rawVals[u]
        if hasSubst[u] {
            var budget = cssVarMaxBytes
            value = cssSubstituteVars(rawVals[u], lookup: { dep in
                if let v = resolved[dep] { return v.stringValue }
                return cssEnvInheritedOrInitial(parentCustom, dep, nonInheriting, propInitials)
            }, depth: 0, budget: &budget)
        }
        let wide = value.flatMap(cssWideKeyword)
        if wide == "revert-layer", !declared.isEmpty {
            declared[u].rollBack()
            if let below = declared[u].standing() {
                rawVals[u] = below.1
                rawScalars[u] = Array(below.1.unicodeScalars)
                hasSubst[u] = substitutes(u)
                return false
            }
        }
        let outV: String?
        switch (wide, value) {
        case ("initial"?, _): outV = pdef?.initialValue
        case ("inherit"?, _): outV = cssEnvGetComputed(parentCustom, cname, nonInheriting, propInitials)
        case (nil, nil) where pdef.map({ cssSame($0.syntax, "*") }) ?? true: outV = nil
        case (nil, let v?) where pdef.map({ cssPropertyValueMatchesSyntax(v, $0.syntax) }) ?? true: outV = v
        default: outV = cssEnvInheritedOrInitial(parentCustom, cname, nonInheriting, propInitials)
        }
        resolved[cname] = CssCustomVal.from(outV)
        return true
    }

    struct TarjanFrame {
        let u: Int
        var spans: [(Int, Int, Int)]
        var waiting: (Int, (Int, Int)?, Int)?
    }
    func ask(_ u: Int) -> TarjanFrame {
        TarjanFrame(u: u, spans: hasSubst[u] ? [(0, rawScalars[u].count, 0)] : [], waiting: nil)
    }

    var indexArr = Array(repeating: -1, count: vCount)
    var lowlink = Array(repeating: 0, count: vCount)
    var onStack = Array(repeating: false, count: vCount)
    var selfLoop = Array(repeating: false, count: vCount)
    var tStack: [Int] = []
    var nextIndex = 0

    for startU in 0..<vCount {
        if indexArr[startU] != -1 { continue }
        indexArr[startU] = nextIndex
        lowlink[startU] = nextIndex
        nextIndex += 1
        tStack.append(startU)
        onStack[startU] = true
        var callSt: [TarjanFrame] = [ask(startU)]
        while !callSt.isEmpty {
            let fIdx = callSt.count - 1
            let u = callSt[fIdx].u
            if let (w, fb, fbDepth) = callSt[fIdx].waiting {
                callSt[fIdx].waiting = nil
                if lowlink[w] < lowlink[u] { lowlink[u] = lowlink[w] }
                if let (fl, fh) = fb, fbDepth <= 64, !onStack[w], resolved[names[w]]?.stringValue == nil {
                    callSt[fIdx].spans.append((fl, fh, fbDepth))
                }
            }
            var childToPush: Int? = nil
            let rvSc = rawScalars[u]
            // One name at a time: the rest of the value waits until this one is settled.
            names: while let (lo, hi, curDepth) = callSt[fIdx].spans.popLast() {
                guard let (_, lparen, kind) = cssFindSubstOpen(rvSc, lo, hi) else { continue }
                guard let closeP = findCssMatchingParen(rvSc, lparen), closeP < hi else { continue }
                if closeP + 1 < hi {
                    callSt[fIdx].spans.append((closeP + 1, hi, curDepth))
                }
                let innerLo = lparen + 1
                switch kind {
                case .var:
                    let comma = cssFindTopLevelComma(rvSc, innerLo, closeP)
                    let nameEnd = comma ?? closeP
                    let rawName = String(String.UnicodeScalarView(rvSc[innerLo..<nameEnd]))
                    let fb: (Int, Int)? = comma.map { ($0 + 1, closeP) }
                    guard let depStr = cssIsValidCustomPropName(rawName) else { continue }
                    let dep = CssWord(text: depStr)
                    if let w = idxOf[dep] {
                        if w == u {
                            selfLoop[u] = true
                        } else if indexArr[w] == -1 {
                            indexArr[w] = nextIndex
                            lowlink[w] = nextIndex
                            nextIndex += 1
                            tStack.append(w)
                            onStack[w] = true
                            callSt[fIdx].waiting = (w, fb, curDepth + 1)
                            childToPush = w
                            break names
                        } else if onStack[w] {
                            if indexArr[w] < lowlink[u] { lowlink[u] = indexArr[w] }
                        } else if let (fl, fh) = fb, curDepth < 64, resolved[names[w]]?.stringValue == nil {
                            callSt[fIdx].spans.append((fl, fh, curDepth + 1))
                        }
                    } else if let (fl, fh) = fb, curDepth < 64,
                              cssEnvInheritedOrInitial(parentCustom, dep, nonInheriting, propInitials) == nil {
                        callSt[fIdx].spans.append((fl, fh, curDepth + 1))
                    }
                case .env:
                    if let c = cssFindTopLevelComma(rvSc, innerLo, closeP), curDepth < 64 {
                        callSt[fIdx].spans.append((c + 1, closeP, curDepth + 1))
                    }
                case .attr:
                    break
                }
            }
            if let w = childToPush {
                callSt.append(ask(w))
            } else {
                _ = callSt.popLast()
                if lowlink[u] == indexArr[u] {
                    var comp: [Int] = []
                    while true {
                        let w = tStack.removeLast()
                        onStack[w] = false
                        comp.append(w)
                        if w == u { break }
                    }
                    if comp.count > 1 || selfLoop[u] {
                        for cu in comp {
                            let cname = names[cu]
                            if let d = propDefs[cname], !cssSame(d.syntax, "*") {
                                resolved[cname] = CssCustomVal.from(cssEnvInheritedOrInitial(parentCustom, cname, nonInheriting, propInitials))
                            } else {
                                resolved[cname] = .invalid
                            }
                        }
                    } else if !evalAcyclic(u) {
                        lowlink[u] = indexArr[u]
                        tStack.append(u)
                        onStack[u] = true
                        callSt.append(ask(u))
                    }
                }
            }
        }
    }
    return resolved
}

private func cssClearPropAttr(_ node: XMLElement, _ prop: String) {
    let dest: String
    switch prop {
    case "transform": dest = cssTransformAttr
    case "transform-origin": dest = cssTransformOriginAttr
    case "transform-box": dest = cssTransformBoxAttr
    case "translate": dest = cssTranslateAttr
    case "rotate": dest = cssRotateAttr
    case "scale": dest = cssScaleAttr
    default: dest = prop
    }
    node.removeAttribute(forName: dest)
}

private func cssWritePropAttr(_ node: XMLElement, _ tag: String, outermost: Bool, _ prop: String, _ value: String) {
    if geometryProperties.contains(prop) {
        if cssGeometryApplies(tag, prop, outermost: outermost) {
            node.removeAttribute(forName: prop)
            if !((prop == "rx" || prop == "ry") && cssAsciiLower(trimSvgWs(value)) == "auto") {
                node.addAttribute(XMLNode.attribute(withName: prop, stringValue: value) as! XMLNode)
            }
        }
    } else {
        let dest: String
        switch prop {
        case "transform": dest = cssTransformAttr
        case "transform-origin": dest = cssTransformOriginAttr
        case "transform-box": dest = cssTransformBoxAttr
        case "translate": dest = cssTranslateAttr
        case "rotate": dest = cssRotateAttr
        case "scale": dest = cssScaleAttr
        default: dest = prop
        }
        node.removeAttribute(forName: dest)
        node.addAttribute(XMLNode.attribute(withName: dest, stringValue: value) as! XMLNode)
    }
}

private struct PreCssDecl {
    let prop: String
    let norm: String
    let tier: Int
    let lKey: Int
    let idx: Int
    let needsParentGeom: Bool
    let isCustom: Bool
    let isVar: Bool
}

private struct PreCssRule {
    let steps: [CssStep]
    let weight: Int
    let decls: [PreCssDecl]
    let order: Int
    let scopeChain: CssScopeChainBox
    let isCtx: Bool
}

private func prenormalizeRuleDecls(_ prop: String, _ value: String, includeUnreadCss: Bool = false) -> [(String, String, Bool, Bool, Bool)] {
    if cssSame(prop, "font") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            let tagged = cssFontVarPrefix + value
            var out = cssFontLonghands.map { ($0, tagged, false, false, true) }
            if includeUnreadCss {
                for lp in unreadFvLonghandAttrs {
                    out.append((lp, tagged, false, false, true))
                }
                for lp in unreadFontExtraAttrs {
                    out.append((lp, tagged, false, false, true))
                }
            }
            return out
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            var out = cssFontLonghands.map { ($0, "revert-layer", false, false, false) }
            if includeUnreadCss {
                for lp in unreadFvLonghandAttrs {
                    out.append((lp, "revert-layer", false, false, false))
                }
                for lp in unreadFontExtraAttrs {
                    out.append((lp, "revert-layer", false, false, false))
                }
            }
            return out
        }
        guard let expanded = expandCssFontShorthand(value) else { return [] }
        var out = expanded.map { ($0.0, $0.1, false, false, false) }
        if includeUnreadCss {
            let vlow = cssAsciiLower(trimmed)
            if cssWideKeyword(vlow) != nil {
                for lp in unreadFvLonghandAttrs {
                    out.append((lp, vlow, false, false, false))
                }
                for lp in unreadFontExtraAttrs {
                    out.append((lp, vlow, false, false, false))
                }
            } else {
                let fvVal = expanded.first(where: { $0.0 == "font-variant" })?.1 ?? "normal"
                out.append(("_u_font-variant-caps", fvVal, false, false, false))
                for lp in unreadFvLonghandAttrs.dropFirst() {
                    out.append((lp, "normal", false, false, false))
                }
                out.append(("font-size-adjust", "none", false, false, false))
                out.append(("font-stretch", cssFontShorthandStretch(value), false, false, false))
                out.append(("_u_font-kerning", "auto", false, false, false))
                out.append(("_u_font-feature-settings", "normal", false, false, false))
                out.append(("_u_font-variation-settings", "normal", false, false, false))
            }
        }
        return out
    }
    if cssSame(prop, "mask") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            var out: [(String, String, Bool, Bool, Bool)] = [
                ("mask", value, false, false, true),
                ("mask-mode", cssMaskVarPrefix + value, false, false, true),
            ]
            if includeUnreadCss {
                let ur = cssUnreadResetVarPrefix + value
                out.append(("_u_-webkit-mask", ur, false, false, true))
                out.append(("mask-image", ur, false, false, true))
            }
            return out
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            var out: [(String, String, Bool, Bool, Bool)] = [
                ("mask", "revert-layer", false, false, false),
                ("mask-mode", "revert-layer", false, false, false),
            ]
            if includeUnreadCss {
                out.append(("_u_-webkit-mask", "revert-layer", false, false, false))
                out.append(("mask-image", "revert-layer", false, false, false))
            }
            return out
        }
        guard let n = normalizeCssPresentationValue(prop, value, allowCssWide: true, isCss: true) else { return [] }
        let mm = cssWideKeyword(n) ?? (maskShorthandMode(n) ?? "match-source")
        var out: [(String, String, Bool, Bool, Bool)] = [("mask", n, false, false, false), ("mask-mode", mm, false, false, false)]
        if includeUnreadCss {
            out.append(("_u_-webkit-mask", "", false, false, false))
            out.append(("mask-image", "", false, false, false))
        }
        return out
    }
    if cssSame(prop, "text-decoration") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            return [
                ("text-decoration", value, false, false, true),
                ("text-decoration-style", cssTdStyleVarPrefix + value, false, false, true),
                ("text-decoration-thickness", cssTdThickVarPrefix + value, false, false, true),
            ]
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            return [
                ("text-decoration", "revert-layer", false, false, false),
                ("text-decoration-style", "revert-layer", false, false, false),
                ("text-decoration-thickness", "revert-layer", false, false, false),
            ]
        }
        if let wk = cssWideKeyword(trimmed) {
            return [
                ("text-decoration", wk, false, false, false),
                ("text-decoration-style", wk, false, false, false),
                ("text-decoration-thickness", wk, false, false, false),
            ]
        }
        guard let parts = parseCssTextDecorationParts(value, isCss: true) else { return [] }
        return [
            ("text-decoration", parts.0, false, false, false),
            ("text-decoration-style", parts.1 ?? "solid", false, false, false),
            ("text-decoration-thickness", parts.2 ?? "auto", false, false, false),
        ]
    }
    if prop.utf8.starts(with: "--".utf8) {
        return [(prop, value, false, true, false)]
    }
    if cssSame(prop, "overflow-x") || cssSame(prop, "overflow-inline") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            return [("overflow", cssOvxVarPrefix + value, false, false, true)]
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            return [("overflow", "revert-layer", false, false, false)]
        }
        guard let n = normalizeCssPresentationValue(prop, value, allowCssWide: true, isCss: true) else { return [] }
        return [("overflow", n, false, false, false)]
    }
    if cssSame(prop, "white-space-collapse") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            return [("white-space", cssWscVarPrefix + value, false, false, true)]
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            return [("white-space", "revert-layer", false, false, false)]
        }
        guard let n = normalizeCssPresentationValue(prop, value, allowCssWide: true, isCss: true) else { return [] }
        return [("white-space", n, false, false, false)]
    }
    if cssSame(prop, "font-variant-caps") {
        var out: [(String, String, Bool, Bool, Bool)] = []
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            out.append(("font-variant", cssFvcVarPrefix + value, false, false, true))
            if includeUnreadCss {
                out.append(("_u_font-variant-caps", value, false, false, true))
            }
            return out
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            out.append(("font-variant", "revert-layer", false, false, false))
            if includeUnreadCss {
                out.append(("_u_font-variant-caps", "revert-layer", false, false, false))
            }
            return out
        }
        if let n = normalizeCssPresentationValue(prop, value, allowCssWide: true, isCss: true) {
            out.append(("font-variant", n, false, false, false))
            if includeUnreadCss {
                out.append(("_u_font-variant-caps", cssAsciiLower(trimmed), false, false, false))
            }
        }
        return out
    }
    if includeUnreadCss && cssSame(prop, "-webkit-writing-mode") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            return [("writing-mode", value, false, false, true)]
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            return [("writing-mode", "revert-layer", false, false, false)]
        }
        guard let n = normalizeCssPresentationValue("writing-mode", value, allowCssWide: true, isCss: true) else { return [] }
        return [("writing-mode", n, false, false, false)]
    }
    if includeUnreadCss && cssSame(prop, "font-width") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            return [("font-stretch", value, false, false, true)]
        }
        let trimmed = trimSvgWs(value)
        if cssSame(cssAsciiLower(trimmed), "revert-layer") {
            return [("font-stretch", "revert-layer", false, false, false)]
        }
        guard let n = normalizeCssPresentationValue("font-stretch", value, allowCssWide: true, isCss: true) else { return [] }
        return [("font-stretch", n, false, false, false)]
    }
    if includeUnreadCss && cssSame(prop, "font-synthesis") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            let tagged = cssFsVarPrefix + value
            var out: [(String, String, Bool, Bool, Bool)] = [("_u_font-synthesis", cssUnreadResetVarPrefix + value, false, false, true)]
            for lp in unreadFsLonghandAttrs {
                out.append((lp, tagged, false, false, true))
            }
            return out
        }
        let vlow = cssAsciiLower(trimSvgWs(value))
        if vlow == "revert-layer" || cssWideKeyword(vlow) != nil {
            var out: [(String, String, Bool, Bool, Bool)] = [("_u_font-synthesis", vlow, false, false, false)]
            for lp in unreadFsLonghandAttrs {
                out.append((lp, vlow, false, false, false))
            }
            return out
        }
        guard let fsParts = unreadParseFontSynthesis(value) else { return [] }
        var out: [(String, String, Bool, Bool, Bool)] = [("_u_font-synthesis", "", false, false, false)]
        for (lp, part) in zip(unreadFsLonghandAttrs, fsParts) {
            out.append((lp, part, false, false, false))
        }
        return out
    }
    if includeUnreadCss && cssSame(prop, "font-variant") {
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            let tagged = cssFvVarPrefix + value
            var out: [(String, String, Bool, Bool, Bool)] = [("font-variant", value, false, false, true)]
            for lp in unreadFvLonghandAttrs {
                out.append((lp, tagged, false, false, true))
            }
            return out
        }
        let vlow = cssAsciiLower(trimSvgWs(value))
        if vlow == "revert-layer" || cssWideKeyword(vlow) != nil {
            var out: [(String, String, Bool, Bool, Bool)] = [("font-variant", vlow, false, false, false)]
            for lp in unreadFvLonghandAttrs {
                out.append((lp, vlow, false, false, false))
            }
            return out
        }
        guard let fvParts = unreadParseFvShorthand(value) else { return [] }
        var out: [(String, String, Bool, Bool, Bool)] = []
        if let n = normalizeCssPresentationValue("font-variant", value, allowCssWide: true, isCss: true) {
            out.append(("font-variant", n, false, false, false))
        }
        for (lp, part) in zip(unreadFvLonghandAttrs, fvParts) {
            out.append((lp, part, false, false, false))
        }
        return out
    }
    if includeUnreadCss, let lhIdx = unreadFvLonghandIndex(prop) {
        let destU = "_u_" + prop
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            return [(destU, value, false, false, true)]
        }
        let vlow = cssAsciiLower(trimSvgWs(value))
        if vlow.isEmpty { return [] }
        if vlow == "revert-layer" || cssWideKeyword(vlow) != nil {
            return [(destU, vlow, false, false, false)]
        }
        guard unreadEvalFvLonghand(lhIdx, vlow) != nil else { return [] }
        return [(destU, vlow, false, false, false)]
    }
    if includeUnreadCss && unreadBrowserCssOnlyProps.contains(prop) {
        let isWkMask = cssSame(prop, "-webkit-mask") || cssSame(prop, "-webkit-mask-image")
        let destU = isWkMask ? "_u_-webkit-mask" : ("_u_" + prop)
        let covered = unreadShorthandCovered(prop)
        if cssHasVar(value) {
            guard cssValidateVarSyntax(value) else { return [] }
            let ur = cssUnreadResetVarPrefix + value
            if unreadIsExpandedShorthand(prop) {
                let shVal = cssUnreadShVarPrefix + prop + ":" + value
                var out: [(String, String, Bool, Bool, Bool)] = [(destU, ur, false, false, true)]
                for lp in covered {
                    out.append((lp, unreadIsIntermediateShorthandAttr(lp) ? ur : shVal, false, false, true))
                }
                return out
            }
            var out: [(String, String, Bool, Bool, Bool)] = [(destU, value, false, false, true)]
            if isWkMask {
                out.append(("mask-image", ur, false, false, true))
            }
            for lp in covered {
                out.append((lp, ur, false, false, true))
            }
            return out
        }
        let trimmed = trimSvgWs(value)
        if trimmed.isEmpty { return [] }
        let vlow = cssAsciiLower(trimmed)
        if vlow == "revert-layer" {
            var out: [(String, String, Bool, Bool, Bool)] = [(destU, "revert-layer", false, false, false)]
            if isWkMask {
                out.append(("mask-image", "revert-layer", false, false, false))
            }
            for lp in covered {
                out.append((lp, "revert-layer", false, false, false))
            }
            return out
        }
        if !unreadIsValidCssBoxProp(prop, trimmed) {
            return []
        }
        if cssWideKeyword(vlow) != nil {
            var out: [(String, String, Bool, Bool, Bool)] = [(destU, vlow, false, false, false)]
            if isWkMask {
                out.append(("mask-image", "", false, false, false))
            }
            for lp in covered {
                out.append((lp, vlow, false, false, false))
            }
            return out
        }
        if prop == "outline" {
            guard let (st, w, c) = unreadParseLineShorthand(trimmed, isOutline: true) else { return [] }
            return [
                ("_u_outline", "", false, false, false),
                ("_u_outline-style", st, false, false, false),
                ("_u_outline-width", w, false, false, false),
                ("_u_outline-color", c, false, false, false),
            ]
        }
        if prop == "padding" {
            let sides = unreadBox4Sides(splitCssTopLevelWs(trimmed))
            return [
                ("_u_padding", "", false, false, false),
                ("_u_padding-top", sides[0], false, false, false),
                ("_u_padding-right", sides[1], false, false, false),
                ("_u_padding-bottom", sides[2], false, false, false),
                ("_u_padding-left", sides[3], false, false, false),
            ]
        }
        if prop == "border" {
            guard let (st, w, _) = unreadParseLineShorthand(trimmed, isOutline: false) else { return [] }
            var out: [(String, String, Bool, Bool, Bool)] = [
                "_u_border", "_u_border-top", "_u_border-right", "_u_border-bottom", "_u_border-left",
                "_u_border-style", "_u_border-width",
            ].map { ($0, "", false, false, false) }
            for s in ["top", "right", "bottom", "left"] {
                out.append(("_u_border-\(s)-style", st, false, false, false))
                out.append(("_u_border-\(s)-width", w, false, false, false))
            }
            return out
        }
        if prop == "border-top" || prop == "border-right" || prop == "border-bottom" || prop == "border-left" {
            guard let (st, w, _) = unreadParseLineShorthand(trimmed, isOutline: false) else { return [] }
            return [
                (destU, "", false, false, false),
                (destU + "-style", st, false, false, false),
                (destU + "-width", w, false, false, false),
            ]
        }
        if prop == "border-style" {
            let sides = unreadBox4Sides(splitCssTopLevelWs(vlow))
            return [
                ("_u_border-style", "", false, false, false),
                ("_u_border-top-style", sides[0], false, false, false),
                ("_u_border-right-style", sides[1], false, false, false),
                ("_u_border-bottom-style", sides[2], false, false, false),
                ("_u_border-left-style", sides[3], false, false, false),
            ]
        }
        if prop == "border-width" {
            let sides = unreadBox4Sides(splitCssTopLevelWs(trimmed))
            return [
                ("_u_border-width", "", false, false, false),
                ("_u_border-top-width", sides[0], false, false, false),
                ("_u_border-right-width", sides[1], false, false, false),
                ("_u_border-bottom-width", sides[2], false, false, false),
                ("_u_border-left-width", sides[3], false, false, false),
            ]
        }
        if prop == "background" {
            guard let (bgCol, bgImg) = unreadParseBackgroundShorthand(trimmed) else { return [] }
            return [
                ("_u_background", "", false, false, false),
                ("_u_background-color", bgCol, false, false, false),
                ("_u_background-image", bgImg, false, false, false),
            ]
        }
        if prop == "offset" {
            guard let op = unreadParseOffsetShorthand(trimmed) else { return [] }
            return [
                ("_u_offset", "", false, false, false),
                ("_u_offset-path", op, false, false, false),
            ]
        }
        var out: [(String, String, Bool, Bool, Bool)] = [(destU, trimmed, false, false, false)]
        if isWkMask {
            out.append(("mask-image", "", false, false, false))
        }
        for lp in covered {
            out.append((lp, "", false, false, false))
        }
        return out
    }
    let dest = cssSame(prop, "text-decoration-line") ? "text-decoration" : prop
    if cssHasVar(value) {
        guard cssValidateVarSyntax(value) else { return [] }
        if includeUnreadCss && cssSame(prop, "mask-image") {
            return [(dest, value, false, false, true), ("_u_-webkit-mask", cssUnreadResetVarPrefix + value, false, false, true)]
        }
        return [(dest, value, false, false, true)]
    }
    let trimmed = trimSvgWs(value)
    if cssAsciiLower(trimmed) == "revert-layer" {
        if includeUnreadCss && cssSame(prop, "mask-image") {
            return [(dest, "revert-layer", false, false, false), ("_u_-webkit-mask", "revert-layer", false, false, false)]
        }
        return [(dest, "revert-layer", false, false, false)]
    }
    if geometryProperties.contains(prop) {
        if cssAsciiLower(trimmed) == "inherit" {
            return [(prop, value, true, false, false)]
        }
        guard let norm = resolveCssGeometryValue(prop, value, [:]) else { return [] }
        return [(prop, norm, false, false, false)]
    }
    guard let n = normalizeCssPresentationValue(prop, value, allowCssWide: true, isCss: true) else { return [] }
    if includeUnreadCss && cssSame(prop, "mask-image") {
        return [(dest, n, false, false, false), ("_u_-webkit-mask", "", false, false, false)]
    }
    return [(dest, n, false, false, false)]
}

private struct PreRulesBundle {
    let rulesByTag: [CssWord: [PreCssRule]]
    let universalRules: [PreCssRule]
    let hasActiveRules: Bool
    let anyDocRevertLayer: Bool
    let hasCtxAny: Bool
    let ctxDispOrders: Set<Int>
    let hasLangCtx: Bool
}

private func buildPreRules(
    _ rules: [CssRule],
    _ layerRanks: [Int],
    _ maxLayerRank: Int,
    includeUnreadCss: Bool = false
) -> PreRulesBundle {
    var anyDocRevertLayer = false
    var rulesByTag: [CssWord: [PreCssRule]] = [:]
    var universalRules: [PreCssRule] = []
    var hasCtxAny = false
    var ctxDispOrders: Set<Int> = []
    var hasLangCtx = false
    var hasActiveRules = false
    for rule in rules {
        let lRank = layerRanks[rule.layerId]
        var preDecls: [PreCssDecl] = []
        for (idx, d) in rule.decls.enumerated() {
            for (dest, norm, needsPg, isCustom, isVar) in prenormalizeRuleDecls(d.prop, d.value, includeUnreadCss: includeUnreadCss) {
                if (!isCustom && !isVar && cssSame(norm, "revert-layer"))
                    || (isCustom && (cssAsciiLower(norm).contains("revert-layer") || norm.utf8.contains(UInt8(ascii: "\\"))))
                    || (isVar && (cssAsciiLower(norm).contains("revert-layer") || norm.utf8.contains(UInt8(ascii: "\\")))) {
                    anyDocRevertLayer = true
                }
                let tier = d.important ? 3 : 1
                let lKey = d.important ? (maxLayerRank - lRank) : lRank
                preDecls.append(PreCssDecl(
                    prop: dest, norm: norm, tier: tier, lKey: lKey, idx: idx,
                    needsParentGeom: needsPg, isCustom: isCustom, isVar: isVar
                ))
            }
        }
        if preDecls.isEmpty { continue }
        hasActiveRules = true
        let isCtx = cssRuleIsContextDependent(rule)
        if isCtx {
            hasCtxAny = true
            if preDecls.contains(where: { cssSame($0.prop, "display") }) {
                ctxDispOrders.insert(rule.order)
            }
            if !hasLangCtx && cssRuleHasLang(rule) {
                hasLangCtx = true
            }
        }
        let entry = PreCssRule(steps: rule.steps, weight: rule.weight, decls: preDecls, order: rule.order, scopeChain: rule.scopeChain, isCtx: isCtx)
        if let lastTag = rule.steps.last?.tag {
            let cw = CssWord(text: lastTag)
            rulesByTag[cw, default: []].append(entry)
        } else {
            universalRules.append(entry)
        }
    }
    return PreRulesBundle(
        rulesByTag: rulesByTag,
        universalRules: universalRules,
        hasActiveRules: hasActiveRules,
        anyDocRevertLayer: anyDocRevertLayer,
        hasCtxAny: hasCtxAny,
        ctxDispOrders: ctxDispOrders,
        hasLangCtx: hasLangCtx
    )
}

private func applyCssNode(
    _ node: XMLElement,
    rulesByTag: [CssWord: [PreCssRule]],
    universalRules: [PreCssRule],
    hasActiveRules: Bool,
    maxLayerRank: Int,
    anyDocRevertLayer: Bool,
    propDefs: [CssWord: CssPropertyDef],
    propInitials: [CssWord: String],
    nonInheriting: Set<CssWord>,
    dom: [CssNode],
    nid: Int,
    cssCache: CssMatchCache,
    outermost: Bool,
    parentGeom: [String: String],
    parentFont: Double,
    parentCustom: CssCustomEnv?,
    rootFont: inout Double,
    rootVw: inout Double,
    rootVh: inout Double,
    hasUse: Bool,
    useRecords: inout [CssUseNodeData],
    useEnvs: inout [CssUseEnv],
    useEnvNodes: inout [XMLElement],
    matchTagOverride: String? = nil,
    geomTagOverride: String? = nil,
    ctxMatchesOut: UnsafeMutablePointer<[(Int, Int)]>? = nil,
    includeUnreadCss: Bool = false
) -> ([String: String], Double, CssCustomEnv?) {
    node.removeAttribute(forName: cssUseDataAttr)
    node.removeAttribute(forName: cssUseEnvAttr)
    node.removeAttribute(forName: cssUseVarsAttr)
    if node.said("mask-mode") == nil,
       let rawAttrMask = node.said("mask"),
       let attrMm = maskShorthandMode(rawAttrMask)
    {
        node.say("mask-mode", attrMm)
    }
    if let rawAttrTd = node.said("text-decoration"),
       let tdParts = parseCssTextDecorationParts(rawAttrTd, isCss: false)
    {
        if let st = tdParts.1, node.said("text-decoration-style") == nil {
            node.say("text-decoration-style", st)
        }
        if let th = tdParts.2, node.said("text-decoration-thickness") == nil {
            node.say("text-decoration-thickness", th)
        }
    }
    let tag = matchTagOverride ?? (node.localName ?? node.name ?? "")
    let geomTag = geomTagOverride ?? (node.localName ?? node.name ?? "")
    let rawStyle = node.said("style")
    let elemRl = anyDocRevertLayer || (rawStyle.map { cssAsciiLower($0).contains("revert-layer") || $0.utf8.contains(UInt8(ascii: "\\")) } ?? false)
    var winners: [String: (CssKey, String)] = [:]
    var customRaw: [CssWord: (CssKey, String)] = [:]
    var pendingVars: [String: (CssKey, String)] = [:]
    var candidates: [String: [CssCand]] = [:]
    var customCands: [CssWord: [CssCand]] = [:]

    func bestKey(_ dest: String) -> CssKey? {
        switch (winners[dest]?.0, pendingVars[dest]?.0) {
        case (let a?, let b?): return cssKeyGreater(a, b) ? a : b
        case (let a?, nil): return a
        case (nil, let b?): return b
        case (nil, nil): return nil
        }
    }

    func recordStd(_ dest: String, _ key: CssKey, _ val: String, _ isVar: Bool) {
        if elemRl {
            candidates[dest, default: []].append((key, val, isVar))
            return
        }
        if let best = bestKey(dest), !cssKeyGreater(key, best) { return }
        if isVar {
            winners.removeValue(forKey: dest)
            pendingVars[dest] = (key, val)
        } else {
            pendingVars.removeValue(forKey: dest)
            winners[dest] = (key, val)
        }
    }

    func recordCustom(_ prop: String, _ key: CssKey, _ val: String) {
        let cw = CssWord(text: prop)
        if elemRl {
            customCands[cw, default: []].append((key, val, cssHasVar(val)))
            return
        }
        if let (k, _) = customRaw[cw], !cssKeyGreater(key, k) { return }
        customRaw[cw] = (key, val)
    }

    func offer(_ prop: String, _ key: CssKey, _ value: String) {
        for (dest, norm, needsPg, isCustom, isVar) in prenormalizeRuleDecls(prop, value, includeUnreadCss: includeUnreadCss) {
            if isCustom {
                recordCustom(dest, key, norm)
                continue
            }
            let normUse: String
            if needsPg {
                guard let resolved = resolveCssGeometryValue(dest, norm, parentGeom) else { continue }
                normUse = resolved
            } else {
                normUse = norm
            }
            recordStd(dest, key, normUse, isVar)
        }
    }

    if hasActiveRules {
        let tagBucket = rulesByTag[CssWord(text: tag)] ?? []
        for bucket in [tagBucket, universalRules] {
            for rule in bucket {
                let negProx: Int
                if !rule.scopeChain.scopes.isEmpty {
                    guard let prox = cssMatchScopedRule(rule.steps, rule.scopeChain, dom, nid, cssCache) else { continue }
                    negProx = max(0, 1_000_000_000 - prox)
                } else {
                    if !cssSelectsDom(rule.steps, dom, nid, nil, cssCache, nil) { continue }
                    negProx = 0
                }
                if rule.isCtx, let out = ctxMatchesOut {
                    out.pointee.append((rule.order, negProx))
                }
                for d in rule.decls {
                    let key: CssKey = (d.tier, d.lKey, rule.weight, negProx, rule.order, d.idx)
                    if d.isCustom {
                        recordCustom(d.prop, key, d.norm)
                    } else {
                        let valUse: String
                        if d.needsParentGeom {
                            guard let r = resolveCssGeometryValue(d.prop, d.norm, parentGeom) else { continue }
                            valUse = r
                        } else {
                            valUse = d.norm
                        }
                        recordStd(d.prop, key, valUse, d.isVar)
                    }
                }
            }
        }
    }
    if let style = rawStyle {
        let closedStyle = cssCloseOpenEof(stripCssComments(style))
        for (i, d) in parseCssDeclarations(closedStyle, includeUnreadCss: includeUnreadCss).enumerated() {
            offer(d.prop, (d.important ? 4 : 2, 0, 0, 0, 0, i), d.value)
        }
        if !cssSame(closedStyle, style) {
            node.say("style", closedStyle)
        }
    }

    var savedRlCustom: [CssWord: [CssCand]] = [:]
    var savedRlStd: [(String, String?, [CssCand])] = []
    var savedPending: [(String, String)] = hasUse && !pendingVars.isEmpty
        ? pendingVars.map { ($0.key, $0.value.1) } : []

    var customNames: [CssWord] = []
    var customVals: [String] = []
    var ownResolved: [CssWord: CssCustomVal]? = nil
    if elemRl && !customCands.isEmpty {
        ownResolved = cssEvalRolling(customCands, maxLayerRank, parentCustom, propDefs, propInitials, nonInheriting)
        if hasUse { savedRlCustom = customCands }
    } else if !customRaw.isEmpty {
        customNames.reserveCapacity(customRaw.count)
        customVals.reserveCapacity(customRaw.count)
        for (k, (_, v)) in customRaw {
            customNames.append(k)
            customVals.append(v)
        }
        ownResolved = cssEvalCustomProps(customNames, customVals, parentCustom, propDefs, propInitials, nonInheriting)
    }

    func lookupMyCustom(_ k: CssWord) -> String? {
        if let own = ownResolved, let v = own[k] { return v.stringValue }
        return cssEnvInheritedOrInitial(parentCustom, k, nonInheriting, propInitials)
    }

    func resolveStdCands(_ prop: String, _ cands: [CssCand]) {
        if hasUse && cands.contains(where: { $0.2 }) {
            savedRlStd.append((prop, node.said(prop), cands))
        }
        if let won = cssPickDeclared(prop, cands, maxLayerRank, parentGeom, lookup: lookupMyCustom) {
            winners[prop] = won
        }
    }

    if elemRl, let fsCands = candidates.removeValue(forKey: "font-size") {
        resolveStdCands("font-size", fsCands)
    }
    if let (fsKey, fsRawV) = pendingVars.removeValue(forKey: "font-size") {
        let finalVal = cssResolveVarStd("font-size", fsRawV, parentGeom, lookup: lookupMyCustom)
        winners["font-size"] = (fsKey, finalVal)
    }
    if winners["font-size"] == nil, let rawFs = node.said("font-size") {
        let rawFsClean = stripCssComments(rawFs)
        if cssHasVar(rawFsClean) {
            let attrFs = cssCloseOpenEof(rawFsClean)
            if cssValidateVarSyntax(attrFs) {
                if hasUse { savedPending.append(("font-size", attrFs)) }
                var budget = cssVarMaxBytes
                let sub = cssSubstituteVars(attrFs, lookup: lookupMyCustom, depth: 0, budget: &budget)
                let finalVal = sub.flatMap { cssValidateStdProp("font-size", $0, parentGeom)?.1 } ?? cssIacvtValue("font-size")
                node.say("font-size", finalVal)
            }
        }
    }

    let fsRaw = winners["font-size"]?.1 ?? node.said("font-size")
    let myFont: Double
    if let raw = fsRaw {
        let low = cssAsciiLower(trimSvgWs(raw))
        if low == "inherit" || low == "unset" || low == "revert" {
            myFont = parentFont
        } else {
            myFont = fontSizeVp(raw, parentFont, rootFont, rootVw, rootVh) ?? parentFont
        }
    } else {
        myFont = parentFont
    }
    if outermost {
        rootFont = myFont
    }

    if !propDefs.isEmpty, var own = ownResolved {
        for (cname, cvalOpt) in own {
            if let cval = cvalOpt.stringValue, let pdef = propDefs[cname],
               let abs = cssAbsolutizeRegisteredLength(cval, pdef.syntax, myFont: myFont, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh) {
                own[cname] = .value(abs)
            }
        }
        ownResolved = own
    }

    if elemRl && !candidates.isEmpty {
        for (dest, cands) in candidates {
            resolveStdCands(dest, cands)
        }
    }
    if !pendingVars.isEmpty {
        for (dest, (key, rawV)) in pendingVars {
            let finalVal = cssResolveVarStd(dest, rawV, parentGeom, lookup: lookupMyCustom)
            winners[dest] = (key, finalVal)
        }
    }

    if includeUnreadCss, var rawFvAttr = node.said("font-variant") {
        let cleanFv = stripCssComments(rawFvAttr)
        if cssHasVar(cleanFv) {
            let closedFv = cssCloseOpenEof(cleanFv)
            if cssValidateVarSyntax(closedFv) {
                var budget = cssVarMaxBytes
                rawFvAttr = cssSubstituteVars(closedFv, lookup: lookupMyCustom, depth: 0, budget: &budget) ?? "unset"
            }
        }
        node.say("_u_font-variant-attr", rawFvAttr)
    }

    if let attrs = node.attributes, !attrs.isEmpty {
        var attrUpdates: [(String, String)] = []
        for attr in attrs {
            guard let attrK = attr.name,
                  !cssSame(attrK, "d"),
                  winners[attrK] == nil,
                  (presentationProperties.contains(attrK) || geometryProperties.contains(attrK)),
                  let rawAttrV = attr.stringValue else { continue }
            let rawClean = stripCssComments(rawAttrV)
            guard cssHasVar(rawClean) else { continue }
            let attrV = cssCloseOpenEof(rawClean)
            guard cssValidateVarSyntax(attrV) else { continue }
            if hasUse { savedPending.append((attrK, attrV)) }
            var budget = cssVarMaxBytes
            let sub = cssSubstituteVars(attrV, lookup: lookupMyCustom, depth: 0, budget: &budget)
            let finalVal = sub.flatMap { cssValidateStdProp(attrK, $0, parentGeom)?.1 } ?? cssIacvtValue(attrK)
            attrUpdates.append((attrK, finalVal))
        }
        for (k, v) in attrUpdates {
            node.say(k, v)
        }
    }

    let hasKids = node.children?.contains(where: { $0 is XMLElement }) ?? false
    let isUseNode = hasUse && cssSame(tag, "use")
    let myCustom: CssCustomEnv? = (!hasKids && !isUseNode)
        ? parentCustom
        : cssPushCustomEnv(parentCustom, ownResolved, nonInheriting)

    func handedDown(_ prop: String, _ value: String) -> String {
        let low = cssAsciiLower(value)
        guard !cssSame(prop, "d"), low != "auto", low.contains("em") || low.contains("ex") || low.contains("ch") else { return value }
        let nonNeg = ["width", "height", "r", "rx", "ry"].contains(prop)
        return lengthVp(value, .nan, myFont, rootFont, rootVw, rootVh, clampNonNeg: nonNeg).map(fmtFull) ?? value
    }
    var myGeom: [String: String] = [:]
    let placed = cssSame(geomTag, "svg") || cssSame(geomTag, "symbol")
    for gprop in geometryProperties {
        let applies = cssGeometryApplies(geomTag, gprop, outermost: outermost) || (placed && (gprop == "x" || gprop == "y"))
        if applies, let v = node.said(gprop) {
            myGeom[gprop] = handedDown(gprop, v)
        }
    }
    for (prop, (_, value)) in winners {
        if geometryProperties.contains(prop) {
            myGeom[prop] = handedDown(prop, value)
        }
        cssWritePropAttr(node, geomTag, outermost: outermost, prop, value)
    }
    if outermost {
        (rootVw, rootVh) = rootViewportSize(node, rootFont)
    }
    for p in ["display", "visibility", "mix-blend-mode", "isolation"] {
        if let v = node.said(p), v != cssAsciiLower(v) { node.say(p, cssAsciiLower(v)) }
    }
    if hasUse && (!customNames.isEmpty || !savedPending.isEmpty || !savedRlCustom.isEmpty || !savedRlStd.isEmpty) {
        let rid = useRecords.count
        let hasVars = !savedPending.isEmpty || !savedRlStd.isEmpty
        let hasDisp = savedPending.contains { cssSame($0.0, "display") }
            || savedRlStd.contains { cssSame($0.0, "display") }
        useRecords.append(CssUseNodeData(
            customNames: customNames, customVals: customVals, pendingVars: savedPending,
            rlCustom: savedRlCustom, rlStd: savedRlStd
        ))
        node.say(cssUseDataAttr, String(rid))
        if hasVars {
            node.say(cssUseVarsAttr, hasDisp ? "d" : "1")
        }
    }
    if isUseNode {
        let eid = useEnvs.count
        let lang = (nid < dom.count) ? dom[nid].lang : nil
        useEnvs.append(CssUseEnv(custom: myCustom, font: myFont, geom: myGeom, lang: lang))
        node.say(cssUseEnvAttr, String(eid))
        useEnvNodes.append(node)
    }
    return (myGeom, myFont, myCustom)
}

private func useNodeHrefId(_ node: XMLElement) -> String? {
    guard let raw = node.svgHref() else { return nil }
    return linkFragmentId(raw)
}

private func cssOptSame(_ a: String?, _ b: String?) -> Bool {
    switch (a, b) {
    case (nil, nil): return true
    case (let x?, let y?): return cssSame(x, y)
    default: return false
    }
}

private struct CssOrderProx: Hashable {
    let order: Int
    let negProx: Int
}

private func markDifferingUseTargets(
    dom: [CssNode],
    domXmlNodes: [XMLElement],
    targetNids: [CssWord: Int],
    useTargetLangs: [CssWord: [String?]],
    useNidTarget: [Int: CssWord],
    rulesByTag: [CssWord: [PreCssRule]],
    universalRules: [PreCssRule],
    ctxDispOrders: Set<Int>,
    lightCtxMatches: [[(Int, Int)]],
    hasLangCtx: Bool
) {
    var budget = max(2 * dom.count, 64)
    let ctxHasDisplay = !ctxDispOrders.isEmpty
    let sortedTargets = targetNids.sorted { $0.value < $1.value }

    func markOpen(_ tNode: XMLElement, _ hasDisp: Bool) {
        if hasDisp {
            tNode.say(cssUseVarsAttr, "d")
        } else if tNode.said(cssUseVarsAttr) == nil {
            tNode.say(cssUseVarsAttr, "1")
        }
    }

    var langMarked: Set<Int> = []
    if hasLangCtx {
        let xmlLangKey = CssAttrKey(ns: "http://www.w3.org/XML/1998/namespace", name: "lang")
        let plainLangKey = CssAttrKey(ns: "", name: "lang")
        var langQueue: [Int] = []
        for (tid, tNid) in sortedTargets {
            let parentLang = dom[tNid].parent.flatMap { dom[$0].lang }
            if let langs = useTargetLangs[tid], langs.contains(where: { !cssOptSame($0, parentLang) }) {
                markOpen(domXmlNodes[tNid], ctxHasDisplay)
                langMarked.insert(tNid)
                langQueue.append(tNid)
            }
        }
        var langVisited: Set<Int> = []
        while let rootTNid = langQueue.popLast() {
            var descSt: [Int] = [rootTNid]
            while let curNid = descSt.popLast() {
                if !langVisited.insert(curNid).inserted { continue }
                let curAttrs = dom[curNid].attrs
                if curAttrs[xmlLangKey] != nil || curAttrs[plainLangKey] != nil { continue }
                if let innerTid = useNidTarget[curNid],
                   let innerNid = targetNids[innerTid],
                   langMarked.insert(innerNid).inserted {
                    markOpen(domXmlNodes[innerNid], ctxHasDisplay)
                    langQueue.append(innerNid)
                }
                for chNid in dom[curNid].children.reversed() {
                    descSt.append(chNid)
                }
            }
        }
    }

    for (_, tNid) in sortedTargets {
        if langMarked.contains(tNid) { continue }
        let tNode = domXmlNodes[tNid]
        var subOrig: [Int] = []
        var miniDom: [CssNode] = []
        var st: [(Int, Int?)] = [(tNid, nil)]
        var overBudget = false
        while let (origNid, miniParent) = st.popLast() {
            budget -= 1
            if budget < 0 {
                overBudget = true
                break
            }
            let src = dom[origNid]
            let sNid = miniDom.count
            subOrig.append(origNid)
            if let mp = miniParent {
                miniDom[mp].children.append(sNid)
                let copy = CssNode(
                    tag: src.tag, ns: src.ns, id: src.id, classes: src.classes, attrs: src.attrs,
                    parent: mp, childIndex: src.childIndex, hasNonEmptyText: src.hasNonEmptyText,
                    lang: src.lang, isShadow: true
                )
                copy.typeIndex = src.typeIndex
                copy.typeCount = src.typeCount
                miniDom.append(copy)
            } else {
                miniDom.append(CssNode(
                    tag: src.tag, ns: src.ns, id: src.id, classes: src.classes, attrs: src.attrs,
                    parent: nil, childIndex: 0, hasNonEmptyText: src.hasNonEmptyText,
                    lang: src.lang, isShadow: true
                ))
            }
            for chNid in src.children.reversed() {
                st.append((chNid, sNid))
            }
        }
        if overBudget {
            if ctxHasDisplay {
                tNode.say(cssUseVarsAttr, "d")
            } else if tNode.said(cssUseVarsAttr) == nil {
                tNode.say(cssUseVarsAttr, "1")
            }
            continue
        }
        let miniCache = CssMatchCache()
        for (sNid, origNid) in subOrig.enumerated() {
            let tagBucket = rulesByTag[CssWord(text: miniDom[sNid].tag)] ?? []
            var shadowM: [(Int, Int)] = []
            for bucket in [tagBucket, universalRules] {
                for rule in bucket {
                    if !rule.isCtx { continue }
                    if !rule.scopeChain.scopes.isEmpty {
                        guard let prox = cssMatchScopedRule(rule.steps, rule.scopeChain, miniDom, sNid, miniCache) else { continue }
                        shadowM.append((rule.order, max(0, 1_000_000_000 - prox)))
                    } else if cssSelectsDom(rule.steps, miniDom, sNid, nil, miniCache) {
                        shadowM.append((rule.order, 0))
                    }
                }
            }
            let lightM = lightCtxMatches[origNid]
            let same = shadowM.count == lightM.count
                && zip(shadowM, lightM).allSatisfy { $0.0 == $1.0 && $0.1 == $1.1 }
            if !same {
                if sNid == 0 && !ctxDispOrders.isEmpty {
                    let sSet = Set(shadowM.map { CssOrderProx(order: $0.0, negProx: $0.1) })
                    let lSet = Set(lightM.map { CssOrderProx(order: $0.0, negProx: $0.1) })
                    if sSet.symmetricDifference(lSet).contains(where: { ctxDispOrders.contains($0.order) }) {
                        tNode.say(cssUseVarsAttr, "d")
                        break
                    }
                }
                if tNode.said(cssUseVarsAttr) == nil {
                    tNode.say(cssUseVarsAttr, "1")
                }
                break
            }
        }
    }
}

private func applyCss(_ root: XMLElement, _ rules: [CssRule], _ layerRanks: [Int], _ propDefs: [CssWord: CssPropertyDef],
                      recordUseVars: Bool = false, includeUnreadCss: Bool = false) -> CssUseContext? {
    enum Step {
        case enter(XMLElement)
        case exit
    }
    var propInitials: [CssWord: String] = [:]
    var nonInheriting: Set<CssWord> = []
    for (pk, pd) in propDefs {
        if let iv = pd.initialValue { propInitials[pk] = iv }
        if !pd.inherits { nonInheriting.insert(pk) }
    }

    var hasUse = false
    var usedIds: Set<CssWord> = []
    if recordUseVars {
        var scan: [XMLElement] = [root]
        while let sn = scan.popLast() {
            if cssSame(sn.localName ?? sn.name ?? "", "use") {
                hasUse = true
                if let tid = useNodeHrefId(sn) {
                    usedIds.insert(CssWord(text: tid))
                }
            }
            if let kids = sn.children {
                for c in kids {
                    if let el = c as? XMLElement { scan.append(el) }
                }
            }
        }
    }

    var useRecords: [CssUseNodeData] = []
    var useEnvs: [CssUseEnv] = []
    var useEnvNodes: [XMLElement] = []
    var origSnapshots: [CssOrigSnapshot] = []
    var lightCtxMatches: [[(Int, Int)]] = []
    var domXmlNodes: [XMLElement] = []
    var targetNids: [CssWord: Int] = [:]
    var useTargetLangs: [CssWord: [String?]] = [:]
    var useNidTarget: [Int: CssWord] = [:]

    let maxLayerRank = layerRanks.first ?? 0
    let pre = buildPreRules(rules, layerRanks, maxLayerRank, includeUnreadCss: includeUnreadCss)
    let hasCtxRules = !usedIds.isEmpty && pre.hasCtxAny
    let dom = pre.hasActiveRules ? buildCssDom(root) : []
    let cssCache = CssMatchCache()
    var domCursor = 0
    var (rootVw, rootVh) = rootViewportSize(root, 16.0)
    var rootFont = 16.0
    var geomStack: [[String: String]] = []
    var fontStack: [Double] = []
    var customStack: [CssCustomEnv?] = []
    var work: [Step] = [.enter(root)]
    let xmlLangKey = CssAttrKey(ns: "http://www.w3.org/XML/1998/namespace", name: "lang")
    let plainLangKey = CssAttrKey(ns: "", name: "lang")
    while let step = work.popLast() {
        switch step {
        case .exit:
            _ = geomStack.popLast()
            _ = fontStack.popLast()
            _ = customStack.popLast()
        case .enter(let node):
            node.removeAttribute(forName: cssUseOrigAttr)
            let nid = domCursor
            if !dom.isEmpty { domCursor += 1 }
            let outermost = (node === root)
            let origOid: Int?
            if hasCtxRules {
                domXmlNodes.append(node)
            }
            if hasCtxRules && !outermost {
                let d = dom[nid]
                let ownLang = d.attrs[xmlLangKey] ?? d.attrs[plainLangKey]
                var snapAttrs: [(String, String)] = []
                for a in node.attributes ?? [] {
                    if let n = a.name, let v = a.stringValue {
                        snapAttrs.append((n, v))
                    }
                }
                let oid = origSnapshots.count
                origSnapshots.append(CssOrigSnapshot(
                    tag: d.tag,
                    ns: d.ns,
                    id: d.id,
                    classes: d.classes,
                    cssAttrs: d.attrs,
                    ownLang: ownLang,
                    hasNonEmptyText: d.hasNonEmptyText,
                    attrs: snapAttrs
                ))
                if let elId = d.id {
                    let cw = CssWord(text: elId)
                    if usedIds.contains(cw) && targetNids[cw] == nil {
                        targetNids[cw] = nid
                    }
                }
                origOid = oid
            } else {
                origOid = nil
            }
            if hasCtxRules && pre.hasLangCtx && cssSame(node.localName ?? node.name ?? "", "use"),
               let tid = useNodeHrefId(node) {
                let ul = (nid < dom.count) ? dom[nid].lang : nil
                let cw = CssWord(text: tid)
                useTargetLangs[cw, default: []].append(ul)
                useNidTarget[nid] = cw
            }
            let parentGeom = geomStack.last ?? [:]
            let parentFont = fontStack.last ?? 16.0
            let parentCustom: CssCustomEnv? = customStack.last ?? nil
            var ctxM: [(Int, Int)] = []
            let (myGeom, myFont, myCustom): ([String: String], Double, CssCustomEnv?)
            if hasCtxRules {
                (myGeom, myFont, myCustom) = withUnsafeMutablePointer(to: &ctxM) { ptr in
                    applyCssNode(
                        node,
                        rulesByTag: pre.rulesByTag,
                        universalRules: pre.universalRules,
                        hasActiveRules: pre.hasActiveRules,
                        maxLayerRank: maxLayerRank,
                        anyDocRevertLayer: pre.anyDocRevertLayer,
                        propDefs: propDefs,
                        propInitials: propInitials,
                        nonInheriting: nonInheriting,
                        dom: dom,
                        nid: nid,
                        cssCache: cssCache,
                        outermost: outermost,
                        parentGeom: parentGeom,
                        parentFont: parentFont,
                        parentCustom: parentCustom,
                        rootFont: &rootFont,
                        rootVw: &rootVw,
                        rootVh: &rootVh,
                        hasUse: hasUse,
                        useRecords: &useRecords,
                        useEnvs: &useEnvs,
                        useEnvNodes: &useEnvNodes,
                        ctxMatchesOut: ptr,
                        includeUnreadCss: includeUnreadCss
                    )
                }
                lightCtxMatches.append(ctxM)
            } else {
                (myGeom, myFont, myCustom) = applyCssNode(
                    node,
                    rulesByTag: pre.rulesByTag,
                    universalRules: pre.universalRules,
                    hasActiveRules: pre.hasActiveRules,
                    maxLayerRank: maxLayerRank,
                    anyDocRevertLayer: pre.anyDocRevertLayer,
                    propDefs: propDefs,
                    propInitials: propInitials,
                    nonInheriting: nonInheriting,
                    dom: dom,
                    nid: nid,
                    cssCache: cssCache,
                    outermost: outermost,
                    parentGeom: parentGeom,
                    parentFont: parentFont,
                    parentCustom: parentCustom,
                    rootFont: &rootFont,
                    rootVw: &rootVw,
                    rootVh: &rootVh,
                    hasUse: hasUse,
                    useRecords: &useRecords,
                    useEnvs: &useEnvs,
                    useEnvNodes: &useEnvNodes,
                    includeUnreadCss: includeUnreadCss
                )
            }
            if let oid = origOid {
                node.say(cssUseOrigAttr, String(oid))
            }
            geomStack.append(myGeom)
            fontStack.append(myFont)
            customStack.append(myCustom)
            work.append(.exit)
            if let kids = node.children {
                for child in kids.reversed() {
                    if let e = child as? XMLElement { work.append(.enter(e)) }
                }
            }
        }
    }

    if hasCtxRules && !targetNids.isEmpty {
        markDifferingUseTargets(
            dom: dom,
            domXmlNodes: domXmlNodes,
            targetNids: targetNids,
            useTargetLangs: useTargetLangs,
            useNidTarget: useNidTarget,
            rulesByTag: pre.rulesByTag,
            universalRules: pre.universalRules,
            ctxDispOrders: pre.ctxDispOrders,
            lightCtxMatches: lightCtxMatches,
            hasLangCtx: pre.hasLangCtx
        )
    }

    if hasUse && (!useRecords.isEmpty || hasCtxRules) {
        return CssUseContext(
            propDefs: propDefs,
            propInitials: propInitials,
            nonInheriting: nonInheriting,
            maxLayerRank: maxLayerRank,
            rootFont: rootFont,
            rootVw: rootVw,
            rootVh: rootVh,
            records: useRecords,
            useEnvs: useEnvs,
            hasCtxRules: hasCtxRules,
            anyDocRevertLayer: pre.anyDocRevertLayer,
            rules: hasCtxRules ? rules : [],
            layerRanks: hasCtxRules ? layerRanks : [],
            origSnapshots: origSnapshots
        )
    }
    for un in useEnvNodes {
        un.removeAttribute(forName: cssUseEnvAttr)
    }
    return nil
}

private func buildShadowCssDom(
    _ shadowRoot: XMLElement,
    _ origSnapshots: [CssOrigSnapshot],
    _ initLang: String?
) -> [CssNode] {
    var dom: [CssNode] = []
    var stack: [(XMLElement, Int?, String?)] = [(shadowRoot, nil, initLang)]
    while let (node, parentId, inhLang) = stack.popLast() {
        let snap: CssOrigSnapshot? = node.said(cssUseOrigAttr).flatMap(Int.init).flatMap {
            ($0 >= 0 && $0 < origSnapshots.count) ? origSnapshots[$0] : nil
        }
        let local: String
        let ns: String
        let id: String?
        let classes: Set<CssWord>
        let attrs: [CssAttrKey: String]
        let ownLang: String?
        let hasText: Bool
        if let sp = snap {
            local = sp.tag
            ns = sp.ns
            id = sp.id
            classes = sp.classes
            attrs = sp.cssAttrs
            ownLang = sp.ownLang
            hasText = sp.hasNonEmptyText
        } else {
            local = node.localName ?? node.name ?? ""
            ns = node.uri ?? ""
            id = nil
            classes = []
            attrs = [:]
            ownLang = nil
            hasText = false
        }
        let lang = ownLang ?? inhLang
        let isNestedUse = node.said(openedMark) != nil
        var elemKids: [XMLElement] = []
        if !isNestedUse {
            for ch in node.children ?? [] {
                if let e = ch as? XMLElement {
                    elemKids.append(e)
                }
            }
        }
        let nid = dom.count
        let childIndex: Int
        if let pid = parentId {
            childIndex = dom[pid].children.count
            dom[pid].children.append(nid)
        } else {
            childIndex = 0
        }
        dom.append(CssNode(
            tag: local, ns: ns, id: id, classes: classes, attrs: attrs,
            parent: parentId, childIndex: childIndex, hasNonEmptyText: hasText, lang: lang, isShadow: true
        ))
        for ch in elemKids.reversed() {
            stack.append((ch, nid, lang))
        }
    }
    for entry in dom where !entry.children.isEmpty {
        var counts: [CssAttrKey: Int] = [:]
        for cid in entry.children {
            let key = CssAttrKey(ns: dom[cid].ns, name: dom[cid].tag)
            let idxT = counts[key] ?? 0
            dom[cid].typeIndex = idxT
            counts[key] = idxT + 1
        }
        for cid in entry.children {
            let key = CssAttrKey(ns: dom[cid].ns, name: dom[cid].tag)
            dom[cid].typeCount = counts[key] ?? 1
        }
    }
    return dom
}

private func reapplyShadowRoot(
    _ initialRoot: XMLElement,
    useCustom: CssCustomEnv?,
    useFont: Double,
    useGeom: [String: String],
    useLang: String?,
    rulesByTag: [CssWord: [PreCssRule]],
    universalRules: [PreCssRule],
    hasActiveRules: Bool,
    ctx: CssUseContext
) {
    enum SStep {
        case enter(XMLElement)
        case exit
    }
    var pendingShadows: [(XMLElement, CssCustomEnv?, Double, [String: String], String?)] = [
        (initialRoot, useCustom, useFont, useGeom, useLang)
    ]
    var dummyRecords: [CssUseNodeData] = []
    var dummyEnvs: [CssUseEnv] = []
    var dummyEnvNodes: [XMLElement] = []
    var rootFont = ctx.rootFont
    var rootVw = ctx.rootVw
    var rootVh = ctx.rootVh

    while let (shadowRoot, sCustom, sFont, sGeom, sLang) = pendingShadows.popLast() {
        let sdom = buildShadowCssDom(shadowRoot, ctx.origSnapshots, sLang)
        let scache = CssMatchCache()
        var domCursor = 0
        var geomStack: [[String: String]] = [sGeom]
        var fontStack: [Double] = [sFont]
        var customStack: [CssCustomEnv?] = [sCustom]
        var work: [SStep] = [.enter(shadowRoot)]

        while let step = work.popLast() {
            switch step {
            case .exit:
                _ = geomStack.popLast()
                _ = fontStack.popLast()
                _ = customStack.popLast()
            case .enter(let node):
                let nid = domCursor
                domCursor += 1
                let isOpenedUse = node.said(openedMark) != nil
                let oid = node.said(cssUseOrigAttr).flatMap(Int.init)
                node.removeAttribute(forName: cssUseOrigAttr)
                node.removeAttribute(forName: cssUseEnvAttr)
                node.removeAttribute(forName: cssUseDataAttr)
                node.removeAttribute(forName: cssUseVarsAttr)
                let origTag: String
                if let i = oid, i >= 0, i < ctx.origSnapshots.count {
                    let sp = ctx.origSnapshots[i]
                    let softVp = node.said(svgSoftVpClipAttr)
                    let useW = node.said(svgUseWidthAttr)
                    let useH = node.said(svgUseHeightAttr)
                    let tpTf = node.said(textPathTransformAttr)
                    let tpPl = node.said(textPathPathLengthAttr)
                    let tpPath = cssSame(sp.tag, "textPath") ? node.said("path") : nil
                    let curTag = node.localName ?? node.name ?? ""
                    let boxedWh: (String?, String?)? =
                        ((cssSame(sp.tag, "symbol") || cssSame(sp.tag, "svg")) && cssSame(curTag, "svg"))
                        ? (node.said("width"), node.said("height")) : nil
                    for a in node.attributes ?? [] {
                        if let n = a.name { node.removeAttribute(forName: n) }
                    }
                    for (k, v) in sp.attrs {
                        if cssSame(k, "id") || cssSame(k, cssUseEnvAttr) || cssSame(k, cssUseDataAttr) { continue }
                        if cssSame(k, cssUseVarsAttr) || cssSame(k, cssUseOrigAttr) { continue }
                        if cssSame(k, svgUseWidthAttr) || cssSame(k, svgUseHeightAttr) { continue }
                        node.say(k, v)
                    }
                    if isOpenedUse {
                        node.say(openedMark, "")
                        for p in ["href", svgXlinkHrefAttr, "width", "height"] {
                            node.removeAttribute(forName: p)
                        }
                    }
                    if let v = softVp { node.say(svgSoftVpClipAttr, v) }
                    if let v = useW { node.say(svgUseWidthAttr, v) }
                    if let v = useH { node.say(svgUseHeightAttr, v) }
                    if let v = tpTf { node.say(textPathTransformAttr, v) }
                    if let v = tpPl { node.say(textPathPathLengthAttr, v) }
                    if let v = tpPath { node.say("path", v) }
                    if let (bw, bh) = boxedWh {
                        if let w = bw { node.say("width", w) }
                        if let h = bh { node.say("height", h) }
                    }
                    origTag = sp.tag
                } else {
                    origTag = node.localName ?? node.name ?? ""
                }
                let geomTag = isOpenedUse ? "use" : (node.localName ?? node.name ?? "")
                let parentGeom = geomStack.last!
                let parentFont = fontStack.last!
                let parentCustom = customStack.last!
                let (myGeom, myFont, myCustom) = applyCssNode(
                    node,
                    rulesByTag: rulesByTag,
                    universalRules: universalRules,
                    hasActiveRules: hasActiveRules,
                    maxLayerRank: ctx.maxLayerRank,
                    anyDocRevertLayer: ctx.anyDocRevertLayer,
                    propDefs: ctx.propDefs,
                    propInitials: ctx.propInitials,
                    nonInheriting: ctx.nonInheriting,
                    dom: sdom,
                    nid: nid,
                    cssCache: scache,
                    outermost: false,
                    parentGeom: parentGeom,
                    parentFont: parentFont,
                    parentCustom: parentCustom,
                    rootFont: &rootFont,
                    rootVw: &rootVw,
                    rootVh: &rootVh,
                    hasUse: false,
                    useRecords: &dummyRecords,
                    useEnvs: &dummyEnvs,
                    useEnvNodes: &dummyEnvNodes,
                    matchTagOverride: origTag,
                    geomTagOverride: geomTag
                )
                geomStack.append(myGeom)
                fontStack.append(myFont)
                customStack.append(myCustom)
                work.append(.exit)
                if isOpenedUse {
                    let nextLang = (nid < sdom.count) ? sdom[nid].lang : nil
                    if let kids = node.children {
                        for ch in kids.reversed() {
                            if let e = ch as? XMLElement {
                                pendingShadows.append((e, myCustom, myFont, myGeom, nextLang))
                            }
                        }
                    }
                } else if let kids = node.children {
                    for ch in kids.reversed() {
                        if let e = ch as? XMLElement { work.append(.enter(e)) }
                    }
                }
            }
        }
    }
}

/// Re-resolve custom properties and `var(...)` inside opened `<use>` shadow
/// subtrees using each `<use>` element's own inherited custom property
/// environment (Row 777), and re-match context-dependent stylesheet selectors
/// inside each `<use>` shadow tree as a standalone tree (Row 790).
func reapplyCssVarsInOpenedUses(_ root: XMLElement, _ ctx: CssUseContext) {
    if ctx.hasCtxRules {
        let pre = buildPreRules(ctx.rules, ctx.layerRanks, ctx.maxLayerRank)
        var scan: [XMLElement] = [root]
        while let node = scan.popLast() {
            let envId = node.said(cssUseEnvAttr).flatMap(Int.init)
            node.removeAttribute(forName: cssUseEnvAttr)
            node.removeAttribute(forName: cssUseDataAttr)
            node.removeAttribute(forName: cssUseVarsAttr)
            node.removeAttribute(forName: cssUseOrigAttr)
            if node.said(openedMark) != nil, let eid = envId, eid >= 0, eid < ctx.useEnvs.count {
                let ue = ctx.useEnvs[eid]
                for ch in node.children ?? [] {
                    if let e = ch as? XMLElement {
                        reapplyShadowRoot(
                            e,
                            useCustom: ue.custom,
                            useFont: ue.font,
                            useGeom: ue.geom,
                            useLang: ue.lang,
                            rulesByTag: pre.rulesByTag,
                            universalRules: pre.universalRules,
                            hasActiveRules: pre.hasActiveRules,
                            ctx: ctx
                        )
                    }
                }
            } else if let kids = node.children {
                for ch in kids.reversed() {
                    if let e = ch as? XMLElement { scan.append(e) }
                }
            }
        }
        return
    }

    enum Step {
        case enter(XMLElement)
        case exit(Bool)
    }
    var geomStack: [[String: String]] = []
    var fontStack: [Double] = []
    var customStack: [CssCustomEnv?] = []
    var work: [Step] = [.enter(root)]

    while let step = work.popLast() {
        switch step {
        case .exit(let pushed):
            if pushed {
                _ = geomStack.popLast()
                _ = fontStack.popLast()
                _ = customStack.popLast()
            }
        case .enter(let node):
            let envId = node.said(cssUseEnvAttr).flatMap(Int.init)
            let dataId = node.said(cssUseDataAttr).flatMap(Int.init)
            node.removeAttribute(forName: cssUseEnvAttr)
            node.removeAttribute(forName: cssUseDataAttr)
            node.removeAttribute(forName: cssUseVarsAttr)
            node.removeAttribute(forName: cssUseOrigAttr)

            let pushed: Bool
            if customStack.isEmpty {
                if node.said(openedMark) != nil, let eid = envId, eid >= 0, eid < ctx.useEnvs.count {
                    let ue = ctx.useEnvs[eid]
                    geomStack.append(ue.geom)
                    fontStack.append(ue.font)
                    customStack.append(ue.custom)
                    pushed = true
                } else {
                    pushed = false
                }
            } else {
                let parentGeom = geomStack.last!
                let parentFont = fontStack.last!
                let parentCustom = customStack.last!
                let tag = node.localName ?? node.name ?? ""
                let geomTag = node.said(openedMark) != nil ? "use" : tag
                let rec: CssUseNodeData? = dataId.flatMap { ($0 >= 0 && $0 < ctx.records.count) ? ctx.records[$0] : nil }
                var ownResolved: [CssWord: CssCustomVal]? = nil
                if let r = rec {
                    if !r.rlCustom.isEmpty {
                        ownResolved = cssEvalRolling(
                            r.rlCustom, ctx.maxLayerRank, parentCustom,
                            ctx.propDefs, ctx.propInitials, ctx.nonInheriting
                        )
                    } else if !r.customNames.isEmpty {
                        ownResolved = cssEvalCustomProps(
                            r.customNames, r.customVals, parentCustom,
                            ctx.propDefs, ctx.propInitials, ctx.nonInheriting
                        )
                    }
                }

                func lookupMyCustom(_ k: CssWord) -> String? {
                    if let own = ownResolved, let v = own[k] { return v.stringValue }
                    return cssEnvInheritedOrInitial(parentCustom, k, ctx.nonInheriting, ctx.propInitials)
                }

                // A property that may roll back asks its attribute itself, so the same attribute
                // among the pending ones is not asked again. `font-size` first: the lengths of
                // the others go by it.
                let rolled = rec?.rlStd ?? []
                let pending = (rec?.pendingVars ?? []).filter { item in !rolled.contains { cssSame($0.0, item.0) } }
                for item in rolled where cssSame(item.0, "font-size") {
                    if let value = cssRolledInCopy(node, item, ctx.maxLayerRank, parentGeom, lookup: lookupMyCustom) {
                        node.say("font-size", value)
                    }
                }
                for (dest, rawV) in pending where cssSame(dest, "font-size") {
                    node.say("font-size", cssResolveVarStd("font-size", rawV, parentGeom, lookup: lookupMyCustom))
                }

                let myFont: Double
                if let raw = node.said("font-size") {
                    let low = cssAsciiLower(trimSvgWs(raw))
                    if low == "inherit" || low == "unset" || low == "revert" {
                        myFont = parentFont
                    } else {
                        myFont = fontSizeVp(raw, parentFont, ctx.rootFont, ctx.rootVw, ctx.rootVh) ?? parentFont
                    }
                } else {
                    myFont = parentFont
                }

                if !ctx.propDefs.isEmpty, var own = ownResolved {
                    for (cname, cvalOpt) in own {
                        if let cval = cvalOpt.stringValue, let pdef = ctx.propDefs[cname],
                           let abs = cssAbsolutizeRegisteredLength(
                               cval, pdef.syntax, myFont: myFont,
                               rootFont: ctx.rootFont, rootVw: ctx.rootVw, rootVh: ctx.rootVh
                           ) {
                            own[cname] = .value(abs)
                        }
                    }
                    ownResolved = own
                }

                func handedDown(_ prop: String, _ value: String) -> String {
                    let low = cssAsciiLower(value)
                    guard prop != "d", low != "auto", low.contains("em") || low.contains("ex") || low.contains("ch") else { return value }
                    let nonNeg = ["width", "height", "r", "rx", "ry"].contains(prop)
                    return lengthVp(value, .nan, myFont, ctx.rootFont, ctx.rootVw, ctx.rootVh, clampNonNeg: nonNeg).map(fmtFull) ?? value
                }

                var myGeom: [String: String] = [:]
                let placed = geomTag == "svg" || geomTag == "symbol"
                for gprop in geometryProperties {
                    let applies = cssGeometryApplies(geomTag, gprop, outermost: false) || (placed && (gprop == "x" || gprop == "y"))
                    if applies, let v = node.said(gprop) {
                        myGeom[gprop] = handedDown(gprop, v)
                    }
                }

                for item in rolled where !cssSame(item.0, "font-size") {
                    guard let value = cssRolledInCopy(node, item, ctx.maxLayerRank, parentGeom, lookup: lookupMyCustom)
                    else { continue }
                    if geometryProperties.contains(item.0) { myGeom[item.0] = handedDown(item.0, value) }
                    cssWritePropAttr(node, geomTag, outermost: false, item.0, value)
                }
                for (dest, rawV) in pending where !cssSame(dest, "font-size") {
                    let finalVal = cssResolveVarStd(dest, rawV, parentGeom, lookup: lookupMyCustom)
                    if geometryProperties.contains(dest) {
                        myGeom[dest] = handedDown(dest, finalVal)
                    }
                    cssWritePropAttr(node, geomTag, outermost: false, dest, finalVal)
                }

                for p in ["display", "visibility", "mix-blend-mode", "isolation"] {
                    if let v = node.said(p), v != cssAsciiLower(v) { node.say(p, cssAsciiLower(v)) }
                }

                let hasKids = node.children?.contains(where: { $0 is XMLElement }) ?? false
                let myCustom: CssCustomEnv? = hasKids
                    ? cssPushCustomEnv(parentCustom, ownResolved, ctx.nonInheriting)
                    : parentCustom
                geomStack.append(myGeom)
                fontStack.append(myFont)
                customStack.append(myCustom)
                pushed = true
            }

            work.append(.exit(pushed))
            if let kids = node.children {
                for child in kids.reversed() {
                    if let e = child as? XMLElement { work.append(.enter(e)) }
                }
            }
        }
    }
}

/// Run the CSS cascade iteratively over the whole tree before flattening so
/// `class` rules are materialized before any deep container is opened.
@discardableResult
private func applyCssOnly(
    _ root: XMLElement,
    recordUseVars: Bool = false,
    hasExternalImport: UnsafeMutablePointer<Bool>? = nil,
    includeUnreadCss: Bool = false,
    keyframesOut: UnsafeMutablePointer<Set<String>>? = nil
) -> CssUseContext? {
    let (rootVw, rootVh) = rootViewportSize(root, 16.0)
    var sheets: [(String, Int?)] = []
    collectStyleSheets(root, rootVw, rootVh, into: &sheets)
    let layers = CssLayerTree()
    var rules: [CssRule] = []
    var propDefsRaw: [(CssWord, CssPropertyDef, Int, Int)] = []
    let importState = CssImportState()
    var order = 0
    var nextPseudoId = 0
    for (sheet, styleParentNid) in sheets where !trimSvgWs(sheet).isEmpty {
        parseStyleSheetInto(
            sheet, rules: &rules, order: &order, nextPseudoId: &nextPseudoId,
            layers: layers, propDefsRaw: &propDefsRaw, rootVw: rootVw, rootVh: rootVh,
            styleParentNid: styleParentNid, importState: importState,
            includeUnreadCss: includeUnreadCss, keyframesOut: keyframesOut
        )
    }
    hasExternalImport?.pointee = importState.hasExternal
    let layerRanks = layers.computeRanks()
    var propDefs: [CssWord: CssPropertyDef] = [:]
    if !propDefsRaw.isEmpty {
        var best: [CssWord: (Int, Int)] = [:]
        for (pname, pdef, lid, pOrder) in propDefsRaw {
            let pkey = (layerRanks[lid], pOrder)
            if let prev = best[pname], !(pkey.0 > prev.0 || (pkey.0 == prev.0 && pkey.1 > prev.1)) {
                continue
            }
            best[pname] = pkey
            propDefs[pname] = pdef
        }
    }
    return applyCss(root, rules, layerRanks, propDefs, recordUseVars: recordUseVars, includeUnreadCss: includeUnreadCss)
}

/// The import proper, run with the root's user unit bound (`svgToDocument`).
private func svgRootToDocument(_ root: XMLElement) -> Document {
    let (parsedSetup, parsedPrefs) = parseJasPrintBlocks(root)
    // Artboards ride a <sodipodi:namedview> + <inkscape:page> block (Inkscape's
    // multi-page convention); SVG has no native artboard concept. Empty when the
    // file carries no namedview/pages (the at-least-one-artboard invariant is
    // repaired at actual file open, not here). Mirrors Rust `parse_artboards`.
    let parsedArtboards = parseArtboards(root)
    var layers: [Layer] = []
    // Symbols (master store, SYMBOLS.md §5 / Fork S3): <defs> children parse
    // into doc.symbols (NOT into layers), so masters are never painted in
    // document order. Each <defs> child is its normal element (carrying its
    // id); instances ride the existing <use href="#id"> path in the layers.
    var symbols: [Element] = []
    // How many layers there were when the last of them was made, here, round an
    // element that had none.
    var wrappedAt = -1
    if let childNodes = root.children {
        for child in childNodes {
            // Skip the namedview wrapper — it carries
            // <jas:document-setup> / <jas:print-preferences>
            // metadata pulled out by parseJasPrintBlocks above.
            if let elem = child as? XMLElement, elem.localName == "namedview" {
                continue
            }
            // A <defs> block holds the master store: its element children
            // become doc.symbols, never layers.
            if let defs = child as? XMLElement, defs.localName == "defs" {
                if let defChildren = defs.children {
                    for def in defChildren {
                        // A master is named by its id. What another program
                        // keeps in `<defs>` without one nothing can draw.
                        if let master = parseElement(def), master.id != nil {
                            symbols.append(master)
                        }
                    }
                }
                continue
            }
            guard let elem = parseElement(child) else { continue }
            switch elem {
            case .layer(let l):
                layers.append(l)
            case .group(let g) where (child as? XMLElement)?.localName == "g":
                // A top-level <g> with no inkscape:groupmode is PROMOTED to a
                // Layer. This rebuilds the container field by field, so every
                // field not named here is silently reset to its default — the
                // Swift copy-site omission class. Rust's equivalent promotion
                // (`svg_to_document`) carries `common: g.common.clone()` and so
                // loses nothing. `locked` is threaded here because LOCKSVG
                // makes it reachable from a file; the fields still missing
                // (`visibility`, `blendMode`, `mask`, `isolatedBlending`,
                // `knockoutGroup`) were a REAL divergence from Rust that the SVG
                // codec could not see while no file said them. The
                // `locked_all_kinds` fixture drives this branch.
                // ALL ELEVEN stored properties cross here. Layer and Group carry
                // the same eleven, and Rust's twin (`svg.rs`'s `Element::Group`
                // arm) clones `g.common` wholesale plus both opacity flags -- so
                // anything not named here is a live cross-port disagreement
                // about what an SVG means, not merely a Swift-internal loss.
                // The list this replaced named five, then six.
                //
                // This is a cross-TYPE conversion, so an explicit list is
                // unavoidable; it is written as `g.<field>` so
                // `scripts/check_swift_copy_sites.py` counts it -- 12 of 12
                // today, and a thirteenth field ON LAYER turns it RED (measured
                // when the twelfth, `color`, landed: STATUS-jas row 53(b); a
                // Group carries no colour, so the promoted layer has none).
                // A twelfth on GROUP alone does not, because the gate counts a
                // construction against the type being CONSTRUCTED; that
                // asymmetry is the honest limit of this particular watch.
                layers.append(Layer(name: g.name, children: g.children,
                                    opacity: g.opacity, transform: g.transform,
                                    locked: g.locked, visibility: g.visibility,
                                    blendMode: g.blendMode,
                                    isolatedBlending: g.isolatedBlending,
                                    knockoutGroup: g.knockoutGroup,
                                    mask: g.mask, id: g.id, color: nil))
            default:
                // If the last layer is a wrapper this same loop made on a
                // previous bare element, append to it; otherwise start a fresh
                // one. A promoted group is not one, nameless or not: an element
                // after it is not in it, and wears none of its transform or
                // opacity.
                if wrappedAt != layers.count {
                    layers.append(Layer(children: [elem]))
                    wrappedAt = layers.count
                } else {
                    // Mutate `children` in place, mirroring Rust's
                    // `le.children.push`: preserves every property on `Layer`
                    // without rebuilding `children + [elem]` on every bare
                    // shape (which made opening N top-level shapes O(n²)).
                    layers[layers.count - 1].children.append(elem)
                }
            }
        }
    }
    // The root's own opacity is over the drawing as one picture: on its one
    // layer, or on a layer round them all.
    let rootOpacity = min(max(parseOpacity(root), 0.0), 1.0)
    if rootOpacity < 1.0 && layers.count == 1 {
        if case .layer(let only) = Element.layer(layers[0]).withCommon(opacity: layers[0].opacity * rootOpacity) {
            layers[0] = only
        }
    } else if rootOpacity < 1.0 && !layers.isEmpty {
        layers = [Layer(children: layers.map { .layer($0) }, opacity: rootOpacity)]
    }
    if layers.isEmpty { layers = [Layer(name: "Layer", children: [])] }
    return dedupeElementIds(normalizeDocument(Document(
        layers: layers, symbols: symbols, artboards: parsedArtboards,
        artboardOptions: parseArtboardOptions(root),
        documentSetup: parsedSetup,
        printPreferences: parsedPrefs)))
}

// MARK: - Jas-namespaced print metadata parsing (PRINT.md §Phase 2)

private func attrAny(_ node: XMLElement, _ name: String) -> String? {
    // Try the bare name first; fall back to a `jas:`-prefixed
    // variant if a writer happens to keep namespace prefixes.
    if let v = node.attribute(forName: name)?.stringValue { return v }
    if let v = node.attribute(forName: "jas:" + name)?.stringValue { return v }
    return nil
}

private func parseBoolAttr(_ node: XMLElement, _ name: String, _ def: Bool) -> Bool {
    guard let v = attrAny(node, name) else { return def }
    switch v {
    case "true", "1", "yes": return true
    case "false", "0", "no": return false
    default: return def
    }
}

private func parseDoubleAttr(_ node: XMLElement, _ name: String, _ def: Double) -> Double {
    guard let v = attrAny(node, name), let n = parseSvgNumber(v) else { return def }
    return n
}

private func parseIntAttr(_ node: XMLElement, _ name: String, _ def: Int) -> Int {
    guard let v = attrAny(node, name), let n = Int(v) else { return def }
    return n
}

private func parseDocumentSetupNode(_ node: XMLElement) -> DocumentSetup {
    let d = DocumentSetup.default
    return DocumentSetup(
        bleedTop: parseDoubleAttr(node, "bleed-top", d.bleedTop),
        bleedRight: parseDoubleAttr(node, "bleed-right", d.bleedRight),
        bleedBottom: parseDoubleAttr(node, "bleed-bottom", d.bleedBottom),
        bleedLeft: parseDoubleAttr(node, "bleed-left", d.bleedLeft),
        bleedUniform: parseBoolAttr(node, "bleed-uniform", d.bleedUniform),
        showImagesOutline: parseBoolAttr(node, "show-images-outline", d.showImagesOutline),
        highlightSubstitutedGlyphs: parseBoolAttr(node, "highlight-substituted-glyphs", d.highlightSubstitutedGlyphs),
        gridSize: parseDoubleAttr(node, "grid-size", d.gridSize),
        gridColor: attrAny(node, "grid-color") ?? d.gridColor,
        paperColor: attrAny(node, "paper-color") ?? d.paperColor,
        simulateColoredPaper: parseBoolAttr(node, "simulate-colored-paper", d.simulateColoredPaper),
        transparencyFlattenerPreset: FlattenerPreset(rawValue: attrAny(node, "transparency-flattener-preset") ?? "") ?? d.transparencyFlattenerPreset,
        discardWhiteOverprint: parseBoolAttr(node, "discard-white-overprint", d.discardWhiteOverprint),
        pageIsolatedBlending: parseBoolAttr(node, "page-isolated-blending", d.pageIsolatedBlending),
        pageKnockoutGroup: parseBoolAttr(node, "page-knockout-group", d.pageKnockoutGroup)
    )
}

private func parseAdvancedNode(_ node: XMLElement) -> Advanced {
    let d = Advanced.default
    return Advanced(
        printAsBitmap: parseBoolAttr(node, "print-as-bitmap", d.printAsBitmap),
        overprintFlattenerPreset: FlattenerPreset(rawValue: attrAny(node, "overprint-flattener-preset") ?? "") ?? d.overprintFlattenerPreset
    )
}

private func parseInkOverrideNode(_ node: XMLElement) -> InkOverride {
    return InkOverride(
        name: attrAny(node, "name") ?? "",
        print: parseBoolAttr(node, "print", true),
        frequency: parseDoubleAttr(node, "frequency", 75.0),
        angle: parseDoubleAttr(node, "angle", 45.0),
        dotShape: DotShape(rawValue: attrAny(node, "dot-shape") ?? "") ?? .round
    )
}

private func parseColorManagementNode(_ node: XMLElement) -> ColorManagement {
    let d = ColorManagement.default
    return ColorManagement(
        documentProfile: attrAny(node, "document-profile") ?? d.documentProfile,
        colorHandling: ColorHandling(rawValue: attrAny(node, "color-handling") ?? "") ?? d.colorHandling,
        printerProfile: attrAny(node, "printer-profile") ?? d.printerProfile,
        renderingIntent: RenderingIntent(rawValue: attrAny(node, "rendering-intent") ?? "") ?? d.renderingIntent,
        preserveRgbNumbers: parseBoolAttr(node, "preserve-rgb-numbers", d.preserveRgbNumbers)
    )
}

private func parseGraphicsNode(_ node: XMLElement) -> Graphics {
    let d = Graphics.default
    return Graphics(
        flatness: parseDoubleAttr(node, "flatness", d.flatness),
        fontDownload: FontDownload(rawValue: attrAny(node, "font-download") ?? "") ?? d.fontDownload,
        postscriptLevel: PostScriptLevel(rawValue: attrAny(node, "postscript-level") ?? "") ?? d.postscriptLevel,
        dataFormat: DataFormat(rawValue: attrAny(node, "data-format") ?? "") ?? d.dataFormat,
        compatibleGradientPrinting: parseBoolAttr(node, "compatible-gradient-printing", d.compatibleGradientPrinting),
        rasterEffectsResolution: parseDoubleAttr(node, "raster-effects-resolution", d.rasterEffectsResolution)
    )
}

private func parseOutputNode(_ node: XMLElement) -> Output {
    let d = Output.default
    var inks: [InkOverride] = []
    for k in node.children ?? [] {
        if let e = k as? XMLElement, e.localName == "ink" {
            inks.append(parseInkOverrideNode(e))
        }
    }
    if inks.isEmpty {
        inks = d.inks
    }
    return Output(
        mode: OutputMode(rawValue: attrAny(node, "mode") ?? "") ?? d.mode,
        emulsion: Emulsion(rawValue: attrAny(node, "emulsion") ?? "") ?? d.emulsion,
        imagePolarity: ImagePolarity(rawValue: attrAny(node, "image-polarity") ?? "") ?? d.imagePolarity,
        printerResolution: attrAny(node, "printer-resolution") ?? d.printerResolution,
        convertSpotToProcess: parseBoolAttr(node, "convert-spot-to-process", d.convertSpotToProcess),
        overprintBlack: parseBoolAttr(node, "overprint-black", d.overprintBlack),
        inks: inks
    )
}

private func parseMarksAndBleedNode(_ node: XMLElement) -> MarksAndBleed {
    let d = MarksAndBleed.default
    return MarksAndBleed(
        allPrinterMarks: parseBoolAttr(node, "all-printer-marks", d.allPrinterMarks),
        trimMarks: parseBoolAttr(node, "trim-marks", d.trimMarks),
        registrationMarks: parseBoolAttr(node, "registration-marks", d.registrationMarks),
        colorBars: parseBoolAttr(node, "color-bars", d.colorBars),
        pageInformation: parseBoolAttr(node, "page-information", d.pageInformation),
        printerMarkType: PrinterMarkType(rawValue: attrAny(node, "printer-mark-type") ?? "") ?? d.printerMarkType,
        trimMarkWeight: parseDoubleAttr(node, "trim-mark-weight", d.trimMarkWeight),
        markOffset: parseDoubleAttr(node, "mark-offset", d.markOffset),
        useDocumentBleed: parseBoolAttr(node, "use-document-bleed", d.useDocumentBleed),
        bleedTop: parseDoubleAttr(node, "bleed-top", d.bleedTop),
        bleedRight: parseDoubleAttr(node, "bleed-right", d.bleedRight),
        bleedBottom: parseDoubleAttr(node, "bleed-bottom", d.bleedBottom),
        bleedLeft: parseDoubleAttr(node, "bleed-left", d.bleedLeft)
    )
}

private func parsePrintPreferencesNode(_ node: XMLElement) -> PrintPreferences {
    let d = PrintPreferences.default
    var mab = MarksAndBleed.default
    var output = Output.default
    var graphics = Graphics.default
    var colorManagement = ColorManagement.default
    var advanced = Advanced.default
    if let kids = node.children {
        for k in kids {
            guard let e = k as? XMLElement else { continue }
            switch e.localName {
            case "marks-and-bleed": mab = parseMarksAndBleedNode(e)
            case "output": output = parseOutputNode(e)
            case "graphics": graphics = parseGraphicsNode(e)
            case "color-management": colorManagement = parseColorManagementNode(e)
            case "advanced": advanced = parseAdvancedNode(e)
            default: break
            }
        }
    }
    return PrintPreferences(
        presetName: attrAny(node, "preset-name") ?? d.presetName,
        printerName: attrAny(node, "printer-name"),
        copies: parseIntAttr(node, "copies", d.copies),
        collate: parseBoolAttr(node, "collate", d.collate),
        reverseOrder: parseBoolAttr(node, "reverse-order", d.reverseOrder),
        artboardRangeMode: ArtboardRangeMode(rawValue: attrAny(node, "artboard-range-mode") ?? "") ?? d.artboardRangeMode,
        artboardRange: attrAny(node, "artboard-range") ?? d.artboardRange,
        ignoreArtboards: parseBoolAttr(node, "ignore-artboards", d.ignoreArtboards),
        skipBlankArtboards: parseBoolAttr(node, "skip-blank-artboards", d.skipBlankArtboards),
        mediaSize: MediaSize(rawValue: attrAny(node, "media-size") ?? "") ?? d.mediaSize,
        mediaWidth: parseDoubleAttr(node, "media-width", d.mediaWidth),
        mediaHeight: parseDoubleAttr(node, "media-height", d.mediaHeight),
        orientation: Orientation(rawValue: attrAny(node, "orientation") ?? "") ?? d.orientation,
        autoRotate: parseBoolAttr(node, "auto-rotate", d.autoRotate),
        transverse: parseBoolAttr(node, "transverse", d.transverse),
        printLayers: PrintLayers(rawValue: attrAny(node, "print-layers") ?? "") ?? d.printLayers,
        placementX: parseDoubleAttr(node, "placement-x", d.placementX),
        placementY: parseDoubleAttr(node, "placement-y", d.placementY),
        scalingMode: ScalingMode(rawValue: attrAny(node, "scaling-mode") ?? "") ?? d.scalingMode,
        customScale: parseDoubleAttr(node, "custom-scale", d.customScale),
        tileOverlapH: parseDoubleAttr(node, "tile-overlap-h", d.tileOverlapH),
        tileOverlapV: parseDoubleAttr(node, "tile-overlap-v", d.tileOverlapV),
        tileRange: attrAny(node, "tile-range") ?? d.tileRange,
        marksAndBleed: mab,
        output: output,
        graphics: graphics,
        colorManagement: colorManagement,
        advanced: advanced
    )
}

/// What an artboard says that a page of Inkscape's does not, only where it is
/// not the default. Mirrors Rust `artboard_attrs`.
private func artboardAttrs(_ ab: Artboard) -> String {
    var s = ab.fill == .transparent ? "" : " jas:fill=\"\(escapeXml(ab.fill.asCanonical))\""
    if ab.showCenterMark { s += " jas:center-mark=\"true\"" }
    if ab.showCrossHairs { s += " jas:cross-hairs=\"true\"" }
    if ab.showVideoSafeAreas { s += " jas:video-safe-areas=\"true\"" }
    if ab.videoRulerPixelAspectRatio != 1 { s += " jas:video-ruler-pixel-aspect-ratio=\"\(fmt(ab.videoRulerPixelAspectRatio))\"" }
    return s
}

/// The two switches all the artboards share, both on until turned off.
private func artboardOptionsAttrs(_ o: ArtboardOptions) -> String {
    (o.fadeRegionOutsideArtboard ? "" : " jas:fade-region-outside-artboard=\"false\"")
        + (o.updateWhileDragging ? "" : " jas:update-while-dragging=\"false\"")
}

private func parseArtboardOptions(_ root: XMLElement) -> ArtboardOptions {
    let view = (root.children ?? []).lazy.compactMap { $0 as? XMLElement }.first { $0.localName == "namedview" }
    return ArtboardOptions(fadeRegionOutsideArtboard: view?.said("jas:fade-region-outside-artboard") != "false",
                           updateWhileDragging: view?.said("jas:update-while-dragging") != "false")
}

/// Parse <inkscape:page> children of any top-level <sodipodi:namedview> block
/// into Artboard structs. The writer stores x/y/width/height in px; convert
/// back to internal pt units here (×0.75). Returns [] when no namedview / pages
/// are present (the caller seeds the at-least-one-artboard invariant separately
/// at actual file open). Mirrors Rust `svg::parse_artboards`.
private func parseArtboards(_ root: XMLElement) -> [Artboard] {
    var out: [Artboard] = []
    guard let children = root.children else { return out }
    for child in children {
        guard let nv = child as? XMLElement, nv.localName == "namedview" else { continue }
        for sub in nv.children ?? [] {
            guard let page = sub as? XMLElement, page.localName == "page" else { continue }
            // inkscape:label carries the user-visible name; fall back to the id
            // if absent. Foundation drops the namespace prefix, so `label`.
            let label = (page.attribute(forName: "inkscape:label")?.stringValue
                ?? page.attribute(forName: "label")?.stringValue) ?? ""
            let id = page.attribute(forName: "id")?.stringValue ?? ""
            let name = label.isEmpty ? id : label
            func f(_ n: String) -> Double { attrF(page, n) }
            out.append(Artboard(
                id: id, name: name,
                x: toPt(f("x")), y: toPt(f("y")),
                width: toPt(f("width")), height: toPt(f("height")),
                fill: page.said("jas:fill").map(ArtboardFill.fromCanonical) ?? .transparent,
                showCenterMark: page.said("jas:center-mark") == "true",
                showCrossHairs: page.said("jas:cross-hairs") == "true",
                showVideoSafeAreas: page.said("jas:video-safe-areas") == "true",
                videoRulerPixelAspectRatio: page.said("jas:video-ruler-pixel-aspect-ratio").flatMap(parseSvgNumber) ?? 1.0))
        }
    }
    return out
}

private func parseJasPrintBlocks(_ root: XMLElement) -> (DocumentSetup, PrintPreferences) {
    var setup = DocumentSetup.default
    var prefs = PrintPreferences.default
    guard let children = root.children else { return (setup, prefs) }
    for child in children {
        guard let nv = child as? XMLElement, nv.localName == "namedview" else { continue }
        for sub in nv.children ?? [] {
            guard let e = sub as? XMLElement, let tag = e.localName else { continue }
            switch tag {
            case "document-setup": setup = parseDocumentSetupNode(e)
            case "print-preferences": prefs = parsePrintPreferencesNode(e)
            default: break
            }
        }
    }
    return (setup, prefs)
}

/// The page a file states on its root when it declares none of its own: the
/// `viewBox` window when there is one (at paper size, since `toPt` already
/// carries the root's unit), else the root's absolute `width`/`height` at the
/// origin. nil when the root states no size, so an unsized file keeps the
/// document's own default. Mirrors Rust `root_sheet`.
private func rootSheet(_ root: XMLElement) -> Artboard? {
    let x, y, w, h: Double
    if let vbRaw = root.attribute(forName: "viewBox")?.stringValue,
       let vb = parseViewBox(vbRaw) {
        (x, y, w, h) = (toPt(vb[0]), toPt(vb[1]), toPt(vb[2]), toPt(vb[3]))
    } else {
        // No viewBox: user units are px, so the size converts px -> pt.
        let rootFont = rootFontPx(root)
        guard let wp = root.attribute(forName: "width")?.stringValue.flatMap({ rootLengthPx($0, rootFont) }),
              let hp = root.attribute(forName: "height")?.stringValue.flatMap({ rootLengthPx($0, rootFont) })
        else { return nil }
        (x, y, w, h) = (0, 0, wp * pxToPt, hp * pxToPt)
    }
    guard w > 0, h > 0 else { return nil }
    return Artboard.defaultWithId(generateArtboardId()).with(x: x, y: y, width: w, height: h)
}

/// Parse an SVG for OPENING it — parse, then repair the invariants that a
/// parse deliberately does not.
///
/// `svgToDocument` leaves `artboards` empty BY DESIGN; both ports say so in
/// their parsers, and the repair belongs at the open layer where session
/// restore already does it. Rust's `open_file_dialog` calls
/// `ensure_artboards_invariant` immediately after its parse, with the reason
/// spelled out: "without it, current_artboard is {} after open and
/// fit_active_artboard / Cmd+0 silently no-op against a zero rect, making the
/// document look like it has no canvas to zoom against."
///
/// **This port's `openFile` never did.** JYH opened an SVG in JasSwift and said
/// "there is no artboard" (2026-08-06). Not a missing feature — a repair one
/// port performs and the other skips, on the same file.
///
/// Named rather than inline so it is testable: `openFile` wraps `NSOpenPanel`
/// and cannot be driven from a test. The single line inside `openFile` that
/// calls this is covered only by an artist opening a file, which is how the
/// gap was found.
///
/// Opening also puts the drawing on the sheet its root states when the file
/// declares no pages of its own (`rootSheet`), before the invariant. The
/// codec stays a faithful read: the shared cross-language corpus pins that
/// reading a file invents no page. Mirrors Rust `open_svg_document`.
func documentForOpen(_ svgText: String) -> Document {
    if let doc = tryDocumentForOpen(svgText) { return doc }
    return finalizePagesForOpen(svgToDocument(svgText), nil)
}

/// `documentForOpen` for a caller that must REFUSE a file it cannot read: `nil`
/// for text that is not well-formed XML. Mirrors Rust `try_open_svg_document`.
func tryDocumentForOpen(_ svgText: String) -> Document? {
    guard let (root, synthetic) = svgRootElementWithMended(svgText) else { return nil }
    let (doc, sheet) = parseSvgRootElement(root, syntheticPrefixes: synthetic, captureSheet: true)
    return finalizePagesForOpen(doc, sheet)
}

/// What File > Open does with a file's text.
enum OpenedSvg {
    case document(Document)
    /// The parameters of `workspace/dialogs/open_refused_notice.yaml`.
    case refused([String: Any])
}

/// The document, with its pages, or, for text that is not well-formed XML, what
/// the person is told. A refused file opens NO canvas: an empty one under the
/// file's own name looks like the drawing, and File > Save would put an empty
/// drawing in its place. Mirrors Rust `open_svg_or_refuse`.
func openSvgOrRefuse(_ svgText: String, filename: String) -> OpenedSvg {
    tryDocumentForOpen(svgText).map(OpenedSvg.document) ?? .refused(["filename": filename])
}

private func finalizePagesForOpen(_ read: Document, _ sheet: Artboard?) -> Document {
    var doc = read
    if doc.artboards.isEmpty, let sheet {
        doc = doc.replacing(artboards: [sheet])
    }
    let (repaired, _) = ensureArtboardsInvariant(doc.artboards)
    guard repaired.count != doc.artboards.count else { return doc }
    // Clone-then-mutate: `replacing` touches ONLY `artboards`, so the repair
    // cannot eat a field the way a field-by-field rebuild did in Session.swift.
    return doc.replacing(artboards: repaired)
}

private let unreadFeatureOrder: [String] = [
    "image",
    "clip_path",
    "mask",
    "filter",
    "pattern",
    "marker",
    "foreign_object",
    "animation",
    "deep_groups",
    "external_stylesheet",
    "word_spacing",
    "text_places",
    "text_length",
    "vertical_text",
    "letter_order",
    "blending",
    "paint_order",
    "text_line_style",
    "long_dash_list",
    "motion_path",
    "text_features",
    "css_box",
]

private let unreadBrowserCssOnlyProps: Set<String> = [
    "-webkit-mask", "-webkit-mask-image",
    "offset-path", "offset",
    "outline", "outline-style", "outline-width", "outline-color",
    "animation", "animation-name",
    "background", "background-color", "background-image",
    "border", "border-top", "border-right", "border-bottom", "border-left",
    "border-style", "border-top-style", "border-right-style", "border-bottom-style", "border-left-style",
    "border-width", "border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
    "padding", "padding-top", "padding-right", "padding-bottom", "padding-left",
    "box-shadow",
    "text-shadow", "font-width", "font-kerning",
    "font-feature-settings", "font-variation-settings",
    "font-variant-ligatures", "font-variant-numeric", "font-variant-east-asian",
    "font-variant-position", "font-variant-alternates", "font-variant-emoji",
    "font-synthesis", "font-synthesis-weight", "font-synthesis-style",
    "font-synthesis-small-caps", "font-synthesis-position",
    "-webkit-text-security", "-webkit-writing-mode",
]

private let unreadFvLonghandAttrs: [String] = [
    "_u_font-variant-caps",
    "_u_font-variant-ligatures",
    "_u_font-variant-numeric",
    "_u_font-variant-east-asian",
    "_u_font-variant-position",
    "_u_font-variant-alternates",
    "_u_font-variant-emoji",
]
private let unreadFontExtraAttrs: [String] = [
    "font-size-adjust",
    "font-stretch",
    "_u_font-kerning",
    "_u_font-feature-settings",
    "_u_font-variation-settings",
]
private let unreadFsLonghandAttrs: [String] = [
    "_u_font-synthesis-weight",
    "_u_font-synthesis-style",
    "_u_font-synthesis-small-caps",
    "_u_font-synthesis-position",
]
private let unreadFvAllBits: UInt32 = 0x7F00

private func unreadParseFontSynthesis(_ raw: String) -> [String]? {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty { return nil }
    if low == "none" { return ["none", "none", "none", "none"] }
    let toks = splitSvgWs(low)
    if toks.isEmpty || toks.count > 4 { return nil }
    var hasW = false
    var hasS = false
    var hasSc = false
    var hasP = false
    for t in toks {
        switch t {
        case "weight" where !hasW: hasW = true
        case "style" where !hasS: hasS = true
        case "small-caps" where !hasSc: hasSc = true
        case "position" where !hasP: hasP = true
        default: return nil
        }
    }
    return [hasW ? "auto" : "none", hasS ? "auto" : "none", "auto", "auto"]
}

private func unreadBox4Sides(_ toks: [String]) -> [String] {
    switch toks.count {
    case 1: return [toks[0], toks[0], toks[0], toks[0]]
    case 2: return [toks[0], toks[1], toks[0], toks[1]]
    case 3: return [toks[0], toks[1], toks[2], toks[1]]
    default: return [toks[0], toks[1], toks[2], toks[3]]
    }
}

private func unreadIsExpandedShorthand(_ prop: String) -> Bool {
    switch prop {
    case "outline", "padding", "border",
         "border-top", "border-right", "border-bottom", "border-left",
         "border-style", "border-width", "background", "offset":
        return true
    default:
        return false
    }
}

private func unreadIsIntermediateShorthandAttr(_ lp: String) -> Bool {
    switch lp {
    case "_u_border-top", "_u_border-right", "_u_border-bottom", "_u_border-left",
         "_u_border-style", "_u_border-width":
        return true
    default:
        return false
    }
}

private let unreadBgImageFuncs: [String] = [
    "url(", "linear-gradient(", "radial-gradient(", "conic-gradient(",
    "repeating-linear-gradient(", "repeating-radial-gradient(", "repeating-conic-gradient(",
    "-webkit-linear-gradient(", "-webkit-radial-gradient(",
    "-webkit-repeating-linear-gradient(", "-webkit-repeating-radial-gradient(",
    "-webkit-gradient(", "-webkit-cross-fade(",
    "image-set(", "-webkit-image-set(", "cross-fade(", "image(", "element(",
]

private func unreadIsDeprecatedSystemColor(_ low: String) -> Bool {
    switch low {
    case "activeborder", "activecaption", "appworkspace", "background",
         "buttonhighlight", "buttonshadow", "captiontext",
         "inactiveborder", "inactivecaption", "inactivecaptiontext",
         "infobackground", "infotext", "menu", "menutext", "scrollbar",
         "threeddarkshadow", "threedface", "threedhighlight",
         "threedlightshadow", "threedshadow",
         "window", "windowframe", "windowtext":
        return true
    default:
        return false
    }
}

private func unreadUnescapeIdentLower(_ raw: String) -> String {
    let s = trimSvgWs(raw)
    if !s.utf8.contains(UInt8(ascii: "\\")) {
        return cssAsciiLower(s)
    }
    let sc = Array(s.unicodeScalars)
    if let (ident, end) = cssParseIdentAt(sc, 0), end == sc.count {
        return cssAsciiLower(ident)
    }
    return cssAsciiLower(s)
}

private func unreadUnescapeHashToken(_ s: String) -> String? {
    let sc = Array(s.unicodeScalars)
    let n = sc.count
    var out = String.UnicodeScalarView()
    out.append("#")
    var i = 1
    while i < n {
        let c = sc[i]
        if c == "\\" {
            guard let (dec, nxt) = cssDecodeEscape(sc, i) else { return nil }
            out.append(dec)
            i = nxt
        } else if isCssIdentScalar(c) {
            out.append(c)
            i += 1
        } else {
            return nil
        }
    }
    return String(out)
}

private func unreadUnescapeCssToken(_ raw: String) -> String? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    if s.utf8.first == UInt8(ascii: "#") {
        if s.utf8.contains(UInt8(ascii: "\\")) {
            return unreadUnescapeHashToken(s)
        }
        return s
    }
    if !s.utf8.contains(UInt8(ascii: "(")) {
        if s.utf8.contains(UInt8(ascii: "\\")) {
            let sc = Array(s.unicodeScalars)
            guard let (ident, end) = cssParseIdentAt(sc, 0), end == sc.count else { return nil }
            return ident
        }
        return s
    }
    let sc = Array(s.unicodeScalars)
    guard let lp = sc.firstIndex(of: "("), lp > 0 else { return nil }
    guard findCssMatchingParen(sc, lp) == sc.count - 1 else { return nil }
    let fnRaw = Array(sc[0..<lp])
    if fnRaw.contains("\\") {
        guard let (ident, end) = cssParseIdentAt(fnRaw, 0), end == fnRaw.count else { return nil }
        return cssAsciiLower(ident) + String(String.UnicodeScalarView(sc[lp..<sc.count]))
    }
    return s
}

private func unreadIsCssColor(_ raw: String, depth: Int = 0) -> Bool {
    if depth > 8 { return false }
    guard let s = unreadUnescapeCssToken(raw) else { return false }
    if s.utf8.first == UInt8(ascii: "#") {
        return parseCssColor4WithCurrent(s, allowTransparent: true, currentColor: c4BlackCss) != nil
    }
    if !s.utf8.contains(UInt8(ascii: "(")) {
        if unreadIsDeprecatedSystemColor(cssAsciiLower(s)) { return true }
        return parseCssColor4WithCurrent(s, allowTransparent: true, currentColor: c4BlackCss) != nil
    }
    let sc = Array(s.unicodeScalars)
    guard let lp = sc.firstIndex(of: "("), lp > 0, sc.last == ")" else { return false }
    let fnName = cssAsciiLower(String(String.UnicodeScalarView(sc[0..<lp])))
    if fnName == "contrast-color" {
        let inner = String(String.UnicodeScalarView(sc[(lp + 1)..<(sc.count - 1)]))
        return unreadIsCssColor(inner, depth: depth + 1)
    }
    return parseCssColor4WithCurrent(s, allowTransparent: true, currentColor: c4BlackCss) != nil
}

private func unreadIsBgImageToken(_ tok: String) -> Bool {
    let toks = splitCssTopLevelWs(tok)
    if toks.count != 1 { return false }
    let low = cssAsciiLower(toks[0])
    if low == "none" { return true }
    return low.hasSuffix(")") && unreadBgImageFuncs.contains(where: { low.hasPrefix($0) })
}

private func unreadParseBackgroundShorthand(_ raw: String) -> (String, String)? {
    let layers = splitCssTopLevel(raw, sep: ",")
    if layers.isEmpty { return nil }
    var bgCol = "transparent"
    var bgImg = "none"
    let lastIdx = layers.count - 1
    for (li, layer) in layers.enumerated() {
        let toks = splitCssTopLevelWs(layer)
        if toks.isEmpty { return nil }
        var seenImg = false
        var seenCol = false
        var seenSlash = false
        var prevPos = false
        let isLast = (li == lastIdx)
        for t in toks {
            let tl = cssAsciiLower(t)
            if tl == "/" {
                if seenSlash || !prevPos { return nil }
                seenSlash = true
                prevPos = false
            } else if unreadIsBgImageToken(t) {
                if seenImg { return nil }
                seenImg = true
                prevPos = false
                if tl != "none" && bgImg == "none" { bgImg = t }
            } else if tl == "repeat" || tl == "repeat-x" || tl == "repeat-y" || tl == "no-repeat"
                || tl == "space" || tl == "round" || tl == "scroll" || tl == "fixed" || tl == "local"
                || tl == "border-box" || tl == "padding-box" || tl == "content-box" || tl == "border-area"
                || tl == "text"
            {
                prevPos = false
            } else if tl == "left" || tl == "right" || tl == "top" || tl == "bottom" || tl == "center" {
                prevPos = true
            } else if tl == "auto" || tl == "cover" || tl == "contain" {
                prevPos = false
            } else if unreadCssLenPx(t, allowPct: true, allowNeg: true) != nil {
                prevPos = true
            } else if isLast && !seenCol && unreadIsCssColor(t) {
                seenCol = true
                bgCol = t
                prevPos = false
            } else {
                return nil
            }
        }
    }
    return (bgCol, bgImg)
}

private func unreadIsOffsetFuncTok(_ low: String) -> Bool {
    low.hasSuffix(")") && unreadOffsetFuncPrefixes.contains(where: { low.hasPrefix($0) })
}

private func unreadIsOffsetPathValue(_ raw: String) -> Bool {
    let toks = splitCssTopLevelWs(raw)
    if toks.count == 1 {
        let tl = cssAsciiLower(toks[0])
        return tl == "none" || cssClipBoxWords.contains(tl) || unreadIsOffsetFuncTok(tl)
    }
    if toks.count == 2 {
        let a = cssAsciiLower(toks[0])
        let b = cssAsciiLower(toks[1])
        let aShape = unreadIsOffsetFuncTok(a)
        let bShape = unreadIsOffsetFuncTok(b)
        return (aShape && cssClipBoxWords.contains(b)) || (cssClipBoxWords.contains(a) && bShape)
    }
    return false
}

private func unreadIsCssAngle(_ tok: String) -> Bool {
    parseCssAngleDeg(trimSvgWs(tok)) != nil
}

private func unreadParseOffsetShorthand(_ raw: String) -> String? {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty { return nil }
    if low == "none" || low == "auto" { return "none" }
    let toks = splitCssTopLevelWs(raw)
    if toks.isEmpty { return nil }
    var pathTok: String? = nil
    var seenFunc = false
    var seenBox = false
    for t in toks {
        let tl = cssAsciiLower(t)
        if unreadIsOffsetFuncTok(tl) {
            if seenFunc || pathTok == "none" { return nil }
            seenFunc = true
            pathTok = t
        } else if cssClipBoxWords.contains(tl) {
            if seenBox || pathTok == "none" { return nil }
            seenBox = true
            if pathTok == nil { pathTok = tl }
        } else if tl == "none" || tl == "auto" || tl == "reverse" || tl == "normal" || tl == "/"
            || tl == "left" || tl == "right" || tl == "top" || tl == "bottom" || tl == "center"
        {
            if tl == "none" {
                if seenFunc || seenBox { return nil }
                if pathTok == nil { pathTok = "none" }
            }
        } else if unreadCssLenPx(t, allowPct: true, allowNeg: true) != nil || unreadIsCssAngle(t) {
        } else {
            return nil
        }
    }
    return pathTok ?? "none"
}

private func unreadIsValidFontStretch(_ raw: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty { return false }
    switch low {
    case "normal", "ultra-condensed", "extra-condensed", "condensed", "semi-condensed",
         "semi-expanded", "expanded", "extra-expanded", "ultra-expanded":
        return true
    default:
        break
    }
    guard let v = parseCssPercentage(low) else { return false }
    return isCssCalc(low) ? true : v >= 0.0
}

private func unreadIsValidFontSizeAdjust(_ raw: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty { return false }
    if low == "none" { return true }
    let toks = splitCssTopLevelWs(low)
    let valTok: String
    if toks.count == 1 {
        valTok = toks[0]
    } else if toks.count == 2 {
        switch toks[0] {
        case "ex-height", "cap-height", "ch-width", "ic-width", "ic-height":
            valTok = toks[1]
        default:
            return false
        }
    } else {
        return false
    }
    if valTok == "from-font" { return true }
    if let v = parseSvgNumberStrict(valTok) { return v >= 0.0 }
    if isCssCalc(valTok) {
        return evalCssCalc(
            valTok, mode: .number, whole: 100.0, font: 16.0, rootFont: 16.0,
            rootVw: 300.0, rootVh: 150.0, allowUnitless: true, allowPct: false, pctAsNumber: false
        ) != nil
    }
    return false
}

private func unreadIs4CharAsciiString(_ tok: String) -> Bool {
    let b = Array(tok.utf8)
    if b.count < 2 || !(b[0] == 34 || b[0] == 39) || b[b.count - 1] != b[0] { return false }
    let inner = String(decoding: b[1..<(b.count - 1)], as: UTF8.self)
    guard let dec = cssDecodeEscapesInText(inner) else { return false }
    let db = Array(dec.utf8)
    return db.count == 4 && db.allSatisfy { $0 >= 0x20 && $0 <= 0x7E }
}

private func unreadIsValidFontFeatureSettings(_ raw: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low == "normal" { return true }
    let items = splitCssTopLevel(raw, sep: ",")
    if items.isEmpty { return false }
    for item in items {
        let toks = splitCssTopLevelWs(item)
        if toks.count < 1 || toks.count > 2 || !unreadIs4CharAsciiString(toks[0]) { return false }
        if toks.count == 2 {
            let v = cssAsciiLower(toks[1])
            if v != "on" && v != "off" {
                if isCssCalc(v) {
                    if parseCssNumber(v) == nil { return false }
                } else {
                    let digits = (v.hasPrefix("+") || v.hasPrefix("-")) ? String(v.dropFirst()) : v
                    if digits.isEmpty || !digits.utf8.allSatisfy({ $0 >= 48 && $0 <= 57 }) { return false }
                }
            }
        }
    }
    return true
}

private func unreadIsValidFontVariationSettings(_ raw: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low == "normal" { return true }
    let items = splitCssTopLevel(raw, sep: ",")
    if items.isEmpty { return false }
    for item in items {
        let toks = splitCssTopLevelWs(item)
        if toks.count != 2 || !unreadIs4CharAsciiString(toks[0]) || parseCssNumber(toks[1]) == nil {
            return false
        }
    }
    return true
}

private func cssUnreadShPart(_ shProp: String, _ destProp: String, _ sub: String?) -> String? {
    guard let s = sub else { return nil }
    let t = trimSvgWs(s)
    if t.isEmpty { return nil }
    let low = cssAsciiLower(t)
    if cssWideKeyword(low) != nil || low == "revert-layer" { return low }
    if !unreadIsValidCssBoxProp(shProp, t) { return nil }
    switch shProp {
    case "outline":
        guard let (st, w, c) = unreadParseLineShorthand(t, isOutline: true) else { return nil }
        switch destProp {
        case "_u_outline-style": return st
        case "_u_outline-width": return w
        case "_u_outline-color": return c
        default: return nil
        }
    case "border", "border-top", "border-right", "border-bottom", "border-left":
        guard let (st, w, _) = unreadParseLineShorthand(t, isOutline: false) else { return nil }
        return destProp.hasSuffix("-style") ? st : w
    case "border-style", "border-width", "padding":
        let toks = splitCssTopLevelWs((shProp == "border-style") ? low : t)
        let sides = unreadBox4Sides(toks)
        if destProp.contains("-top") { return sides[0] }
        if destProp.contains("-right") { return sides[1] }
        if destProp.contains("-bottom") { return sides[2] }
        if destProp.contains("-left") { return sides[3] }
        return nil
    case "background":
        guard let (bgCol, bgImg) = unreadParseBackgroundShorthand(t) else { return nil }
        return (destProp == "_u_background-color") ? bgCol : bgImg
    case "offset":
        return unreadParseOffsetShorthand(t)
    default:
        return nil
    }
}

private func unreadShorthandCovered(_ prop: String) -> [String] {
    switch prop {
    case "outline": return ["_u_outline-style", "_u_outline-width", "_u_outline-color"]
    case "background": return ["_u_background-color", "_u_background-image"]
    case "offset": return ["_u_offset-path"]
    case "animation": return ["_u_animation-name"]
    case "padding": return ["_u_padding-top", "_u_padding-right", "_u_padding-bottom", "_u_padding-left"]
    case "border":
        return [
            "_u_border-top", "_u_border-right", "_u_border-bottom", "_u_border-left",
            "_u_border-style", "_u_border-width",
            "_u_border-top-style", "_u_border-right-style", "_u_border-bottom-style", "_u_border-left-style",
            "_u_border-top-width", "_u_border-right-width", "_u_border-bottom-width", "_u_border-left-width",
        ]
    case "border-top": return ["_u_border-top-style", "_u_border-top-width"]
    case "border-right": return ["_u_border-right-style", "_u_border-right-width"]
    case "border-bottom": return ["_u_border-bottom-style", "_u_border-bottom-width"]
    case "border-left": return ["_u_border-left-style", "_u_border-left-width"]
    case "border-style":
        return ["_u_border-top-style", "_u_border-right-style", "_u_border-bottom-style", "_u_border-left-style"]
    case "border-width":
        return ["_u_border-top-width", "_u_border-right-width", "_u_border-bottom-width", "_u_border-left-width"]
    default: return []
    }
}

private func unreadFvLonghandIndex(_ prop: String) -> Int? {
    switch prop {
    case "font-variant-ligatures": return 1
    case "font-variant-numeric": return 2
    case "font-variant-east-asian": return 3
    case "font-variant-position": return 4
    case "font-variant-alternates": return 5
    case "font-variant-emoji": return 6
    default: return nil
    }
}

private func unreadFvAttrIndex(_ prop: String) -> Int? {
    unreadFvLonghandAttrs.firstIndex(of: prop)
}

private func unreadIsCssCustomIdent(_ s: String) -> Bool {
    let t = trimSvgWs(s)
    if t.isEmpty { return false }
    let low = cssAsciiLower(t)
    switch low {
    case "initial", "inherit", "unset", "revert", "revert-layer", "default": return false
    default: break
    }
    let bytes = Array(t.utf8)
    if bytes[0] >= 48 && bytes[0] <= 57 { return false }
    if bytes[0] == 45 && (bytes.count < 2 || bytes[1] == 45 || (bytes[1] >= 48 && bytes[1] <= 57)) {
        return false
    }
    for b in bytes {
        let ok = b >= 0x80 || (b >= 97 && b <= 122) || (b >= 65 && b <= 90)
            || (b >= 48 && b <= 57) || b == 45 || b == 95
        if !ok { return false }
    }
    return true
}

private func unreadFvAltFnSlot(_ tok: String) -> Int? {
    guard tok.hasSuffix(")"), let openIdx = tok.firstIndex(of: "(") else { return nil }
    let name = String(tok[..<openIdx])
    let argsStart = tok.index(after: openIdx)
    let argsEnd = tok.index(before: tok.endIndex)
    let args = String(tok[argsStart..<argsEnd])
    if args.contains("(") || args.contains(")") { return nil }
    let slot: Int
    let multi: Bool
    switch name {
    case "stylistic": slot = 1; multi = false
    case "styleset": slot = 2; multi = true
    case "character-variant": slot = 3; multi = true
    case "swash": slot = 4; multi = false
    case "ornaments": slot = 5; multi = false
    case "annotation": slot = 6; multi = false
    default: return nil
    }
    if multi {
        let parts = args.split(separator: ",", omittingEmptySubsequences: false)
        return (!parts.isEmpty && parts.allSatisfy { unreadIsCssCustomIdent(String($0)) }) ? slot : nil
    }
    return unreadIsCssCustomIdent(args) ? slot : nil
}

private func unreadFvTokenInfo(_ tok: String) -> (Int, Int, Bool)? {
    switch tok {
    case "small-caps": return (0, 0, false)
    case "all-small-caps", "petite-caps", "all-petite-caps", "unicase", "titling-caps":
        return (0, 0, true)
    case "common-ligatures": return (1, 0, false)
    case "no-common-ligatures": return (1, 0, true)
    case "discretionary-ligatures", "no-discretionary-ligatures": return (1, 1, true)
    case "historical-ligatures", "no-historical-ligatures": return (1, 2, true)
    case "contextual", "no-contextual": return (1, 3, true)
    case "lining-nums", "oldstyle-nums": return (2, 0, true)
    case "proportional-nums", "tabular-nums": return (2, 1, true)
    case "diagonal-fractions", "stacked-fractions": return (2, 2, true)
    case "ordinal": return (2, 3, true)
    case "slashed-zero": return (2, 4, true)
    case "jis78", "jis83", "jis90", "jis04", "simplified", "traditional": return (3, 0, true)
    case "full-width", "proportional-width": return (3, 1, true)
    case "ruby": return (3, 2, true)
    case "sub", "super": return (4, 0, true)
    case "historical-forms": return (5, 0, true)
    case "text", "emoji", "unicode": return (6, 0, true)
    default:
        return unreadFvAltFnSlot(tok).map { (5, $0, true) }
    }
}

private func unreadEvalFvLonghand(_ lhIdx: Int, _ raw: String) -> Bool? {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty { return nil }
    if low == "normal" { return false }
    if lhIdx == 1 && low == "none" { return true }
    let toks = splitCssWsTokens(low)
    if toks.isEmpty { return nil }
    var seen = 0
    var anyFires = false
    for tok in toks {
        guard let (tokLh, slot, fires) = unreadFvTokenInfo(tok), tokLh == lhIdx else { return nil }
        let bit = 1 << slot
        if (seen & bit) != 0 { return nil }
        seen |= bit
        if fires { anyFires = true }
    }
    return anyFires
}

private func unreadParseFvShorthand(_ raw: String) -> [String]? {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty { return nil }
    if low == "normal" { return Array(repeating: "normal", count: 7) }
    if low == "none" { return ["normal", "none", "normal", "normal", "normal", "normal", "normal"] }
    let toks = splitCssWsTokens(low)
    if toks.isEmpty { return nil }
    var seen = Array(repeating: 0, count: 7)
    var parts = Array(repeating: [String](), count: 7)
    for tok in toks {
        guard let (lh, slot, _) = unreadFvTokenInfo(tok) else { return nil }
        let bit = 1 << slot
        if (seen[lh] & bit) != 0 { return nil }
        seen[lh] |= bit
        parts[lh].append(tok)
    }
    return parts.map { $0.isEmpty ? "normal" : $0.joined(separator: " ") }
}

private enum UnreadTextFeatMode {
    case nonHarmless
    case onlyNone
    case fvShorthand
    case fvLonghand(Int)
    case webkitSec
    case stretch
    case fontSynth
}

private let unreadTextFeatTable: [(String, UInt32, Set<String>, UnreadTextFeatMode)] = [
    ("_u_text-shadow", 0, ["none"], .nonHarmless),
    ("font-size-adjust", 1, ["none"], .nonHarmless),
    ("font-stretch", 2, ["normal"], .stretch),
    ("_u_font-width", 3, ["normal"], .stretch),
    ("_u_font-kerning", 4, ["auto", "normal"], .onlyNone),
    ("_u_font-feature-settings", 5, ["normal"], .nonHarmless),
    ("_u_font-variation-settings", 6, ["normal"], .nonHarmless),
    ("_u_font-variant-attr", 7, [], .fvShorthand),
    ("_u_font-variant-caps", 8, [], .fvLonghand(0)),
    ("_u_font-variant-ligatures", 9, [], .fvLonghand(1)),
    ("_u_font-variant-numeric", 10, [], .fvLonghand(2)),
    ("_u_font-variant-east-asian", 11, [], .fvLonghand(3)),
    ("_u_font-variant-position", 12, [], .fvLonghand(4)),
    ("_u_font-variant-alternates", 13, [], .fvLonghand(5)),
    ("_u_font-variant-emoji", 14, [], .fvLonghand(6)),
    ("_u_font-synthesis", 15, [], .fontSynth),
    ("_u_font-synthesis-weight", 16, ["auto"], .onlyNone),
    ("_u_font-synthesis-style", 17, ["auto"], .onlyNone),
    ("_u_font-synthesis-small-caps", 18, ["auto"], .onlyNone),
    ("_u_font-synthesis-position", 19, ["auto"], .onlyNone),
    ("_u_-webkit-text-security", 20, ["none"], .webkitSec),
]

private func unreadIsLineStyle(_ tok: String) -> Bool {
    switch tok {
    case "solid", "dashed", "dotted", "double", "groove", "ridge", "inset", "outset": return true
    default: return false
    }
}

private func unreadIsOutlineStyle(_ tok: String) -> Bool {
    unreadIsLineStyle(tok) || tok == "auto"
}

private func unreadIsClipBoxWord(_ tok: String) -> Bool {
    switch tok {
    case "border-box", "padding-box", "content-box", "margin-box", "fill-box", "stroke-box", "view-box": return true
    default: return false
    }
}

private func unreadCssLenPx(_ tok: String, allowPct: Bool, allowNeg: Bool) -> Double? {
    let low = cssAsciiLower(trimSvgWs(tok))
    if low.isEmpty { return nil }
    if isCssCalc(low) {
        guard let v = evalCssCalc(
            low, mode: .length, whole: 100.0, font: 16.0, rootFont: 16.0,
            rootVw: 300.0, rootVh: 150.0, allowUnitless: false, allowPct: allowPct, pctAsNumber: false
        ) else { return nil }
        return allowNeg ? v : max(0.0, v)
    }
    guard let (val, rawUnit) = splitCssNumberAndUnit(low) else { return nil }
    if !allowNeg && val < 0.0 { return nil }
    if rawUnit.isEmpty { return val == 0.0 ? 0.0 : nil }
    if rawUnit == "%" { return allowPct ? val : nil }
    let unit: String
    if rawUnit.utf8.contains(UInt8(ascii: "\\")) {
        let sc = Array(rawUnit.unicodeScalars)
        guard let (dec, end) = cssParseIdentAt(sc, 0), end == sc.count else { return nil }
        unit = cssAsciiLower(dec)
    } else {
        unit = rawUnit
    }
    return cssLengthUnits.contains(unit) ? val : nil
}

private func unreadIsLineWidth(_ tok: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(tok))
    if low == "thin" || low == "medium" || low == "thick" { return true }
    return unreadCssLenPx(tok, allowPct: false, allowNeg: false) != nil
}

private func unreadIsValidCssBoxProp(_ prop: String, _ raw: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty { return false }
    if cssWideKeyword(low) != nil || low == "revert-layer" { return true }
    switch prop {
    case "padding", "padding-top", "padding-right", "padding-bottom", "padding-left":
        let toks = splitCssTopLevelWs(raw)
        let maxN = (prop == "padding") ? 4 : 1
        return toks.count >= 1 && toks.count <= maxN
            && toks.allSatisfy { unreadCssLenPx($0, allowPct: true, allowNeg: false) != nil }
    case "border-width", "border-top-width", "border-right-width", "border-bottom-width", "border-left-width", "outline-width":
        let toks = splitCssTopLevelWs(raw)
        let maxN = (prop == "border-width") ? 4 : 1
        return toks.count >= 1 && toks.count <= maxN && toks.allSatisfy(unreadIsLineWidth)
    case "border-style", "border-top-style", "border-right-style", "border-bottom-style", "border-left-style":
        let toks = splitCssTopLevelWs(low)
        let maxN = (prop == "border-style") ? 4 : 1
        return toks.count >= 1 && toks.count <= maxN
            && toks.allSatisfy { $0 == "none" || $0 == "hidden" || unreadIsLineStyle($0) }
    case "outline-style":
        return low == "none" || unreadIsOutlineStyle(low)
    case "outline-color":
        return low == "invert" || unreadIsCssColor(raw)
    case "background-color":
        return unreadIsCssColor(raw)
    case "background-image":
        let layers = splitCssTopLevel(raw, sep: ",")
        return !layers.isEmpty && layers.allSatisfy(unreadIsBgImageToken)
    case "background":
        return unreadParseBackgroundShorthand(raw) != nil
    case "offset-path":
        return unreadIsOffsetPathValue(raw)
    case "offset":
        return unreadParseOffsetShorthand(raw) != nil
    case "font-kerning":
        return low == "auto" || low == "normal" || low == "none"
    case "font-width":
        return unreadIsValidFontStretch(raw)
    case "font-feature-settings":
        return unreadIsValidFontFeatureSettings(raw)
    case "font-variation-settings":
        return unreadIsValidFontVariationSettings(raw)
    case "border", "border-top", "border-right", "border-bottom", "border-left", "outline":
        return unreadParseLineShorthand(raw, isOutline: prop == "outline") != nil
    case "box-shadow", "text-shadow":
        let isBox = (prop == "box-shadow")
        let maxLens = isBox ? 4 : 3
        if unreadUnescapeIdentLower(raw) == "none" { return true }
        let layers = splitCssTopLevel(raw, sep: ",")
        if layers.isEmpty { return false }
        for layer in layers {
            let toks = splitCssTopLevelWs(layer)
            if toks.isEmpty { return false }
            var seenInset = false
            var seenColor = false
            var inLens = false
            var doneLens = false
            var lenCount = 0
            for t in toks {
                let tl = unreadUnescapeIdentLower(t)
                if isBox && tl == "inset" {
                    if seenInset { return false }
                    seenInset = true
                    if inLens { doneLens = true; inLens = false }
                } else if unreadCssLenPx(t, allowPct: false, allowNeg: lenCount != 2) != nil {
                    if doneLens || lenCount >= maxLens { return false }
                    inLens = true
                    lenCount += 1
                } else if !seenColor && unreadIsCssColor(t) {
                    seenColor = true
                    if inLens { doneLens = true; inLens = false }
                } else {
                    return false
                }
            }
            if lenCount < 2 || lenCount > maxLens { return false }
        }
        return true
    default:
        return true
    }
}

private func unreadParseLineShorthand(_ raw: String, isOutline: Bool) -> (String, String, String)? {
    let toks = splitCssTopLevelWs(raw)
    guard toks.count >= 1 && toks.count <= 3 else { return nil }
    var st = "none"
    var w = "medium"
    var c = "currentcolor"
    var seenW = false
    var seenS = false
    var seenC = false
    for t in toks {
        let tl = cssAsciiLower(t)
        let isSt = isOutline
            ? (tl == "none" || unreadIsOutlineStyle(tl))
            : (tl == "none" || tl == "hidden" || unreadIsLineStyle(tl))
        if !seenS && isSt {
            seenS = true
            st = tl
        } else if !seenW && unreadIsLineWidth(t) {
            seenW = true
            w = tl
        } else if !seenC && ((isOutline && tl == "invert") || unreadIsCssColor(t)) {
            seenC = true
            c = t
        } else {
            return nil
        }
    }
    return (st, w, c)
}

private func unreadLenIsZero(_ tok: String) -> Bool {
    unreadCssLenPx(tok, allowPct: false, allowNeg: false) == 0.0
}

private func unreadLenIsPos(_ tok: String) -> Bool {
    guard let v = unreadCssLenPx(tok, allowPct: true, allowNeg: false) else { return false }
    return v > 0.0
}

private func unreadUpdateTextFeatMask(_ node: XMLElement, _ startMask: UInt32) -> UInt32 {
    let parentMask = startMask
    var mask = startMask
    for (attrName, bit, harmless, mode) in unreadTextFeatTable {
        guard let raw = node.attribute(forName: attrName)?.stringValue else { continue }
        let low = cssAsciiLower(trimSvgWs(raw))
        if low.isEmpty { continue }
        let bits: UInt32
        if case .fvShorthand = mode {
            bits = unreadFvAllBits
        } else {
            bits = UInt32(1) << bit
        }
        if low == "inherit" || low == "unset" || low == "revert" || low == "revert-layer" {
            mask = (mask & ~bits) | (parentMask & bits)
            continue
        }
        if low == "initial" {
            mask &= ~bits
            continue
        }
        let fires: Bool
        switch mode {
        case .fvShorthand:
            guard let parts = unreadParseFvShorthand(low) else { continue }
            for (lhIdx, part) in parts.enumerated() {
                if unreadEvalFvLonghand(lhIdx, part) == true {
                    mask |= (UInt32(1) << UInt32(8 + lhIdx))
                } else {
                    mask &= ~(UInt32(1) << UInt32(8 + lhIdx))
                }
            }
            continue
        case .fvLonghand(let lhIdx):
            guard let res = unreadEvalFvLonghand(lhIdx, low) else { continue }
            fires = res
        case .nonHarmless:
            fires = !harmless.contains(unreadUnescapeIdentLower(raw))
        case .onlyNone:
            fires = (low == "none")
        case .webkitSec:
            fires = (low == "disc" || low == "circle" || low == "square")
        case .stretch:
            if harmless.contains(low) {
                fires = false
            } else if low == "ultra-condensed" || low == "extra-condensed" || low == "condensed"
                || low == "semi-condensed" || low == "semi-expanded" || low == "expanded"
                || low == "extra-expanded" || low == "ultra-expanded"
            {
                fires = true
            } else if let v = parseCssPercentage(low) {
                let eff = isCssCalc(low) ? max(0.0, v) : v
                fires = eff >= 0.0 && abs(eff - 100.0) > 1e-6
            } else {
                fires = false
            }
        case .fontSynth:
            let toks = splitSvgWs(low)
            if toks.isEmpty {
                fires = false
            } else if toks.contains("none") {
                fires = true
            } else if toks.allSatisfy({ $0 == "weight" || $0 == "style" || $0 == "small-caps" || $0 == "position" }) {
                fires = !(toks.contains("weight") && toks.contains("style"))
            } else {
                fires = false
            }
        }
        if fires {
            mask |= (UInt32(1) << bit)
        } else {
            mask &= ~(UInt32(1) << bit)
        }
    }
    return mask
}

private func unreadShapeRendUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty || low == "inherit" { return inherited }
    if low == "crispedges" || low == "optimizespeed" { return true }
    if low == "auto" || low == "geometricprecision" || low == "initial" || low == "unset" || low == "revert" || low == "revert-layer" {
        return false
    }
    return inherited
}

private let unreadOffsetFuncPrefixes: [String] = [
    "path(", "ray(", "circle(", "ellipse(", "inset(", "polygon(", "rect(", "xywh(", "shape(", "url(",
]

private func unreadOffsetStartsFunc(_ low: String) -> Bool {
    unreadOffsetFuncPrefixes.contains { low.hasPrefix($0) }
}

private func unreadOffsetHasPath(_ node: XMLElement) -> Bool {
    if let op = node.attribute(forName: "_u_offset-path")?.stringValue.map(trimSvgWs), !op.isEmpty {
        let low = cssAsciiLower(op)
        if low == "none" || low == "initial" || low == "inherit" || low == "unset" || low == "revert" || low == "revert-layer" {
            return false
        }
        return splitCssTopLevelWs(low).contains(where: { unreadOffsetStartsFunc($0) || unreadIsClipBoxWord($0) })
    }
    if let of = node.attribute(forName: "_u_offset")?.stringValue.map(trimSvgWs), !of.isEmpty {
        let low = cssAsciiLower(of)
        if low != "none" && low != "auto" && low != "initial" && low != "inherit" && low != "unset" && low != "revert" && low != "revert-layer" {
            for tok in splitCssTopLevelWs(low) {
                if unreadOffsetStartsFunc(tok) || unreadIsClipBoxWord(tok) {
                    return true
                }
            }
        }
    }
    return false
}

private func unreadColorIsTransparent(_ raw: String) -> Bool {
    guard let s = unreadUnescapeCssToken(raw) else { return false }
    let low = cssAsciiLower(s)
    if low == "transparent" || low == "none" { return true }
    guard let c = parseCssColor4WithCurrent(s, allowTransparent: true, currentColor: c4BlackCss) else { return false }
    let (_, _, _, a) = c.toRgba()
    return a <= 1e-6
}

private func unreadPosLen(_ raw: String?) -> Bool {
    guard let raw else { return false }
    let s = trimSvgWs(raw)
    if s.isEmpty { return false }
    if let (v, _) = unreadParseLen(s) {
        return v > 0.0
    }
    return true
}

private func unreadTextHasContent(_ textNode: XMLElement, keepWs: Bool) -> Bool {
    var stack: [(XMLElement, Bool)] = [(textNode, keepWs)]
    var seen = 0
    while let (cur, origKws) = stack.popLast() {
        seen += 1
        if seen > 4096 { return true }
        let t = cur.localName ?? cur.name ?? ""
        var kws = origKws
        if cur !== textNode {
            if t != "text" && t != "tspan" && t != "textPath" && t != "a" { continue }
            if let disp = cur.attribute(forName: "display")?.stringValue,
               cssAsciiLower(trimSvgWs(disp)) == "none"
            {
                continue
            }
            kws = unreadKeepWsUpdate(cur, kws, true)
        }
        if let kids = cur.children {
            for ch in kids.reversed() {
                if ch.kind == .text,
                   let s = ch.stringValue?.replacingOccurrences(of: svgGapMark, with: ""),
                   !s.isEmpty
                {
                    if kws || s.unicodeScalars.contains(where: { $0 != " " && $0 != "\t" && $0 != "\n" && $0 != "\r" }) {
                        return true
                    }
                } else if let el = ch as? XMLElement {
                    stack.append((el, kws))
                }
            }
        }
    }
    return false
}

private func unreadNodeHasDrawnBox(_ node: XMLElement, keepWs: Bool) -> Bool {
    var stack: [(XMLElement, Bool)] = [(node, keepWs)]
    var seen = 0
    while let (cur, origKws) = stack.popLast() {
        seen += 1
        if seen > 4096 { return true }
        let t = cur.localName ?? cur.name ?? ""
        var curKws = origKws
        if cur !== node {
            if unreadNonRenderedContainers.contains(t) { continue }
            if let disp = cur.attribute(forName: "display")?.stringValue,
               cssAsciiLower(trimSvgWs(disp)) == "none"
            {
                continue
            }
            curKws = unreadKeepWsUpdate(cur, curKws, t == "text" || t == "tspan" || t == "textPath")
        }
        switch t {
        case "rect":
            if unreadPosLen(cur.attribute(forName: "width")?.stringValue)
                && unreadPosLen(cur.attribute(forName: "height")?.stringValue)
            {
                return true
            }
        case "circle":
            if unreadPosLen(cur.attribute(forName: "r")?.stringValue) { return true }
        case "ellipse":
            // A radius that is not given takes the other one.
            let radii = ["rx", "ry"].compactMap { cur.attribute(forName: $0)?.stringValue }
            if !radii.isEmpty && radii.allSatisfy({ unreadPosLen($0) }) {
                return true
            }
        case "text":
            if unreadTextHasContent(cur, keepWs: curKws) { return true }
        case "g", "a", "switch":
            if let kids = cur.children {
                for ch in kids.reversed() {
                    if let el = ch as? XMLElement {
                        stack.append((el, curKws))
                    }
                }
            }
        default:
            return true
        }
    }
    return false
}

private func unreadOutlineIsVisible(_ node: XMLElement) -> Bool {
    let osVal = cssAsciiLower(trimSvgWs(node.attribute(forName: "_u_outline-style")?.stringValue ?? ""))
    let owVal = cssAsciiLower(trimSvgWs(node.attribute(forName: "_u_outline-width")?.stringValue ?? ""))
    let ocVal = trimSvgWs(node.attribute(forName: "_u_outline-color")?.stringValue ?? "")
    let oVal = cssAsciiLower(trimSvgWs(node.attribute(forName: "_u_outline")?.stringValue ?? ""))
    if !owVal.isEmpty && unreadLenIsZero(owVal) { return false }
    if !ocVal.isEmpty && unreadColorIsTransparent(ocVal) { return false }
    if !osVal.isEmpty { return unreadIsOutlineStyle(osVal) }
    if oVal.isEmpty || oVal == "none" || oVal == "initial" || oVal == "inherit" || oVal == "unset" || oVal == "revert" || oVal == "revert-layer" {
        return false
    }
    let toks = splitCssTopLevelWs(oVal)
    return toks.contains(where: unreadIsOutlineStyle)
        && !(owVal.isEmpty && toks.contains(where: unreadLenIsZero))
        && !(ocVal.isEmpty && toks.contains(where: unreadColorIsTransparent))
}

private func unreadColorIsTransparentOrWhite(_ raw: String) -> Bool {
    guard let s = unreadUnescapeCssToken(raw) else { return false }
    let low = cssAsciiLower(s)
    if low == "transparent" || low == "none" { return true }
    guard let c = parseCssColor4WithCurrent(s, allowTransparent: true, currentColor: c4BlackCss) else { return false }
    let (r, g, b, a) = c.toRgba()
    if a <= 1e-6 { return true }
    return r >= 0.999 && g >= 0.999 && b >= 0.999 && a >= 0.999
}

private func unreadRootBoxIsVisible(_ node: XMLElement) -> Bool {
    let bgImg = cssAsciiLower(trimSvgWs(node.attribute(forName: "_u_background-image")?.stringValue ?? ""))
    if !bgImg.isEmpty
        && bgImg != "none" && bgImg != "initial" && bgImg != "inherit" && bgImg != "unset" && bgImg != "revert" && bgImg != "revert-layer"
    {
        return true
    }
    let bgCol = trimSvgWs(node.attribute(forName: "_u_background-color")?.stringValue ?? "")
    if !bgCol.isEmpty {
        let low = cssAsciiLower(unreadUnescapeCssToken(bgCol) ?? bgCol)
        if low != "transparent" && low != "initial" && low != "inherit" && low != "unset" && low != "revert" && low != "revert-layer"
            && unreadIsCssColor(bgCol) && !unreadColorIsTransparentOrWhite(bgCol)
        {
            return true
        }
    }
    if let bg = node.attribute(forName: "_u_background")?.stringValue.map(trimSvgWs), !bg.isEmpty {
        let low = cssAsciiLower(bg)
        if low != "none" && low != "transparent" && low != "initial" && low != "inherit" && low != "unset" && low != "revert" && low != "revert-layer" {
            if bgImg.isEmpty && unreadBgImageFuncs.contains(where: { low.contains($0) }) { return true }
            if bgCol.isEmpty {
                for tok in splitCssTopLevelWs(bg) {
                    if unreadIsCssColor(tok) && !unreadColorIsTransparentOrWhite(tok) { return true }
                }
            }
        }
    }
    let bSh = cssAsciiLower(trimSvgWs(node.attribute(forName: "_u_border")?.stringValue ?? ""))
    let bShParsed: (String, String, String)? =
        (!bSh.isEmpty && bSh != "initial" && bSh != "inherit" && bSh != "unset" && bSh != "revert" && bSh != "revert-layer")
        ? unreadParseLineShorthand(bSh, isOutline: false)
        : nil
    let bsSh = cssAsciiLower(trimSvgWs(node.attribute(forName: "_u_border-style")?.stringValue ?? ""))
    let bsShToks =
        (!bsSh.isEmpty && bsSh != "initial" && bsSh != "inherit" && bsSh != "unset" && bsSh != "revert" && bsSh != "revert-layer")
        ? splitSvgWs(bsSh)
        : []
    let bsShSides: [String]? = (bsShToks.count >= 1 && bsShToks.count <= 4) ? unreadBox4Sides(bsShToks) : nil
    let bwSh = trimSvgWs(node.attribute(forName: "_u_border-width")?.stringValue ?? "")
    let bwShLow = cssAsciiLower(bwSh)
    let bwShToks =
        (!bwSh.isEmpty && bwShLow != "initial" && bwShLow != "inherit" && bwShLow != "unset" && bwShLow != "revert" && bwShLow != "revert-layer")
        ? splitCssTopLevelWs(bwSh)
        : []
    let bwShSides: [String]? = (bwShToks.count >= 1 && bwShToks.count <= 4) ? unreadBox4Sides(bwShToks) : nil
    let borderKeys: [(String, String, String)] = [
        ("_u_border-top", "_u_border-top-style", "_u_border-top-width"),
        ("_u_border-right", "_u_border-right-style", "_u_border-right-width"),
        ("_u_border-bottom", "_u_border-bottom-style", "_u_border-bottom-width"),
        ("_u_border-left", "_u_border-left-style", "_u_border-left-width"),
    ]
    for (idx, (bKey, bsKey, bwKey)) in borderKeys.enumerated() {
        let sideSh = cssAsciiLower(trimSvgWs(node.attribute(forName: bKey)?.stringValue ?? ""))
        let sideShParsed: (String, String, String)? =
            (!sideSh.isEmpty && sideSh != "initial" && sideSh != "inherit" && sideSh != "unset" && sideSh != "revert" && sideSh != "revert-layer")
            ? unreadParseLineShorthand(sideSh, isOutline: false)
            : nil
        var st = cssAsciiLower(trimSvgWs(node.attribute(forName: bsKey)?.stringValue ?? ""))
        if st.isEmpty {
            if let sides = bsShSides {
                st = sides[idx]
            } else if let sp = sideShParsed {
                st = sp.0
            } else if let bp = bShParsed {
                st = bp.0
            }
        }
        if unreadIsLineStyle(st) {
            var w = cssAsciiLower(trimSvgWs(node.attribute(forName: bwKey)?.stringValue ?? ""))
            if w.isEmpty {
                if let sides = bwShSides {
                    w = cssAsciiLower(sides[idx])
                } else if let sp = sideShParsed {
                    w = sp.1
                } else if let bp = bShParsed {
                    w = bp.1
                }
            }
            if !(!w.isEmpty && unreadLenIsZero(w)) {
                return true
            }
        }
    }
    let pSh = trimSvgWs(node.attribute(forName: "_u_padding")?.stringValue ?? "")
    let pShLow = cssAsciiLower(pSh)
    let pShToks =
        (!pSh.isEmpty && pShLow != "0" && pShLow != "initial" && pShLow != "inherit" && pShLow != "unset" && pShLow != "revert" && pShLow != "revert-layer")
        ? splitCssTopLevelWs(pSh)
        : []
    let pShSides: [String]? = (pShToks.count >= 1 && pShToks.count <= 4) ? unreadBox4Sides(pShToks) : nil
    for (idx, pk) in ["_u_padding-top", "_u_padding-right", "_u_padding-bottom", "_u_padding-left"].enumerated() {
        var pv = trimSvgWs(node.attribute(forName: pk)?.stringValue ?? "")
        if pv.isEmpty, let sides = pShSides {
            pv = sides[idx]
        }
        if !pv.isEmpty {
            let low = cssAsciiLower(pv)
            if low != "0" && low != "initial" && low != "inherit" && low != "unset" && low != "revert" && low != "revert-layer"
                && unreadLenIsPos(pv)
            {
                return true
            }
        }
    }
    if let bsh = node.attribute(forName: "_u_box-shadow")?.stringValue.map(trimSvgWs),
       !bsh.isEmpty
    {
        let bshLow = cssAsciiLower(unreadUnescapeCssToken(bsh) ?? bsh)
        if bshLow != "none" && bshLow != "initial" && bshLow != "inherit" && bshLow != "unset" && bshLow != "revert" && bshLow != "revert-layer" {
            return true
        }
    }
    return false
}

private let unreadAnimKeywords: Set<String> = [
    "none", "normal", "reverse", "alternate", "alternate-reverse",
    "forwards", "backwards", "both", "running", "paused", "infinite",
    "linear", "ease", "ease-in", "ease-out", "ease-in-out", "step-start", "step-end",
    "initial", "inherit", "unset", "revert", "revert-layer",
]

private func unreadAnimationMatchesKeyframes(_ node: XMLElement, _ keyframes: Set<String>) -> Bool {
    if keyframes.isEmpty { return false }
    if let an = node.attribute(forName: "_u_animation-name")?.stringValue.map(trimSvgWs), !an.isEmpty {
        let low = cssAsciiLower(an)
        if low == "none" || low == "initial" || low == "inherit" || low == "unset" || low == "revert" || low == "revert-layer" {
            return false
        }
        for part in an.split(separator: ",") {
            var t = trimSvgWs(String(part))
            let tb = Array(t.utf8)
            if tb.count >= 2 && (tb[0] == 39 || tb[0] == 34) && tb[tb.count - 1] == tb[0] {
                t = String(t.dropFirst().dropLast())
            } else if t.utf8.contains(UInt8(ascii: "\\")) {
                let sc = Array(t.unicodeScalars)
                if let (ident, end) = cssParseIdentAt(sc, 0), end == sc.count {
                    t = ident
                }
            }
            if keyframes.contains(t) { return true }
        }
        return false
    }
    guard let a = node.attribute(forName: "_u_animation")?.stringValue.map(trimSvgWs), !a.isEmpty else { return false }
    let low = cssAsciiLower(a)
    if low == "none" || low == "initial" || low == "inherit" || low == "unset" || low == "revert" || low == "revert-layer" {
        return false
    }
    for layer in splitCssTopLevel(a, sep: ",") {
        let sc = Array(layer.unicodeScalars)
        let n = sc.count
        var i = 0
        while i < n {
            while i < n && (sc[i] == " " || sc[i] == "\t" || sc[i] == "\n" || sc[i] == "\r" || sc[i] == "\u{000C}") {
                i += 1
            }
            if i >= n { break }
            if sc[i] == "'" || sc[i] == "\"" {
                let q = sc[i]
                i += 1
                var sBuf = String.UnicodeScalarView()
                while i < n && sc[i] != q {
                    if sc[i] == "\\" && i + 1 < n {
                        sBuf.append(sc[i])
                        sBuf.append(sc[i + 1])
                        i += 2
                    } else {
                        sBuf.append(sc[i])
                        i += 1
                    }
                }
                if i < n { i += 1 }
                if keyframes.contains(String(sBuf)) { return true }
                continue
            }
            if let (ident, end) = cssParseIdentAt(sc, i) {
                if end < n && sc[end] == "(" {
                    var depth = 0
                    i = end
                    while i < n {
                        if sc[i] == "(" {
                            depth += 1
                        } else if sc[i] == ")" {
                            depth -= 1
                            if depth == 0 { i += 1; break }
                        }
                        i += 1
                    }
                    continue
                }
                i = end
                if !unreadAnimKeywords.contains(cssAsciiLower(ident)) && keyframes.contains(ident) {
                    return true
                }
                continue
            }
            var depth = 0
            while i < n {
                if sc[i] == "(" {
                    depth += 1
                } else if sc[i] == ")" && depth > 0 {
                    depth -= 1
                } else if depth == 0 && (sc[i] == " " || sc[i] == "\t" || sc[i] == "\n" || sc[i] == "\r" || sc[i] == "\u{000C}") {
                    break
                }
                i += 1
            }
        }
    }
    return false
}

private let unreadNonRenderedContainers: Set<String> = [
    "defs", "clipPath", "mask", "filter", "pattern", "marker",
    "metadata", "title", "desc", "style", "script", "namedview", "symbol",
]

private let unreadEmbeddedTags: Set<String> = ["foreignObject", "video", "audio"]
private let unreadAnimationTags: Set<String> = ["animate", "animateTransform", "animateMotion", "set"]

private func unreadExtractUrlId(_ val: String) -> String? {
    let trimmed = trimSvgWs(val)
    if trimmed.isEmpty || cssAsciiLower(trimmed) == "none" { return nil }
    let lower = cssAsciiLower(trimmed)
    guard let r = lower.range(of: "url(") else { return nil }
    let urlStart = trimmed.index(trimmed.startIndex, offsetBy: lower.distance(from: lower.startIndex, to: r.lowerBound))
    if let sp = splitPaintUrl(String(trimmed[urlStart...])) {
        return linkFragmentId(sp.rawUrl)
    }
    let startIdx = trimmed.index(trimmed.startIndex, offsetBy: lower.distance(from: lower.startIndex, to: r.upperBound))
    let rest = trimmed[startIdx...]
    guard let closeIdx = rest.firstIndex(of: ")") else { return nil }
    let inner = trimSvgWs(
        trimSvgWs(String(rest[..<closeIdx]))
            .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
    )
    return linkFragmentId(inner)
}

private func unreadPercentDecode(_ s: String) -> String {
    guard s.contains("%") else { return s }
    let bytes = Array(s.utf8)
    var out: [UInt8] = []
    out.reserveCapacity(bytes.count)
    func hexVal(_ b: UInt8) -> UInt8? {
        if b >= 48 && b <= 57 { return b - 48 }
        if b >= 65 && b <= 70 { return b - 55 }
        if b >= 97 && b <= 102 { return b - 87 }
        return nil
    }
    var i = 0
    while i < bytes.count {
        if bytes[i] == 37 && i + 2 < bytes.count,
           let h = hexVal(bytes[i + 1]), let l = hexVal(bytes[i + 2])
        {
            out.append((h << 4) | l)
            i += 3
            continue
        }
        out.append(bytes[i])
        i += 1
    }
    return String(bytes: out, encoding: .utf8) ?? s
}

private func unreadUrlMatches(_ val: String?, validIds: Set<String>) -> Bool {
    guard let v = val else { return false }
    var cur = trimSvgWs(v)
    if cur.isEmpty || cssAsciiLower(cur) == "none" { return false }
    while !cur.isEmpty {
        let lower = cssAsciiLower(cur)
        guard let r = lower.range(of: "url(") else { return false }
        let urlStart = cur.index(cur.startIndex, offsetBy: lower.distance(from: lower.startIndex, to: r.lowerBound))
        let tail = String(cur[urlStart...])
        let rawUrl: String
        let nextCur: String
        if let sp = splitPaintUrl(tail) {
            rawUrl = trimSvgWs(sp.rawUrl)
            nextCur = sp.rest
        } else {
            let afterOpen = tail.index(tail.startIndex, offsetBy: 4)
            let rest = tail[afterOpen...]
            guard let closeIdx = rest.firstIndex(of: ")") else { return true }
            rawUrl = trimSvgWs(
                trimSvgWs(String(rest[..<closeIdx]))
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
            )
            nextCur = String(rest[rest.index(after: closeIdx)...])
        }
        if rawUrl.isEmpty {
            cur = nextCur
            continue
        }
        if rawUrl.hasPrefix("#") {
            let frag = String(rawUrl.dropFirst())
            if !frag.isEmpty && (validIds.contains(frag) || validIds.contains(unreadPercentDecode(frag))) {
                return true
            }
            cur = nextCur
            continue
        }
        guard let uid = linkFragmentId(rawUrl) else { return true }
        if validIds.contains(uid) || validIds.contains(unreadPercentDecode(uid)) { return true }
        cur = nextCur
    }
    return false
}

private func unreadFilterHasFunc(_ val: String?) -> Bool {
    guard let v = val else { return false }
    let filterFuncs = [
        "brightness(", "contrast(", "drop-shadow(", "grayscale(",
        "hue-rotate(", "invert(", "opacity(", "saturate(", "sepia(",
    ]
    let (tokens, _) = maskLayerTokens(v)
    for tok in tokens {
        let low = cssAsciiLower(tok)
        guard low.hasSuffix(")") else { continue }
        if low.hasPrefix("blur(") {
            let b = Array(low.utf8)
            let inner = trimSvgWs(String(decoding: b[5..<(b.count - 1)], as: UTF8.self))
            if inner.isEmpty { continue }
            if let num = Double(inner), num != 0.0 { continue }
            return true
        }
        if filterFuncs.contains(where: { low.hasPrefix($0) }) {
            return true
        }
    }
    return false
}

private let unreadWordSpacingUnits: Set<String> = [
    "", "%", "px", "pt", "pc", "in", "cm", "mm", "q",
    "em", "ex", "ch", "rem", "vw", "vh", "vmin", "vmax", "lh", "rlh", "ic", "cap",
]

private func unreadWordSpacingState(_ val: String?) -> Bool? {
    guard let v = val else { return nil }
    let low = cssAsciiLower(trimSvgWs(v))
    if low.isEmpty || low == "inherit" || low == "unset" || low == "revert" {
        return nil
    }
    if low == "normal" || low == "initial" {
        return false
    }
    if (low.hasPrefix("calc(") || low.hasPrefix("min(") || low.hasPrefix("max(") || low.hasPrefix("clamp("))
        && low.hasSuffix(")")
    {
        return true
    }
    let bytes = Array(low.utf8)
    let n = bytes.count
    var i = 0
    if i < n && (bytes[i] == 43 || bytes[i] == 45) { i += 1 }
    var dig = false
    while i < n && bytes[i] >= 48 && bytes[i] <= 57 { dig = true; i += 1 }
    if i < n && bytes[i] == 46 {
        i += 1
        while i < n && bytes[i] >= 48 && bytes[i] <= 57 { dig = true; i += 1 }
    }
    guard dig else { return nil }
    if i < n && bytes[i] == 101 {
        var j = i + 1
        if j < n && (bytes[j] == 43 || bytes[j] == 45) { j += 1 }
        if j < n && bytes[j] >= 48 && bytes[j] <= 57 {
            i = j
            while i < n && bytes[i] >= 48 && bytes[i] <= 57 { i += 1 }
        }
    }
    let unit = String(decoding: bytes[i..<n], as: UTF8.self)
    guard unreadWordSpacingUnits.contains(unit) else { return nil }
    guard let num = Double(String(decoding: bytes[0..<i], as: UTF8.self)), num.isFinite else { return nil }
    return num != 0.0
}

private func unreadTextHasWordSep(_ node: XMLElement, _ tag: String) -> Bool {
    guard let kids = node.children else { return false }
    var direct = ""
    var hasElemChildren = false
    for ch in kids {
        if ch.kind == .text, let s = ch.stringValue {
            direct += s
        } else if ch is XMLElement {
            hasElemChildren = true
        }
    }
    if direct.isEmpty { return false }
    if direct.contains("\u{00A0}") { return true }
    let s = (hasElemChildren || tag != "text") ? direct : trimSvgWs(direct)
    return s.utf8.contains { $0 == 32 || $0 == 9 || $0 == 10 || $0 == 13 || $0 == 12 }
}

private func unreadSplitTopLevelCommas(_ s: String) -> [String] {
    let bytes = Array(s.utf8)
    var parts: [String] = []
    var depth = 0
    var inQ: UInt8? = nil
    var start = 0
    var i = 0
    while i < bytes.count {
        let ch = bytes[i]
        if let q = inQ {
            if ch == 92 && i + 1 < bytes.count { i += 2; continue }
            if ch == q { inQ = nil }
        } else if ch == 39 || ch == 34 {
            inQ = ch
        } else if ch == 40 {
            depth += 1
        } else if ch == 41 {
            if depth > 0 { depth -= 1 }
        } else if ch == 44 && depth == 0 {
            parts.append(String(decoding: bytes[start..<i], as: UTF8.self))
            start = i + 1
        }
        i += 1
    }
    parts.append(String(decoding: bytes[start..<bytes.count], as: UTF8.self))
    return parts
}

private func unreadMaskHasEffect(_ raw: String, maskIds: Set<String>) -> Bool {
    let cssImgFuncs = [
        "linear-gradient(", "radial-gradient(", "conic-gradient(",
        "repeating-linear-gradient(", "repeating-radial-gradient(",
        "repeating-conic-gradient(", "image-set(", "cross-fade(", "element(",
    ]
    for layer in unreadSplitTopLevelCommas(raw) {
        let (tokens, _) = maskLayerTokens(layer)
        for tok in tokens {
            let low = cssAsciiLower(tok)
            if low == "none" || low == "initial" || low == "inherit" || low == "unset" || low == "revert" {
                continue
            }
            if cssImgFuncs.contains(where: { low.hasPrefix($0) }) {
                return true
            }
            if low.hasPrefix("url(") && tok.hasSuffix(")") {
                let b = Array(tok.utf8)
                var inner = trimSvgWs(String(decoding: b[4..<(b.count - 1)], as: UTF8.self))
                let ib = Array(inner.utf8)
                if ib.count >= 2 && ib[0] == ib[ib.count - 1] && (ib[0] == 39 || ib[0] == 34) {
                    inner = trimSvgWs(String(decoding: ib[1..<(ib.count - 1)], as: UTF8.self))
                }
                if inner.isEmpty { continue }
                if inner.hasPrefix("#") {
                    let frag = String(inner.dropFirst())
                    if !frag.isEmpty && (maskIds.contains(frag) || maskIds.contains(unreadPercentDecode(frag))) {
                        return true
                    }
                } else {
                    return true
                }
            }
        }
    }
    return false
}

private func unreadCollectDefs(
    _ root: XMLElement,
    patternIds: inout Set<String>,
    gradientIds: inout Set<String>,
    clipIds: inout Set<String>,
    maskIds: inout Set<String>,
    filterIds: inout Set<String>,
    markerIds: inout Set<String>,
    byId: inout [String: XMLElement]
) -> Int {
    var stack: [XMLElement] = [root]
    var count = 0
    while let node = stack.popLast() {
        count += 1
        if let id = node.attribute(forName: "id")?.stringValue, !id.isEmpty, byId[id] == nil {
            byId[id] = node
            let t = node.localName ?? node.name ?? ""
            if t == "pattern" {
                patternIds.insert(id)
            } else if t == "linearGradient" || t == "radialGradient" {
                gradientIds.insert(id)
            } else if t == "clipPath" {
                clipIds.insert(id)
            } else if t == "mask" {
                maskIds.insert(id)
            } else if t == "filter" {
                filterIds.insert(id)
            } else if t == "marker" {
                markerIds.insert(id)
            }
        }
        if let children = node.children {
            for child in children.reversed() {
                if let el = child as? XMLElement {
                    stack.append(el)
                }
            }
        }
    }
    return count
}


private struct UnreadTextCtx: Hashable {
    var dispNone: Bool = false
    var opZero: Bool = false
    var visHidden: Bool = false
    var vertWm: Bool = false
    var dirRtl: Bool = false
    var anchor: UInt8 = 0 // 0=start, 1=middle, 2=end
    var keepWs: Bool = false
    var hasDecor: Bool = false
    var hasDomBl: Bool = false
    var hasDir: Bool = false
    var paintStroke: Bool = false
    var isolated: Bool = false
    var hasFill: Bool = true
    var hasStroke: Bool = false
    var swPos: Bool = true
    var hasStrike: Bool = false
    var styledDecor: Bool = false
    var tdsNonDefault: Bool = false
    var tdtNonDefault: Bool = false
    var fsZero: Bool = false
    var daLong: Bool = false
    var tfMask: UInt32 = 0
    var shapeRend: Bool = false
}

private func unreadHasLineThrough(_ raw: String?) -> Bool {
    guard let raw else { return false }
    for tok in splitSvgWs(cssAsciiLower(raw)) {
        if tok == "line-through" {
            return true
        }
    }
    return false
}

private func unreadPaintOrderUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty || low == "inherit" || low == "unset" || low == "revert" { return inherited }
    if low == "initial" { return false }
    guard let norm = normalizeCssPaintOrder(low) else { return inherited }
    return norm == "stroke"
}

private func unreadTdsNonDefault(_ raw: String?, _ parentNonDefault: Bool) -> Bool {
    guard let raw else { return false }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low == "inherit" { return parentNonDefault }
    return low == "double" || low == "dotted" || low == "dashed" || low == "wavy"
}

private func unreadTdtNonDefault(_ raw: String?, _ parentNonDefault: Bool) -> Bool {
    guard let raw else { return false }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low == "inherit" { return parentNonDefault }
    if low.isEmpty || low == "auto" || low == "initial" || low == "unset" || low == "revert" { return false }
    return isValidCssDecorationThickness(low, isCss: true)
}

private func unreadFillActiveUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty || low == "inherit" || low == "unset" || low == "revert" { return inherited }
    return low != "none" && low != "transparent"
}

private func unreadStrokeActiveUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty || low == "inherit" || low == "unset" || low == "revert" { return inherited }
    return low != "none" && low != "initial" && low != "transparent"
}

private func unreadStrokeWPosUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    let low = cssAsciiLower(trimSvgWs(raw))
    if low.isEmpty || low == "inherit" || low == "unset" || low == "revert" { return inherited }
    if low == "initial" { return true }
    if let (v, _) = unreadParseLen(low) {
        if v < 0.0 { return inherited }
        return v > 0.0
    }
    return true
}

private struct UnreadRefKey: Hashable {
    let tid: String
    let effWs: Bool
    let nowInText: Bool
    let tctx: UnreadTextCtx
}

private func unreadParseLen(_ raw: String?) -> (Double, String)? {
    guard let raw else { return nil }
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    let bytes = Array(s.utf8)
    let n = bytes.count
    var i = 0
    if i < n && (bytes[i] == 0x2B || bytes[i] == 0x2D) { i += 1 }
    var dig = false
    while i < n && bytes[i] >= 0x30 && bytes[i] <= 0x39 {
        dig = true
        i += 1
    }
    if i < n && bytes[i] == 0x2E {
        i += 1
        while i < n && bytes[i] >= 0x30 && bytes[i] <= 0x39 {
            dig = true
            i += 1
        }
    }
    if !dig { return nil }
    if i < n && (bytes[i] == 0x65 || bytes[i] == 0x45) {
        var j = i + 1
        if j < n && (bytes[j] == 0x2B || bytes[j] == 0x2D) { j += 1 }
        var k = j
        while k < n && bytes[k] >= 0x30 && bytes[k] <= 0x39 { k += 1 }
        if k > j { i = k }
    }
    let numStr = String(decoding: bytes[..<i], as: UTF8.self)
    let unit = cssAsciiLower(String(decoding: bytes[i...], as: UTF8.self))
    switch unit {
    case "", "px", "pt", "pc", "mm", "cm", "in", "q", "em", "ex", "rem", "ch", "%",
         "vw", "vh", "vmin", "vmax":
        break
    default:
        return nil
    }
    guard let v = Double(numStr), v.isFinite else { return nil }
    return (v, unit)
}

private func unreadParseLenList(_ raw: String?) -> [(Double, String)] {
    guard let raw, let toks = splitCommaWsp(raw) else { return [] }
    var out: [(Double, String)] = []
    for tok in toks {
        guard let p = unreadParseLen(tok) else { return [] }
        out.append(p)
    }
    return out
}

private func unreadSameLen(_ a: (Double, String), _ b: (Double, String)) -> Bool {
    let uEq = a.1 == b.1 || ((a.1.isEmpty || a.1 == "px") && (b.1.isEmpty || b.1 == "px"))
    return uEq && abs(a.0 - b.0) <= 1e-6
}

private func unreadStripImportant(_ raw: String) -> String {
    let s = trimSvgWs(raw)
    if s.count >= 9 && cssAsciiLower(String(s.suffix(9))) == "important" {
        let pre = trimSvgWs(String(s.dropLast(9)))
        if pre.hasSuffix("!") {
            return trimSvgWs(String(pre.dropLast()))
        }
    }
    return s
}

private func unreadOpacityIsZero(_ raw: String?) -> Bool {
    guard let raw else { return false }
    let s = trimSvgWs(raw)
    if s.isEmpty { return false }
    let num = s.hasSuffix("%") ? String(s.dropLast()) : s
    guard let v = Double(num), v.isFinite else { return false }
    return v <= 0.0
}

private func unreadVisUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    switch cssAsciiLower(trimSvgWs(raw)) {
    case "hidden", "collapse": return true
    case "visible", "initial": return false
    default: return inherited
    }
}

private func unreadWmUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    switch cssAsciiLower(trimSvgWs(raw)) {
    case "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr", "tb", "tb-rl": return true
    case "horizontal-tb", "lr", "lr-tb", "rl", "rl-tb", "initial": return false
    default: return inherited
    }
}

private func unreadDirUpdate(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    switch cssAsciiLower(trimSvgWs(raw)) {
    case "rtl": return true
    case "ltr", "initial": return false
    default: return inherited
    }
}

private func unreadAnchorUpdate(_ raw: String?, _ inherited: UInt8) -> UInt8 {
    guard let raw else { return inherited }
    switch cssAsciiLower(trimSvgWs(raw)) {
    case "start", "initial": return 0
    case "middle": return 1
    case "end": return 2
    default: return inherited
    }
}

private func unreadParseWsKw(_ raw: String) -> Bool? {
    switch cssAsciiLower(trimSvgWs(raw)) {
    case "pre", "pre-wrap", "break-spaces": return true
    case "normal", "nowrap", "pre-line", "initial": return false
    default: return nil
    }
}

private func unreadKeepWsUpdate(_ node: XMLElement, _ inherited: Bool, _ inText: Bool) -> Bool {
    let tag = node.localName ?? node.name ?? ""
    if tag == "text" || tag == "tspan" || tag == "textPath" || (tag == "a" && inText) {
        if let st = node.attribute(forName: "style")?.stringValue {
            var impRes: Bool? = nil
            var normRes: Bool? = nil
            for item in splitCssDeclarations(st) {
                if let idx = item.firstIndex(of: ":") {
                    let k = cssAsciiLower(trimSvgWs(String(item[..<idx])))
                    if k == "white-space" {
                        let vt = trimSvgWs(String(item[item.index(after: idx)...]))
                        let stripped = unreadStripImportant(vt)
                        let isImp = stripped != vt
                        if let parsed = unreadParseWsKw(stripped) {
                            if isImp { impRes = parsed } else { normRes = parsed }
                        }
                    }
                }
            }
            if let r = impRes { return r }
            if let r = normRes { return r }
        }
        if let w = node.attribute(forName: "white-space")?.stringValue,
           let parsed = unreadParseWsKw(unreadStripImportant(w)) {
            return parsed
        }
    }
    if let xs = node.attribute(forName: "xml:space")?.stringValue {
        switch cssAsciiLower(trimSvgWs(xs)) {
        case "preserve": return true
        case "default": return false
        default: break
        }
    }
    return inherited
}

private func unreadHasDecor(_ raw: String?) -> Bool {
    guard let raw else { return false }
    for tok in splitSvgWs(cssAsciiLower(raw)) {
        if tok == "underline" || tok == "overline" || tok == "line-through" {
            return true
        }
    }
    return false
}

private func unreadDasharrayIsLong(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    let s = trimSvgWs(raw)
    let low = cssAsciiLower(s)
    if low.isEmpty || low == "inherit" || low == "unset" || low == "revert" { return inherited }
    if low == "none" || low == "initial" { return false }
    guard let toks = splitCommaWsp(s) else { return false }
    var parsed: [(Double, String)] = []
    parsed.reserveCapacity(toks.count)
    for tok in toks {
        guard let lv = unreadParseLen(tok), lv.0 >= 0.0 else { return false }
        parsed.append(lv)
    }
    let n = parsed.count
    if n <= 6 || !parsed.contains(where: { $0.0 > 0.0 }) { return false }
    let eff = (n % 2 == 0) ? parsed : (parsed + parsed)
    let effLen = eff.count
    for p in 1...6 {
        let cand = Array(parsed[0..<p])
        let cyc = (p % 2 == 0) ? cand : (cand + cand)
        let c = cyc.count
        if effLen % c == 0 && (0..<effLen).allSatisfy({ unreadSameLen(eff[$0], cyc[$0 % c]) }) {
            return false
        }
    }
    return true
}

private func unreadOpacityIsPartial(_ raw: String?) -> Bool {
    guard let raw else { return false }
    let s = trimSvgWs(raw)
    if s.isEmpty { return false }
    guard let v = parseCssAlpha(s) else { return false }
    return v > 0.0 && v < 1.0
}

private func unreadFsIsZero(_ raw: String?, _ inherited: Bool) -> Bool {
    guard let raw else { return inherited }
    let s = cssAsciiLower(trimSvgWs(raw))
    if s.isEmpty || s == "inherit" || s == "unset" || s == "revert" { return inherited }
    guard let parsed = unreadParseLen(s) else { return false }
    if parsed.0 < 0.0 { return inherited }
    return parsed.0 == 0.0
}

private func unreadIsCombiningMarkScalar(_ sc: UnicodeScalar) -> Bool {
    let cp = sc.value
    return (0x0300...0x036F).contains(cp)
        || (0x0483...0x0489).contains(cp)
        || (0x0591...0x05BD).contains(cp)
        || cp == 0x05BF || cp == 0x05C1 || cp == 0x05C2 || cp == 0x05C4 || cp == 0x05C5 || cp == 0x05C7
        || (0x0610...0x061A).contains(cp)
        || (0x064B...0x065F).contains(cp)
        || cp == 0x0670
        || (0x06D6...0x06ED).contains(cp)
        || (0x1AB0...0x1AFF).contains(cp)
        || (0x1DC0...0x1DFF).contains(cp)
        || (0x20D0...0x20FF).contains(cp)
        || (0xFE20...0xFE2F).contains(cp)
}

private func unreadBidiOverrideUpdate(_ raw: String?, _ effectiveRtl: Bool, _ inherited: UInt8) -> UInt8 {
    guard let raw else { return inherited }
    switch cssAsciiLower(trimSvgWs(raw)) {
    case "bidi-override", "isolate-override": return effectiveRtl ? 2 : 1
    case "plaintext": return 3
    case "embed", "isolate": return 0
    default: return inherited
    }
}

private func unreadIsRtlScalar(_ sc: UnicodeScalar) -> Bool {
    let cp = sc.value
    return (0x0590...0x08FF).contains(cp)
        || (0xFB1D...0xFDFF).contains(cp)
        || (0xFE70...0xFEFF).contains(cp)
        || (0x10800...0x10FFF).contains(cp)
        || (0x1E800...0x1EFFF).contains(cp)
}

private func unreadIsLtrScalar(_ sc: UnicodeScalar) -> Bool {
    let cp = sc.value
    return (0x0041...0x005A).contains(cp)
        || (0x0061...0x007A).contains(cp)
        || ((0x00C0...0x02AF).contains(cp) && cp != 0x00D7 && cp != 0x00F7)
        || (0x0370...0x058F).contains(cp)
        || (0x0900...0x1FFF).contains(cp)
        || (0x3040...0xD7FF).contains(cp)
}

private struct UnreadTextNodeMeta {
    var parent: Int?
    var tag: String
    var inTp: Bool
    var vertWm: Bool
    var dirRtl: Bool
    var bidiOv: UInt8 // 0=none, 1=ltr, 2=rtl, 3=plaintext
    var anchor: UInt8
    var hasDecor: Bool
    var visHasDecor: Bool = false
    var opLt1: Bool = false
    var daLong: Bool = false
    var tfMask: UInt32 = 0
    var hasOutline: Bool = false
    var po: Bool
    var hasFill: Bool
    var hasStroke: Bool
    var hasStrike: Bool
    var styledDecor: Bool
    var posX: [(Double, String)]
    var posY: [(Double, String)]
    var posDx: [(Double, String)]
    var posDy: [(Double, String)]
    var tl: (Double, String)?
    var laGlyphs: Bool
    var firstI: Int? = nil
    var lastI: Int = 0
    var lastVisNonWsI: Int? = nil
    var visNonWs: Int = 0
}

private func unreadScanText(
    _ textNode: XMLElement,
    _ ctx: UnreadTextCtx,
    found: inout Set<String>
) {
    let ours = !(ctx.visHidden || ctx.hasDomBl || ctx.hasDir || ctx.paintStroke) && isOurText(textNode)
    var nodesMeta: [UnreadTextNodeMeta] = []
    var rawChars: [(UnicodeScalar, Int, Bool, Bool)] = []

    struct WalkFrame {
        let el: XMLElement
        let parent: Int?
        let isRoot: Bool
        var inTp: Bool
        var vh: Bool
        var oz: Bool
        var opLt1: Bool
        var fsz: Bool
        var dal: Bool
        var tfm: UInt32
        var wm: Bool
        var dr: Bool
        var bov: UInt8
        var anc: UInt8
        var kws: Bool
        var hdec: Bool
        var po: Bool
        var hf: Bool
        var hs: Bool
        var sw: Bool
        var hst: Bool
        var sdec: Bool
        var etds: Bool
        var etdt: Bool
        var entered: Bool = false
        var nid: Int = 0
        var kids: [XMLNode] = []
        var cidx: Int = 0
    }

    var stack: [WalkFrame] = [WalkFrame(
        el: textNode, parent: nil, isRoot: true, inTp: false,
        vh: ctx.visHidden, oz: false, opLt1: false, fsz: ctx.fsZero, dal: ctx.daLong, tfm: ctx.tfMask,
        wm: ctx.vertWm, dr: ctx.dirRtl,
        bov: 0, anc: ctx.anchor, kws: ctx.keepWs, hdec: ctx.hasDecor,
        po: ctx.paintStroke, hf: ctx.hasFill, hs: ctx.hasStroke, sw: ctx.swPos,
        hst: ctx.hasStrike, sdec: ctx.styledDecor, etds: ctx.tdsNonDefault, etdt: ctx.tdtNonDefault
    )]

    while !stack.isEmpty {
        let topIdx = stack.count - 1
        if !stack[topIdx].entered {
            stack[topIdx].entered = true
            let el = stack[topIdx].el
            let tag = el.localName ?? el.name ?? ""
            guard tag == "text" || tag == "tspan" || tag == "textPath" || tag == "a" else {
                stack.removeLast()
                continue
            }
            if let d = el.attribute(forName: "display")?.stringValue, cssAsciiLower(trimSvgWs(d)) == "none" {
                stack.removeLast()
                continue
            }
            if !stack[topIdx].isRoot {
                stack[topIdx].vh = unreadVisUpdate(el.attribute(forName: "visibility")?.stringValue, stack[topIdx].vh)
                stack[topIdx].oz = stack[topIdx].oz || unreadOpacityIsZero(el.attribute(forName: "opacity")?.stringValue)
                stack[topIdx].opLt1 = stack[topIdx].opLt1 || unreadOpacityIsPartial(el.attribute(forName: "opacity")?.stringValue)
                stack[topIdx].fsz = unreadFsIsZero(el.attribute(forName: "font-size")?.stringValue, stack[topIdx].fsz)
                stack[topIdx].wm = stack[topIdx].wm
                    || unreadWmUpdate(el.attribute(forName: "writing-mode")?.stringValue, stack[topIdx].wm)
                stack[topIdx].dr = unreadDirUpdate(el.attribute(forName: "direction")?.stringValue, stack[topIdx].dr)
                stack[topIdx].anc = unreadAnchorUpdate(el.attribute(forName: "text-anchor")?.stringValue, stack[topIdx].anc)
                stack[topIdx].kws = unreadKeepWsUpdate(el, stack[topIdx].kws, true)
                let tdRaw = el.attribute(forName: "text-decoration")?.stringValue
                let ownDec = unreadHasDecor(tdRaw)
                stack[topIdx].hdec = stack[topIdx].hdec || ownDec
                stack[topIdx].hst = stack[topIdx].hst || unreadHasLineThrough(tdRaw)
                stack[topIdx].etds = unreadTdsNonDefault(el.attribute(forName: "text-decoration-style")?.stringValue, stack[topIdx].etds)
                stack[topIdx].etdt = unreadTdtNonDefault(el.attribute(forName: "text-decoration-thickness")?.stringValue, stack[topIdx].etdt)
                if ownDec && (stack[topIdx].etds || stack[topIdx].etdt) {
                    stack[topIdx].sdec = true
                }
                stack[topIdx].po = unreadPaintOrderUpdate(el.attribute(forName: "paint-order")?.stringValue, stack[topIdx].po)
                stack[topIdx].hf = unreadFillActiveUpdate(el.attribute(forName: "fill")?.stringValue, stack[topIdx].hf)
                stack[topIdx].hs = unreadStrokeActiveUpdate(el.attribute(forName: "stroke")?.stringValue, stack[topIdx].hs)
                stack[topIdx].sw = unreadStrokeWPosUpdate(el.attribute(forName: "stroke-width")?.stringValue, stack[topIdx].sw)
                stack[topIdx].dal = unreadDasharrayIsLong(el.attribute(forName: "stroke-dasharray")?.stringValue, stack[topIdx].dal)
                stack[topIdx].tfm = unreadUpdateTextFeatMask(el, stack[topIdx].tfm)
            }
            stack[topIdx].bov = unreadBidiOverrideUpdate(el.attribute(forName: "unicode-bidi")?.stringValue, stack[topIdx].dr, stack[topIdx].bov)
            stack[topIdx].inTp = stack[topIdx].inTp || tag == "textPath"
            let nid = nodesMeta.count
            stack[topIdx].nid = nid
            let isPos = tag == "text" || tag == "tspan"
            let isTl = tag == "text" || tag == "tspan" || tag == "textPath"
            let posX = isPos ? unreadParseLenList(el.attribute(forName: "x")?.stringValue) : []
            let posY = isPos ? unreadParseLenList(el.attribute(forName: "y")?.stringValue) : []
            let posDx = isPos ? unreadParseLenList(el.attribute(forName: "dx")?.stringValue) : []
            let posDy = isPos ? unreadParseLenList(el.attribute(forName: "dy")?.stringValue) : []
            let tl = isTl ? unreadParseLen(el.attribute(forName: "textLength")?.stringValue) : nil
            let laGlyphs = isTl && (el.attribute(forName: "lengthAdjust")?.stringValue.map { trimSvgWs($0) == "spacingAndGlyphs" } ?? false)
            nodesMeta.append(UnreadTextNodeMeta(
                parent: stack[topIdx].parent, tag: tag, inTp: stack[topIdx].inTp,
                vertWm: stack[topIdx].wm, dirRtl: stack[topIdx].dr, bidiOv: stack[topIdx].bov,
                anchor: stack[topIdx].anc, hasDecor: stack[topIdx].hdec,
                visHasDecor: false, opLt1: stack[topIdx].opLt1, daLong: stack[topIdx].dal, tfMask: stack[topIdx].tfm,
                hasOutline: !stack[topIdx].isRoot && (tag == "tspan" || tag == "textPath" || tag == "a") && unreadOutlineIsVisible(el),
                po: stack[topIdx].po, hasFill: stack[topIdx].hf,
                hasStroke: stack[topIdx].hs && stack[topIdx].sw,
                hasStrike: stack[topIdx].hst, styledDecor: stack[topIdx].sdec,
                posX: posX, posY: posY, posDx: posDx, posDy: posDy,
                tl: tl, laGlyphs: laGlyphs
            ))
            stack[topIdx].kids = el.children ?? []
        } else if stack[topIdx].cidx < stack[topIdx].kids.count {
            let ch = stack[topIdx].kids[stack[topIdx].cidx]
            stack[topIdx].cidx += 1
            // The mark before a gap is ours, and no letter of the file.
            if ch.kind == .text, let s = ch.stringValue?.replacingOccurrences(of: svgGapMark, with: "") {
                let curVis = !stack[topIdx].vh && !stack[topIdx].oz && !stack[topIdx].fsz
                let nid = stack[topIdx].nid
                let kws = stack[topIdx].kws
                for sc in s.unicodeScalars {
                    rawChars.append((sc, nid, curVis, kws))
                }
            } else if let sub = ch as? XMLElement {
                let f = stack[topIdx]
                stack.append(WalkFrame(
                    el: sub, parent: f.nid, isRoot: false, inTp: f.inTp,
                    vh: f.vh, oz: f.oz, opLt1: f.opLt1, fsz: f.fsz, dal: f.dal, tfm: f.tfm,
                    wm: f.wm, dr: f.dr,
                    bov: f.bov, anc: f.anc, kws: f.kws, hdec: f.hdec,
                    po: f.po, hf: f.hf, hs: f.hs, sw: f.sw,
                    hst: f.hst, sdec: f.sdec, etds: f.etds, etdt: f.etdt
                ))
            }
        } else {
            stack.removeLast()
        }
    }

    func isAsciiWs(_ sc: UnicodeScalar) -> Bool {
        sc == " " || sc == "\t" || sc == "\n" || sc == "\r"
    }

    var chars: [(UnicodeScalar, Int, Bool, Bool)] = []
    chars.reserveCapacity(rawChars.count)
    var afterSp = false
    for (sc, lnid, vis, kws) in rawChars {
        if kws {
            chars.append((sc, lnid, vis, true))
            afterSp = false
        } else if isAsciiWs(sc) {
            if !afterSp {
                chars.append((" ", lnid, vis, false))
                afterSp = true
            }
        } else {
            chars.append((sc, lnid, vis, false))
            afterSp = false
        }
    }
    var startIdx = 0
    while startIdx < chars.count && !chars[startIdx].3 && chars[startIdx].0 == " " {
        startIdx += 1
    }
    if startIdx > 0 { chars.removeFirst(startIdx) }
    while let last = chars.last, !last.3 && last.0 == " " {
        chars.removeLast()
    }
    if chars.isEmpty { return }

    let nChars = chars.count
    var rtlOvTotal = 0
    var rtlOvVisNonWs = 0
    var ltrOvTotal = 0
    var ltrOvVisNonWs = 0
    var ltrOvHasRtlScript = false
    var poSeenStroke = false
    var poSeenNormal = false
    var poDiffPainted = false
    var anyVisFill = false
    var anyVisStroke = false
    var anyVisStrike = false

    for (idx, (sc, lnid, vis, _)) in chars.enumerated() {
        let nonWs = !isAsciiWs(sc)
        if nodesMeta[lnid].firstI == nil { nodesMeta[lnid].firstI = idx }
        nodesMeta[lnid].lastI = idx
        if vis {
            if nodesMeta[lnid].hasOutline { found.insert("css_box") }
            if nodesMeta[lnid].hasDecor { nodesMeta[lnid].visHasDecor = true }
            if nodesMeta[lnid].opLt1 && (nodesMeta[lnid].hasFill || nodesMeta[lnid].hasStroke) && (nonWs || nodesMeta[lnid].hasDecor) {
                found.insert("blending")
            }
            if nonWs {
                nodesMeta[lnid].visNonWs += 1
                nodesMeta[lnid].lastVisNonWsI = idx
                if nodesMeta[lnid].vertWm { found.insert("vertical_text") }
                if nodesMeta[lnid].tfMask != 0 && (nodesMeta[lnid].hasFill || nodesMeta[lnid].hasStroke) {
                    found.insert("text_features")
                }
                if nodesMeta[lnid].styledDecor { found.insert("text_line_style") }
                if nodesMeta[lnid].po { poSeenStroke = true } else { poSeenNormal = true }
                if nodesMeta[lnid].hasFill { anyVisFill = true }
                if nodesMeta[lnid].hasStroke {
                    anyVisStroke = true
                    if nodesMeta[lnid].daLong { found.insert("long_dash_list") }
                }
                if nodesMeta[lnid].hasStrike { anyVisStrike = true }
                if nodesMeta[lnid].po != ctx.paintStroke && nodesMeta[lnid].hasFill && nodesMeta[lnid].hasStroke {
                    poDiffPainted = true
                }
            }
        }
        let bov = nodesMeta[lnid].bidiOv
        if bov == 2 {
            rtlOvTotal += 1
            if vis && nonWs { rtlOvVisNonWs += 1 }
        } else if bov == 1 {
            ltrOvTotal += 1
            if vis && nonWs { ltrOvVisNonWs += 1 }
            if unreadIsRtlScalar(sc) { ltrOvHasRtlScript = true }
        }
    }
    if poSeenStroke && poSeenNormal && poDiffPainted {
        found.insert("paint_order")
    } else if poSeenStroke && !poSeenNormal && anyVisFill && anyVisStroke && anyVisStrike {
        found.insert("paint_order")
    }
    if rtlOvTotal >= 2 && rtlOvVisNonWs >= 1 { found.insert("letter_order") }
    if ltrOvTotal >= 2 && ltrOvVisNonWs >= 1 && ltrOvHasRtlScript { found.insert("letter_order") }

    if nodesMeta.count > 1 {
        for nid in stride(from: nodesMeta.count - 1, through: 1, by: -1) {
            guard let fi = nodesMeta[nid].firstI, let pid = nodesMeta[nid].parent else { continue }
            let li = nodesMeta[nid].lastI
            let lvnw = nodesMeta[nid].lastVisNonWsI
            let vhd = nodesMeta[nid].visHasDecor
            let vnw = nodesMeta[nid].visNonWs
            if nodesMeta[pid].firstI == nil || fi < nodesMeta[pid].firstI! {
                nodesMeta[pid].firstI = fi
            }
            if nodesMeta[pid].lastI < li {
                nodesMeta[pid].lastI = li
            }
            if let lv = lvnw {
                if nodesMeta[pid].lastVisNonWsI == nil || lv > nodesMeta[pid].lastVisNonWsI! {
                    nodesMeta[pid].lastVisNonWsI = lv
                }
            }
            if vhd { nodesMeta[pid].visHasDecor = true }
            nodesMeta[pid].visNonWs += vnw
        }
    }

    var startsX = Array(repeating: false, count: nChars)
    startsX[0] = true
    var startsY = Array(repeating: false, count: nChars)
    startsY[0] = true
    var hasMulti = [false, false, false, false]
    for m in nodesMeta {
        if (m.tag == "text" || m.tag == "tspan"), let fi = m.firstI {
            if m.posX.count >= 2 { hasMulti[0] = true }
            if m.posY.count >= 2 { hasMulti[1] = true }
            if m.posDx.count >= 2 { hasMulti[2] = true }
            if m.posDy.count >= 2 { hasMulti[3] = true }
            if m.tag == "tspan" && !m.inTp {
                if !m.posX.isEmpty { startsX[fi] = true }
                if !m.posY.isEmpty { startsY[fi] = true }
            }
        }
    }

    var chunkId = Array(repeating: 0, count: nChars)
    var lineStartAt = Array(repeating: 0, count: nChars)
    var chunkFirstVnw: [Int?] = []
    var chunkLastVnw: [Int?] = []
    // (hasRtlDir, hasRtlCh, hasLtrOrDig, firstNonwsNeutral, lastNonwsNeutral, ptFirstStrong)
    var chunkRtlInfo: [(Bool, Bool, Bool, Bool, Bool, Int8)] = []
    var curLineStart = 0
    for (idx, (sc, lnid, vis, _)) in chars.enumerated() {
        if startsX[idx] {
            curLineStart = idx
            chunkFirstVnw.append(nil)
            chunkLastVnw.append(nil)
            chunkRtlInfo.append((false, false, false, false, false, 0))
        }
        let cid = chunkFirstVnw.count - 1
        chunkId[idx] = cid
        lineStartAt[idx] = curLineStart
        if vis && !isAsciiWs(sc) {
            if chunkFirstVnw[cid] == nil { chunkFirstVnw[cid] = idx }
            chunkLastVnw[cid] = idx
            if !unreadIsCombiningMarkScalar(sc) {
                let isR = unreadIsRtlScalar(sc)
                let isLtrStrong = unreadIsLtrScalar(sc)
                let isL = isLtrStrong || (sc.value >= 0x30 && sc.value <= 0x39)
                if nodesMeta[lnid].bidiOv == 3 {
                    if chunkRtlInfo[cid].5 == 0 {
                        if isR {
                            chunkRtlInfo[cid].5 = 1
                        } else if isLtrStrong {
                            chunkRtlInfo[cid].5 = -1
                        }
                    }
                    if chunkRtlInfo[cid].5 == 1 {
                        chunkRtlInfo[cid].0 = true
                    }
                } else if nodesMeta[lnid].dirRtl {
                    chunkRtlInfo[cid].0 = true
                }
                let isNeut = !isR && !isL
                if !chunkRtlInfo[cid].1 && !chunkRtlInfo[cid].2 && !chunkRtlInfo[cid].3 && !chunkRtlInfo[cid].4 {
                    chunkRtlInfo[cid].3 = isNeut
                }
                chunkRtlInfo[cid].4 = isNeut
                if isR { chunkRtlInfo[cid].1 = true }
                if isL { chunkRtlInfo[cid].2 = true }
            }
        }
    }
    for (hasRtlDir, hasRtlCh, hasLtrOrDig, firstNeut, lastNeut, _) in chunkRtlInfo {
        if hasRtlDir
            && ((hasRtlCh && hasLtrOrDig)
                || ((hasRtlCh || hasLtrOrDig) && (firstNeut || lastNeut)))
        {
            found.insert("letter_order")
        }
    }

    func anchorResetsChunk(_ mNode: UnreadTextNodeMeta, _ sIdx: Int) -> Bool {
        let lsLeaf = nodesMeta[chars[lineStartAt[sIdx]].1]
        let curLeaf = nodesMeta[chars[sIdx].1]
        return mNode.anchor != 0 || mNode.dirRtl
            || lsLeaf.anchor != 0 || lsLeaf.dirRtl
            || curLeaf.anchor != 0 || curLeaf.dirRtl
    }

    for m in nodesMeta {
        if let tl = m.tl, tl.0 > 0.0, let fi = m.firstI {
            let li = m.lastI
            let totalInM = li - fi + 1
            if m.visNonWs >= 1 {
                if m.laGlyphs {
                    found.insert("text_length")
                } else if totalInM >= 2
                    && (m.visNonWs >= 2
                        || (m.lastVisNonWsI.map { $0 > fi } ?? false)
                        || m.visHasDecor
                        || m.anchor != 0
                        || m.dirRtl)
                {
                    found.insert("text_length")
                }
            } else if m.laGlyphs || totalInM >= 2 {
                let cidEnd = chunkId[li]
                let cidStart = chunkId[fi]
                if (chunkLastVnw[cidEnd].map { $0 > li } ?? false)
                    || ((chunkFirstVnw[cidStart].map { $0 < fi } ?? false)
                        && anchorResetsChunk(m, fi))
                {
                    found.insert("text_length")
                }
            }
        }
    }

    var hasVisX = Array(repeating: false, count: nChars)
    var hasVisY = Array(repeating: false, count: nChars)
    var nextVisX = false
    var nextVisY = false
    for j in stride(from: nChars - 1, through: 0, by: -1) {
        var visJ = false
        if chars[j].2 {
            let leaf = nodesMeta[chars[j].1]
            if !isAsciiWs(chars[j].0) || leaf.hasDecor
                || (chunkFirstVnw[chunkId[j]] != nil && anchorResetsChunk(leaf, j))
            {
                visJ = true
            }
        }
        let vx = visJ || nextVisX
        let vy = visJ || nextVisY
        hasVisX[j] = vx
        hasVisY[j] = vy
        nextVisX = startsX[j] ? false : vx
        nextVisY = startsY[j] ? false : vy
    }

    func posOf(_ m: UnreadTextNodeMeta, _ pIdx: Int) -> [(Double, String)] {
        switch pIdx {
        case 0: return m.posX
        case 1: return m.posY
        case 2: return m.posDx
        default: return m.posDy
        }
    }

    for pIdx in 0..<4 {
        if !hasMulti[pIdx] { continue }
        var owner: [(Int, (Double, String))?] = Array(repeating: nil, count: nChars)
        for (nid, m) in nodesMeta.enumerated() {
            guard (m.tag == "text" || m.tag == "tspan"), let fi = m.firstI else { continue }
            let vals = posOf(m, pIdx)
            if vals.isEmpty { continue }
            for (k, val) in vals.enumerated() {
                let idx = fi + k
                if idx > m.lastI { break }
                owner[idx] = (nid, val)
            }
        }
        var prevEffY: [(Double, String)?] = []
        var prevYHasDy: [Bool] = []
        if pIdx == 1 {
            var dyOwner: [(Double, String)?] = Array(repeating: nil, count: nChars)
            for m in nodesMeta {
                guard (m.tag == "text" || m.tag == "tspan"), let fi = m.firstI else { continue }
                if m.posDy.isEmpty { continue }
                for (k, val) in m.posDy.enumerated() {
                    let idx = fi + k
                    if idx > m.lastI { break }
                    dyOwner[idx] = val
                }
            }
            prevEffY = Array(repeating: nil, count: nChars)
            prevYHasDy = Array(repeating: false, count: nChars)
            var curY: (Double, String)? = nil
            var curYDy = false
            for idx in 0..<nChars {
                prevEffY[idx] = curY
                prevYHasDy[idx] = curYDy
                if let (_, val) = owner[idx] {
                    curY = val
                    curYDy = false
                }
                if let dv = dyOwner[idx], abs(dv.0) > 1e-6 {
                    curYDy = true
                }
            }
        }
        let resetArr = (pIdx == 0 || pIdx == 2) ? startsX : startsY
        let hasVisArr = (pIdx == 0 || pIdx == 2) ? hasVisX : hasVisY
        for (nid, m) in nodesMeta.enumerated() {
            guard (m.tag == "text" || m.tag == "tspan"), let fi = m.firstI else { continue }
            let vals = posOf(m, pIdx)
            if vals.count < 2 { continue }
            for k in 1..<vals.count {
                let idx = fi + k
                if idx > m.lastI { break }
                guard let ow = owner[idx], ow.0 == nid else { continue }
                if unreadIsCombiningMarkScalar(chars[idx].0)
                    && (pIdx == 0
                        || pIdx == 1
                        || idx + 1 >= nChars
                        || resetArr[idx + 1]
                        || !hasVisArr[idx + 1])
                {
                    continue
                }
                if !hasVisArr[idx] { continue }
                if pIdx == 0 {
                    found.insert("text_places")
                } else if pIdx == 1 {
                    if nodesMeta[chars[idx].1].inTp { continue }
                    let diffY: Bool = if let pv = prevEffY[idx] {
                        !unreadSameLen(vals[k], pv)
                    } else {
                        !unreadSameLen(vals[k], vals[0])
                    }
                    if diffY
                        || prevYHasDy[idx]
                        || (!m.inTp && hasVisX[idx] && anchorResetsChunk(m, idx))
                    {
                        found.insert("text_places")
                    }
                } else if abs(vals[k].0) > 1e-6 {
                    found.insert("text_places")
                }
            }
        }
    }

    for m in nodesMeta {
        guard m.tag == "tspan", let s = m.firstI else { continue }
        if m.inTp && !m.posX.isEmpty && s > 0 && nodesMeta[chars[s - 1].1].inTp {
            if hasVisX[s] { found.insert("text_places") }
        }
        if m.posDx.isEmpty || abs(m.posDx[0].0) <= 1e-6 { continue }
        if startsX[s] { continue }
        if ours && !m.inTp && m.posDx.count == 1 && m.posDx[0].1 == "em" { continue }
        if hasVisX[s] { found.insert("text_places") }
    }

    for m in nodesMeta {
        guard m.tag == "tspan" && !m.inTp && !m.posY.isEmpty, let s = m.firstI else { continue }
        if startsX[s] { continue }
        if !hasVisX[s] { continue }
        if anchorResetsChunk(m, s) { found.insert("text_places") }
    }
}

private func unreadSubtreeHasBlend(
    _ startNode: XMLElement,
    isUse: Bool,
    byId: [String: XMLElement]
) -> Bool {
    var stack: [(XMLElement, Bool)] = []
    var seenUse: Set<String> = []
    if isUse {
        if let tid = linkFragmentId(startNode.svgHref() ?? ""), let target = byId[tid] {
            seenUse.insert(tid)
            stack.append((target, true))
        }
    } else if let children = startNode.children {
        for ch in children {
            if let el = ch as? XMLElement {
                stack.append((el, false))
            }
        }
    }
    while let (cur, viaUse) = stack.popLast() {
        let ctag = cur.localName ?? cur.name ?? ""
        if !viaUse && unreadNonRenderedContainers.contains(ctag) { continue }
        if let d = cur.attribute(forName: "display")?.stringValue, cssAsciiLower(trimSvgWs(d)) == "none" { continue }
        if unreadOpacityIsZero(cur.attribute(forName: "opacity")?.stringValue) { continue }
        if let cmbm = cur.attribute(forName: "mix-blend-mode")?.stringValue {
            let low = cssAsciiLower(trimSvgWs(cmbm))
            if !low.isEmpty && low != "normal" { return true }
        }
        if let children = cur.children {
            for ch in children {
                if let el = ch as? XMLElement {
                    stack.append((el, false))
                }
            }
        }
        if ctag == "use" {
            if let tid = linkFragmentId(cur.svgHref() ?? ""), let target = byId[tid], seenUse.insert(tid).inserted {
                stack.append((target, true))
            }
        }
    }
    return false
}

private func unreadScanIterative(
    _ root: XMLElement,
    totalNodes: Int,
    patternIds: Set<String>,
    gradientIds: Set<String>,
    clipIds: Set<String>,
    maskIds: Set<String>,
    filterIds: Set<String>,
    markerIds: Set<String>,
    byId: [String: XMLElement],
    keyframes: Set<String>,
    found: inout Set<String>
) -> Int {
    let maxVisits = max(totalNodes * 10, 64)
    var visitedRefs: Set<UnreadRefKey> = []
    var visitedMasks: Set<String> = []
    let initTctx = UnreadTextCtx()
    var worklist: [(XMLElement, Bool, Bool, Bool, Bool, UnreadTextCtx)] = [(root, false, false, false, false, initTctx)]
    var visits = 0

    while let (node, inUseTarget, inMask, inheritedWs, inText, tctx) = worklist.popLast() {
        visits += 1
        if visits > maxVisits { break }
        let tag = node.localName ?? node.name ?? ""
        if !inUseTarget && unreadNonRenderedContainers.contains(tag) { continue }
        let effWs = unreadWordSpacingState(node.attribute(forName: "word-spacing")?.stringValue) ?? inheritedWs
        let nowInText = inText || tag == "text" || tag == "tspan" || tag == "textPath"
        var nextTctx = tctx
        if let d = node.attribute(forName: "display")?.stringValue, cssAsciiLower(trimSvgWs(d)) == "none" {
            nextTctx.dispNone = true
        }
        if unreadOpacityIsZero(node.attribute(forName: "opacity")?.stringValue) {
            nextTctx.opZero = true
        }
        nextTctx.fsZero = unreadFsIsZero(node.attribute(forName: "font-size")?.stringValue, tctx.fsZero)
        nextTctx.daLong = unreadDasharrayIsLong(node.attribute(forName: "stroke-dasharray")?.stringValue, tctx.daLong)
        nextTctx.tfMask = unreadUpdateTextFeatMask(node, tctx.tfMask)
        nextTctx.shapeRend = unreadShapeRendUpdate(node.attribute(forName: "shape-rendering")?.stringValue, tctx.shapeRend)
        nextTctx.visHidden = unreadVisUpdate(node.attribute(forName: "visibility")?.stringValue, tctx.visHidden)
        nextTctx.vertWm = unreadWmUpdate(node.attribute(forName: "writing-mode")?.stringValue, tctx.vertWm)
        nextTctx.dirRtl = unreadDirUpdate(node.attribute(forName: "direction")?.stringValue, tctx.dirRtl)
        nextTctx.anchor = unreadAnchorUpdate(node.attribute(forName: "text-anchor")?.stringValue, tctx.anchor)
        nextTctx.keepWs = unreadKeepWsUpdate(node, tctx.keepWs, nowInText)
        let tdRaw = node.attribute(forName: "text-decoration")?.stringValue
        let ownDec = unreadHasDecor(tdRaw)
        let etds = unreadTdsNonDefault(node.attribute(forName: "text-decoration-style")?.stringValue, tctx.tdsNonDefault)
        let etdt = unreadTdtNonDefault(node.attribute(forName: "text-decoration-thickness")?.stringValue, tctx.tdtNonDefault)
        nextTctx.hasDecor = tctx.hasDecor || ownDec
        nextTctx.hasStrike = tctx.hasStrike || unreadHasLineThrough(tdRaw)
        nextTctx.styledDecor = tctx.styledDecor || (ownDec && (etds || etdt))
        nextTctx.tdsNonDefault = etds
        nextTctx.tdtNonDefault = etdt
        if node.attribute(forName: "dominant-baseline") != nil { nextTctx.hasDomBl = true }
        if node.attribute(forName: "direction") != nil { nextTctx.hasDir = true }
        nextTctx.paintStroke = unreadPaintOrderUpdate(node.attribute(forName: "paint-order")?.stringValue, tctx.paintStroke)
        nextTctx.hasFill = unreadFillActiveUpdate(node.attribute(forName: "fill")?.stringValue, tctx.hasFill)
        nextTctx.hasStroke = unreadStrokeActiveUpdate(node.attribute(forName: "stroke")?.stringValue, tctx.hasStroke)
        nextTctx.swPos = unreadStrokeWPosUpdate(node.attribute(forName: "stroke-width")?.stringValue, tctx.swPos)
        let isoAttr = cssAsciiLower(trimSvgWs(node.attribute(forName: "isolation")?.stringValue ?? ""))
        let effIso = (isoAttr == "inherit") ? tctx.isolated : (isoAttr == "isolate")
        nextTctx.isolated = effIso
        if !nextTctx.dispNone && !nextTctx.opZero && !nextTctx.visHidden
            && (tag == "path" || tag == "rect" || tag == "circle" || tag == "ellipse"
                || tag == "line" || tag == "polyline" || tag == "polygon")
        {
            if nextTctx.hasStroke && nextTctx.swPos && nextTctx.daLong {
                found.insert("long_dash_list")
            }
            if nextTctx.shapeRend
                && (nextTctx.hasFill || (nextTctx.hasStroke && nextTctx.swPos))
                && unreadNodeHasDrawnBox(node, keepWs: nextTctx.keepWs)
            {
                found.insert("css_box")
            }
        }
        if !nextTctx.dispNone && !nextTctx.opZero {
            if !nextTctx.visHidden {
                if node === root && unreadRootBoxIsVisible(node) {
                    found.insert("css_box")
                }
                if !inText && tag != "tspan" && tag != "textPath" {
                    if unreadOutlineIsVisible(node) && unreadNodeHasDrawnBox(node, keepWs: nextTctx.keepWs) {
                        found.insert("css_box")
                    }
                    if unreadOffsetHasPath(node) && unreadNodeHasDrawnBox(node, keepWs: nextTctx.keepWs) {
                        found.insert("motion_path")
                    }
                }
                if unreadAnimationMatchesKeyframes(node, keyframes) {
                    found.insert("animation")
                }
                if let cpSelf = node.attribute(forName: "clip-path")?.stringValue.map(trimSvgWs), !cpSelf.isEmpty {
                    let cpLow = cssAsciiLower(cpSelf)
                    if cpLow != "none" && cpLow != "initial" && cpLow != "inherit" && cpLow != "unset" && cpLow != "revert"
                        && isValidCssClipPath(cpSelf) && !clipPathHasUrl(cpSelf)
                    {
                        found.insert("clip_path")
                    }
                }
                for wmk in ["_u_-webkit-mask", "_u_-webkit-mask-image"] {
                    if let wmv = node.attribute(forName: wmk)?.stringValue.map(trimSvgWs), !wmv.isEmpty {
                        let wmLow = cssAsciiLower(wmv)
                        if wmLow != "none" && wmLow != "initial" && wmLow != "inherit" && wmLow != "unset" && wmLow != "revert" && wmLow != "revert-layer"
                            && unreadMaskHasEffect(wmv, maskIds: maskIds)
                        {
                            found.insert("mask")
                        } else if (wmLow == "none" || wmLow == "initial" || wmLow == "unset" || wmLow == "revert"),
                                  let mCur = node.attribute(forName: "mask")?.stringValue.map(trimSvgWs), !mCur.isEmpty
                        {
                            let mLow = cssAsciiLower(mCur)
                            if mLow != "none" && mLow != "initial" && mLow != "inherit" && mLow != "unset" && mLow != "revert" && mLow != "revert-layer"
                                && unreadMaskHasEffect(mCur, maskIds: maskIds)
                            {
                                found.insert("mask")
                            }
                        }
                    }
                }
            }
            let mbm = cssAsciiLower(trimSvgWs(node.attribute(forName: "mix-blend-mode")?.stringValue ?? ""))
            if mbm == "plus-lighter" {
                found.insert("blending")
            } else if tag == "tspan" && !mbm.isEmpty && mbm != "normal" {
                found.insert("blending")
            }
            if node !== root
                && (tag == "g" || tag == "a" || tag == "switch" || tag == "svg" || tag == "use" || tag == "symbol")
                && (mbm.isEmpty || mbm == "normal")
            {
                var brokenClip = false
                if let cpRaw = node.attribute(forName: "clip-path")?.stringValue.map(trimSvgWs),
                   !cpRaw.isEmpty, clipPathHasUrl(cpRaw) {
                    if let cid = clipPathUrlId(cpRaw) {
                        if !clipIds.contains(cid) && !clipIds.contains(unreadPercentDecode(cid)) {
                            brokenClip = true
                        }
                    } else {
                        brokenClip = true
                    }
                }
                var brokenMask = false
                if node.attribute(forName: "jas:mask") == nil,
                   let mRaw = node.attribute(forName: "mask")?.stringValue.map(trimSvgWs),
                   !mRaw.isEmpty, maskHasUrl(mRaw) {
                    let layersM = unreadSplitTopLevelCommas(mRaw)
                    if let first = layersM.first, let midM = maskUrlId(first) {
                        if !maskIds.contains(midM) && !maskIds.contains(unreadPercentDecode(midM)) {
                            brokenMask = true
                        }
                    } else {
                        brokenMask = true
                    }
                }
                let isoAttr = node.attribute(forLocalName: "isolated-blending", uri: "urn:jas:1")?.stringValue
                    ?? node.attribute(forName: "jas:isolated-blending")?.stringValue
                let isoUnpainted = (effIso && isoAttr != "true")
                    || brokenClip || brokenMask
                if isoUnpainted && unreadSubtreeHasBlend(node, isUse: tag == "use", byId: byId) {
                    found.insert("blending")
                }
            }
        }
        if tag == "image" {
            found.insert("image")
        } else if unreadEmbeddedTags.contains(tag) {
            found.insert("foreign_object")
        } else if unreadAnimationTags.contains(tag) {
            found.insert("animation")
        }
        if effWs
            && (tag == "text" || tag == "tspan" || tag == "textPath" || (inText && tag == "a"))
            && unreadTextHasWordSep(node, tag)
        {
            found.insert("word_spacing")
        }
        if tag == "text" && !inText && !nextTctx.dispNone && !nextTctx.opZero {
            unreadScanText(node, nextTctx, found: &found)
        }

        func attr(_ name: String) -> String? {
            node.attribute(forName: name)?.stringValue
        }

        let filtVal = attr("filter")
        if unreadUrlMatches(filtVal, validIds: filterIds) || unreadFilterHasFunc(filtVal) {
            found.insert("filter")
        }
        for mk in ["marker", "marker-start", "marker-mid", "marker-end"] {
            if unreadUrlMatches(attr(mk), validIds: markerIds) { found.insert("marker") }
        }
        for pk in ["fill", "stroke"] {
            if let v = attr(pk), let uid = unreadExtractUrlId(v) {
                if patternIds.contains(uid) {
                    found.insert("pattern")
                }
                if inMask && (tag == "text" || tag == "tspan" || tag == "textPath") && gradientIds.contains(uid) {
                    found.insert("mask")
                }
            }
        }
        if let mi = attr("mask-image").map(trimSvgWs), !mi.isEmpty {
            if unreadMaskHasEffect(mi, maskIds: maskIds) {
                found.insert("mask")
            } else if !nextTctx.dispNone && !nextTctx.opZero && !nextTctx.visHidden {
                let miLow = cssAsciiLower(mi)
                if (miLow == "none" || miLow == "initial" || miLow == "unset" || miLow == "revert"),
                   let mCur = attr("mask").map(trimSvgWs), !mCur.isEmpty
                {
                    let mLow = cssAsciiLower(mCur)
                    if mLow != "none" && mLow != "initial" && mLow != "inherit" && mLow != "unset" && mLow != "revert" && mLow != "revert-layer"
                        && unreadMaskHasEffect(mCur, maskIds: maskIds)
                    {
                        found.insert("mask")
                    }
                }
            }
        }
        if let mv = attr("mask").map(trimSvgWs), !mv.isEmpty {
            let low = cssAsciiLower(mv)
            if low != "none" && low != "initial" && low != "inherit" && low != "unset" && low != "revert"
                && isValidCssMaskValue(mv, allowUnitless: true)
            {
                let layers = unreadSplitTopLevelCommas(mv)
                if let mid = maskUrlId(layers[0]) {
                    if let target = byId[mid],
                       maskIds.contains(mid),
                       !isJasSavedMask(target),
                       visitedMasks.insert(mid).inserted
                    {
                        worklist.append((target, true, true, effWs, false, initTctx))
                    }
                    if layers.count > 1 && layers.dropFirst().contains(where: { unreadMaskHasEffect($0, maskIds: maskIds) }) {
                        found.insert("mask")
                    }
                } else if unreadMaskHasEffect(mv, maskIds: maskIds) {
                    found.insert("mask")
                }
            }
        }

        if let children = node.children {
            for child in children.reversed() {
                if let el = child as? XMLElement {
                    worklist.append((el, false, inMask, effWs, nowInText, nextTctx))
                }
            }
        }
        if tag == "use" {
            if let tid = linkFragmentId(node.svgHref() ?? "") {
                let refKey = UnreadRefKey(tid: tid, effWs: effWs, nowInText: nowInText, tctx: nextTctx)
                if let target = byId[tid], visitedRefs.insert(refKey).inserted {
                    worklist.append((target, true, inMask, effWs, nowInText, nextTctx))
                }
            }
        }
    }
    return visits
}

internal func svgUnreadPartsCounted(_ svg: String) -> (parts: [String], visits: Int, totalNodes: Int) {
    guard let root = svgRootElement(svg) else { return ([], 0, 0) }
    var hasExternalImport = false
    var keyframes: Set<String> = []
    stripCssOnlyXmlAttrs(root, keepTextTransform: false)
    withUnsafeMutablePointer(to: &keyframes) { kfPtr in
        _ = applyCssOnly(root, hasExternalImport: &hasExternalImport, includeUnreadCss: true, keyframesOut: kfPtr)
    }
    let flat = flattenDeepGroups(root)

    var patternIds: Set<String> = []
    var gradientIds: Set<String> = []
    var clipIds: Set<String> = []
    var maskIds: Set<String> = []
    var filterIds: Set<String> = []
    var markerIds: Set<String> = []
    var byId: [String: XMLElement] = [:]
    let totalNodes = unreadCollectDefs(
        root,
        patternIds: &patternIds,
        gradientIds: &gradientIds,
        clipIds: &clipIds,
        maskIds: &maskIds,
        filterIds: &filterIds,
        markerIds: &markerIds,
        byId: &byId
    )

    var found: Set<String> = []
    if hasExternalImport { found.insert("external_stylesheet") }
    if flat.flattened { found.insert("deep_groups") }
    if flat.droppedClip { found.insert("clip_path") }
    if flat.droppedMask { found.insert("mask") }
    if flat.droppedFilter { found.insert("filter") }
    let visits = unreadScanIterative(
        root,
        totalNodes: totalNodes,
        patternIds: patternIds,
        gradientIds: gradientIds,
        clipIds: clipIds,
        maskIds: maskIds,
        filterIds: filterIds,
        markerIds: markerIds,
        byId: byId,
        keyframes: keyframes,
        found: &found
    )

    return (unreadFeatureOrder.filter { found.contains($0) }, visits, totalNodes)
}

/// Return canonical unread feature keys actually used in the SVG drawing
/// (row 552, first half). Unused definitions inside `<defs>` are ignored.
/// Mirrors Rust `svg_unread_parts` and Python `svg_unread_parts`.
public func svgUnreadParts(_ svg: String) -> [String] {
    svgUnreadPartsCounted(svg).parts
}

/// Parameters for `workspace/dialogs/open_unread_notice.yaml` when opening
/// `svg`, or `nil` when nothing in the drawing was left out. `canOverwrite`
/// is true where File > Save overwrites the opened file on disk.
public func svgUnreadNoticeParams(_ svg: String, canOverwrite: Bool) -> [String: Any]? {
    let parts = svgUnreadParts(svg)
    guard !parts.isEmpty else { return nil }
    let present = Set(parts)
    var params: [String: Any] = [:]
    for k in unreadFeatureOrder {
        params[k] = present.contains(k)
    }
    params["can_overwrite"] = canOverwrite
    return params
}
