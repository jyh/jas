import Foundation

/// Canonical Test JSON serialization for cross-language equivalence testing.
///
/// See `CROSS_LANGUAGE_TESTING.md` at the repository root for the full
/// specification.  Every semantic document value has exactly one JSON
/// string representation, so byte-for-byte comparison of the output is a
/// valid equivalence check.

// MARK: - Float formatting

/// Round to 4 decimal places, always include decimal point.
/// R3 (JYH, 2026-08-01): the canonical-JSON oracle prints SIX decimals.
///
/// MIRRORS `jas_dioxus/src/geometry/test_json.rs::fmt` — see the long note
/// there for why 6 and not 4, 9, 12 or 17. In short: at 4dp this oracle shared
/// the SVG writer's own quantizer, so every divergence below 1e-4 was invisible
/// BY CONSTRUCTION and the codec gates passed because they could not see.
///
/// Uniform, INCLUDING the matrix multipliers. An amendment giving `a`/`b`/`c`/`d`
/// full precision here was withdrawn: `svg.rs::fmt_matrix_entry` scopes that
/// spelling to the two `matrix(...)` writers and says DO NOT WIDEN IT, naming
/// this layer as the hazard — and the property it protected is already pinned
/// harder, by `to_bits()` comparison across all 360 rotations.
private func fmt(_ v: Double) -> String {
    // `+ 0.0` turns a -0.0 into +0.0 and leaves every other value alone: a value
    // that rounds to zero is written `0.0`, never `-0.0`, because its sign is
    // below the precision and is platform noise. Mirrors Rust `fmt`; the
    // reference's floor(x + 0.5) already writes `0.0`.
    let rounded = (v * 1000000.0).rounded() / 1000000.0 + 0.0
    if rounded == rounded.rounded(.towardZero) && rounded.truncatingRemainder(dividingBy: 1) == 0 {
        return String(format: "%.1f", rounded)
    }
    var s = String(format: "%.6f", rounded)
    // Strip trailing zeros but keep at least one digit after decimal.
    while s.hasSuffix("0") && !s.hasSuffix(".0") {
        s.removeLast()
    }
    return s
}

// MARK: - String escaping

/// The canonical Test-JSON spelling of one string, quotes included.
///
/// Every string VALUE the canonical writers emit goes through here -- element
/// names and ids, tspan content, enum tags, text-decoration members, recipe op
/// names, recorded input ids, concept params. Object KEYS deliberately do not:
/// they are compile-time literals in these files (`JsonObj.build`), never
/// data. The one key that IS data -- a recipe param's object key -- does go
/// through here, in `canonicalRecordedValue`.
///
/// Before 2026-07-27 this port had
/// two escaping levels, neither of which produced JSON for a control
/// character, and the params level disagreed byte-for-byte with jas_dioxus's
/// `canonical_value` (which used Rust's `{:?}` Debug, escaping combining
/// marks, ZWJ, NBSP and soft hyphens that this port emitted raw).
/// `test_fixtures/algorithms/canonical_json_string.json` is the rule's whole
/// contract and both ports run it.
///
/// The rule is Python's `json.dumps(s, ensure_ascii=False)` -- the house
/// adjudication hierarchy's "absent a guiding principle, the reference
/// decides": short escapes for backslash, quote, U+0008, U+000C, U+000A,
/// U+000D and U+0009; `\u00xx` with LOWER-CASE hex below U+0020; every scalar
/// at U+0020 and above emitted literally (including U+007F, which JSON does
/// not require escaping). Solidus is not escaped.
///
/// Iterates UNICODE SCALARS, not Characters: an astral scalar is one scalar
/// and must stay one, and a combining mark must not be swallowed into the
/// grapheme cluster ahead of it. Mirrors `json_escape_string` in
/// jas_dioxus/src/geometry/test_json.rs, which iterates Rust `char`s.
func jsonEscapeString(_ s: String) -> String {
    var out = "\""
    out.reserveCapacity(s.utf8.count + 2)
    for u in s.unicodeScalars {
        switch u {
        case "\"":       out += "\\\""
        case "\\":       out += "\\\\"
        case "\u{08}":   out += "\\b"
        case "\u{0C}":   out += "\\f"
        case "\u{0A}":   out += "\\n"
        case "\u{0D}":   out += "\\r"
        case "\u{09}":   out += "\\t"
        default:
            if u.value < 0x20 {
                out += String(format: "\\u%04x", u.value)
            } else {
                out.unicodeScalars.append(u)
            }
        }
    }
    return out + "\""
}

// MARK: - JSON builder with sorted keys

private class JsonObj {
    private var entries: [(String, String)] = []

    func str(_ key: String, _ v: String) {
        entries.append((key, jsonEscapeString(v)))
    }

    func num(_ key: String, _ v: Double) {
        entries.append((key, fmt(v)))
    }

    func int(_ key: String, _ v: Int) {
        entries.append((key, "\(v)"))
    }

    func bool(_ key: String, _ v: Bool) {
        entries.append((key, v ? "true" : "false"))
    }

    func null(_ key: String) {
        entries.append((key, "null"))
    }

    /// Emit an empty string as null, otherwise as a JSON string.
    /// Matches the canonical-JSON rule that default / omitted
    /// attributes render as null.
    func emptyAsNull(_ key: String, _ v: String) {
        if v.isEmpty { null(key) } else { str(key, v) }
    }

    /// Emit `Some(v)` as a string, `None` as null.
    func optStr(_ key: String, _ v: String?) {
        if let v = v { str(key, v) } else { null(key) }
    }

    /// Emit `Some(v)` as a number, `None` as null.
    func optNum(_ key: String, _ v: Double?) {
        if let v = v { num(key, v) } else { null(key) }
    }

    /// Emit `Some(v)` as a bool, `None` as null.
    func optBool(_ key: String, _ v: Bool?) {
        if let v = v { bool(key, v) } else { null(key) }
    }

    func raw(_ key: String, _ json: String) {
        entries.append((key, json))
    }

    func build() -> String {
        entries.sort { $0.0 < $1.0 }
        let pairs = entries.map { "\"\($0.0)\":\($0.1)" }
        return "{\(pairs.joined(separator: ","))}"
    }
}

private func jsonArray(_ items: [String]) -> String {
    "[\(items.joined(separator: ","))]"
}

// MARK: - Type serializers

private func colorJson(_ c: Color) -> String {
    let o = JsonObj()
    switch c {
    case .rgb(let r, let g, let b, let a):
        o.num("a", a)
        o.num("b", b)
        o.num("g", g)
        o.num("r", r)
        o.str("space", "rgb")
    case .hsb(let h, let s, let b, let a):
        o.num("a", a)
        o.num("b", b)
        o.num("h", h)
        o.num("s", s)
        o.str("space", "hsb")
    case .cmyk(let c, let m, let y, let k, let a):
        o.num("a", a)
        o.num("c", c)
        o.num("k", k)
        o.num("m", m)
        o.str("space", "cmyk")
        o.num("y", y)
    }
    return o.build()
}

// A fill, a stroke and a recipe in the one spelling every port writes, for the
// SVG file too (SvgKept.swift).
func canonicalFill(_ f: Fill?) -> String { fillJson(f) }
func canonicalStroke(_ s: Stroke?) -> String { strokeJson(s) }
func fillFromCanonical(_ v: Any?) -> Fill? { parseFill(v) }
func strokeFromCanonical(_ v: Any?) -> Stroke? { parseStroke(v) }
func recordedOps(fromCanonical v: Any?) -> [PrimitiveOp] { (v as? [[String: Any]] ?? []).map { parseRecordedOp($0) } }

private func fillJson(_ fill: Fill?) -> String {
    guard let f = fill else { return "null" }
    let o = JsonObj()
    o.raw("color", colorJson(f.color))
    o.num("opacity", f.opacity)
    return o.build()
}

private func strokeJson(_ stroke: Stroke?) -> String {
    guard let s = stroke else { return "null" }
    let o = JsonObj()
    o.raw("color", colorJson(s.color))
    o.str("linecap", linecapStr(s.linecap))
    o.str("linejoin", linejoinStr(s.linejoin))
    o.num("opacity", s.opacity)
    o.num("width", s.width)
    // The four stroke fields the canonical test JSON dropped by construction
    // until 2026-07-28 (see `extendedElementFields`). Emitted only when
    // non-default, per this file's identity-omission convention, so a stroke
    // that carries none of them serializes byte-identically to before.
    // Mirrors the Rust serializer key for key.
    if s.align != .center {
        o.str("align", strokeAlignStr(s.align))
    }
    if !s.dashPattern.isEmpty {
        o.raw("dash_pattern", jsonArray(s.dashPattern.map { fmt($0) }))
    }
    if s.dashOffset != 0.0 && s.dashOffset.isFinite {
        o.num("dash_offset", s.dashOffset)
    }
    if s.dashAlignAnchors {
        o.bool("dash_align_anchors", true)
    }
    if s.miterLimit != 10.0 {
        o.num("miter_limit", s.miterLimit)
    }
    // The five arrowhead fields, under the same identity-omission convention
    // (codec_field_survival's test_json column closed 2026-10-17). Defaults:
    // no arrow, 100 %, tip at the end. Mirrors Rust `stroke_json`.
    if s.startArrow != .none { o.str("start_arrow", s.startArrow.rawValue) }
    if s.endArrow != .none { o.str("end_arrow", s.endArrow.rawValue) }
    if s.startArrowScale != 100.0 { o.num("start_arrow_scale", s.startArrowScale) }
    if s.endArrowScale != 100.0 { o.num("end_arrow_scale", s.endArrowScale) }
    if s.arrowAlign != .tipAtEnd { o.str("arrow_align", "center_at_end") }
    return o.build()
}

private func strokeAlignStr(_ a: StrokeAlign) -> String {
    switch a {
    case .center: "center"
    case .inside: "inside"
    case .outside: "outside"
    }
}

/// A gradient, in the ONE form both ports can write byte-identically.
///
/// A stop's colour is emitted as this file's shared colour OBJECT rather than
/// as the hex string this port stores, deliberately: jas_dioxus stores it as a
/// `Color` (rgb / hsb / cmyk with alpha) and this port as a `"#rrggbb"`
/// String, so hex is the NARROWER of the two and writing it would silently
/// flatten an hsb or translucent Rust stop — a codec speaks to nothing, so it
/// may not narrow anything. The cost is stated rather than hidden: a shared
/// fixture can only carry a stop colour THIS port can express, because the
/// reader below converts the object back to hex.
func gradientJson(_ g: Gradient) -> String {
    let o = JsonObj()
    o.num("angle", g.angle)
    o.num("aspect_ratio", g.aspectRatio)
    o.bool("dither", g.dither)
    o.str("method", g.method.rawValue)
    o.raw("nodes", jsonArray(g.nodes.map { n in
        let no = JsonObj()
        no.raw("color", colorJson(Color.fromHex(n.color) ?? Color(r: 0, g: 0, b: 0, a: 1)))
        no.num("opacity", n.opacity)
        no.num("spread", n.spread)
        no.num("x", n.x)
        no.num("y", n.y)
        return no.build()
    }))
    o.raw("stops", jsonArray(g.stops.map { s in
        let so = JsonObj()
        so.raw("color", colorJson(Color.fromHex(s.color) ?? Color(r: 0, g: 0, b: 0, a: 1)))
        so.num("location", s.location)
        so.num("midpoint_to_next", s.midpointToNext)
        so.num("opacity", s.opacity)
        return so.build()
    }))
    for (key, value) in g.placed { o.num(key, value) }
    if g.spreadMethod != .pad { o.str("spread_method", g.spreadMethod.rawValue) }
    o.str("stroke_sub_mode", g.strokeSubMode.rawValue)
    o.str("type", g.type.rawValue)
    return o.build()
}

/// An opacity mask. The subtree is a FULL nested element, so the mask's own
/// artwork carries everything an element carries — including, recursively, a
/// mask of its own.
private func maskJson(_ m: Mask) -> String {
    let o = JsonObj()
    o.bool("clip", m.clip)
    o.bool("disabled", m.disabled)
    o.bool("invert", m.invert)
    o.bool("linked", m.linked)
    o.raw("subtree", m.subtree.first.map { elementJson($0) } ?? "null")
    o.raw("unlink_transform", transformJson(m.unlinkTransform))
    return o.build()
}

private func widthPointsJson(_ pts: [StrokeWidthPoint]) -> String {
    jsonArray(pts.map { p in
        let o = JsonObj()
        o.num("t", p.t)
        o.num("width_left", p.widthLeft)
        o.num("width_right", p.widthRight)
        return o.build()
    })
}

private func elementWidthPoints(_ elem: Element) -> [StrokeWidthPoint] {
    switch elem {
    case .line(let v): return v.widthPoints
    case .path(let v): return v.widthPoints
    default: return []
    }
}

private func elementToolOrigin(_ elem: Element) -> String? {
    // `toolOrigin` is a stored property of `Path` alone in this port, while
    // jas_dioxus carries it on every element's CommonProps
    // (EDIT_SEMANTICS_FREEZE.md §3.5, "Cross-port field vocabulary"). A value
    // a port cannot hold is a value it cannot lose, so the key simply never
    // appears for the other kinds here — the same answer the binary codec
    // gives.
    if case .path(let v) = elem { return v.toolOrigin }
    return nil
}

/// The TWELVE fields the canonical test JSON dropped by construction until
/// 2026-07-28, emitted here for every element kind that can hold them.
///
/// WHY THIS EXISTS, and why it is not a nicety. Every document-level gate in
/// this repository — including THE PRESERVATION LAW's primary gate
/// (transcripts/EDIT_SEMANTICS_FREEZE.md §4.1/§4.2, "serialize before,
/// serialize after, diff") — snapshots this codec. A field the codec does not
/// emit is a field the law cannot range over: before 2026-07-28 an edit that
/// destroyed a BYSTANDER's mask, blend mode, dash pattern, stroke brush,
/// width profile or either gradient produced byte-identical canonical JSON
/// and the gate stayed green. The blindness was measured, not inferred: it is
/// the `test_json` column of test_fixtures/expected/codec_field_survival.json,
/// where all twelve read DROPPED while the BINARY codec's dropped set was a
/// strict SUBSET of it.
///
/// Every key is emitted CONDITIONALLY on being non-default, per this file's
/// identity-omission convention (the same rule `id` and `fill_rule` already
/// follow). That is what keeps an element carrying none of them serializing
/// byte-identically to before — and it is also what makes destruction
/// visible: a bystander whose mask is destroyed loses the key entirely, and
/// key-presence is part of the diff. Mirrors Rust `extended_element_fields`.
private func extendedElementFields(_ o: JsonObj, _ elem: Element) {
    if elem.blendMode != .normal {
        o.str("mode", elem.blendMode.rawValue)
    }
    if let m = elem.mask {
        o.raw("mask", maskJson(m))
    }
    if let t = elementToolOrigin(elem) {
        o.str("tool_origin", t)
    }
    if let g = elem.fillGradient {
        o.raw("fill_gradient", gradientJson(g))
    }
    if let g = elem.strokeGradient {
        o.raw("stroke_gradient", gradientJson(g))
    }
    let wp = elementWidthPoints(elem)
    if !wp.isEmpty {
        o.raw("width_points", widthPointsJson(wp))
    }
    if case .path(let p) = elem {
        if let b = p.strokeBrush { o.str("stroke_brush", b) }
        if let b = p.strokeBrushOverrides { o.str("stroke_brush_overrides", b) }
    }
    // The two CONTAINER-only flags (Opacity panel, transcripts/OPACITY.md
    // §Group). They live on Group and Layer and nowhere else, so they are
    // written here rather than beside the eleven common keys — and, like every
    // key above, only when true, which is what keeps every shipped golden
    // (whose containers are all false) byte-identical. Mirrors the tail of
    // Rust `extended_element_fields`.
    let flags = containerBlendFlags(elem)
    if flags.isolatedBlending { o.bool("isolated_blending", true) }
    if flags.knockoutGroup { o.bool("knockout_group", true) }
    // A layer's own colour (STATUS-jas row 53(b)), only when it has one,
    // which keeps every shipped golden byte-identical.
    if case .layer(let l) = elem, let c = l.color { o.str("color", c) }
    if case .layer(let l) = elem, !l.prints { o.bool("print", false) }
    // The paint a live element holds itself, only when set.
    if case .live(let v) = elem {
        let own = v.ownPaint
        if own.fill != nil { o.raw("fill", fillJson(own.fill)) }
        if own.stroke != nil { o.raw("stroke", strokeJson(own.stroke)) }
    }
}

private func linecapStr(_ lc: LineCap) -> String {
    switch lc {
    case .butt: "butt"
    case .round: "round"
    case .square: "square"
    }
}

private func linejoinStr(_ lj: LineJoin) -> String {
    switch lj {
    case .miter: "miter"
    case .round: "round"
    case .bevel: "bevel"
    }
}

private func transformJson(_ t: Transform?) -> String {
    guard let t = t else { return "null" }
    let o = JsonObj()
    o.num("a", t.a)
    o.num("b", t.b)
    o.num("c", t.c)
    o.num("d", t.d)
    o.num("e", t.e)
    o.num("f", t.f)
    return o.build()
}

private func visibilityStr(_ v: Visibility) -> String {
    switch v {
    case .invisible: "invisible"
    case .outline: "outline"
    case .preview: "preview"
    }
}

private func commonFields(_ o: JsonObj, _ opacity: Double, _ transform: Transform?,
                           _ locked: Bool, _ visibility: Visibility,
                           _ name: String? = nil, _ id: String? = nil) {
    o.bool("locked", locked)
    // User-visible name. Layer uses commonFieldsNoName since Layer.name
    // is its own required field (predates common.name).
    if let n = name, !n.isEmpty {
        o.str("name", n)
    } else {
        o.null("name")
    }
    // Stable id is additive: emit only when set, so id-less elements
    // serialize byte-identically to before (keys are sorted on output).
    if let id = id, !id.isEmpty {
        o.str("id", id)
    }
    o.num("opacity", opacity)
    o.raw("transform", transformJson(transform))
    o.str("visibility", visibilityStr(visibility))
}

/// commonFields variant that omits the optional name (Layer emits
/// its own required name field separately).
private func commonFieldsNoName(_ o: JsonObj, _ opacity: Double, _ transform: Transform?,
                                  _ locked: Bool, _ visibility: Visibility) {
    o.bool("locked", locked)
    o.num("opacity", opacity)
    o.raw("transform", transformJson(transform))
    o.str("visibility", visibilityStr(visibility))
}

private func pathCommandJson(_ cmd: PathCommand) -> String {
    let o = JsonObj()
    switch cmd {
    case .moveTo(let x, let y):
        o.str("cmd", "M")
        o.num("x", x)
        o.num("y", y)
    case .lineTo(let x, let y):
        o.str("cmd", "L")
        o.num("x", x)
        o.num("y", y)
    case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
        o.str("cmd", "C")
        o.num("x", x)
        o.num("x1", x1)
        o.num("x2", x2)
        o.num("y", y)
        o.num("y1", y1)
        o.num("y2", y2)
    case .smoothCurveTo(let x2, let y2, let x, let y):
        o.str("cmd", "S")
        o.num("x", x)
        o.num("x2", x2)
        o.num("y", y)
        o.num("y2", y2)
    case .quadTo(let x1, let y1, let x, let y):
        o.str("cmd", "Q")
        o.num("x", x)
        o.num("x1", x1)
        o.num("y", y)
        o.num("y1", y1)
    case .smoothQuadTo(let x, let y):
        o.str("cmd", "T")
        o.num("x", x)
        o.num("y", y)
    case .arcTo(let rx, let ry, let rotation, let largeArc, let sweep, let x, let y):
        o.str("cmd", "A")
        o.bool("large_arc", largeArc)
        o.num("rx", rx)
        o.num("ry", ry)
        o.bool("sweep", sweep)
        o.num("x", x)
        o.num("x_rotation", rotation)
        o.num("y", y)
    case .closePath:
        o.str("cmd", "Z")
    }
    return o.build()
}

private func pointsJson(_ points: [(Double, Double)]) -> String {
    let items = points.map { "[\(fmt($0.0)),\(fmt($0.1))]" }
    return jsonArray(items)
}

// MARK: - Element serializer

/// Canonical JSON for the `text_decoration` element-wide field.
/// Stored as a String (space-separated tokens); emitted as a
/// sorted array for byte-stable output. `"none"` and empty both
/// serialize to `[]`.
private func textDecorationJson(_ td: String) -> String {
    var tokens = td.split(separator: " ", omittingEmptySubsequences: true)
                   .map { String($0) }
                   .filter { $0 != "none" }
    tokens.sort()
    let quoted = tokens.map { jsonEscapeString($0) }
    return "[\(quoted.joined(separator: ","))]"
}

/// Canonical JSON for a single tspan. Mirrors the Rust emitter:
/// every override field is serialized as a sorted key with null
/// for inherit or the concrete value for an explicit override.
private func tspanFillJson(_ fill: TspanFill?) -> String {
    switch fill {
    case nil: return "null"
    case .some(.noFill): return "\"none\""
    case .some(.paint(let f)): return fillJson(f)
    }
}

private func tspanStrokeJson(_ stroke: TspanStroke?) -> String {
    switch stroke {
    case nil: return "null"
    case .some(.noStroke): return "\"none\""
    case .some(.paint(let s)): return strokeJson(s)
    }
}

private func tspanJson(_ t: Tspan) -> String {
    let o = JsonObj()
    o.optNum("baseline_shift", t.baselineShift)
    o.str("content", t.content)
    o.optNum("dx", t.dx)
    // Per-tspan fill is additive: emitted only when set ("none" or a Fill
    // object), so every golden written before the field existed stays
    // byte-identical. Mirrors Rust `test_json.rs`.
    if t.fill != nil {
        o.raw("fill", tspanFillJson(t.fill))
    }
    if t.stroke != nil {
        o.raw("stroke", tspanStrokeJson(t.stroke))
    }
    o.optStr("font_family", t.fontFamily)
    o.optNum("font_size", t.fontSize)
    o.optStr("font_style", t.fontStyle)
    o.optStr("font_variant", t.fontVariant)
    o.optStr("font_weight", t.fontWeight)
    o.int("id", Int(t.id))
    o.optStr("jas_aa_mode", t.jasAaMode)
    o.optBool("jas_fractional_widths", t.jasFractionalWidths)
    o.optStr("jas_kerning_mode", t.jasKerningMode)
    o.optBool("jas_no_break", t.jasNoBreak)
    // Said only when set, as the fill above.
    if t.jasScript != nil { o.optStr("jas_script", t.jasScript) }
    if t.horizontalScale != nil { o.optNum("horizontal_scale", t.horizontalScale) }
    if t.verticalScale != nil { o.optNum("vertical_scale", t.verticalScale) }
    // The paragraph attributes (the paragraph wrapper tspan carries them),
    // null when absent like every key here. `build` sorts the keys.
    o.optStr("jas_role", t.jasRole)
    o.optStr("jas_list_style", t.jasListStyle)
    o.optStr("text_align", t.textAlign)
    o.optStr("text_align_last", t.textAlignLast)
    o.optStr("jas_single_word_justify", t.jasSingleWordJustify)
    o.optBool("jas_hyphenate", t.jasHyphenate)
    o.optBool("jas_hanging_punctuation", t.jasHangingPunctuation)
    o.optBool("jas_hyphenate_capitalized", t.jasHyphenateCapitalized)
    o.optNum("jas_left_indent", t.jasLeftIndent)
    o.optNum("jas_right_indent", t.jasRightIndent)
    o.optNum("text_indent", t.textIndent)
    o.optNum("jas_space_before", t.jasSpaceBefore)
    o.optNum("jas_space_after", t.jasSpaceAfter)
    o.optNum("jas_word_spacing_min", t.jasWordSpacingMin)
    o.optNum("jas_word_spacing_desired", t.jasWordSpacingDesired)
    o.optNum("jas_word_spacing_max", t.jasWordSpacingMax)
    o.optNum("jas_letter_spacing_min", t.jasLetterSpacingMin)
    o.optNum("jas_letter_spacing_desired", t.jasLetterSpacingDesired)
    o.optNum("jas_letter_spacing_max", t.jasLetterSpacingMax)
    o.optNum("jas_glyph_scaling_min", t.jasGlyphScalingMin)
    o.optNum("jas_glyph_scaling_desired", t.jasGlyphScalingDesired)
    o.optNum("jas_glyph_scaling_max", t.jasGlyphScalingMax)
    o.optNum("jas_auto_leading", t.jasAutoLeading)
    o.optNum("jas_hyphenate_min_word", t.jasHyphenateMinWord)
    o.optNum("jas_hyphenate_min_before", t.jasHyphenateMinBefore)
    o.optNum("jas_hyphenate_min_after", t.jasHyphenateMinAfter)
    o.optNum("jas_hyphenate_limit", t.jasHyphenateLimit)
    o.optNum("jas_hyphenate_zone", t.jasHyphenateZone)
    o.optNum("jas_hyphenate_bias", t.jasHyphenateBias)
    o.optNum("letter_spacing", t.letterSpacing)
    o.optNum("line_height", t.lineHeight)
    o.optNum("rotate", t.rotate)
    o.optStr("style_name", t.styleName)
    if let decor = t.textDecoration {
        var sorted = decor
        sorted.sort()
        let quoted = sorted.map { jsonEscapeString($0) }
        o.raw("text_decoration", "[\(quoted.joined(separator: ","))]")
    } else {
        o.null("text_decoration")
    }
    o.optStr("text_rendering", t.textRendering)
    o.optStr("text_transform", t.textTransform)
    o.raw("transform", transformJson(t.transform))
    o.optStr("xml_lang", t.xmlLang)
    return o.build()
}

package func elementJson(_ elem: Element) -> String {
    let o = JsonObj()
    switch elem {
    case .line(let e):
        o.str("type", "line")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        o.raw("stroke", strokeJson(e.stroke))
        o.num("x1", e.x1)
        o.num("x2", e.x2)
        o.num("y1", e.y1)
        o.num("y2", e.y2)
    case .rect(let e):
        o.str("type", "rect")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        o.raw("fill", fillJson(e.fill))
        o.num("height", e.height)
        o.num("rx", e.rx)
        o.num("ry", e.ry)
        o.raw("stroke", strokeJson(e.stroke))
        o.num("width", e.width)
        o.num("x", e.x)
        o.num("y", e.y)
    case .ellipse(let e):
        o.str("type", "ellipse")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        o.num("cx", e.cx)
        o.num("cy", e.cy)
        o.raw("fill", fillJson(e.fill))
        o.num("rx", e.rx)
        o.num("ry", e.ry)
        o.raw("stroke", strokeJson(e.stroke))
    case .polyline(let e):
        o.str("type", "polyline")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        o.raw("fill", fillJson(e.fill))
        o.raw("points", pointsJson(e.points))
        o.raw("stroke", strokeJson(e.stroke))
    case .polygon(let e):
        o.str("type", "polygon")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        o.raw("fill", fillJson(e.fill))
        o.raw("points", pointsJson(e.points))
        o.raw("stroke", strokeJson(e.stroke))
    case .path(let e):
        o.str("type", "path")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        let cmds = e.d.map { pathCommandJson($0) }
        o.raw("d", jsonArray(cmds))
        o.raw("fill", fillJson(e.fill))
        // The carried rule is part of what a path MEANS, so a golden
        // that omits it cannot see a port filling a hole
        // (transcripts/BOOLEAN.md). Emitted only when it is not the
        // `nonzero` default, per this file's identity-omission
        // convention. Mirrors the Rust serializer key for key.
        if e.fillRule != .nonzero {
            o.str("fill_rule", "evenodd")
        }
        o.raw("stroke", strokeJson(e.stroke))
    case .text(let e):
        o.str("type", "text")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        // Extended element-wide attribute slots. Still-null slots are
        // placeholders until Text grows per-element override fields
        // (see TSPAN.md Attribute Home).
        o.emptyAsNull("baseline_shift", e.baselineShift)
        o.null("dx")
        o.raw("fill", fillJson(e.fill))
        o.str("font_family", e.fontFamily)
        o.num("font_size", e.fontSize)
        o.str("font_style", e.fontStyle)
        o.emptyAsNull("font_variant", e.fontVariant)
        o.str("font_weight", e.fontWeight)
        o.num("height", e.height)
        o.emptyAsNull("horizontal_scale", e.horizontalScale)
        o.emptyAsNull("jas_aa_mode", e.aaMode)
        o.null("jas_fractional_widths")
        o.emptyAsNull("jas_kerning_mode", e.kerning)
        o.null("jas_no_break")
        o.emptyAsNull("letter_spacing", e.letterSpacing)
        o.emptyAsNull("line_height", e.lineHeight)
        o.emptyAsNull("rotate", e.rotate)
        o.raw("stroke", strokeJson(e.stroke))
        o.null("style_name")
        // Point-text anchor: emitted ONLY when set, so every golden written
        // before the field existed is byte-identical. Mirrors Rust.
        if !e.textAnchor.isEmpty {
            o.str("text_anchor", e.textAnchor)
        }
        o.raw("text_decoration", textDecorationJson(e.textDecoration))
        o.null("text_rendering")
        o.emptyAsNull("text_transform", e.textTransform)
        // Per-tspan list (always non-empty).
        let tspans = e.tspans.map { tspanJson($0) }
        o.raw("tspans", jsonArray(tspans))
        o.emptyAsNull("vertical_scale", e.verticalScale)
        o.num("width", e.width)
        o.num("x", e.x)
        o.emptyAsNull("xml_lang", e.xmlLang)
        o.num("y", e.y)
    case .textPath(let e):
        o.str("type", "text_path")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        o.emptyAsNull("baseline_shift", e.baselineShift)
        let cmds = e.d.map { pathCommandJson($0) }
        o.raw("d", jsonArray(cmds))
        o.null("dx")
        o.raw("fill", fillJson(e.fill))
        o.str("font_family", e.fontFamily)
        o.num("font_size", e.fontSize)
        o.str("font_style", e.fontStyle)
        o.emptyAsNull("font_variant", e.fontVariant)
        o.str("font_weight", e.fontWeight)
        o.emptyAsNull("horizontal_scale", e.horizontalScale)
        o.emptyAsNull("jas_aa_mode", e.aaMode)
        o.null("jas_fractional_widths")
        o.emptyAsNull("jas_kerning_mode", e.kerning)
        o.null("jas_no_break")
        o.emptyAsNull("letter_spacing", e.letterSpacing)
        o.emptyAsNull("line_height", e.lineHeight)
        o.emptyAsNull("rotate", e.rotate)
        o.num("start_offset", e.startOffset)
        o.raw("stroke", strokeJson(e.stroke))
        o.null("style_name")
        if !e.textAnchor.isEmpty {
            o.str("text_anchor", e.textAnchor)
        }
        o.raw("text_decoration", textDecorationJson(e.textDecoration))
        o.null("text_rendering")
        o.emptyAsNull("text_transform", e.textTransform)
        let tspans = e.tspans.map { tspanJson($0) }
        o.raw("tspans", jsonArray(tspans))
        o.emptyAsNull("vertical_scale", e.verticalScale)
        o.emptyAsNull("xml_lang", e.xmlLang)
    case .group(let e):
        o.str("type", "group")
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        let children = e.children.map { elementJson($0) }
        o.raw("children", jsonArray(children))
    case .layer(let e):
        o.str("type", "layer")
        // After Layer.name → common-name merge, Layer uses the same
        // nullable name path as every other element.
        commonFields(o, e.opacity, e.transform, e.locked, e.visibility, e.name, e.id)
        let children = e.children.map { elementJson($0) }
        o.raw("children", jsonArray(children))
    case .live(let v):
        o.str("type", "live")
        o.str("kind", v.kind)
        switch v {
        case .compoundShape(let cs):
            // `operation` was previously omitted (a round-trip bug, since
            // the reader had no live arm at all and trapped); now emitted
            // so compound shapes round-trip through test_json.
            o.str("operation", cs.operation.rawValue)
            // A live element carries its `name` like every other element
            // (jas_dioxus routes all four kinds through the same
            // `common_fields`). This used to hand-write a literal `nil` here,
            // with a comment claiming that matched the Rust writer — it did
            // not: Rust emitted `"name":"hull"` where this emitted
            // `"name":null`.
            commonFields(o, cs.opacity, cs.transform, cs.locked, cs.visibility, cs.name, cs.id)
            let children = cs.operands.map { elementJson($0) }
            o.raw("children", jsonArray(children))
        case .reference(let r):
            o.str("target", r.target.id)
            commonFields(o, r.opacity, r.transform, r.locked, r.visibility, r.name, r.id)
            // Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance `transform`
            // field (distinct from the render CTM, which `commonFields` emits as
            // the `transform` key) is emitted as a separate `instance_transform`
            // key, and ONLY when set — omitting it when nil keeps existing
            // reference fixtures byte-identical.
            if let it = r.instanceTransform {
                o.raw("instance_transform", transformJson(it))
            }
        case .recorded(let rec):
            // RECORDED_ELEMENTS.md §8: a recorded element serializes its
            // common props (id and name only when set), plus the input ids
            // and the normalized recipe ops, canonicalized so the recorded
            // element serializes byte-identically across apps.
            commonFields(o, rec.opacity, rec.transform, rec.locked, rec.visibility, rec.name, rec.id)
            let inputs = rec.inputs.map { jsonEscapeString($0.id) }
            o.raw("inputs", jsonArray(inputs))
            let ops = rec.ops.map { canonicalRecordedOp($0) }
            o.raw("ops", jsonArray(ops))
        case .generated(let gen):
            // CONCEPTS.md §6: a generated element serializes its common props,
            // the concept id, and the parameter values, canonicalized so it
            // serializes byte-identically across apps.
            commonFields(o, gen.opacity, gen.transform, gen.locked, gen.visibility, gen.name, gen.id)
            o.str("concept", gen.conceptId)
            o.raw("params", canonicalRecordedValue(gen.params))
        case .transformed(let t):
            // The live transform operation (council 2026-10-16, ruling 4):
            // its common props, the child whole, the matrix and the Scale
            // Strokes choice. Mirrors jas_dioxus test_json.rs.
            commonFields(o, t.opacity, t.transform, t.locked, t.visibility, t.name, t.id)
            o.raw("child", elementJson(t.child))
            o.raw("matrix", transformJson(t.matrix))
            o.bool("scale_strokes", t.scaleStrokes)
        }
    }
    extendedElementFields(o, elem)
    return o.build()
}

// MARK: - Selection serializer

private func selectionJson(_ sel: [ElementSelection]) -> String {
    let entries: [(path: [Int], json: String)] = sel.map { es in
        let o = JsonObj()
        switch es.kind {
        case .all:
            o.str("kind", "all")
        case .partial(let cps):
            let indices = cps.toArray().map { "\($0)" }
            o.raw("kind", "{\"partial\":[\(indices.joined(separator: ","))]}")
        }
        let path = es.path.map { "\($0)" }
        o.raw("path", "[\(path.joined(separator: ","))]")
        return (es.path, o.build())
    }
    // EMISSION ORDER IS THE SELECTION'S OWN ORDER — deliberately NOT sorted.
    //
    // This serializer used to sort by path, and that sort is why the shared
    // corpus was structurally blind to the D6 defect (LAYER_STRUCTURE.md §10):
    // `Selection` was a `Set`, so its iteration order was per-process hash
    // order, and every golden agreed anyway because BOTH ports sorted on the way
    // out. Selection order is artwork — it decides the z-order of what a copy
    // emits — so the canonical JSON must show it. Mirrors Rust `selection_json`.
    //
    // Dropping the sort also makes a DUPLICATE entry visible: `Selection` is an
    // ARRAY now, so dedup is a manual guard at every insertion site and a
    // missing one shows up here as a repeated path.
    let items = entries.map { $0.json }
    return jsonArray(items)
}

// MARK: - Document serializer (public API)

// MARK: - Artboard serialization (ARTBOARDS.md cross-app contract, ART-441)

private func artboardJson(_ ab: Artboard) -> String {
    let o = JsonObj()
    o.str("id", ab.id)
    o.str("name", ab.name)
    o.num("x", ab.x)
    o.num("y", ab.y)
    o.num("width", ab.width)
    o.num("height", ab.height)
    o.str("fill", ab.fill.asCanonical)
    o.bool("show_center_mark", ab.showCenterMark)
    o.bool("show_cross_hairs", ab.showCrossHairs)
    o.bool("show_video_safe_areas", ab.showVideoSafeAreas)
    o.num("video_ruler_pixel_aspect_ratio", ab.videoRulerPixelAspectRatio)
    return o.build()
}

private func artboardsJson(_ artboards: [Artboard]) -> String {
    jsonArray(artboards.map(artboardJson))
}

private func artboardOptionsJson(_ opts: ArtboardOptions) -> String {
    let o = JsonObj()
    o.bool("fade_region_outside_artboard", opts.fadeRegionOutsideArtboard)
    o.bool("update_while_dragging", opts.updateWhileDragging)
    return o.build()
}

private func documentSetupJson(_ s: DocumentSetup) -> String {
    let o = JsonObj()
    o.num("bleed_bottom", s.bleedBottom)
    o.num("bleed_left", s.bleedLeft)
    o.num("bleed_right", s.bleedRight)
    o.num("bleed_top", s.bleedTop)
    o.bool("bleed_uniform", s.bleedUniform)
    o.bool("discard_white_overprint", s.discardWhiteOverprint)
    o.str("grid_color", s.gridColor)
    o.num("grid_size", s.gridSize)
    o.bool("highlight_substituted_glyphs", s.highlightSubstitutedGlyphs)
    // The page flags (row 192 A1) are written only when true, so every
    // document written before they existed keeps its canonical bytes.
    if s.pageIsolatedBlending { o.bool("page_isolated_blending", true) }
    if s.pageKnockoutGroup { o.bool("page_knockout_group", true) }
    o.str("paper_color", s.paperColor)
    o.bool("show_images_outline", s.showImagesOutline)
    o.bool("simulate_colored_paper", s.simulateColoredPaper)
    o.str("transparency_flattener_preset", s.transparencyFlattenerPreset.rawValue)
    return o.build()
}

private func advancedJson(_ a: Advanced) -> String {
    let o = JsonObj()
    o.str("overprint_flattener_preset", a.overprintFlattenerPreset.rawValue)
    o.bool("print_as_bitmap", a.printAsBitmap)
    return o.build()
}

private func colorManagementJson(_ c: ColorManagement) -> String {
    let o = JsonObj()
    o.str("color_handling", c.colorHandling.rawValue)
    o.str("document_profile", c.documentProfile)
    o.bool("preserve_rgb_numbers", c.preserveRgbNumbers)
    o.str("printer_profile", c.printerProfile)
    o.str("rendering_intent", c.renderingIntent.rawValue)
    return o.build()
}

private func graphicsJson(_ g: Graphics) -> String {
    let o = JsonObj()
    o.bool("compatible_gradient_printing", g.compatibleGradientPrinting)
    o.str("data_format", g.dataFormat.rawValue)
    o.num("flatness", g.flatness)
    o.str("font_download", g.fontDownload.rawValue)
    o.str("postscript_level", g.postscriptLevel.rawValue)
    o.num("raster_effects_resolution", g.rasterEffectsResolution)
    return o.build()
}

private func inkOverrideJson(_ ink: InkOverride) -> String {
    let o = JsonObj()
    o.num("angle", ink.angle)
    o.str("dot_shape", ink.dotShape.rawValue)
    o.num("frequency", ink.frequency)
    o.str("name", ink.name)
    o.bool("print", ink.print)
    return o.build()
}

private func inksJson(_ inks: [InkOverride]) -> String {
    let items = inks.map(inkOverrideJson)
    return jsonArray(items)
}

private func outputJson(_ out: Output) -> String {
    let o = JsonObj()
    o.bool("convert_spot_to_process", out.convertSpotToProcess)
    o.str("emulsion", out.emulsion.rawValue)
    o.str("image_polarity", out.imagePolarity.rawValue)
    o.raw("inks", inksJson(out.inks))
    o.str("mode", out.mode.rawValue)
    o.bool("overprint_black", out.overprintBlack)
    o.str("printer_resolution", out.printerResolution)
    return o.build()
}

private func marksAndBleedJson(_ m: MarksAndBleed) -> String {
    let o = JsonObj()
    o.bool("all_printer_marks", m.allPrinterMarks)
    o.num("bleed_bottom", m.bleedBottom)
    o.num("bleed_left", m.bleedLeft)
    o.num("bleed_right", m.bleedRight)
    o.num("bleed_top", m.bleedTop)
    o.bool("color_bars", m.colorBars)
    o.num("mark_offset", m.markOffset)
    o.bool("page_information", m.pageInformation)
    o.str("printer_mark_type", m.printerMarkType.rawValue)
    o.bool("registration_marks", m.registrationMarks)
    o.num("trim_mark_weight", m.trimMarkWeight)
    o.bool("trim_marks", m.trimMarks)
    o.bool("use_document_bleed", m.useDocumentBleed)
    return o.build()
}

private func printPreferencesJson(_ p: PrintPreferences) -> String {
    let o = JsonObj()
    o.raw("advanced", advancedJson(p.advanced))
    o.str("artboard_range", p.artboardRange)
    o.str("artboard_range_mode", p.artboardRangeMode.rawValue)
    o.bool("auto_rotate", p.autoRotate)
    o.bool("collate", p.collate)
    o.raw("color_management", colorManagementJson(p.colorManagement))
    o.int("copies", p.copies)
    o.num("custom_scale", p.customScale)
    o.raw("graphics", graphicsJson(p.graphics))
    o.bool("ignore_artboards", p.ignoreArtboards)
    o.raw("marks_and_bleed", marksAndBleedJson(p.marksAndBleed))
    o.num("media_height", p.mediaHeight)
    o.str("media_size", p.mediaSize.rawValue)
    o.num("media_width", p.mediaWidth)
    o.str("orientation", p.orientation.rawValue)
    o.raw("output", outputJson(p.output))
    o.num("placement_x", p.placementX)
    o.num("placement_y", p.placementY)
    o.str("preset_name", p.presetName)
    o.str("print_layers", p.printLayers.rawValue)
    if let pn = p.printerName {
        o.str("printer_name", pn)
    } else {
        o.raw("printer_name", "null")
    }
    o.bool("reverse_order", p.reverseOrder)
    o.str("scaling_mode", p.scalingMode.rawValue)
    o.bool("skip_blank_artboards", p.skipBlankArtboards)
    o.num("tile_overlap_h", p.tileOverlapH)
    o.num("tile_overlap_v", p.tileOverlapV)
    o.str("tile_range", p.tileRange)
    o.bool("transverse", p.transverse)
    return o.build()
}

/// Serialize a Document to canonical test JSON.
///
/// The output is a compact JSON string with sorted keys and normalized
/// floats, suitable for byte-for-byte cross-language comparison.
///
/// Artboards and artboard_options are **omitted** from the output when
/// they carry their defaults (empty list, default options) so the
/// byte-for-byte contract with legacy Python fixtures (which predate
/// the artboards feature) still holds. Native docs authored with
/// artboards or non-default options serialize them explicitly.
package func documentToTestJson(_ doc: Document) -> String {
    let layers = doc.layers.map { elementJson(.layer($0)) }
    let o = pagesObj(doc)
    o.raw("layers", jsonArray(layers))
    o.int("selected_layer", doc.selectedLayer)
    o.raw("selection", selectionJson(Array(doc.selection)))
    // Symbols (master store, SYMBOLS.md §5): emit only when non-empty so
    // existing fixtures stay byte-identical, mirroring print_preferences /
    // artboards. Masters are sorted by id (the §2 deterministic-order rule);
    // an id-less master sorts as the empty string.
    if !doc.symbols.isEmpty {
        o.raw("symbols", symbolsJson(doc.symbols))
    }
    return o.build()
}

/// What a document says of its pages, each part only where it is not the default.
private func pagesObj(_ doc: Document) -> JsonObj {
    let o = JsonObj()
    if doc.artboardOptions != .default {
        o.raw("artboard_options", artboardOptionsJson(doc.artboardOptions))
    }
    if !doc.artboards.isEmpty {
        o.raw("artboards", artboardsJson(doc.artboards))
    }
    if doc.documentSetup != .default {
        o.raw("document_setup", documentSetupJson(doc.documentSetup))
    }
    if doc.printPreferences != .default {
        o.raw("print_preferences", printPreferencesJson(doc.printPreferences))
    }
    return o
}

/// The artboards, their options, the Document Setup and the print preferences as
/// one canonical JSON text, the binary format's; `nil` at their defaults.
/// Mirrors Rust `pages_json`.
func pagesJson(_ doc: Document) -> String? {
    let text = pagesObj(doc).build()
    return text == "{}" ? nil : text
}

/// The pages that `pagesJson` wrote; `nil` for a text that is none.
func readPagesJson(_ json: String) -> (artboards: [Artboard], options: ArtboardOptions, setup: DocumentSetup, print: PrintPreferences)? {
    guard let v = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any] else { return nil }
    return (parseArtboards(v["artboards"]), parseArtboardOptions(v["artboard_options"]),
            parseDocumentSetup(v["document_setup"]), parsePrintPreferences(v["print_preferences"]))
}

/// Serialize the master store as a sorted-by-id JSON array of element JSON.
/// Sorting is on `id` (id-less masters sort as the empty string) so the output
/// is deterministic regardless of storage order (SYMBOLS.md §2).
private func symbolsJson(_ symbols: [Element]) -> String {
    let sorted = symbols.sorted { ($0.id ?? "") < ($1.id ?? "") }
    return jsonArray(sorted.map { elementJson($0) })
}

// MARK: - JSON → Document parser (inverse of documentToTestJson)

/// Local alias to the shared strict JSON number reader (`JsonScalar.swift`).
private func jsonDouble(_ v: Any?) -> Double? {
    jsonNumber(v)
}

private func parseF(_ v: Any?) -> Double {
    jsonDouble(v) ?? 0.0
}

private func parseColor(_ v: Any?) -> Color {
    guard let d = v as? [String: Any] else { return Color(r: 0, g: 0, b: 0, a: 1) }
    // Missing or non-numeric alpha defaults to opaque (1.0), matching Rust
    // and Python. Explicit `"a": 0` stays 0.0; reject JSON booleans.
    let a = jsonDouble(d["a"]) ?? 1.0
    let space = d["space"] as? String ?? "rgb"
    switch space {
    case "hsb":
        return .hsb(h: parseF(d["h"]), s: parseF(d["s"]), b: parseF(d["b"]), a: a)
    case "cmyk":
        return .cmyk(c: parseF(d["c"]), m: parseF(d["m"]), y: parseF(d["y"]), k: parseF(d["k"]), a: a)
    default:
        return Color(r: parseF(d["r"]), g: parseF(d["g"]), b: parseF(d["b"]), a: a)
    }
}

private func parseFill(_ v: Any?) -> Fill? {
    guard let d = v as? [String: Any] else { return nil }
    let opacity = jsonDouble(d["opacity"]) ?? 1.0
    return Fill(color: parseColor(d["color"]), opacity: opacity)
}

/// A paint in hand, as a corpus case's `paint` states it.
func paintTestJson(fill: Fill?, stroke: Stroke?) -> String {
    "{\"fill\":\(fillJson(fill)),\"stroke\":\(strokeJson(stroke))}"
}

func paintFromTestJson(_ v: [String: Any]) -> (Fill?, Stroke?) { (parseFill(v["fill"]), parseStroke(v["stroke"])) }

private func parseStroke(_ v: Any?) -> Stroke? {
    guard let d = v as? [String: Any] else { return nil }
    let lc: LineCap
    switch d["linecap"] as? String ?? "butt" {
    case "round": lc = .round
    case "square": lc = .square
    default: lc = .butt
    }
    let lj: LineJoin
    switch d["linejoin"] as? String ?? "miter" {
    case "round": lj = .round
    case "bevel": lj = .bevel
    default: lj = .miter
    }
    let opacity = jsonDouble(d["opacity"]) ?? 1.0
    // The four extended stroke keys (absent ⇒ the default, matching the
    // writer's identity-omission convention). These took the initializer's
    // defaults here until 2026-07-28, which is why a dashed, inside-aligned
    // stroke came back solid and centred.
    let align: StrokeAlign
    switch d["align"] as? String ?? "center" {
    case "inside": align = .inside
    case "outside": align = .outside
    default: align = .center
    }
    let dashes = (d["dash_pattern"] as? [Any] ?? []).prefix(6).map { parseF($0) }
    let rawDashOffset = jsonDouble(d["dash_offset"]) ?? 0.0
    let dashOffset = (rawDashOffset.isFinite && rawDashOffset != 0.0) ? rawDashOffset : 0.0
    // The five arrowhead fields, absent when default (the writer's identity
    // omission). Measured in all three codecs by codec_field_survival (rows
    // added 2026-10-17); binary and SVG already carried them, and this reader
    // and its writer close test_json. Mirrors Rust `test_json_to_stroke`.
    return Stroke(color: parseColor(d["color"]), width: parseF(d["width"]),
                  linecap: lc, linejoin: lj,
                  miterLimit: jsonDouble(d["miter_limit"]) ?? 10.0,
                  align: align,
                  dashPattern: Array(dashes),
                  dashOffset: dashOffset,
                  dashAlignAnchors: jsonBool(d["dash_align_anchors"]) ?? false,
                  startArrow: Arrowhead(rawValue: d["start_arrow"] as? String ?? "none") ?? .none,
                  endArrow: Arrowhead(rawValue: d["end_arrow"] as? String ?? "none") ?? .none,
                  startArrowScale: jsonDouble(d["start_arrow_scale"]) ?? 100.0,
                  endArrowScale: jsonDouble(d["end_arrow_scale"]) ?? 100.0,
                  arrowAlign: d["arrow_align"] as? String == "center_at_end" ? .centerAtEnd : .tipAtEnd,
                  opacity: opacity)
}

func parseGradient(_ v: Any?) -> Gradient? {
    guard let d = v as? [String: Any] else { return nil }
    let stops = (d["stops"] as? [[String: Any]] ?? []).map { s in
        GradientStop(color: "#" + parseColor(s["color"]).toHex(),
                     opacity: jsonDouble(s["opacity"]) ?? 100,
                     location: parseF(s["location"]),
                     midpointToNext: jsonDouble(s["midpoint_to_next"]) ?? 50)
    }
    let nodes = (d["nodes"] as? [[String: Any]] ?? []).map { n in
        GradientNode(x: parseF(n["x"]), y: parseF(n["y"]),
                     color: "#" + parseColor(n["color"]).toHex(),
                     opacity: jsonDouble(n["opacity"]) ?? 100,
                     spread: jsonDouble(n["spread"]) ?? 25)
    }
    return Gradient(
        type: GradientType(rawValue: d["type"] as? String ?? "linear") ?? .linear,
        angle: parseF(d["angle"]),
        aspectRatio: jsonDouble(d["aspect_ratio"]) ?? 100,
        method: GradientMethod(rawValue: d["method"] as? String ?? "classic") ?? .classic,
        dither: jsonBool(d["dither"]) ?? false,
        strokeSubMode: StrokeSubMode(rawValue: d["stroke_sub_mode"] as? String ?? "within") ?? .within,
        stops: stops, nodes: nodes,
        radius: jsonDouble(d["radius"]) ?? 100,
        centerX: jsonDouble(d["center_x"]) ?? 0.5,
        centerY: jsonDouble(d["center_y"]) ?? 0.5,
        focusX: jsonDouble(d["focus_x"]),
        focusY: jsonDouble(d["focus_y"]),
        spreadMethod: SpreadMethod(rawValue: d["spread_method"] as? String ?? "pad") ?? .pad
    ).fromBefore(saysRadius: d["radius"] != nil && !(d["radius"] is NSNull))
}

private func parseMask(_ v: Any?) -> Mask? {
    guard let d = v as? [String: Any], d["subtree"] != nil else { return nil }
    return Mask(subtreeElement: parseElement(d["subtree"]),
                clip: jsonBool(d["clip"]) ?? true,
                invert: jsonBool(d["invert"]) ?? false,
                disabled: jsonBool(d["disabled"]) ?? false,
                linked: jsonBool(d["linked"]) ?? true,
                unlinkTransform: parseTransform(d["unlink_transform"]))
}

private func parseWidthPoints(_ v: Any?) -> [StrokeWidthPoint] {
    (v as? [[String: Any]] ?? []).map {
        StrokeWidthPoint(t: parseF($0["t"]), widthLeft: parseF($0["width_left"]),
                         widthRight: parseF($0["width_right"]))
    }
}

/// Read back the twelve extended fields `extendedElementFields` writes.
/// Kept as a post-pass over the built element rather than threaded through the
/// twelve constructor calls below: every kind that can hold a field gets it
/// from ONE place, so a new element kind cannot silently miss one. Every
/// helper it routes through is clone-then-mutate, so this pass adds no new
/// omission site. Mirrors Rust `apply_extended_element_fields`.
private func applyExtendedElementFields(_ elem: Element, _ d: [String: Any]) -> Element {
    var e = elem.withCommon(
        blendMode: BlendMode(rawValue: d["mode"] as? String ?? "normal") ?? .normal)
    e = withMask(e, mask: parseMask(d["mask"]))
    e = withFillGradient(e, fillGradient: parseGradient(d["fill_gradient"]))
    e = withStrokeGradient(e, strokeGradient: parseGradient(d["stroke_gradient"]))
    e = withWidthPoints(e, widthPoints: parseWidthPoints(d["width_points"]))
    if case .path = e {
        e = withStrokeBrush(e, strokeBrush: d["stroke_brush"] as? String)
        e = withStrokeBrushOverrides(e, overrides: d["stroke_brush_overrides"] as? String)
        if case .path(var p) = e {
            p.toolOrigin = d["tool_origin"] as? String
            e = .path(p)
        }
    }
    // The container-only flags. The `group` / `layer` arms of `parseElement`
    // still take the initializer defaults, exactly as `parseCommon` leaves the
    // blend mode alone: this post-pass is the ONE place either flag is read,
    // so a new container kind cannot silently miss it, and it routes through a
    // clone-then-mutate helper so no copy site is created.
    e = withContainerBlendFlags(e,
                                isolatedBlending: jsonBool(d["isolated_blending"]) ?? false,
                                knockoutGroup: jsonBool(d["knockout_group"]) ?? false)
    // A layer's own colour, clone-then-mutate like the flags above.
    if case .layer(var l) = e {
        l.color = normalizeLayerColor(d["color"] as? String)
        l.prints = jsonBool(d["print"]) ?? true
        e = .layer(l)
    }
    return e
}

private func parseTransform(_ v: Any?) -> Transform? {
    guard let d = v as? [String: Any] else { return nil }
    return Transform(a: parseF(d["a"]), b: parseF(d["b"]), c: parseF(d["c"]),
                     d: parseF(d["d"]), e: parseF(d["e"]), f: parseF(d["f"]))
}

/// The test-JSON transform parser, reachable from the AlgorithmRoundtrip
/// target so a fixture's `layer_transform` (the element_evaluated_bounds
/// family's ancestor leg) goes through the SAME parser the element's own
/// `transform` does. Distinctly named because widening this one to `package`
/// made the call in OpApply.swift ambiguous: the module holds three other
/// `parseTransform` declarations (private free functions in OpApply.swift and
/// Svg.swift, and a private static one in WorkspaceIcon.swift).
package func parseTestJsonTransform(_ v: Any?) -> Transform? {
    parseTransform(v)
}

private func parseVisibility(_ v: Any?) -> Visibility {
    switch v as? String ?? "preview" {
    case "invisible": return .invisible
    case "outline": return .outline
    default: return .preview
    }
}

private func parseCommon(_ d: [String: Any]) -> (Double, Transform?, Bool, Visibility, String?, String?) {
    (parseF(d["opacity"]),
     parseTransform(d["transform"]),
     jsonBool(d["locked"]) ?? false,
     parseVisibility(d["visibility"]),
     d["name"] as? String,
     d["id"] as? String)
}

private func parsePathCommands(_ v: Any?) -> [PathCommand] {
    guard let arr = v as? [[String: Any]] else { return [] }
    return arr.map { c in
        switch c["cmd"] as? String ?? "" {
        case "M": return .moveTo(parseF(c["x"]), parseF(c["y"]))
        case "L": return .lineTo(parseF(c["x"]), parseF(c["y"]))
        case "C": return .curveTo(x1: parseF(c["x1"]), y1: parseF(c["y1"]),
                                  x2: parseF(c["x2"]), y2: parseF(c["y2"]),
                                  x: parseF(c["x"]), y: parseF(c["y"]))
        case "S": return .smoothCurveTo(x2: parseF(c["x2"]), y2: parseF(c["y2"]),
                                        x: parseF(c["x"]), y: parseF(c["y"]))
        case "Q": return .quadTo(x1: parseF(c["x1"]), y1: parseF(c["y1"]),
                                 x: parseF(c["x"]), y: parseF(c["y"]))
        case "T": return .smoothQuadTo(parseF(c["x"]), parseF(c["y"]))
        case "A": return .arcTo(rx: parseF(c["rx"]), ry: parseF(c["ry"]),
                                rotation: parseF(c["x_rotation"]),
                                largeArc: jsonBool(c["large_arc"]) ?? false,
                                sweep: jsonBool(c["sweep"]) ?? false,
                                x: parseF(c["x"]), y: parseF(c["y"]))
        default: return .closePath
        }
    }
}

private func parsePoints(_ v: Any?) -> [(Double, Double)] {
    guard let arr = v as? [[Any]] else { return [] }
    return arr.map { p in
        (parseF(p[0]), parseF(p[1]))
    }
}

/// A Test-JSON tspan `id`: the number's value when that value is an id in the
/// declared domain, else 0.
///
/// CROSS_LANGUAGE_TESTING.md's Tspan notes declare `id` a monotonic `u32`.
/// Nothing in that file gives a meaning to a value outside the domain, so each
/// one reads as 0 — the answer both ports already gave for a negative, missing
/// or non-numeric id. Before risk R9 this port's `NSNumber.intValue` truncated a
/// fraction to 3 and `UInt32(_:)` of a negative was a precondition failure.
///
/// jas_dioxus read this slot with `as_u64().unwrap_or(0) as u32` until the same
/// corpus was written; that form parted the ports twice (`3.0` → 0 there and 3
/// here, `4294967297` → 1 there and 0 here) and now spells the rule below. See
/// `parse_tspan_id` in jas_dioxus/src/geometry/test_json.rs for why neither of
/// those two answers survived, and
/// `test_fixtures/algorithms/tspan_id_from_json.json` for the shared gate.
func tspanIdFromJson(_ any: Any?) -> UInt32 {
    // A JSON `true` is boxed as an NSNumber whose doubleValue is 1, so without
    // `isBool` this read `"id": true` as the id 1 while jas_dioxus's `as_f64()`
    // on a JSON bool is None and read 0. A boolean is not a number; it takes the
    // same road as a string or a null.
    guard let n = any as? NSNumber, !n.isBool else { return 0 }
    let d = n.doubleValue
    guard d >= 0, d <= 4_294_967_295, d == d.rounded(.towardZero) else { return 0 }
    return UInt32(d)
}

/// Parse the canonical-JSON `tspans` array, or fall back to the
/// legacy `content: String` shape and wrap it in a single default
/// tspan. Keeps older fixtures readable during the migration.
private func parseTspansOrLegacy(_ d: [String: Any]) -> [Tspan] {
    if let arr = d["tspans"] as? [[String: Any]] {
        return arr.map { parseTspan($0) }
    }
    let content = d["content"] as? String ?? ""
    return [Tspan(id: 0, content: content)]
}

/// Parse a single tspan dict from canonical JSON.
private func parseTspanFill(_ v: Any?) -> TspanFill? {
    guard let v = v, !(v is NSNull) else { return nil }
    if let s = v as? String, s == "none" { return .noFill }
    return parseFill(v).map { .paint($0) }
}

private func parseTspanStroke(_ v: Any?) -> TspanStroke? {
    guard let v = v, !(v is NSNull) else { return nil }
    if let s = v as? String, s == "none" { return .noStroke }
    return parseStroke(v).map { .paint($0) }
}

private func parseTspan(_ d: [String: Any]) -> Tspan {
    let decor: [String]?
    if let arr = d["text_decoration"] as? [Any] {
        decor = arr.compactMap { $0 as? String }
    } else {
        decor = nil
    }
    return Tspan(
        // tspanIdFromJson, not a bare cast: `UInt32(_:)` of a negative Int is a
        // precondition failure here and the domain rule is shared with
        // jas_dioxus's parse_tspan_id (risk R9).
        id: tspanIdFromJson(d["id"]),
        content: d["content"] as? String ?? "",
        baselineShift: jsonDouble(d["baseline_shift"]),
        dx: jsonDouble(d["dx"]),
        fill: parseTspanFill(d["fill"]),
        stroke: parseTspanStroke(d["stroke"]),
        fontFamily: d["font_family"] as? String,
        fontSize: jsonDouble(d["font_size"]),
        fontStyle: d["font_style"] as? String,
        fontVariant: d["font_variant"] as? String,
        fontWeight: d["font_weight"] as? String,
        jasAaMode: d["jas_aa_mode"] as? String,
        jasFractionalWidths: jsonBool(d["jas_fractional_widths"]),
        jasKerningMode: d["jas_kerning_mode"] as? String,
        jasNoBreak: jsonBool(d["jas_no_break"]),
        jasScript: d["jas_script"] as? String,
        horizontalScale: jsonDouble(d["horizontal_scale"]),
        verticalScale: jsonDouble(d["vertical_scale"]),
        jasRole: d["jas_role"] as? String,
        jasLeftIndent: jsonDouble(d["jas_left_indent"]),
        jasRightIndent: jsonDouble(d["jas_right_indent"]),
        jasHyphenate: jsonBool(d["jas_hyphenate"]),
        jasHangingPunctuation: jsonBool(d["jas_hanging_punctuation"]),
        jasListStyle: d["jas_list_style"] as? String,
        textAlign: d["text_align"] as? String,
        textAlignLast: d["text_align_last"] as? String,
        textIndent: jsonDouble(d["text_indent"]),
        jasSpaceBefore: jsonDouble(d["jas_space_before"]),
        jasSpaceAfter: jsonDouble(d["jas_space_after"]),
        jasWordSpacingMin: jsonDouble(d["jas_word_spacing_min"]),
        jasWordSpacingDesired: jsonDouble(d["jas_word_spacing_desired"]),
        jasWordSpacingMax: jsonDouble(d["jas_word_spacing_max"]),
        jasLetterSpacingMin: jsonDouble(d["jas_letter_spacing_min"]),
        jasLetterSpacingDesired: jsonDouble(d["jas_letter_spacing_desired"]),
        jasLetterSpacingMax: jsonDouble(d["jas_letter_spacing_max"]),
        jasGlyphScalingMin: jsonDouble(d["jas_glyph_scaling_min"]),
        jasGlyphScalingDesired: jsonDouble(d["jas_glyph_scaling_desired"]),
        jasGlyphScalingMax: jsonDouble(d["jas_glyph_scaling_max"]),
        jasAutoLeading: jsonDouble(d["jas_auto_leading"]),
        jasSingleWordJustify: d["jas_single_word_justify"] as? String,
        jasHyphenateMinWord: jsonDouble(d["jas_hyphenate_min_word"]),
        jasHyphenateMinBefore: jsonDouble(d["jas_hyphenate_min_before"]),
        jasHyphenateMinAfter: jsonDouble(d["jas_hyphenate_min_after"]),
        jasHyphenateLimit: jsonDouble(d["jas_hyphenate_limit"]),
        jasHyphenateZone: jsonDouble(d["jas_hyphenate_zone"]),
        jasHyphenateBias: jsonDouble(d["jas_hyphenate_bias"]),
        jasHyphenateCapitalized: jsonBool(d["jas_hyphenate_capitalized"]),
        letterSpacing: jsonDouble(d["letter_spacing"]),
        lineHeight: jsonDouble(d["line_height"]),
        rotate: jsonDouble(d["rotate"]),
        styleName: d["style_name"] as? String,
        textDecoration: decor,
        textRendering: d["text_rendering"] as? String,
        textTransform: d["text_transform"] as? String,
        transform: parseTransform(d["transform"]),
        xmlLang: d["xml_lang"] as? String
    )
}

/// Accept the canonical text_decoration form (sorted array) or the
/// legacy CSS string, normalising to the space-separated CSS form
/// Swift's `Text.textDecoration: String` field stores.
private func parseTextDecorationField(_ v: Any?) -> String {
    if let arr = v as? [String] {
        // An empty list is the word that Rust and the reference read.
        return arr.isEmpty ? "none" : arr.joined(separator: " ")
    }
    if let s = v as? String { return s }
    return "none"
}

/// Parse a single recipe op dict ({op, params, targets}) back into a
/// PrimitiveOp. `params` is kept verbatim as [String: Any] (the same shape the
/// harness builds and replay reads); `targets` is a string array.
private func parseRecordedOp(_ d: [String: Any]) -> PrimitiveOp {
    let op = d["op"] as? String ?? ""
    let params = d["params"] as? [String: Any] ?? [:]
    let targets = (d["targets"] as? [Any] ?? []).compactMap { $0 as? String }
    return PrimitiveOp(op: op, params: params, targets: targets)
}

package func parseElement(_ v: Any?) -> Element {
    guard let d = v as? [String: Any] else { fatalError("Expected JSON object for element") }
    return applyExtendedElementFields(parseElementBase(d), d)
}

/// THIS READER IS STRICT ON PURPOSE, and the reason is the READER'S OWN.
///
/// An unknown `type` traps (see the `default` arm below). In particular a
/// stray `"circle"` -- the kind the model lost on 2026-07-30, one round kind,
/// JYH -- is REFUSED here, even though `Binary.swift` still reads legacy
/// `tagCircle` because .bin is a persisted user format.
///
/// The strictness protects against a STALE FIXTURE INPUT being silently
/// REINTERPRETED. 51 goldens were rewritten that day; if one setup document
/// had kept `"type":"circle"` and this reader were tolerant, it would quietly
/// become a round ellipse and the test would PASS -- while testing something
/// other than what the fixture says it tests. A passing test that tests the
/// wrong thing is worse than a failing one.
///
/// THE REASON THIS COMMENT USED TO GIVE WAS WRONG, and it was refuted by
/// MEASUREMENT rather than spotted by reading: Flask (the Windows seat)
/// checked the corpus runners. They compare the produced canonical JSON as a
/// STRING against a pinned golden, so a port that kept WRITING
/// `"type":"circle"` fails on the string no matter what this reader tolerates.
/// The writer side was never the reader's job. Correction adopted 2026-07-30.
/// Mirrors `parse_element_base` in jas_dioxus/src/geometry/test_json.rs.
private func parseElementBase(_ d: [String: Any]) -> Element {
    let typ = d["type"] as? String ?? ""
    let (opacity, transform, locked, visibility, name, id) = parseCommon(d)

    switch typ {
    case "line":
        return .line(Line(x1: parseF(d["x1"]), y1: parseF(d["y1"]),
                          x2: parseF(d["x2"]), y2: parseF(d["y2"]),
                          stroke: parseStroke(d["stroke"]),
                          opacity: opacity, transform: transform, locked: locked,
                          visibility: visibility, name: name, id: id))
    case "rect":
        return .rect(Rect(x: parseF(d["x"]), y: parseF(d["y"]),
                          width: parseF(d["width"]), height: parseF(d["height"]),
                          rx: parseF(d["rx"]), ry: parseF(d["ry"]),
                          fill: parseFill(d["fill"]), stroke: parseStroke(d["stroke"]),
                          opacity: opacity, transform: transform, locked: locked,
                          visibility: visibility, name: name, id: id))
    case "ellipse":
        return .ellipse(Ellipse(cx: parseF(d["cx"]), cy: parseF(d["cy"]),
                                rx: parseF(d["rx"]), ry: parseF(d["ry"]),
                                fill: parseFill(d["fill"]), stroke: parseStroke(d["stroke"]),
                                opacity: opacity, transform: transform, locked: locked,
                                visibility: visibility, name: name, id: id))
    case "polyline":
        return .polyline(Polyline(points: parsePoints(d["points"]),
                                  fill: parseFill(d["fill"]), stroke: parseStroke(d["stroke"]),
                                  opacity: opacity, transform: transform, locked: locked,
                                  visibility: visibility, name: name, id: id))
    case "polygon":
        return .polygon(Polygon(points: parsePoints(d["points"]),
                                fill: parseFill(d["fill"]), stroke: parseStroke(d["stroke"]),
                                opacity: opacity, transform: transform, locked: locked,
                                visibility: visibility, name: name, id: id))
    case "path":
        // Absent `fill_rule` means the `nonzero` default, matching the
        // serializer's identity-omission convention.
        let pathFillRule: FillRule =
            (d["fill_rule"] as? String) == "evenodd" ? .evenodd : .nonzero
        return .path(Path(d: parsePathCommands(d["d"]),
                          fill: parseFill(d["fill"]), stroke: parseStroke(d["stroke"]),
                          opacity: opacity, transform: transform, locked: locked,
                          visibility: visibility, name: name, id: id,
                          fillRule: pathFillRule))
    case "text":
        let tspans = parseTspansOrLegacy(d)
        return .text(Text(x: parseF(d["x"]), y: parseF(d["y"]),
                          tspans: tspans,
                          fontFamily: d["font_family"] as? String ?? "sans-serif",
                          fontSize: parseF(d["font_size"]),
                          fontWeight: d["font_weight"] as? String ?? "normal",
                          fontStyle: d["font_style"] as? String ?? "normal",
                          textDecoration: parseTextDecorationField(d["text_decoration"]),
                          textTransform: d["text_transform"] as? String ?? "",
                          fontVariant: d["font_variant"] as? String ?? "",
                          baselineShift: d["baseline_shift"] as? String ?? "",
                          lineHeight: d["line_height"] as? String ?? "",
                          letterSpacing: d["letter_spacing"] as? String ?? "",
                          xmlLang: d["xml_lang"] as? String ?? "",
                          aaMode: d["jas_aa_mode"] as? String ?? "",
                          rotate: d["rotate"] as? String ?? "",
                          horizontalScale: d["horizontal_scale"] as? String ?? "",
                          verticalScale: d["vertical_scale"] as? String ?? "",
                          kerning: d["jas_kerning_mode"] as? String ?? "",
                          textAnchor: d["text_anchor"] as? String ?? "",
                          width: parseF(d["width"]), height: parseF(d["height"]),
                          fill: parseFill(d["fill"]), stroke: parseStroke(d["stroke"]),
                          opacity: opacity, transform: transform, locked: locked,
                          visibility: visibility, name: name, id: id))
    case "text_path":
        let tspans = parseTspansOrLegacy(d)
        return .textPath(TextPath(d: parsePathCommands(d["d"]),
                                  tspans: tspans,
                                  startOffset: parseF(d["start_offset"]),
                                  fontFamily: d["font_family"] as? String ?? "sans-serif",
                                  fontSize: parseF(d["font_size"]),
                                  fontWeight: d["font_weight"] as? String ?? "normal",
                                  fontStyle: d["font_style"] as? String ?? "normal",
                                  textDecoration: parseTextDecorationField(d["text_decoration"]),
                                  textTransform: d["text_transform"] as? String ?? "",
                                  fontVariant: d["font_variant"] as? String ?? "",
                                  baselineShift: d["baseline_shift"] as? String ?? "",
                                  lineHeight: d["line_height"] as? String ?? "",
                                  letterSpacing: d["letter_spacing"] as? String ?? "",
                                  xmlLang: d["xml_lang"] as? String ?? "",
                                  aaMode: d["jas_aa_mode"] as? String ?? "",
                                  rotate: d["rotate"] as? String ?? "",
                                  horizontalScale: d["horizontal_scale"] as? String ?? "",
                                  verticalScale: d["vertical_scale"] as? String ?? "",
                                  kerning: d["jas_kerning_mode"] as? String ?? "",
                                  textAnchor: d["text_anchor"] as? String ?? "",
                                  fill: parseFill(d["fill"]), stroke: parseStroke(d["stroke"]),
                                  opacity: opacity, transform: transform, locked: locked,
                                  visibility: visibility, name: name, id: id))
    case "group":
        let children = (d["children"] as? [Any] ?? []).map { parseElement($0) }
        return .group(Group(children: children, opacity: opacity, transform: transform,
                            locked: locked, visibility: visibility, name: name, id: id))
    case "layer":
        let children = (d["children"] as? [Any] ?? []).map { parseElement($0) }
        // After Layer.name → common-name merge, Layer reads its name from
        // the same `name` JSON field as every other element (parsed into
        // the local `name` binding by parseCommon).
        return .layer(Layer(name: name, children: children, opacity: opacity, transform: transform,
                            locked: locked, visibility: visibility, id: id))
    case "live":
        let kind = d["kind"] as? String ?? ""
        // The paint the element holds itself; an absent key is none.
        let (fill, stroke) = (parseFill(d["fill"]), parseStroke(d["stroke"]))
        switch kind {
        case "compound_shape":
            let operation = CompoundOperation(rawValue: d["operation"] as? String ?? "union") ?? .union
            let operands = (d["children"] as? [Any] ?? []).map { parseElement($0) }
            return .live(.compoundShape(CompoundShape(
                operation: operation, operands: operands, name: name, id: id,
                fill: fill, stroke: stroke,
                opacity: opacity, transform: transform,
                locked: locked, visibility: visibility)))
        case "reference":
            let target = ElementRef(d["target"] as? String ?? "")
            // Symbols P4: the instance `transform` field rides the
            // `instance_transform` key (absent ⇒ nil / null ⇒ nil).
            return .live(.reference(ReferenceElem(
                target: target,
                name: name,
                id: id,
                transform: transform,
                instanceTransform: parseTransform(d["instance_transform"]),
                fill: fill, stroke: stroke,
                opacity: opacity, locked: locked, visibility: visibility)))
        case "recorded":
            // RECORDED_ELEMENTS.md §8: read the input ids and the recipe ops
            // back into a RecordedElem. The recipe ops parse {op, params,
            // targets}; params is held as [String: Any] (the same shape the
            // harness builds), routed straight back into evaluate / replay.
            let inputs = (d["inputs"] as? [Any] ?? [])
                .compactMap { $0 as? String }
                .map { ElementRef($0) }
            let ops = (d["ops"] as? [[String: Any]] ?? []).map { parseRecordedOp($0) }
            return .live(.recorded(RecordedElem(
                ops: ops, inputs: inputs, name: name, fill: fill, stroke: stroke, id: id,
                transform: transform, opacity: opacity,
                locked: locked, visibility: visibility)))
        case "generated":
            // CONCEPTS.md §6: read the concept id + parameter values back into
            // a GeneratedElem.
            let conceptId = d["concept"] as? String ?? ""
            let params = d["params"] as? [String: Any] ?? [:]
            return .live(.generated(GeneratedElem(
                conceptId: conceptId, params: params, name: name, fill: fill, stroke: stroke, id: id,
                transform: transform, opacity: opacity,
                locked: locked, visibility: visibility)))
        case "transformed":
            // Strict, like jas_dioxus: a wrapper with no matrix or no Scale
            // Strokes choice is refused, never defaulted.
            guard let matrix = parseTransform(d["matrix"]) else {
                fatalError("transformed: no matrix in \(d)")
            }
            guard let scaleStrokes = jsonBool(d["scale_strokes"]) else {
                fatalError("transformed: no scale_strokes in \(d)")
            }
            return .live(.transformed(TransformedElem(
                child: parseElement(d["child"]), matrix: matrix, scaleStrokes: scaleStrokes,
                name: name, id: id, transform: transform, opacity: opacity,
                locked: locked, visibility: visibility)))
        default:
            fatalError("Unknown live kind: \(kind)")
        }
    // Strict by design -- a stale fixture is refused, never reinterpreted.
    // See the doc comment on this function for why (and for the reason it
    // does NOT give any more).
    default:
        fatalError("Unknown element type: \(typ)")
    }
}

/// DECODE ORDER IS THE STORED ORDER. A codec reads back what was written — it
/// neither reorders nor deduplicates, so a duplicate entry in a golden survives
/// the round trip and is visible rather than silently repaired here. Mirrors
/// Rust `parse_selection`, which collects into the `Vec` directly.
private func parseSelection(_ v: Any?) -> Selection {
    guard let arr = v as? [[String: Any]] else { return [] }
    var sel: Selection = []
    for es in arr {
        let path = (es["path"] as? [Any] ?? []).map { ($0 as! NSNumber).intValue }
        let kind: SelectionKind
        if let s = es["kind"] as? String {
            kind = s == "all" ? .all : .all
        } else if let obj = es["kind"] as? [String: Any],
                  let partial = obj["partial"] as? [Any] {
            let cps = partial.map { ($0 as! NSNumber).intValue }
            kind = .partial(SortedCps(cps))
        } else {
            kind = .all
        }
        sel.append(ElementSelection(path: path, kind: kind))
    }
    return sel
}

private func parseArtboard(_ v: [String: Any]) -> Artboard {
    let rawAspect = parseF(v["video_ruler_pixel_aspect_ratio"])
    return Artboard(
        id: (v["id"] as? String) ?? "",
        name: (v["name"] as? String) ?? "",
        x: parseF(v["x"]),
        y: parseF(v["y"]),
        width: parseF(v["width"]),
        height: parseF(v["height"]),
        fill: ArtboardFill.fromCanonical((v["fill"] as? String) ?? "transparent"),
        showCenterMark: jsonBool(v["show_center_mark"]) ?? false,
        showCrossHairs: jsonBool(v["show_cross_hairs"]) ?? false,
        showVideoSafeAreas: jsonBool(v["show_video_safe_areas"]) ?? false,
        videoRulerPixelAspectRatio: rawAspect == 0.0 ? 1.0 : rawAspect
    )
}

private func parseArtboards(_ v: Any?) -> [Artboard] {
    // Missing key → empty; load-time invariant repair happens at
    // the app layer, not here (matches Python / Rust contract).
    guard let arr = v as? [[String: Any]] else { return [] }
    return arr.map(parseArtboard)
}

private func parseArtboardOptions(_ v: Any?) -> ArtboardOptions {
    guard let d = v as? [String: Any] else { return .default }
    return ArtboardOptions(
        fadeRegionOutsideArtboard: jsonBool(d["fade_region_outside_artboard"]) ?? true,
        updateWhileDragging: jsonBool(d["update_while_dragging"]) ?? true
    )
}

private func parseDocumentSetup(_ v: Any?) -> DocumentSetup {
    guard let d = v as? [String: Any] else { return .default }
    let def = DocumentSetup.default
    return DocumentSetup(
        bleedTop: jsonDouble(d["bleed_top"]) ?? def.bleedTop,
        bleedRight: jsonDouble(d["bleed_right"]) ?? def.bleedRight,
        bleedBottom: jsonDouble(d["bleed_bottom"]) ?? def.bleedBottom,
        bleedLeft: jsonDouble(d["bleed_left"]) ?? def.bleedLeft,
        bleedUniform: jsonBool(d["bleed_uniform"]) ?? def.bleedUniform,
        showImagesOutline: jsonBool(d["show_images_outline"]) ?? def.showImagesOutline,
        highlightSubstitutedGlyphs: jsonBool(d["highlight_substituted_glyphs"]) ?? def.highlightSubstitutedGlyphs,
        gridSize: jsonDouble(d["grid_size"]) ?? def.gridSize,
        gridColor: (d["grid_color"] as? String) ?? def.gridColor,
        paperColor: (d["paper_color"] as? String) ?? def.paperColor,
        simulateColoredPaper: jsonBool(d["simulate_colored_paper"]) ?? def.simulateColoredPaper,
        transparencyFlattenerPreset: FlattenerPreset(rawValue: (d["transparency_flattener_preset"] as? String) ?? "") ?? def.transparencyFlattenerPreset,
        discardWhiteOverprint: jsonBool(d["discard_white_overprint"]) ?? def.discardWhiteOverprint,
        pageIsolatedBlending: jsonBool(d["page_isolated_blending"]) ?? def.pageIsolatedBlending,
        pageKnockoutGroup: jsonBool(d["page_knockout_group"]) ?? def.pageKnockoutGroup
    )
}

private func parseAdvanced(_ v: Any?) -> Advanced {
    guard let d = v as? [String: Any] else { return .default }
    let def = Advanced.default
    return Advanced(
        printAsBitmap: jsonBool(d["print_as_bitmap"]) ?? def.printAsBitmap,
        overprintFlattenerPreset: FlattenerPreset(rawValue: (d["overprint_flattener_preset"] as? String) ?? "") ?? def.overprintFlattenerPreset
    )
}

private func parseColorManagement(_ v: Any?) -> ColorManagement {
    guard let d = v as? [String: Any] else { return .default }
    let def = ColorManagement.default
    return ColorManagement(
        documentProfile: (d["document_profile"] as? String) ?? def.documentProfile,
        colorHandling: ColorHandling(rawValue: (d["color_handling"] as? String) ?? "") ?? def.colorHandling,
        printerProfile: (d["printer_profile"] as? String) ?? def.printerProfile,
        renderingIntent: RenderingIntent(rawValue: (d["rendering_intent"] as? String) ?? "") ?? def.renderingIntent,
        preserveRgbNumbers: jsonBool(d["preserve_rgb_numbers"]) ?? def.preserveRgbNumbers
    )
}

private func parseGraphics(_ v: Any?) -> Graphics {
    guard let d = v as? [String: Any] else { return .default }
    let def = Graphics.default
    return Graphics(
        flatness: jsonDouble(d["flatness"]) ?? def.flatness,
        fontDownload: FontDownload(rawValue: (d["font_download"] as? String) ?? "") ?? def.fontDownload,
        postscriptLevel: PostScriptLevel(rawValue: (d["postscript_level"] as? String) ?? "") ?? def.postscriptLevel,
        dataFormat: DataFormat(rawValue: (d["data_format"] as? String) ?? "") ?? def.dataFormat,
        compatibleGradientPrinting: jsonBool(d["compatible_gradient_printing"]) ?? def.compatibleGradientPrinting,
        rasterEffectsResolution: jsonDouble(d["raster_effects_resolution"]) ?? def.rasterEffectsResolution
    )
}

private func parseInkOverride(_ v: Any?) -> InkOverride {
    guard let d = v as? [String: Any] else {
        return InkOverride(name: "")
    }
    return InkOverride(
        name: (d["name"] as? String) ?? "",
        print: jsonBool(d["print"]) ?? true,
        frequency: jsonDouble(d["frequency"]) ?? 75.0,
        angle: jsonDouble(d["angle"]) ?? 45.0,
        dotShape: DotShape(rawValue: (d["dot_shape"] as? String) ?? "") ?? .round
    )
}

private func parseOutput(_ v: Any?) -> Output {
    guard let d = v as? [String: Any] else { return .default }
    let def = Output.default
    let inks: [InkOverride] = {
        if let arr = d["inks"] as? [Any] {
            return arr.map { parseInkOverride($0) }
        }
        return def.inks
    }()
    return Output(
        mode: OutputMode(rawValue: (d["mode"] as? String) ?? "") ?? def.mode,
        emulsion: Emulsion(rawValue: (d["emulsion"] as? String) ?? "") ?? def.emulsion,
        imagePolarity: ImagePolarity(rawValue: (d["image_polarity"] as? String) ?? "") ?? def.imagePolarity,
        printerResolution: (d["printer_resolution"] as? String) ?? def.printerResolution,
        convertSpotToProcess: jsonBool(d["convert_spot_to_process"]) ?? def.convertSpotToProcess,
        overprintBlack: jsonBool(d["overprint_black"]) ?? def.overprintBlack,
        inks: inks
    )
}

private func parseMarksAndBleed(_ v: Any?) -> MarksAndBleed {
    guard let d = v as? [String: Any] else { return .default }
    let def = MarksAndBleed.default
    return MarksAndBleed(
        allPrinterMarks: jsonBool(d["all_printer_marks"]) ?? def.allPrinterMarks,
        trimMarks: jsonBool(d["trim_marks"]) ?? def.trimMarks,
        registrationMarks: jsonBool(d["registration_marks"]) ?? def.registrationMarks,
        colorBars: jsonBool(d["color_bars"]) ?? def.colorBars,
        pageInformation: jsonBool(d["page_information"]) ?? def.pageInformation,
        printerMarkType: PrinterMarkType(rawValue: (d["printer_mark_type"] as? String) ?? "") ?? def.printerMarkType,
        trimMarkWeight: jsonDouble(d["trim_mark_weight"]) ?? def.trimMarkWeight,
        markOffset: jsonDouble(d["mark_offset"]) ?? def.markOffset,
        useDocumentBleed: jsonBool(d["use_document_bleed"]) ?? def.useDocumentBleed,
        bleedTop: jsonDouble(d["bleed_top"]) ?? def.bleedTop,
        bleedRight: jsonDouble(d["bleed_right"]) ?? def.bleedRight,
        bleedBottom: jsonDouble(d["bleed_bottom"]) ?? def.bleedBottom,
        bleedLeft: jsonDouble(d["bleed_left"]) ?? def.bleedLeft
    )
}

private func parsePrintPreferences(_ v: Any?) -> PrintPreferences {
    guard let d = v as? [String: Any] else { return .default }
    let def = PrintPreferences.default
    let printer: String? = {
        if let s = d["printer_name"] as? String { return s }
        return nil
    }()
    return PrintPreferences(
        presetName: (d["preset_name"] as? String) ?? def.presetName,
        printerName: printer,
        copies: jsonInt(d["copies"]) ?? def.copies,
        collate: jsonBool(d["collate"]) ?? def.collate,
        reverseOrder: jsonBool(d["reverse_order"]) ?? def.reverseOrder,
        artboardRangeMode: ArtboardRangeMode(rawValue: (d["artboard_range_mode"] as? String) ?? "") ?? def.artboardRangeMode,
        artboardRange: (d["artboard_range"] as? String) ?? def.artboardRange,
        ignoreArtboards: jsonBool(d["ignore_artboards"]) ?? def.ignoreArtboards,
        skipBlankArtboards: jsonBool(d["skip_blank_artboards"]) ?? def.skipBlankArtboards,
        mediaSize: MediaSize(rawValue: (d["media_size"] as? String) ?? "") ?? def.mediaSize,
        mediaWidth: jsonDouble(d["media_width"]) ?? def.mediaWidth,
        mediaHeight: jsonDouble(d["media_height"]) ?? def.mediaHeight,
        orientation: Orientation(rawValue: (d["orientation"] as? String) ?? "") ?? def.orientation,
        autoRotate: jsonBool(d["auto_rotate"]) ?? def.autoRotate,
        transverse: jsonBool(d["transverse"]) ?? def.transverse,
        printLayers: PrintLayers(rawValue: (d["print_layers"] as? String) ?? "") ?? def.printLayers,
        placementX: jsonDouble(d["placement_x"]) ?? def.placementX,
        placementY: jsonDouble(d["placement_y"]) ?? def.placementY,
        scalingMode: ScalingMode(rawValue: (d["scaling_mode"] as? String) ?? "") ?? def.scalingMode,
        customScale: jsonDouble(d["custom_scale"]) ?? def.customScale,
        tileOverlapH: jsonDouble(d["tile_overlap_h"]) ?? def.tileOverlapH,
        tileOverlapV: jsonDouble(d["tile_overlap_v"]) ?? def.tileOverlapV,
        tileRange: (d["tile_range"] as? String) ?? def.tileRange,
        marksAndBleed: parseMarksAndBleed(d["marks_and_bleed"]),
        output: parseOutput(d["output"]),
        graphics: parseGraphics(d["graphics"]),
        colorManagement: parseColorManagement(d["color_management"]),
        advanced: parseAdvanced(d["advanced"])
    )
}

/// Parse canonical test JSON into a Document.
///
/// This is the inverse of ``documentToTestJson(_:)``.
package func testJsonToDocument(_ json: String) -> Document {
    let data = json.data(using: .utf8)!
    let v = try! JSONSerialization.jsonObject(with: data) as! [String: Any]
    let layerValues = v["layers"] as? [Any] ?? []
    let layers: [Layer] = layerValues.map { lv in
        let elem = parseElement(lv)
        guard case .layer(let l) = elem else { fatalError("Expected layer element") }
        return l
    }
    let selectedLayer = jsonInt(v["selected_layer"]) ?? 0
    let selection = parseSelection(v["selection"])
    let artboards = parseArtboards(v["artboards"])
    let artboardOptions = parseArtboardOptions(v["artboard_options"])
    let documentSetup = parseDocumentSetup(v["document_setup"])
    let printPreferences = parsePrintPreferences(v["print_preferences"])
    // Symbols (master store): absent key -> empty (legacy fixtures predate
    // symbols and stay byte-identical). Masters parse with the same
    // parseElement as layer content.
    let symbols: [Element] = (v["symbols"] as? [Any] ?? []).map { parseElement($0) }
    return dedupeElementIds(Document(
        rawLayers: layers,
        rawSymbols: symbols,
        rawSelectedLayer: selectedLayer,
        rawSelection: selection,
        rawArtboards: artboards,
        rawArtboardOptions: artboardOptions,
        rawDocumentSetup: documentSetup,
        rawPrintPreferences: printPreferences
    ))
}
