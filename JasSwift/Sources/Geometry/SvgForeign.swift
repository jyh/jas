import Foundation

// An SVG from another program, settled into the SVG this app writes.
//
// The element readers in Svg.swift read one dialect: a plain number for a
// length, a shape's paint written on the shape, a text as a flat list of
// tspans. Other programs write the rest of SVG, and what a reader does not know
// it drops without a word. So the whole difference is settled HERE, once, on
// the XML tree, before any element is read. Mirrors Rust `svg/foreign.rs`,
// whose header is the full statement; the shared vectors are
// `test_fixtures/svg/foreign_shapes.svg`, `foreign_text.svg` and
// `inherited_paint.svg`, each against a twin written as this app writes.

/// The paint SVG hands down: what a shape does not name is its parent's.
private let paintNames = ["fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity",
                          "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray"]
/// The font and layout a text takes from above it. (A decoration is not
/// inherited, it is drawn across everything inside: the same thing here.)
private let fontNames = ["font-family", "font-size", "font-weight", "font-style", "font-variant", "text-transform",
                         "text-anchor", "text-decoration", "letter-spacing", "line-height"]
/// The shapes a reader reads, text aside.
private let shapeTags: Set<String> = ["rect", "circle", "ellipse", "line", "polyline", "polygon", "path"]
/// What a tspan says of its own place, which nothing inside it repeats.
private let placeNames: Set<String> = ["x", "y", "dx", "dy", "rotate", "transform", "id", "class", "style", "textLength"]

private extension XMLElement {
    func said(_ p: String) -> String? { attribute(forName: p)?.stringValue }
    func say(_ p: String, _ v: String?) {
        removeAttribute(forName: p)
        if let v { addAttribute(XMLNode.attribute(withName: p, stringValue: v) as! XMLNode) }
    }
    var tag: String { localName ?? name ?? "" }
}

private func trimmed(_ s: String) -> String { s.trimmingCharacters(in: .whitespacesAndNewlines) }

// MARK: - The file, before its tree

/// Stands before a run of spaces that is all there is between two tags inside a
/// text: Foundation's parser throws such a run away, and it is the space
/// between two words. No script writes this character (U+FFFB).
let svgGapMark = "\u{FFFB}"

/// The file as Foundation's parser must be given it: no DOCTYPE, its own
/// entities put in place of their names, and the gaps of every text marked.
/// `nil` when it is malformed before the root, or its entities would fill the
/// memory. The parser is never shown a DOCTYPE, because it reads the files an
/// external entity names. Mirrors Rust `parse_xml`.
func svgForParser(_ svg: String) -> String? {
    // Every line end is one line feed (XML 1.0 §2.11).
    let svg = svg.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
    var rest = Substring(svg)
    if rest.hasPrefix("\u{FEFF}") { rest = rest.dropFirst() }
    var entities: [(String, String)] = []
    while true {
        rest = rest.drop(while: \.isWhitespace)
        if rest.hasPrefix("<!--") {
            guard let end = rest.range(of: "-->") else { return nil }
            rest = rest[end.upperBound...]
        } else if rest.hasPrefix("<?") {
            guard let end = rest.range(of: "?>") else { return nil }
            rest = rest[end.upperBound...]
        } else if rest.hasPrefix("<!") {
            guard let after = skipDoctype(rest, &entities) else { return nil }
            rest = after
        } else {
            break
        }
    }
    guard let body = entities.isEmpty ? String(rest) : expandEntities(String(rest), entities) else { return nil }
    return markTextGaps(body)
}

/// Skip `<!DOCTYPE ... [ ... ]>`, keeping each `<!ENTITY name "value">` of its
/// internal subset. A quoted `>` or `]`, and one in a comment, ends nothing.
private func skipDoctype(_ input: Substring, _ entities: inout [(String, String)]) -> Substring? {
    var rest = input.dropFirst(2)
    var inside = false
    while let at = rest.firstIndex(where: { "\"'<>[]".contains($0) }) {
        let here = rest[at...]
        rest = here.dropFirst()
        switch here.first! {
        case let q where q == "\"" || q == "'":
            guard let close = rest.firstIndex(of: q) else { return nil }
            rest = rest[close...].dropFirst()
        case "[": inside = true
        case "]": inside = false
        case ">" where !inside: return rest
        case "<" where here.hasPrefix("<!--"):
            guard let end = here.range(of: "-->") else { return nil }
            rest = here[end.upperBound...]
        case "<" where here.hasPrefix("<!ENTITY"):
            let after = here.dropFirst(8).drop(while: \.isWhitespace)
            guard let end = after.firstIndex(where: \.isWhitespace) else { return nil }
            let value = after[end...].drop(while: \.isWhitespace)
            // A parameter entity (`%`) and an external one (`SYSTEM`) put
            // nothing in the document.
            if let q = value.first, q == "\"" || q == "'" {
                guard let close = value.dropFirst().firstIndex(of: q) else { return nil }
                entities.append((String(after[..<end]), String(value[value.index(after: value.startIndex)..<close])))
                rest = value[close...].dropFirst()
            }
        default: break
        }
    }
    return nil
}

/// `&name;` as the DOCTYPE defines it. An entity may use one defined before it.
/// `nil` when the whole would grow past any drawing's size: a few lines can ask
/// for gigabytes.
private func expandEntities(_ body: String, _ entities: [(String, String)]) -> String? {
    let room = 16 << 20
    func put(_ text: String, _ known: [(String, String)]) -> String? {
        var out = text
        for (name, value) in known {
            let parts = out.components(separatedBy: "&\(name);")
            if parts.count == 1 { continue }
            let (bytes, over) = (parts.count - 1).multipliedReportingOverflow(by: value.utf8.count)
            if over || bytes > room { return nil }
            out = parts.joined(separator: value)
        }
        return out
    }
    var known: [(String, String)] = []
    for (name, value) in entities {
        guard let v = put(value, known) else { return nil }
        known.append((name, v))
    }
    return put(body, known)
}

func markTextGaps(_ svg: String) -> String {
    guard svg.contains("text") else { return svg }
    let texts = try! NSRegularExpression(pattern: #"<((?:[\w.-]+:)?text)(?=[\s>])[^>]*(?<!/)>.*?</\1\s*>"#, options: .dotMatchesLineSeparators)
    let gap = try! NSRegularExpression(pattern: #"(?<=>)(?=\s+<)"#)
    let source = svg as NSString
    var out = "", at = 0
    for m in texts.matches(in: svg, range: NSRange(location: 0, length: source.length)) {
        out += source.substring(with: NSRange(location: at, length: m.range.location - at))
        let text = source.substring(with: m.range)
        out += gap.stringByReplacingMatches(in: text, range: NSRange(location: 0, length: (text as NSString).length), withTemplate: svgGapMark)
        at = m.range.location + m.range.length
    }
    return out + source.substring(from: at)
}

/// The letters directly in an element: not a child's, and no gap mark.
func svgOwnText(_ e: XMLElement) -> String {
    (e.children ?? []).filter { $0.kind == .text }.map { $0.stringValue ?? "" }.joined()
        .replacingOccurrences(of: svgGapMark, with: "")
}

// MARK: - Numbers

/// The numbers of an SVG list. Commas and spaces between them are optional
/// wherever the next number can only be the next number (`1-2`, `.5.5`), which
/// is how every program that makes files small writes them. Mirrors Rust
/// `Numbers`.
struct SvgNumbers {
    private let b: [UInt8]
    private var i = 0

    init(_ s: some StringProtocol) { b = Array(s.utf8) }

    private static func isSpace(_ c: UInt8) -> Bool { c == 32 || (9...13).contains(c) && c != 11 }
    private func digits(_ from: Int) -> Int {
        var j = from
        while j < b.count, (48...57).contains(b[j]) { j += 1 }
        return j
    }
    private func at(_ j: Int) -> UInt8 { j < b.count ? b[j] : 0 }

    private mutating func skipSeparators() {
        while i < b.count, Self.isSpace(b[i]) || b[i] == 44 { i += 1 }
    }

    /// What is left after the separators.
    var rest: String {
        mutating get { skipSeparators(); return String(decoding: b[i...], as: UTF8.self) }
    }
    /// The next byte after the separators; `nil` at the end.
    var peek: UInt8? {
        mutating get { skipSeparators(); return i < b.count ? b[i] : nil }
    }
    /// Pass over one byte.
    mutating func skip() { i += 1 }

    /// The next number; `nil`, with nothing taken, when there is none.
    mutating func next() -> Double? {
        skipSeparators()
        let start = i + (at(i) == 45 || at(i) == 43 ? 1 : 0)
        var end = digits(start)
        var any = end > start
        if at(end) == 46 {
            let after = digits(end + 1)
            any = any || after > end + 1
            end = after
        }
        guard any else { return nil }
        if at(end) == 101 || at(end) == 69 {
            let sign = end + 1 + (at(end + 1) == 45 || at(end + 1) == 43 ? 1 : 0)
            let after = digits(sign)
            if after > sign { end = after }
        }
        guard let v = Double(String(decoding: b[i..<end], as: UTF8.self)) else { return nil }
        i = end
        return v
    }

    /// An arc's flag: ONE digit, 0 or 1, which may run into the next number.
    mutating func flag() -> Double? {
        guard let c = peek, c == 48 || c == 49 else { return nil }
        i += 1
        return c == 49 ? 1 : 0
    }

    /// Every number up to the first thing that is not one.
    func list() -> [Double] {
        var me = self, out: [Double] = []
        while let v = me.next() { out.append(v) }
        return out
    }

    /// Every number, or `nil` when anything else is there.
    func all() -> [Double]? {
        var me = self, out: [Double] = []
        while let v = me.next() { out.append(v) }
        return me.peek == nil ? out : nil
    }
}

/// A length in user units: a number, one with a unit, or a percentage of
/// `whole`. `nil` for a word (`auto`) and for a unit this cannot read.
private func length(_ s: String, _ whole: Double, _ font: Double) -> Double? {
    var n = SvgNumbers(s)
    guard let v = n.next() else { return nil }
    let per: Double
    switch trimmed(n.rest).lowercased() {
    case "", "px": per = 1
    case "in": per = 96
    case "cm": per = 96 / 2.54
    case "mm": per = 96 / 25.4
    case "pt": per = 96.0 / 72.0
    case "pc": per = 16
    case "em", "rem": per = font
    case "ex", "ch": per = font / 2
    case "%": return v * whole / 100
    default: return nil
    }
    return v * per
}

/// A font size, in user units, inside a parent's.
private func fontSize(_ s: String, _ parent: Double) -> Double? {
    switch trimmed(s) {
    case "xx-small": return 9
    case "x-small": return 10
    case "small": return 13
    case "medium": return 16
    case "large": return 18
    case "x-large": return 24
    case "xx-large": return 32
    case "smaller": return parent / 1.2
    case "larger": return parent * 1.2
    default: return length(s, parent, parent)
    }
}

/// A `font` in one word: `[style] [variant] [weight] size[/line] family`. Each
/// part it holds, or resets by leaving out, is written on the node unless the
/// node says that part itself.
private func openFont(_ node: XMLElement) {
    guard let font = node.said("font") else { return }
    node.say("font", nil)
    var parts = ["font-style": "normal", "font-weight": "normal", "font-variant": "", "line-height": ""]
    var rest = Substring(trimmed(font))
    var size = ""
    while size.isEmpty {
        let word = String(rest.prefix(while: { !$0.isWhitespace }))
        if word.isEmpty { return }
        rest = rest.dropFirst(word.count).drop(while: \.isWhitespace)
        switch word {
        case "normal": break
        case "italic", "oblique": parts["font-style"] = word
        case "small-caps": parts["font-variant"] = word
        case "bold", "bolder", "lighter": parts["font-weight"] = word
        case _ where Double(word) != nil: parts["font-weight"] = word
        case _ where word.hasSuffix("condensed") || word.hasSuffix("expanded"): break
        default: size = word
        }
    }
    let halves = size.split(separator: "/", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
    if rest.isEmpty || fontSize(halves[0], 16) == nil { return }
    parts["font-size"] = halves[0]
    parts["line-height"] = halves.count > 1 ? halves[1] : ""
    parts["font-family"] = String(rest)
    for (p, v) in parts where node.said(p) == nil { node.say(p, v) }
}

// MARK: - The walk

/// What a node takes from the ones above it.
private struct Above {
    var named: [String: String] = [:]
    /// The nearest drawing's own size, which a percentage is a part of.
    var wide: Double
    var tall: Double
    var font = 16.0
    /// `xml:space="preserve"`, or a style that says the same.
    var keepSpaces = false
    /// Points in a user unit.
    var unit: Double

    var diagonal: Double { ((wide * wide + tall * tall) / 2).squareRoot() }
}

/// Settle a whole file, its style sheet already applied.
func settleForeignSvg(_ root: XMLElement, unit: Double) {
    var here = Above(wide: 300, tall: 150, unit: unit)
    if let vb = viewBox(root) {
        (here.wide, here.tall) = (vb[2], vb[3])
    } else {
        here.wide = root.said("width").flatMap { length($0, 300, 16) } ?? 300
        here.tall = root.said("height").flatMap { length($0, 150, 16) } ?? 150
    }
    settleNode(root, here, root: true)
}

private func viewBox(_ node: XMLElement) -> [Double]? {
    guard let v = node.said("viewBox").map({ SvgNumbers($0).list() }), v.count == 4, v[2] > 0, v[3] > 0 else { return nil }
    return v
}

private func settleNode(_ node: XMLElement, _ above: Above, root: Bool) {
    var here = above
    openFont(node)
    takeNamed(node, &here)
    let tag = node.tag
    switch tag {
    case "a": node.name = "g"
    case "switch":
        node.name = "g"
        let chosen = firstDrawn((node.children ?? []).compactMap { $0 as? XMLElement })
        for child in (node.children ?? []) where child !== chosen { child.detach() }
    case "svg" where !root: openInnerDrawing(node, &here)
    case "text":
        settleText(node, here)
        return
    case _ where shapeTags.contains(tag):
        plainLengths(node, here)
        if tag == "rect" { bothCorners(node) }
        if tag != "line", here.named["fill"] == nil { here.named["fill"] = black }
        writeNamed(node, here.named, paintNames)
        return
    default: break
    }
    // A live shape's paint is its wrapper's and goes no further.
    if node.said("data-jas-live") != nil { here.named = [:] }
    for case let child as XMLElement in node.children ?? [] { settleNode(child, here, root: false) }
}

private let black = "rgb(0,0,0)"

/// Take what this node says over what is above it, each value made plain.
private func takeNamed(_ node: XMLElement, _ here: inout Above) {
    if let s = node.said("font-size").map(trimmed) {
        let v = fontSize(s, here.font)
        if let v { here.font = v }
        if v == nil || Double(s) == nil { node.say("font-size", v.map(fmtFull)) }
    }
    switch node.said("xml:space") {
    case "preserve": here.keepSpaces = true
    case "default": here.keepSpaces = false
    default: break
    }
    if let style = node.said("style"), let at = style.range(of: "white-space") {
        let v = style[at.upperBound...].drop(while: { $0 == " " || $0 == ":" })
        here.keepSpaces = v.hasPrefix("pre") && !v.hasPrefix("pre-line")
    }
    let (diagonal, font) = (here.diagonal, here.font)
    for p in ["opacity", "fill-opacity", "stroke-opacity"] { remake(node, p) { length($0, 1, 1) } }
    remake(node, "stroke-width") { length($0, diagonal, font) }
    if let list = node.said("stroke-dasharray"), list.contains(where: { $0 == "%" || $0.isASCII && $0.isLetter }) {
        let words = list.split(whereSeparator: { $0 == "," || $0.isWhitespace })
        let each = words.compactMap { length(String($0), diagonal, font) }
        if each.count == words.count { node.say("stroke-dasharray", each.map(fmtFull).joined(separator: " ")) }
    }
    for p in paintNames + fontNames + ["color"] {
        guard let v = node.said(p).map(trimmed) else { continue }
        switch v {
        case "inherit", "unset", "revert": break
        case "initial": here.named[p] = nil
        // `url("#g")` is `url(#g)`.
        case _ where v.hasPrefix("url("): here.named[p] = v.filter { $0 != "\"" && $0 != "'" }
        default: here.named[p] = v
        }
    }
}

/// Make one attribute a number; a word in its place leaves the default.
private func remake(_ node: XMLElement, _ p: String, _ read: (String) -> Double?) {
    guard let s = node.said(p).map(trimmed), Double(s) == nil,
          !["inherit", "unset", "revert", "initial"].contains(s) else { return }
    node.say(p, read(s).map(fmtFull))
}

/// Every length a shape is placed by, in user units.
private func plainLengths(_ node: XMLElement, _ here: Above) {
    for p in ["x", "width", "cx", "rx", "x1", "x2"] { remake(node, p) { length($0, here.wide, here.font) } }
    for p in ["y", "height", "cy", "ry", "y1", "y2"] { remake(node, p) { length($0, here.tall, here.font) } }
    remake(node, "r") { length($0, here.diagonal, here.font) }
}

/// A rectangle that names one corner radius has both.
private func bothCorners(_ node: XMLElement) {
    switch (node.said("rx"), node.said("ry")) {
    case let (v?, nil): node.say("ry", v)
    case let (nil, v?): node.say("rx", v)
    default: break
    }
}

/// Write on a node what it takes from above, for the properties it reads.
private func writeNamed(_ node: XMLElement, _ named: [String: String], _ which: [String]) {
    for p in which {
        guard let v = named[p] else { node.removeAttribute(forName: p); continue }
        node.say(p, v.lowercased() == "currentcolor" ? named["color"] ?? black : v)
    }
}

/// The child a `<switch>` draws: the first this app can read that asks for no
/// private extension and no language, else the first that asks for no extension.
private func firstDrawn(_ children: [XMLElement]) -> XMLElement? {
    let can = children.filter {
        (shapeTags.contains($0.tag) || ["g", "a", "switch", "svg", "use", "text"].contains($0.tag))
            && $0.said("requiredExtensions") == nil
    }
    return can.first { $0.said("systemLanguage") == nil } ?? can.first
}

/// A drawing in a drawing is a group, moved to its place and scaled so its
/// `viewBox` fits (SVG 1.1 §7.8). What it would clip is kept.
private func openInnerDrawing(_ node: XMLElement, _ here: inout Above) {
    let font = here.font
    func side(_ p: String, _ whole: Double, _ or: Double) -> Double { node.said(p).flatMap { length($0, whole, font) } ?? or }
    let (x, y) = (side("x", here.wide, 0), side("y", here.tall, 0))
    let (w, h) = (side("width", here.wide, here.wide), side("height", here.tall, here.tall))
    node.name = "g"
    var (sx, sy, tx, ty) = (1.0, 1.0, x, y)
    (here.wide, here.tall) = (w, h)
    if let vb = viewBox(node) {
        (sx, sy) = (w / vb[2], h / vb[3])
        let fit = node.said("preserveAspectRatio") ?? "xMidYMid"
        if !fit.contains("none") {
            let s = fit.contains("slice") ? max(sx, sy) : min(sx, sy)
            (sx, sy) = (s, s)
        }
        func share(_ lo: String, _ hi: String) -> Double { fit.contains(lo) ? 0 : fit.contains(hi) ? 1 : 0.5 }
        tx = x - vb[0] * sx + (w - vb[2] * sx) * share("xMin", "xMax")
        ty = y - vb[1] * sy + (h - vb[3] * sy) * share("YMin", "YMax")
        (here.wide, here.tall) = (vb[2], vb[3])
    }
    if (sx, sy, tx, ty) != (1, 1, 0, 0) {
        let outer = node.said("transform").map { $0 + " " } ?? ""
        node.say("transform", "\(outer)matrix(\(fmtFull(sx)),0,0,\(fmtFull(sy)),\(fmtFull(tx)),\(fmtFull(ty)))")
    }
}

// MARK: - Text

/// Letters in a row that say the same things. `bare` letters stand beside the
/// tspans, in none.
private struct Run {
    var attrs: [String: String]
    var named: [String: String]
    var text: String
    var bare: Bool
    var keepSpaces: Bool
}

/// Whether a text is spelled as this app spells one, letters and all. Its words
/// are then taken as they are: the flat text of an old file does not say that
/// its double spaces and its line ends are meant.
private func isOurs(_ node: XMLElement) -> Bool {
    ["font-family", "font-size", "fill", "stroke"].allSatisfy { node.said($0) != nil }
        && node.said("class") == nil
        && node.said("style")?.hasPrefix("inline-size") ?? true
}

private func settleText(_ node: XMLElement, _ above: Above) {
    var here = above
    let ours = isOurs(node)
    here.keepSpaces = here.keepSpaces || ours
    if !ours {
        for (p, whole) in [("x", here.wide), ("y", here.tall)] {
            if let v = node.said(p).flatMap({ firstLength($0, whole, here.font) }) { node.say(p, v) }
        }
        if let v = here.named["letter-spacing"] {
            let em = length(v, 0, here.font).flatMap { $0 != 0 && here.font > 0 ? svgFmt($0 / here.font) + "em" : nil }
            here.named["letter-spacing"] = em ?? ""
        }
        if let v = here.named["line-height"] {
            let px = Double(v).map { $0 * here.font } ?? length(v, here.font, here.font)
            here.named["line-height"] = px.map { svgFmt($0 * here.unit) + "pt" } ?? ""
        }
    }
    // Text on a path holds its letters one level down, and may be painted there.
    let path = (node.children ?? []).compactMap { $0 as? XMLElement }.first { $0.tag == "textPath" }
    if let path { takeNamed(path, &here) }
    let holder = path ?? node
    var runs: [Run] = []
    gather(holder, nil, here, ours, &runs)
    foldSpaces(&runs)
    runs.removeAll { $0.bare && $0.text.isEmpty }
    // The model keeps one paint for a whole text. Where every letter wears the
    // same, that is the text's, whichever element said it.
    let paints = runs.filter { !trimmed($0.text).isEmpty }.map { paintOf($0.named) }
    if let first = paints.first, paints.allSatisfy({ $0 == first }) {
        for p in paintNames + ["color"] { here.named[p] = first[p] }
    }
    if runs.contains(where: { !$0.bare }) {
        for r in runs {
            let t = XMLElement(name: "tspan", stringValue: r.text)
            for (p, v) in r.attrs { t.say(p, v) }
            holder.addChild(t)
        }
    } else {
        holder.addChild(XMLNode.text(withStringValue: runs.map(\.text).joined()) as! XMLNode)
    }
    if here.named["fill"] == nil { here.named["fill"] = black }
    writeNamed(node, here.named, paintNames + fontNames)
}

/// The first of a list of places, one for each letter.
private func firstLength(_ s: String, _ whole: Double, _ font: Double) -> String? {
    if Double(trimmed(s)) != nil { return nil }
    return s.split(whereSeparator: { $0 == "," || $0.isWhitespace }).first
        .flatMap { length(String($0), whole, font) }.map(fmtFull)
}

/// The paint a run of letters is drawn with, `currentColor` settled.
private func paintOf(_ named: [String: String]) -> [String: String] {
    var paint: [String: String] = [:]
    for p in paintNames {
        if let v = named[p] { paint[p] = v.lowercased() == "currentcolor" ? named["color"] ?? black : v }
    }
    if paint["fill"] == nil { paint["fill"] = black }
    return paint
}

/// Take every run of letters out of `node`, in order. `outer` is what the tspan
/// they are in says; `nil` for the text itself.
private func gather(_ node: XMLElement, _ outer: [String: String]?, _ here: Above, _ ours: Bool, _ out: inout [Run]) {
    var own = outer
    // Letters a comment splits are one piece, as Rust reads them.
    var joins = false
    for child in node.children ?? [] {
        if child.kind == .text {
            let text = (child.stringValue ?? "").replacingOccurrences(of: svgGapMark, with: "")
            child.detach()
            if joins {
                out[out.count - 1].text += text
            } else {
                out.append(Run(attrs: own ?? [:], named: here.named, text: text, bare: own == nil, keepSpaces: here.keepSpaces))
            }
            joins = true
            // A place is the first letters' alone.
            own = own?.filter { !placeNames.contains($0.key) }
        } else if let e = child as? XMLElement {
            joins = false
            let link = e.tag == "a"
            guard link || e.tag == "tspan" else { continue }
            e.detach()
            var inner = here
            openFont(e)
            takeNamed(e, &inner)
            if !ours { tspanSpacing(e, inner) }
            var says: [String: String] = [:]
            if !link { for a in e.attributes ?? [] { if let n = a.name { says[n] = a.stringValue ?? "" } } }
            for (p, v) in own ?? [:] where !placeNames.contains(p) && says[p] == nil { says[p] = v }
            let before = out.count
            gather(e, !link || own != nil ? says : nil, inner, ours, &out)
            // An empty tspan of the text's own: a paragraph mark.
            if out.count == before, own == nil, !link {
                out.append(Run(attrs: says, named: inner.named, text: "", bare: false, keepSpaces: inner.keepSpaces))
            }
        }
    }
}

/// A tspan's letter spacing is in em here, and its line height a multiple of
/// its size (TSPAN.md); a file may say either in any unit.
private func tspanSpacing(_ node: XMLElement, _ here: Above) {
    if let v = node.said("letter-spacing") {
        let em = length(v, 0, here.font).flatMap { here.font > 0 ? svgFmt($0 / here.font) + "em" : nil }
        node.say("letter-spacing", em)
    }
    remake(node, "line-height") { length($0, here.font, here.font).flatMap { here.font > 0 ? $0 / here.font : nil } }
}

/// Fold the file's own layout: a run of spaces, tabs and line ends is one
/// space, and none at either end of the text. A run that was all layout is left
/// empty and `bare`, which is to say gone. Where the file says to keep its
/// spaces they are kept, but for the indentation between two tspans.
private func foldSpaces(_ runs: inout [Run]) {
    var afterSpace = true
    let alone = runs.count == 1
    for i in runs.indices {
        if runs[i].keepSpaces {
            if runs[i].bare, !alone, runs[i].text.contains("\n"), trimmed(runs[i].text).isEmpty { runs[i].text = "" }
            if let last = runs[i].text.unicodeScalars.last { afterSpace = last == " " }
            continue
        }
        var folded = String.UnicodeScalarView()
        for c in runs[i].text.unicodeScalars {
            let space = c == " " || c == "\t" || c == "\n" || c == "\r"
            if !(space && afterSpace) { folded.append(space ? " " : c) }
            afterSpace = space
        }
        if folded.isEmpty, !runs[i].text.isEmpty { runs[i].bare = true }
        runs[i].text = String(folded)
    }
    if let i = runs.lastIndex(where: { !$0.text.isEmpty }), !runs[i].keepSpaces, runs[i].text.hasSuffix(" ") {
        runs[i].text.removeLast()
        if runs[i].text.isEmpty { runs[i].bare = true }
    }
}
