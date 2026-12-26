import Foundation

// An SVG from another program, settled into the SVG this app writes.
//
// The element readers in Svg.swift read one dialect: a plain number for a
// length, a shape's paint written on the shape, a text as a flat list of
// tspans. Other programs write the rest of SVG, and what a reader does not know
// it drops without a word. So the whole difference is settled HERE, once, on
// the XML tree, before any element is read. Mirrors Rust `svg/foreign.rs`,
// whose header is the full statement; the shared vectors are
// `test_fixtures/svg/foreign_shapes.svg`, `foreign_text.svg`, `foreign_corners.svg` and
// `inherited_paint.svg`, each against a twin written as this app writes.

/// The paint SVG hands down: what a shape does not name is its parent's.
private let paintNames = ["fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity",
                          "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "paint-order"]
/// The font and layout a text takes from above it. (A decoration is not
/// inherited, it is drawn across everything inside: the same thing here.)
private let fontNames = ["font-family", "font-size", "font-weight", "font-style", "font-variant", "text-transform",
                         "text-anchor", "text-decoration", "letter-spacing", "line-height", "dominant-baseline", "direction"]
/// The shapes a reader reads, text aside.
private let shapeTags: Set<String> = ["rect", "circle", "ellipse", "line", "polyline", "polygon", "path"]

let svgXlinkNs = "http://www.w3.org/1999/xlink"
let svgXlinkHrefAttr = "_jas_xlink_href"

extension XMLElement {
    func said(_ p: String) -> String? {
        guard let attrs = attributes, !attrs.isEmpty else { return nil }
        for a in attrs where a.name?.utf8.elementsEqual(p.utf8) == true {
            return a.stringValue
        }
        return p.contains(":") ? attribute(forName: p)?.stringValue : nil
    }
    func svgHref() -> String? {
        said("href") ?? said(svgXlinkHrefAttr)
    }
    func say(_ p: String, _ v: String?) {
        if let attrs = attributes, !attrs.isEmpty {
            removeAttribute(forName: p)
        }
        if let v { addAttribute(XMLNode.attribute(withName: p, stringValue: v) as! XMLNode) }
    }
    var tag: String { localName ?? name ?? "" }
}

/// Canonicalizes XLink `href` attributes (`<p>:href` whose namespace URI in
/// scope is `http://www.w3.org/1999/xlink`) onto `svgXlinkHrefAttr` (after
/// stripping any untrusted pre-existing attribute of that name) so every
/// reader asks by namespace URI rather than literal `"xlink:href"` and
/// survives tree cloning/flattening (rows 869, 882 MED-3).
func canonicalizeXlinkHref(_ root: XMLElement) {
    let xlinkNsBytes = Array(svgXlinkNs.utf8)
    let hrefBytes = Array("href".utf8)
    let xmlBytes = Array("xml".utf8)
    let xmlnsBytes = Array("xmlns".utf8)
    let xmlnsColonBytes = Array("xmlns:".utf8)
    let synthBytes = Array(svgXlinkHrefAttr.utf8)

    var stack: [(XMLElement, [[UInt8]: [UInt8]])] = [(root, [:])]
    while let (el, prevNs) = stack.popLast() {
        var nsMap = prevNs
        for nsNode in el.namespaces ?? [] {
            let pfx = Array((nsNode.name ?? "").utf8)
            let uri = Array((nsNode.stringValue ?? "").utf8)
            nsMap[pfx] = uri
        }
        for a in el.attributes ?? [] {
            guard let rawName = a.name else { continue }
            let nb = Array(rawName.utf8)
            if nb == xmlnsBytes {
                nsMap[[]] = Array((a.stringValue ?? "").utf8)
            } else if nb.starts(with: xmlnsColonBytes) {
                nsMap[Array(nb.dropFirst(xmlnsColonBytes.count))] = Array((a.stringValue ?? "").utf8)
            }
        }
        var hasSpoof = false
        var xlinkVal: String? = nil
        for a in el.attributes ?? [] {
            guard let rawName = a.name else { continue }
            let nb = Array(rawName.utf8)
            if nb == synthBytes {
                hasSpoof = true
                continue
            }
            if let colon = nb.firstIndex(of: 0x3A) {
                let pfx = Array(nb[..<colon])
                let loc = Array(nb[(colon + 1)...])
                if loc == hrefBytes && pfx != xmlBytes && pfx != xmlnsBytes {
                    let uriBytes: [UInt8]
                    if let u = a.uri, !u.isEmpty {
                        uriBytes = Array(u.utf8)
                    } else {
                        uriBytes = nsMap[pfx] ?? []
                    }
                    if uriBytes == xlinkNsBytes {
                        xlinkVal = a.stringValue ?? ""
                    }
                }
            }
        }
        if hasSpoof {
            el.removeAttribute(forName: svgXlinkHrefAttr)
        }
        if let v = xlinkVal {
            el.say(svgXlinkHrefAttr, v)
        }
        if let kids = el.children {
            for ch in kids.reversed() {
                if let childEl = ch as? XMLElement {
                    stack.append((childEl, nsMap))
                }
            }
        }
    }
}

private func trimmed(_ s: String) -> String { trimSvgWs(s) }

// MARK: - The file, before its tree

/// Stands before a run of spaces, however each is written (`&#10;`), that is all
/// there is between two tags inside a text: Foundation's parser throws such a
/// run away, and it is the space between two words. No script writes this
/// character (U+FFFB).
let svgGapMark = "\u{FFFB}"

/// The file body after stripping non-XML chars, normalizing line ends, dropping
/// any DOCTYPE (after expanding internal entities), and checking stray `&`.
/// `nil` when malformed before the root, or its entities would fill memory.
func svgBodyForParser(_ svg: String) -> String? {
    // A character no XML file can hold is left out: this app saved such files
    // itself until 2026-12-24, and the drawing around it is whole.
    let svg = svg.unicodeScalars.allSatisfy { isXmlChar($0.value) } ? svg
        : String(String.UnicodeScalarView(svg.unicodeScalars.filter { isXmlChar($0.value) }))
    // Every line end is one line feed (XML 1.0 §2.11).
    let one = svg.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
    var entities: [(String, String)] = []
    var skipUndefEntities = false
    guard let rest = afterProlog(one, &entities, &skipUndefEntities),
          let expanded = entities.isEmpty ? String(rest) : expandEntities(String(rest), entities) else { return nil }
    let body = skipUndefEntities ? stripSkippedEntities(expanded) : expanded
    guard !holdsAStrayAmpersand(body) else { return nil }
    return body
}

/// The file as Foundation's parser must be given it: no DOCTYPE, its own
/// entities put in place of their names, and the gaps of every text marked.
/// `nil` when it is malformed before the root, or its entities would fill the
/// memory. The parser is never shown a DOCTYPE, because it reads the files an
/// external entity names. Mirrors Rust `parse_xml`.
func svgForParser(_ svg: String) -> String? {
    svgBodyForParser(svg).map(markTextGaps)
}

/// Declares missing XML namespace prefixes (e.g. `xlink:href` without
/// `xmlns:xlink`) on the root element, replaces non-URI `xmlns` /
/// `xmlns:<p>` values (e.g. `xmlns:a="h tp://x"`) and a default namespace with
/// no scheme (`xmlns="notes"`) with a deterministic valid URI, and aliases any
/// non-ASCII XML element prefix to a collision-free ASCII prefix so Foundation's
/// `XMLDocument` opens the same files as Rust and Python (rows 860, 876) and
/// does not truncate `localName` or stop the app (`holdsARelativeDefaultNamespace`,
/// `holdsNonAsciiElementPrefix`). `added` holds the UTF-8 bytes of prefixes
/// synthesized onto the root so `isOldJasSvg` does not mistake them for the
/// file's own declarations; `rewrote` says that a URI was replaced, for
/// `restoreSaidNamespaces`. `nil` for malformed markup, which is refused.
func mendSvgNamespaces(_ body: String) -> (text: String, added: Set<[UInt8]>, rewrote: Bool)? {
    let bytes = Array(body.utf8)
    let n = bytes.count
    guard n > 0, bytes[0] == 0x3C else { return nil } // '<'

    func isWs(_ b: UInt8) -> Bool {
        b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D
    }
    func startsWith(_ idx: Int, _ lit: [UInt8]) -> Bool {
        guard idx + lit.count <= n else { return false }
        for k in 0..<lit.count where bytes[idx + k] != lit[k] { return false }
        return true
    }
    func findSeq(_ from: Int, _ lit: [UInt8]) -> Int? {
        let m = lit.count
        guard m > 0, from + m <= n else { return nil }
        var p = from
        let limit = n - m
        while p <= limit {
            if bytes[p] == lit[0] {
                var ok = true
                for k in 1..<m where bytes[p + k] != lit[k] { ok = false; break }
                if ok { return p }
            }
            p += 1
        }
        return nil
    }
    func utf8Str(_ a: Int, _ b: Int) -> String {
        String(decoding: bytes[a..<b], as: UTF8.self)
    }
    func isValidNcNameBytes(_ a: Int, _ b: Int) -> Bool {
        guard a < b else { return false }
        let s = utf8Str(a, b)
        return isValidXmlNcName(s[...])
    }
    func qnamePrefix(_ a: Int, _ b: Int) -> String? {
        var colon = -1
        for k in a..<b where bytes[k] == 0x3A {
            if colon >= 0 { return nil }
            colon = k
        }
        guard colon > a, colon + 1 < b else { return nil }
        let pfx = utf8Str(a, colon)
        if pfx.utf8.elementsEqual("xml".utf8) || pfx.utf8.elementsEqual("xmlns".utf8) { return nil }
        guard isValidNcNameBytes(a, colon), isValidNcNameBytes(colon + 1, b) else { return nil }
        return pfx
    }
    func percentEncodeUtf8(_ s: String) -> String {
        let hex = Array("0123456789ABCDEF".utf8)
        var out: [UInt8] = []
        out.reserveCapacity(s.utf8.count)
        for b in s.utf8 {
            let unreserved = (0x41...0x5A).contains(b) || (0x61...0x7A).contains(b)
                || (0x30...0x39).contains(b) || b == 0x2D || b == 0x2E || b == 0x5F || b == 0x7E
            if unreserved {
                out.append(b)
            } else {
                out.append(0x25)
                out.append(hex[Int(b >> 4)])
                out.append(hex[Int(b & 0x0F)])
            }
        }
        return String(decoding: out, as: UTF8.self)
    }
    func undeclaredPrefixUri(_ pfx: String) -> String {
        switch pfx {
        case "xlink": return "http://www.w3.org/1999/xlink"
        case "svg": return "http://www.w3.org/2000/svg"
        case "jas": return "urn:jas:1"
        case "inkscape": return "http://www.inkscape.org/namespaces/inkscape"
        case "sodipodi": return "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
        default: return "urn:undeclared:\(percentEncodeUtf8(pfx))"
        }
    }
    /// Unescape XML 1.0 attribute value (including §3.3.3 whitespace normalization).
    func unescapeXmlAttr(_ a: Int, _ b: Int) -> String? {
        var out: [UInt8] = []
        out.reserveCapacity(b - a)
        var k = a
        while k < b {
            let ch = bytes[k]
            if ch == 0x09 || ch == 0x0A || ch == 0x0D {
                out.append(0x20)
                k += 1
            } else if ch == 0x26 { // '&'
                guard let semi = bytes[k..<b].firstIndex(of: 0x3B) else { return nil }
                let ref = bytes[(k + 1)..<semi]
                if ref.elementsEqual("amp".utf8) { out.append(0x26) }
                else if ref.elementsEqual("lt".utf8) { out.append(0x3C) }
                else if ref.elementsEqual("gt".utf8) { out.append(0x3E) }
                else if ref.elementsEqual("quot".utf8) { out.append(0x22) }
                else if ref.elementsEqual("apos".utf8) { out.append(0x27) }
                else if ref.first == 0x23 {
                    let isHex = ref.dropFirst().first == 0x78
                    let digits = ref.dropFirst(isHex ? 2 : 1)
                    if digits.isEmpty { return nil }
                    var code: UInt32 = 0
                    for d in digits {
                        let v: UInt32
                        if (0x30...0x39).contains(d) { v = UInt32(d - 0x30) }
                        else if isHex && (0x41...0x46).contains(d) { v = UInt32(d - 0x41 + 10) }
                        else if isHex && (0x61...0x66).contains(d) { v = UInt32(d - 0x61 + 10) }
                        else { return nil }
                        if code > 0x10FFFF { return nil }
                        code = code * (isHex ? 16 : 10) + v
                    }
                    guard isXmlChar(code), let sc = UnicodeScalar(code) else { return nil }
                    out.append(contentsOf: String(sc).utf8)
                } else {
                    return nil
                }
                k = semi + 1
            } else {
                out.append(ch)
                k += 1
            }
        }
        return String(decoding: out, as: UTF8.self)
    }
    /// Strict RFC 3986 ASCII URI-reference check matching libxml2's `xmlParseURI`.
    func isValidRfc3986UriRef(_ u: String) -> Bool {
        let bs = Array(u.utf8)
        let len = bs.count
        func isAlpha(_ c: UInt8) -> Bool { (0x41...0x5A).contains(c) || (0x61...0x7A).contains(c) }
        func isDigit(_ c: UInt8) -> Bool { (0x30...0x39).contains(c) }
        func isHex(_ c: UInt8) -> Bool { isDigit(c) || (0x41...0x46).contains(c) || (0x61...0x66).contains(c) }
        func isUnreserved(_ c: UInt8) -> Bool {
            isAlpha(c) || isDigit(c) || c == 0x2D || c == 0x2E || c == 0x5F || c == 0x7E
        }
        func isSubDelim(_ c: UInt8) -> Bool {
            switch c {
            case 0x21, 0x24, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x3B, 0x3D: return true
            default: return false
            }
        }
        func checkRange(_ lo: Int, _ hi: Int, allowColon: Bool, allowAt: Bool, allowSlash: Bool, allowQuest: Bool) -> Bool {
            var p = lo
            while p < hi {
                let c = bs[p]
                if c == 0x25 { // '%'
                    guard p + 2 < hi, isHex(bs[p + 1]), isHex(bs[p + 2]) else { return false }
                    p += 3
                    continue
                }
                let ok = isUnreserved(c) || isSubDelim(c)
                    || (allowColon && c == 0x3A)
                    || (allowAt && c == 0x40)
                    || (allowSlash && c == 0x2F)
                    || (allowQuest && c == 0x3F)
                if !ok { return false }
                p += 1
            }
            return true
        }
        func checkAuthority(_ lo: Int, _ hi: Int) -> Bool {
            var hostStart = lo
            if let at = bs[lo..<hi].firstIndex(of: 0x40) {
                guard checkRange(lo, at, allowColon: true, allowAt: false, allowSlash: false, allowQuest: false) else { return false }
                hostStart = at + 1
            }
            if hostStart < hi && bs[hostStart] == 0x5B { // '[' IP-literal
                guard let rb = bs[hostStart..<hi].firstIndex(of: 0x5D) else { return false }
                let inner = (hostStart + 1)..<rb
                if inner.isEmpty { return false }
                for k in inner {
                    let c = bs[k]
                    if !(isHex(c) || c == 0x3A || c == 0x2E) { return false }
                }
                let after = rb + 1
                if after < hi {
                    guard bs[after] == 0x3A, after + 1 < hi else { return false }
                    for k in (after + 1)..<hi where !isDigit(bs[k]) { return false }
                }
                return true
            }
            var hostEnd = hi
            if let colon = bs[hostStart..<hi].firstIndex(of: 0x3A) {
                hostEnd = colon
                guard colon + 1 < hi else { return false }
                for k in (colon + 1)..<hi where !isDigit(bs[k]) { return false }
            }
            return checkRange(hostStart, hostEnd, allowColon: false, allowAt: false, allowSlash: false, allowQuest: false)
        }
        // Reject any non-ASCII or control/space characters up front.
        for c in bs where c <= 0x20 || c >= 0x7F { return false }
        var end = len
        if let hash = bs[0..<end].firstIndex(of: 0x23) {
            guard checkRange(hash + 1, end, allowColon: true, allowAt: true, allowSlash: true, allowQuest: true) else { return false }
            end = hash
        }
        if let qm = bs[0..<end].firstIndex(of: 0x3F) {
            guard checkRange(qm + 1, end, allowColon: true, allowAt: true, allowSlash: true, allowQuest: true) else { return false }
            end = qm
        }
        // Determine whether there is a scheme (first ':' before any '/').
        var colonPos: Int? = nil
        for k in 0..<end {
            if bs[k] == 0x2F { break }
            if bs[k] == 0x3A { colonPos = k; break }
        }
        var hierStart = 0
        if let cp = colonPos {
            guard cp > 0, isAlpha(bs[0]) else { return false }
            for k in 1..<cp {
                let c = bs[k]
                if !(isAlpha(c) || isDigit(c) || c == 0x2B || c == 0x2D || c == 0x2E) { return false }
            }
            hierStart = cp + 1
        }
        if hierStart + 2 <= end && bs[hierStart] == 0x2F && bs[hierStart + 1] == 0x2F {
            let authStart = hierStart + 2
            let pathStart = bs[authStart..<end].firstIndex(of: 0x2F) ?? end
            guard checkAuthority(authStart, pathStart) else { return false }
            return checkRange(pathStart, end, allowColon: true, allowAt: true, allowSlash: true, allowQuest: false)
        }
        return checkRange(hierStart, end, allowColon: true, allowAt: true, allowSlash: true, allowQuest: false)
    }

    /// `scheme:` of RFC 3986: what makes a namespace absolute to libxml2.
    func hasScheme(_ u: String) -> Bool {
        let bs = Array(u.utf8)
        guard let colon = bs.firstIndex(of: 0x3A), colon > 0, (bs[0] | 0x20) >= 0x61, (bs[0] | 0x20) <= 0x7A else { return false }
        return bs[..<colon].allSatisfy { ((0x61...0x7A).contains($0 | 0x20)) || (0x30...0x39).contains($0) || $0 == 0x2B || $0 == 0x2D || $0 == 0x2E }
    }

    let litCommentOpen: [UInt8] = Array("<!--".utf8)
    let litCommentClose: [UInt8] = Array("-->".utf8)
    let litCdataOpen: [UInt8] = Array("<![CDATA[".utf8)
    let litCdataClose: [UInt8] = Array("]]>".utf8)
    let litPiClose: [UInt8] = Array("?>".utf8)
    let litXmlns: [UInt8] = Array("xmlns".utf8)
    let litXmlnsColon: [UInt8] = Array("xmlns:".utf8)

    func firstColon(_ a: Int, _ b: Int) -> Int? {
        for k in a..<b where bytes[k] == 0x3A { return k }
        return nil
    }
    func hasNonAscii(_ a: Int, _ b: Int) -> Bool {
        for k in a..<b where bytes[k] >= 0x80 { return true }
        return false
    }

    var rootInsertPos: Int? = nil
    var scopeStack: [[[UInt8]]] = []
    var inScope: [[UInt8]: Int] = [:]
    var missing: [String] = []
    var missingBytes: Set<[UInt8]> = []
    var uriRewrites: [(Int, Int, String)] = []
    var asciiPrefixes: Set<[UInt8]> = []
    var nonAsciiPrefixSpans: [(Int, Int, [UInt8])] = []
    var hasNonAsciiElemPrefix = false

    func closeScope() {
        guard let frame = scopeStack.popLast() else { return }
        for pfx in frame {
            if let c = inScope[pfx] {
                if c <= 1 { inScope.removeValue(forKey: pfx) } else { inScope[pfx] = c - 1 }
            }
        }
    }

    var i = 0
    while i < n {
        guard let lt = bytes[i..<n].firstIndex(of: 0x3C) else { break }
        i = lt
        if startsWith(i, litCommentOpen) {
            guard let end = findSeq(i + 4, litCommentClose) else { return nil }
            i = end + 3
            continue
        }
        if startsWith(i, litCdataOpen) {
            guard let end = findSeq(i + 9, litCdataClose) else { return nil }
            i = end + 3
            continue
        }
        if i + 1 < n && bytes[i + 1] == 0x3F { // '<?'
            guard let end = findSeq(i + 2, litPiClose) else { return nil }
            i = end + 2
            continue
        }
        if i + 1 < n && bytes[i + 1] == 0x2F { // '</'
            guard let end = bytes[(i + 2)..<n].firstIndex(of: 0x3E) else { return nil }
            var nameEnd = i + 2
            while nameEnd < end && !isWs(bytes[nameEnd]) { nameEnd += 1 }
            if let colon = firstColon(i + 2, nameEnd), hasNonAscii(i + 2, colon) {
                guard qnamePrefix(i + 2, nameEnd) != nil else { return nil }
                hasNonAsciiElemPrefix = true
                nonAsciiPrefixSpans.append((i + 2, colon, Array(bytes[(i + 2)..<colon])))
            } else if let ep = qnamePrefix(i + 2, nameEnd) {
                asciiPrefixes.insert(Array(ep.utf8))
            }
            closeScope()
            i = end + 1
            continue
        }
        if i + 1 < n && bytes[i + 1] == 0x21 { // '<!'
            return nil
        }

        // Start tag
        var j = i + 1
        let tagStart = j
        while j < n && !isWs(bytes[j]) && bytes[j] != 0x2F && bytes[j] != 0x3E { j += 1 }
        if j == tagStart { return nil }
        let tagEnd = j

        var elemDeclared: [[UInt8]] = []
        var elemDeclaredSet: Set<[UInt8]> = []
        var elemUsed: [String] = []
        if let colon = firstColon(tagStart, tagEnd), hasNonAscii(tagStart, colon) {
            guard let tp = qnamePrefix(tagStart, tagEnd) else { return nil }
            hasNonAsciiElemPrefix = true
            nonAsciiPrefixSpans.append((tagStart, colon, Array(bytes[tagStart..<colon])))
            elemUsed.append(tp)
        } else if let tp = qnamePrefix(tagStart, tagEnd) {
            asciiPrefixes.insert(Array(tp.utf8))
            elemUsed.append(tp)
        }

        let isRoot = (rootInsertPos == nil)
        var selfClosing = false
        while true {
            let wsStart = j
            while j < n && isWs(bytes[j]) { j += 1 }
            guard j < n else { return nil }
            if bytes[j] == 0x3E { // '>'
                if isRoot { rootInsertPos = j }
                j += 1
                break
            }
            if j + 1 < n && bytes[j] == 0x2F && bytes[j + 1] == 0x3E { // '/>'
                if isRoot { rootInsertPos = j }
                selfClosing = true
                j += 2
                break
            }
            if j == wsStart { return nil } // missing required space between attrs

            let attrStart = j
            while j < n && !isWs(bytes[j]) && bytes[j] != 0x3D && bytes[j] != 0x2F && bytes[j] != 0x3E { j += 1 }
            let attrEnd = j
            if attrEnd == attrStart { return nil }
            while j < n && isWs(bytes[j]) { j += 1 }
            guard j < n && bytes[j] == 0x3D else { return nil } // '='
            j += 1
            while j < n && isWs(bytes[j]) { j += 1 }
            guard j < n && (bytes[j] == 0x22 || bytes[j] == 0x27) else { return nil }
            let quote = bytes[j]
            let valStart = j + 1
            guard let valEnd = bytes[valStart..<n].firstIndex(of: quote) else { return nil }
            if bytes[valStart..<valEnd].contains(0x3C) { return nil }
            j = valEnd + 1

            let attrSlice = bytes[attrStart..<attrEnd]
            let isDefaultXmlns = attrSlice.elementsEqual(litXmlns)
            let isPrefixedXmlns = attrSlice.count > 6 && startsWith(attrStart, litXmlnsColon)
            if isDefaultXmlns || isPrefixedXmlns {
                var checkUri = isDefaultXmlns
                if isPrefixedXmlns {
                    let declStart = attrStart + 6
                    if isValidNcNameBytes(declStart, attrEnd) {
                        let declBytes = Array(bytes[declStart..<attrEnd])
                        if !declBytes.elementsEqual("xml".utf8) && !declBytes.elementsEqual("xmlns".utf8) {
                            if elemDeclaredSet.insert(declBytes).inserted {
                                elemDeclared.append(declBytes)
                            }
                            if hasNonAscii(declStart, attrEnd) {
                                nonAsciiPrefixSpans.append((declStart, attrEnd, declBytes))
                            } else {
                                asciiPrefixes.insert(declBytes)
                            }
                            checkUri = true
                        }
                    }
                }
                if checkUri, let unescaped = unescapeXmlAttr(valStart, valEnd), !unescaped.isEmpty {
                    let isReserved = unescaped.utf8.elementsEqual("http://www.w3.org/2000/xmlns/".utf8)
                        || unescaped.utf8.elementsEqual("http://www.w3.org/XML/1998/namespace".utf8)
                    if !isReserved && (!isValidRfc3986UriRef(unescaped) || (isDefaultXmlns && !hasScheme(unescaped))) {
                        uriRewrites.append((valStart, valEnd, "\(svgSaidUriMark)\(percentEncodeUtf8(unescaped))"))
                    }
                }
            } else if let ap = qnamePrefix(attrStart, attrEnd) {
                elemUsed.append(ap)
                if let colon = firstColon(attrStart, attrEnd) {
                    let pb = Array(bytes[attrStart..<colon])
                    if hasNonAscii(attrStart, colon) {
                        nonAsciiPrefixSpans.append((attrStart, colon, pb))
                    } else {
                        asciiPrefixes.insert(pb)
                    }
                }
            }
        }

        scopeStack.append(elemDeclared)
        for pfx in elemDeclared {
            inScope[pfx, default: 0] += 1
        }
        for pfx in elemUsed {
            let pb = Array(pfx.utf8)
            if inScope[pb, default: 0] == 0 && missingBytes.insert(pb).inserted {
                missing.append(pfx)
            }
        }
        if selfClosing { closeScope() }
        i = j
    }

    // Prefixes are renamed only for an element: Foundation reads an attribute's right.
    if !hasNonAsciiElemPrefix { nonAsciiPrefixSpans = [] }
    if missing.isEmpty && uriRewrites.isEmpty && nonAsciiPrefixSpans.isEmpty { return (body, [], false) }

    var aliasOf: [[UInt8]: [UInt8]] = [:]
    var nextAlias = 0
    func asciiAlias(for orig: [UInt8]) -> [UInt8] {
        if let existing = aliasOf[orig] { return existing }
        while true {
            let cand = Array("j\(nextAlias)_".utf8)
            nextAlias += 1
            if !asciiPrefixes.contains(cand) {
                aliasOf[orig] = cand
                return cand
            }
        }
    }

    // Build sorted edit list: (startByte, endByte, replacementUtf8)
    var edits: [(Int, Int, [UInt8])] = []
    edits.reserveCapacity(uriRewrites.count + nonAsciiPrefixSpans.count + 1)
    for (lo, hi, rep) in uriRewrites {
        edits.append((lo, hi, Array(rep.utf8)))
    }
    for (lo, hi, orig) in nonAsciiPrefixSpans {
        edits.append((lo, hi, asciiAlias(for: orig)))
    }
    var addedSet: Set<[UInt8]> = []
    if !missing.isEmpty, let ins = rootInsertPos {
        var decl = ""
        for pfx in missing {
            let written = aliasOf[Array(pfx.utf8)] ?? Array(pfx.utf8)
            addedSet.insert(written)
            decl += " xmlns:\(String(decoding: written, as: UTF8.self))=\"\(undeclaredPrefixUri(pfx))\""
        }
        edits.append((ins, ins, Array(decl.utf8)))
    }
    edits.sort { $0.0 < $1.0 }

    var out: [UInt8] = []
    out.reserveCapacity(n + 64)
    var cursor = 0
    for (lo, hi, rep) in edits {
        if lo > cursor { out.append(contentsOf: bytes[cursor..<lo]) }
        out.append(contentsOf: rep)
        cursor = hi
    }
    if cursor < n { out.append(contentsOf: bytes[cursor..<n]) }
    return (String(decoding: out, as: UTF8.self), addedSet, !uriRewrites.isEmpty)
}

/// Whether any start or end tag carries a non-ASCII namespace prefix
/// (`<日本:g/>`, `<é:rect/>`, `<b🎨:c/>`). Foundation's `XMLDocument` slices
/// `localName` by the prefix's UTF-8 byte length instead of UTF-16 units,
/// which truncates `<é:rect/>` to `ect`, refuses `<日本:g/>`, and stops the
/// app on `<b🎨:c/>` (row 876).
func holdsNonAsciiElementPrefix(_ body: String) -> Bool {
    let b = Array(body.utf8)
    let n = b.count
    var i = 0
    while i < n {
        guard let lt = b[i..<n].firstIndex(of: 0x3C) else { return false }
        var k = lt + 1
        if k < n && b[k] == 0x2F { k += 1 }
        if k < n && (b[k] == 0x21 || b[k] == 0x3F) {
            i = k + 1
            continue
        }
        var hasNonAscii = false
        while k < n {
            let c = b[k]
            if c == 0x3A {
                if hasNonAscii { return true }
                break
            }
            if c == 0x20 || c == 0x09 || c == 0x0A || c == 0x0D || c == 0x2F || c == 0x3E {
                break
            }
            if c >= 0x80 { hasNonAscii = true }
            k += 1
        }
        i = k + 1
    }
    return false
}

/// Stands before a namespace that Foundation's parser is not shown as the file
/// says it; the file's own word follows, percent-encoded.
private let svgSaidUriMark = "urn:jas:as-said:"

/// Whether an element may say a default namespace with no scheme
/// (`xmlns="notes"`). Foundation's parser stops the app with a segmentation
/// fault, which `try?` does not catch, when any namespace error stands before
/// such an element (macOS 27.3): a drawing cut out of a web page has both. By
/// bytes and without the tags, so a comment can say yes too: that costs a walk.
func holdsARelativeDefaultNamespace(_ body: String) -> Bool {
    let b = Array(body.utf8), word = Array("xmlns".utf8)
    func past(_ from: Int) -> Int { var k = from; while k < b.count, b[k] == 0x20 || b[k] == 0x09 || b[k] == 0x0A || b[k] == 0x0D { k += 1 }; return k }
    var i = 0
    while i + word.count < b.count {
        guard b[i] == word[0], b[i..<(i + word.count)].elementsEqual(word) else { i += 1; continue }
        i += word.count
        var k = past(i)
        guard k < b.count, b[k] == 0x3D else { continue }
        k = past(k + 1)
        guard k < b.count, b[k] == 0x22 || b[k] == 0x27 else { continue }
        let start = k + 1
        guard let end = b[start...].firstIndex(of: b[k]) else { return true }
        i = end
        // Every absolute one in use is `http:`, `https:` or `urn:`; any other is read whole by the mend.
        let absolute = ["http:", "https:", "urn:"].contains { b[start..<end].starts(with: $0.utf8) }
        if !absolute && start < end { return true }
    }
    return false
}

/// Gives a tree the namespaces its file says, where `mendSvgNamespaces` showed
/// the parser others: `@namespace` and `[a|b]` of a style sheet go by them.
func restoreSaidNamespaces(_ root: XMLElement) {
    func said(_ uri: String?) -> String? {
        guard let uri, uri.utf8.starts(with: svgSaidUriMark.utf8) else { return nil }
        return String(decoding: uri.utf8.dropFirst(svgSaidUriMark.utf8.count), as: UTF8.self).removingPercentEncoding
    }
    var stack = [root]
    while let e = stack.popLast() {
        if let u = said(e.uri) { e.uri = u }
        for n in e.namespaces ?? [] { if let u = said(n.stringValue) { n.stringValue = u } }
        for a in e.attributes ?? [] { if let u = said(a.uri) { a.uri = u } }
        for case let c as XMLElement in e.children ?? [] { stack.append(c) }
    }
}

/// Mark runs of spaces/tabs inside text nodes so Foundation's XMLDocument does
/// not drop them. Internal wrapper so `Svg.swift` can call `markTextGaps` on
/// both the un-mended fast path and the refused-parse fallback.
func svgMarkTextGaps(_ body: String) -> String {
    markTextGaps(body)
}

/// Whether an `&` of the file begins no reference XML has (`xmlns="a&b"`,
/// `xml:space="&#0;"`). Such a file is malformed, and Foundation's parser does
/// not always refuse it: in some attributes it STOPS THE APP (a segmentation
/// fault, macOS 27.3, measured 2026-12-24). A comment, an instruction and a
/// CDATA section may say what they like.
private func holdsAStrayAmpersand(_ body: String) -> Bool {
    func found(_ text: String) -> Bool {
        // By bytes: a `&` and an accent after it are one letter to a String.
        text.utf8.split(separator: 0x26, omittingEmptySubsequences: false).dropFirst().contains { !beginsAReference($0) }
    }
    guard found(body) else { return false }
    return found(body.replacingOccurrences(of: #"(?s)<!--.*?-->|<!\[CDATA\[.*?\]\]>|<\?.*?\?>"#, with: "",
                                           options: .regularExpression))
}

/// Whether what follows an `&` is one of XML's five names, or a character XML
/// has by its number, and its `;`.
private func beginsAReference(_ after: Substring.UTF8View) -> Bool {
    guard let end = after.firstIndex(of: 0x3B) else { return false }
    let name = after[..<end]
    if ["amp", "lt", "gt", "quot", "apos"].contains(where: { name.elementsEqual($0.utf8) }) { return true }
    guard name.first == 0x23 else { return false }
    let hex = name.dropFirst().first == 0x78
    var code: UInt32 = 0
    let digits = name.dropFirst(hex ? 2 : 1)
    for d in digits {
        guard let v = Character(Unicode.Scalar(d)).hexDigitValue, hex || v < 10, code <= 0x10FFFF else { return false }
        code = code * (hex ? 16 : 10) + UInt32(v)
    }
    return !digits.isEmpty && isXmlChar(code)
}

/// XML 1.0 §2.2 `Char`: every character a file can hold.
func isXmlChar(_ c: UInt32) -> Bool {
    c == 0x9 || c == 0xA || c == 0xD || (0x20...0xD7FF).contains(c) || (0xE000...0xFFFD).contains(c)
        || (0x10000...0x10FFFF).contains(c)
}

/// Skip comments, instructions and `<!...>` declarations before the root element
/// without enforcing XML 1.0 prolog well-formedness (which `afterProlog` checks).
/// Mirrors Rust `skip_prolog_lenient` (row 862).
private func skipPrologLenient(_ text: String) -> Substring? {
    let bytes = Array(text.utf8)
    let n = bytes.count
    var i = 0
    // Optional UTF-8 BOM (EF BB BF).
    if n >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF { i = 3 }
    func isWs(_ b: UInt8) -> Bool { b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D }
    func hasPrefix(_ pat: [UInt8], at pos: Int) -> Bool {
        guard pos + pat.count <= n else { return false }
        for k in 0..<pat.count { if bytes[pos + k] != pat[k] { return false } }
        return true
    }
    func findSeq(_ pat: [UInt8], from start: Int) -> Int? {
        guard start + pat.count <= n else { return nil }
        var p = start
        while p + pat.count <= n {
            var ok = true
            for k in 0..<pat.count {
                if bytes[p + k] != pat[k] { ok = false; break }
            }
            if ok { return p }
            p += 1
        }
        return nil
    }
    let commentOpen: [UInt8] = [0x3C, 0x21, 0x2D, 0x2D] // <!--
    let commentClose: [UInt8] = [0x2D, 0x2D, 0x3E]      // -->
    let piOpen: [UInt8] = [0x3C, 0x3F]                  // <?
    let piClose: [UInt8] = [0x3F, 0x3E]                 // ?>
    let declOpen: [UInt8] = [0x3C, 0x21]                // <!
    while true {
        while i < n && isWs(bytes[i]) { i += 1 }
        if hasPrefix(commentOpen, at: i) {
            guard let end = findSeq(commentClose, from: i + 4) else { return nil }
            i = end + 3
        } else if hasPrefix(piOpen, at: i) {
            guard let end = findSeq(piClose, from: i + 2) else { return nil }
            i = end + 2
        } else if hasPrefix(declOpen, at: i) {
            var p = i + 2
            var inside = false
            var closed = false
            while p < n {
                let b = bytes[p]
                if b == 0x22 || b == 0x27 { // " or '
                    p += 1
                    while p < n && bytes[p] != b { p += 1 }
                    guard p < n else { return nil }
                    p += 1
                } else if b == 0x5B { // [
                    inside = true; p += 1
                } else if b == 0x5D { // ]
                    inside = false; p += 1
                } else if b == 0x3E && !inside { // >
                    i = p + 1; closed = true; break
                } else if b == 0x3C && hasPrefix(commentOpen, at: p) {
                    guard let end = findSeq(commentClose, from: p + 4) else { return nil }
                    p = end + 3
                } else {
                    p += 1
                }
            }
            guard closed else { return nil }
        } else {
            let idx = text.utf8.index(text.utf8.startIndex, offsetBy: i)
            return text[idx...]
        }
    }
}

/// Whether the first element of `text` is an `<svg>`, whatever a program puts
/// before it. A web page is not one, whatever it holds. Mirrors Rust.
func beginsAnSvg(_ text: String) -> Bool {
    guard let rest = skipPrologLenient(text), rest.utf8.first == 0x3C else { return false }
    // The name must end (a white space, `/` or `>`): a text cut at `<svg` is a text.
    guard let end = rest.utf8.firstIndex(where: { b in
        b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D || b == 0x2F || b == 0x3E
    }) else { return false }
    let tag = rest[rest.utf8.index(after: rest.utf8.startIndex)..<end]
    let local = tag.utf8.split(separator: 0x3A, maxSplits: 1, omittingEmptySubsequences: false).last
    return local?.elementsEqual("svg".utf8) == true && isValidXmlQName(tag)
}

/// XML 1.0 §2.3 whitespace (`#x20 | #x9 | #xD | #xA`).
private func isXmlWsScalar(_ s: Unicode.Scalar) -> Bool {
    s.value == 0x20 || s.value == 0x09 || s.value == 0x0A || s.value == 0x0D
}

private func isXmlWsChar(_ c: Character) -> Bool {
    c.unicodeScalars.count == 1 && isXmlWsScalar(c.unicodeScalars.first!)
}

/// Whether `s` is a valid non-empty XML Namespaces 1.0 `NCName` (by Unicode scalar values);
/// with `colonAllowed`, an XML 1.0 `Name`.
private func isValidXmlNcName(_ s: Substring, colonAllowed: Bool = false) -> Bool {
    var it = s.unicodeScalars.makeIterator()
    guard let first = it.next() else { return false }
    func isStart(_ u: UInt32) -> Bool {
        u == 0x5F || (colonAllowed && u == 0x3A)
            || (0x41...0x5A).contains(u) || (0x61...0x7A).contains(u)
            || (0xC0...0xD6).contains(u) || (0xD8...0xF6).contains(u)
            || (0xF8...0x2FF).contains(u) || (0x370...0x37D).contains(u)
            || (0x37F...0x1FFF).contains(u) || (0x200C...0x200D).contains(u)
            || (0x2070...0x218F).contains(u) || (0x2C00...0x2FEF).contains(u)
            || (0x3001...0xD7FF).contains(u) || (0xF900...0xFDCF).contains(u)
            || (0xFDF0...0xFFFD).contains(u) || (0x10000...0xEFFFF).contains(u)
    }
    func isChar(_ u: UInt32) -> Bool {
        isStart(u) || u == 0x2D || u == 0x2E || (0x30...0x39).contains(u)
            || u == 0xB7 || (0x0300...0x036F).contains(u) || (0x203F...0x2040).contains(u)
    }
    if !isStart(first.value) { return false }
    while let sc = it.next() {
        if !isChar(sc.value) { return false }
    }
    return true
}

/// Whether `s` is a valid non-empty XML 1.0 `Name` (which may hold `:` anywhere).
private func isValidXmlName(_ s: Substring) -> Bool {
    isValidXmlNcName(s, colonAllowed: true)
}

/// Whether `s` is a valid XML Namespaces 1.0 `QName` (`NCName` or `NCName ':' NCName`).
private func isValidXmlQName(_ s: Substring) -> Bool {
    if let colon = s.utf8.firstIndex(of: 0x3A) {
        let after = s.utf8.index(after: colon)
        return isValidXmlNcName(s[..<colon]) && isValidXmlNcName(s[after...])
    }
    return isValidXmlNcName(s)
}

/// Whether the pseudo-attributes of an `<?xml ...?>` declaration specify
/// `standalone="yes"` (XML 1.0 §2.9). Mirrors Rust `xml_decl_standalone_yes`.
private func xmlDeclStandaloneYes(_ body: Substring) -> Bool {
    var rest = body
    while true {
        let trimmed = rest.drop(while: isXmlWsChar)
        if trimmed.startIndex == rest.startIndex || trimmed.isEmpty { return false }
        rest = trimmed
        let nameEnd = rest.firstIndex(where: { isXmlWsChar($0) || $0 == "=" }) ?? rest.endIndex
        if nameEnd == rest.startIndex { return false }
        let name = rest[..<nameEnd]
        rest = rest[nameEnd...].drop(while: isXmlWsChar)
        guard rest.utf8.first == 0x3D else { return false } // '='
        rest = rest.dropFirst().drop(while: isXmlWsChar)
        guard let q = rest.first, q == "\"" || q == "'" else { return false }
        let afterQ = rest.dropFirst()
        guard let close = afterQ.firstIndex(of: q) else { return false }
        let val = afterQ[..<close]
        if name.utf8.elementsEqual("standalone".utf8) {
            return val.utf8.elementsEqual("yes".utf8)
        }
        rest = afterQ[afterQ.index(after: close)...]
    }
}

/// What follows the comments, instructions and DOCTYPE before a root, plus
/// whether an external DTD subset (or internal-subset parameter entity
/// reference) without `standalone="yes"` allows skipping undeclared entities
/// (XML 1.0 §4.1, row 893). Requires the root to begin with `<` so a `U+FEFF`
/// after a prolog construct is refused instead of dropped by Foundation.
private func afterProlog(_ svg: String, _ entities: inout [(String, String)], _ skipUndefEntities: inout Bool) -> Substring? {
    var rest = Substring(svg)
    if rest.unicodeScalars.first?.value == 0xFEFF {
        rest = rest[rest.unicodeScalars.index(after: rest.unicodeScalars.startIndex)...]
    }
    var atStart = true
    var seenDoctype = false
    var standaloneYes = false
    var hasExternalDtd = false
    while true {
        let trimmed = rest.drop(while: isXmlWsChar)
        if trimmed.startIndex != rest.startIndex {
            atStart = false
            rest = trimmed
        }
        if rest.hasPrefix("<!--") {
            let after = rest.dropFirst(4)
            guard let end = after.range(of: "-->") else { return nil }
            let body = after[..<end.lowerBound]
            if body.contains("--") || body.unicodeScalars.last?.value == 0x2D { return nil }
            rest = after[end.upperBound...]
            atStart = false
        } else if rest.hasPrefix("<?") {
            let after = rest.dropFirst(2)
            guard let end = after.range(of: "?>") else { return nil }
            let body = after[..<end.lowerBound]
            let targetEnd = body.firstIndex(where: isXmlWsChar) ?? body.endIndex
            let target = body[..<targetEnd]
            if !isValidXmlNcName(target) { return nil }
            let isXml = target.utf8.elementsEqual("xml".utf8)
            let isXmlCI = target.utf8.count == 3 && target.lowercased().utf8.elementsEqual("xml".utf8)
            if isXmlCI {
                if !atStart || !isXml { return nil }
                standaloneYes = xmlDeclStandaloneYes(body[targetEnd...])
            }
            rest = after[end.upperBound...]
            atStart = false
        } else if rest.hasPrefix("<!DOCTYPE") {
            let afterKw = rest.dropFirst(9)
            guard !seenDoctype, let first = afterKw.first, isXmlWsChar(first) else { return nil }
            seenDoctype = true
            guard let after = skipDoctype(rest, &entities, &hasExternalDtd) else { return nil }
            rest = after
            atStart = false
        } else {
            guard rest.utf8.first == 0x3C else { return nil }
            skipUndefEntities = hasExternalDtd && !standaloneYes
            return rest
        }
    }
}

private func isXmlWsByte(_ b: UInt8) -> Bool {
    b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D
}

private func dropXmlWsUtf8(_ s: Substring) -> Substring {
    var i = s.utf8.startIndex
    while i < s.utf8.endIndex && isXmlWsByte(s.utf8[i]) {
        i = s.utf8.index(after: i)
    }
    return s[i...]
}

private func stripUtf8Prefix(_ s: Substring, _ prefix: String) -> Substring? {
    let pb = prefix.utf8
    guard s.utf8.starts(with: pb) else { return nil }
    return s[s.utf8.index(s.utf8.startIndex, offsetBy: pb.count)...]
}

private func findUtf8Seq(_ s: Substring, _ needle: [UInt8]) -> String.Index? {
    let u = s.utf8
    let count = needle.count
    guard count > 0 else { return u.startIndex }
    var i = u.startIndex
    while i < u.endIndex {
        if u[i] == needle[0] {
            var j = u.index(after: i)
            var k = 1
            while k < count && j < u.endIndex && u[j] == needle[k] {
                j = u.index(after: j)
                k += 1
            }
            if k == count { return i }
        }
        i = u.index(after: i)
    }
    return nil
}

private func skipDtdDeclTail(_ input: Substring) -> Substring? {
    var s = input
    while true {
        guard let at = s.utf8.firstIndex(where: { $0 == 0x22 || $0 == 0x27 || $0 == 0x3E || $0 == 0x3C }) else {
            return nil
        }
        let b = s.utf8[at]
        s = s[s.utf8.index(after: at)...]
        if b == 0x22 || b == 0x27 {
            guard let close = s.utf8.firstIndex(of: b) else { return nil }
            s = s[s.utf8.index(after: close)...]
        } else if b == 0x3E {
            return s
        } else {
            return nil
        }
    }
}

private func skipEntityExtTail(_ s: Substring) -> Substring? {
    let rest: Substring
    if let a = stripUtf8Prefix(s, "SYSTEM") {
        let ws = dropXmlWsUtf8(a)
        guard ws.startIndex != a.startIndex,
              let q = ws.utf8.first, q == 0x22 || q == 0x27 else { return nil }
        let inner = ws[ws.utf8.index(after: ws.utf8.startIndex)...]
        guard let close = inner.utf8.firstIndex(of: q) else { return nil }
        rest = inner[inner.utf8.index(after: close)...]
    } else if let a = stripUtf8Prefix(s, "PUBLIC") {
        let ws1 = dropXmlWsUtf8(a)
        guard ws1.startIndex != a.startIndex,
              let q1 = ws1.utf8.first, q1 == 0x22 || q1 == 0x27 else { return nil }
        let in1 = ws1[ws1.utf8.index(after: ws1.utf8.startIndex)...]
        guard let c1 = in1.utf8.firstIndex(of: q1) else { return nil }
        let afterP = in1[in1.utf8.index(after: c1)...]
        let ws2 = dropXmlWsUtf8(afterP)
        guard ws2.startIndex != afterP.startIndex,
              let q2 = ws2.utf8.first, q2 == 0x22 || q2 == 0x27 else { return nil }
        let in2 = ws2[ws2.utf8.index(after: ws2.utf8.startIndex)...]
        guard let c2 = in2.utf8.firstIndex(of: q2) else { return nil }
        rest = in2[in2.utf8.index(after: c2)...]
    } else {
        return skipDtdDeclTail(s)
    }
    let trimmed = dropXmlWsUtf8(rest)
    if let afterGt = stripUtf8Prefix(trimmed, ">") { return afterGt }
    guard trimmed.startIndex != rest.startIndex else { return nil }
    if let afterNd = stripUtf8Prefix(trimmed, "NDATA") {
        let afterWs = dropXmlWsUtf8(afterNd)
        guard afterWs.startIndex != afterNd.startIndex,
              let end = afterWs.utf8.firstIndex(where: { isXmlWsByte($0) || $0 == 0x3E }),
              isValidXmlName(afterWs[..<end]) else { return nil }
        return stripUtf8Prefix(dropXmlWsUtf8(afterWs[end...]), ">")
    }
    return skipDtdDeclTail(trimmed)
}

private func parseAttlistDecl(_ s: Substring) -> Substring? {
    let afterWs = dropXmlWsUtf8(s)
    guard afterWs.startIndex != s.startIndex,
          let elemEnd = afterWs.utf8.firstIndex(where: { isXmlWsByte($0) || $0 == 0x3E }),
          isValidXmlName(afterWs[..<elemEnd]) else { return nil }
    var rest = afterWs[elemEnd...]
    while true {
        let trimmed = dropXmlWsUtf8(rest)
        if let afterGt = stripUtf8Prefix(trimmed, ">") { return afterGt }
        guard trimmed.startIndex != rest.startIndex,
              let nameEnd = trimmed.utf8.firstIndex(where: isXmlWsByte),
              isValidXmlName(trimmed[..<nameEnd]) else { return nil }
        let afterName = dropXmlWsUtf8(trimmed[nameEnd...])
        let afterType: Substring
        if let afterLp = stripUtf8Prefix(afterName, "(") {
            guard let close = afterLp.utf8.firstIndex(of: 0x29) else { return nil }
            afterType = afterLp[afterLp.utf8.index(after: close)...]
        } else {
            guard let tokEnd = afterName.utf8.firstIndex(where: { isXmlWsByte($0) || $0 == 0x28 }) else { return nil }
            let tok = afterName[..<tokEnd]
            guard !tok.isEmpty else { return nil }
            let afterTok = afterName[tokEnd...]
            if tok.utf8.elementsEqual("NOTATION".utf8) {
                let ws = dropXmlWsUtf8(afterTok)
                guard ws.startIndex != afterTok.startIndex,
                      let afterLp = stripUtf8Prefix(ws, "("),
                      let close = afterLp.utf8.firstIndex(of: 0x29) else { return nil }
                afterType = afterLp[afterLp.utf8.index(after: close)...]
            } else {
                afterType = afterTok
            }
        }
        let afterTypeWs = dropXmlWsUtf8(afterType)
        guard afterTypeWs.startIndex != afterType.startIndex else { return nil }
        if let q = afterTypeWs.utf8.first, q == 0x22 || q == 0x27 {
            let inner = afterTypeWs[afterTypeWs.utf8.index(after: afterTypeWs.utf8.startIndex)...]
            guard let close = inner.utf8.firstIndex(of: q) else { return nil }
            rest = inner[inner.utf8.index(after: close)...]
        } else if let afterFixed = stripUtf8Prefix(afterTypeWs, "#FIXED") {
            let val = dropXmlWsUtf8(afterFixed)
            guard val.startIndex != afterFixed.startIndex,
                  let q = val.utf8.first, q == 0x22 || q == 0x27 else { return nil }
            let inner = val[val.utf8.index(after: val.utf8.startIndex)...]
            guard let close = inner.utf8.firstIndex(of: q) else { return nil }
            rest = inner[inner.utf8.index(after: close)...]
        } else if let afterKw = stripUtf8Prefix(afterTypeWs, "#REQUIRED") ?? stripUtf8Prefix(afterTypeWs, "#IMPLIED") {
            rest = afterKw
        } else {
            return nil
        }
    }
}

/// Skip `<!DOCTYPE ... [ ... ]>`, keeping each `<!ENTITY name "value">` of its
/// internal subset, recording whether the DOCTYPE declares an external DTD
/// (`SYSTEM` / `PUBLIC`) or invokes a parameter entity (`%name;`) in its
/// internal subset (XML 1.0 §4.1, row 893), and enforcing XML 1.0 / Namespaces
/// 1.0 name rules matching Chrome (`Name` on DOCTYPE/ELEMENT/ATTLIST, `NCName`
/// on ENTITY/NOTATION/PI, row 899).
private func skipDoctype(_ input: Substring, _ entities: inout [(String, String)], _ hasExternalDtd: inout Bool) -> Substring? {
    guard let afterKw = stripUtf8Prefix(input, "<!DOCTYPE") else { return nil }
    let afterWs = dropXmlWsUtf8(afterKw)
    guard afterWs.startIndex != afterKw.startIndex,
          let nameEnd = afterWs.utf8.firstIndex(where: { isXmlWsByte($0) || $0 == 0x5B || $0 == 0x3E }),
          isValidXmlName(afterWs[..<nameEnd]) else { return nil }
    var rest = afterWs[nameEnd...]
    let afterName = dropXmlWsUtf8(rest)
    if let afterSys = stripUtf8Prefix(afterName, "SYSTEM"), let b = afterSys.utf8.first, isXmlWsByte(b) {
        hasExternalDtd = true
    } else if let afterPub = stripUtf8Prefix(afterName, "PUBLIC"), let b = afterPub.utf8.first, isXmlWsByte(b) {
        hasExternalDtd = true
    }
    while true {
        rest = dropXmlWsUtf8(rest)
        if let afterGt = stripUtf8Prefix(rest, ">") { return afterGt }
        if let afterLb = stripUtf8Prefix(rest, "[") { rest = afterLb; break }
        if let q = rest.utf8.first, q == 0x22 || q == 0x27 {
            let inner = rest[rest.utf8.index(after: rest.utf8.startIndex)...]
            guard let close = inner.utf8.firstIndex(of: q) else { return nil }
            rest = inner[inner.utf8.index(after: close)...]
        } else if let b = rest.utf8.first, b != 0x3C && b != 0x5D {
            guard let next = rest.utf8.firstIndex(where: {
                isXmlWsByte($0) || $0 == 0x22 || $0 == 0x27 || $0 == 0x5B || $0 == 0x5D || $0 == 0x3C || $0 == 0x3E
            }) else { return nil }
            rest = rest[next...]
        } else {
            return nil
        }
    }
    let commentClose: [UInt8] = [0x2D, 0x2D, 0x3E]
    let doubleDash: [UInt8] = [0x2D, 0x2D]
    let piClose: [UInt8] = [0x3F, 0x3E]
    while true {
        rest = dropXmlWsUtf8(rest)
        if let afterRb = stripUtf8Prefix(rest, "]") {
            return stripUtf8Prefix(dropXmlWsUtf8(afterRb), ">")
        }
        if let afterPct = stripUtf8Prefix(rest, "%") {
            guard let semi = afterPct.utf8.firstIndex(of: 0x3B),
                  isValidXmlNcName(afterPct[..<semi]) else { return nil }
            hasExternalDtd = true
            rest = afterPct[afterPct.utf8.index(after: semi)...]
        } else if let after = stripUtf8Prefix(rest, "<!--") {
            guard let end = findUtf8Seq(after, commentClose) else { return nil }
            let body = after[..<end]
            if findUtf8Seq(body, doubleDash) != nil || body.utf8.last == 0x2D { return nil }
            rest = after[after.utf8.index(end, offsetBy: 3)...]
        } else if let after = stripUtf8Prefix(rest, "<?") {
            guard let end = findUtf8Seq(after, piClose) else { return nil }
            let body = after[..<end]
            let targetEnd = body.utf8.firstIndex(where: isXmlWsByte) ?? body.endIndex
            let target = body[..<targetEnd]
            guard isValidXmlNcName(target) else { return nil }
            let isXmlCI = target.utf8.count == 3 && cssAsciiLower(String(target)).utf8.elementsEqual("xml".utf8)
            if isXmlCI { return nil }
            rest = after[after.utf8.index(end, offsetBy: 2)...]
        } else if let after = stripUtf8Prefix(rest, "<!ENTITY") {
            let afterWs = dropXmlWsUtf8(after)
            guard afterWs.startIndex != after.startIndex else { return nil }
            if let afterPct = stripUtf8Prefix(afterWs, "%") {
                let afterPctWs = dropXmlWsUtf8(afterPct)
                guard afterPctWs.startIndex != afterPct.startIndex,
                      let end = afterPctWs.utf8.firstIndex(where: isXmlWsByte),
                      isValidXmlNcName(afterPctWs[..<end]),
                      let tail = skipDtdDeclTail(afterPctWs[end...]) else { return nil }
                rest = tail
            } else {
                guard let end = afterWs.utf8.firstIndex(where: isXmlWsByte) else { return nil }
                let name = afterWs[..<end]
                guard isValidXmlNcName(name) else { return nil }
                let value = dropXmlWsUtf8(afterWs[end...])
                if let q = value.utf8.first, q == 0x22 || q == 0x27 {
                    let inner = value[value.utf8.index(after: value.utf8.startIndex)...]
                    guard let close = inner.utf8.firstIndex(of: q) else { return nil }
                    entities.append((String(name), String(inner[..<close])))
                    guard let afterGt = stripUtf8Prefix(dropXmlWsUtf8(inner[inner.utf8.index(after: close)...]), ">") else {
                        return nil
                    }
                    rest = afterGt
                } else {
                    guard let tail = skipEntityExtTail(value) else { return nil }
                    rest = tail
                }
            }
        } else if let after = stripUtf8Prefix(rest, "<!NOTATION") {
            let afterWs = dropXmlWsUtf8(after)
            guard afterWs.startIndex != after.startIndex,
                  let end = afterWs.utf8.firstIndex(where: isXmlWsByte),
                  isValidXmlNcName(afterWs[..<end]),
                  let tail = skipDtdDeclTail(afterWs[end...]) else { return nil }
            rest = tail
        } else if let after = stripUtf8Prefix(rest, "<!ELEMENT") {
            let afterWs = dropXmlWsUtf8(after)
            guard afterWs.startIndex != after.startIndex,
                  let end = afterWs.utf8.firstIndex(where: isXmlWsByte),
                  isValidXmlName(afterWs[..<end]),
                  let tail = skipDtdDeclTail(afterWs[end...]) else { return nil }
            rest = tail
        } else if let after = stripUtf8Prefix(rest, "<!ATTLIST") {
            guard let tail = parseAttlistDecl(after) else { return nil }
            rest = tail
        } else {
            return nil
        }
    }
}

/// Remove undeclared named entity references (`&name;` where `name` is a valid
/// XML NCName and not one of the five predefined XML entities) ONLY inside
/// element character data and quoted attribute values (never in tag markup,
/// attribute names, comments, PIs, CDATA sections, or epilog) when an external
/// DTD allows non-validating parsers to skip them (XML 1.0 §4.1, row 893).
/// Malformed references (`&1a;`, `&a:b;`, `&;`, bare `&`) and references in
/// tag markup or epilog are left intact so `holdsAStrayAmpersand` and
/// Foundation refuse them.
private func stripSkippedEntities(_ body: String) -> String {
    guard body.utf8.contains(0x26) else { return body }
    let bytes = Array(body.utf8)
    let n = bytes.count
    var out: [UInt8] = []
    out.reserveCapacity(n)
    func hasPrefix(_ pat: [UInt8], at pos: Int) -> Bool {
        guard pos + pat.count <= n else { return false }
        for k in 0..<pat.count { if bytes[pos + k] != pat[k] { return false } }
        return true
    }
    func findSeq(_ pat: [UInt8], from pos: Int) -> Int? {
        guard pos + pat.count <= n else { return nil }
        var j = pos
        let limit = n - pat.count
        while j <= limit {
            var ok = true
            for k in 0..<pat.count {
                if bytes[j + k] != pat[k] { ok = false; break }
            }
            if ok { return j }
            j += 1
        }
        return nil
    }
    let commentStart: [UInt8] = Array("<!--".utf8)
    let commentEnd: [UInt8] = Array("-->".utf8)
    let cdataStart: [UInt8] = Array("<![CDATA[".utf8)
    let cdataEnd: [UInt8] = Array("]]>".utf8)
    let piStart: [UInt8] = Array("<?".utf8)
    let piEnd: [UInt8] = Array("?>".utf8)
    let builtins: [[UInt8]] = ["amp", "lt", "gt", "quot", "apos"].map { Array($0.utf8) }
    func trySkipEntity(at pos: Int) -> Int? {
        var j = pos + 1
        while j < n && bytes[j] != 0x3B && bytes[j] != 0x26 && bytes[j] != 0x3C
            && bytes[j] != 0x20 && bytes[j] != 0x09 && bytes[j] != 0x0A && bytes[j] != 0x0D {
            j += 1
        }
        guard j < n && bytes[j] == 0x3B && j > pos + 1 && bytes[pos + 1] != 0x23 else { return nil }
        let nameBytes = bytes[(pos + 1)..<j]
        if builtins.contains(where: { $0.elementsEqual(nameBytes) }) {
            return nil
        }
        let nameStr = String(decoding: nameBytes, as: UTF8.self)
        return isValidXmlNcName(Substring(nameStr)) ? (j + 1) : nil
    }
    var depth = 0
    var seenRoot = false
    var inTag = false
    var inEndTag = false
    var quote: UInt8 = 0
    var sawEq = false
    var i = 0
    while i < n {
        let b = bytes[i]
        if !inTag {
            if b == 0x3C { // '<'
                if hasPrefix(commentStart, at: i), let end = findSeq(commentEnd, from: i + 4) {
                    out.append(contentsOf: bytes[i..<(end + 3)])
                    i = end + 3
                    continue
                }
                if hasPrefix(cdataStart, at: i), let end = findSeq(cdataEnd, from: i + 9) {
                    out.append(contentsOf: bytes[i..<(end + 3)])
                    i = end + 3
                    continue
                }
                if hasPrefix(piStart, at: i), let end = findSeq(piEnd, from: i + 2) {
                    out.append(contentsOf: bytes[i..<(end + 2)])
                    i = end + 2
                    continue
                }
                if i + 1 < n && bytes[i + 1] == 0x2F { // '</'
                    inTag = true
                    inEndTag = true
                    quote = 0
                    sawEq = false
                } else if !(seenRoot && depth == 0) {
                    seenRoot = true
                    depth += 1
                    inTag = true
                    inEndTag = false
                    quote = 0
                    sawEq = false
                }
            } else if b == 0x26 && depth > 0 { // '&' in element text
                if let next = trySkipEntity(at: i) {
                    i = next
                    continue
                }
            }
        } else if quote != 0 {
            if b == quote {
                quote = 0
            } else if b == 0x26 { // '&' in quoted attribute value
                if let next = trySkipEntity(at: i) {
                    i = next
                    continue
                }
            }
        } else {
            if !inEndTag && sawEq && (b == 0x22 || b == 0x27) {
                quote = b
                sawEq = false
            } else if b == 0x3E { // '>'
                if inEndTag || (i > 0 && bytes[i - 1] == 0x2F) {
                    if depth > 0 { depth -= 1 }
                }
                inTag = false
                inEndTag = false
                sawEq = false
            } else if b == 0x3D { // '='
                sawEq = true
            } else if b != 0x20 && b != 0x09 && b != 0x0A && b != 0x0D {
                sawEq = false
            }
        }
        out.append(b)
        i += 1
    }
    return String(decoding: out, as: UTF8.self)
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
    let gap = try! NSRegularExpression(pattern: #"(?<=>)(?=(?:\s|&#(?:0*(?:9|10|13|32)|x0*(?:9|[aA]|[dD]|20));)+<)"#)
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

    /// Past the white space here, with at most one comma in it.
    mutating func oneComma() {
        while Self.isSpace(at(i)) { i += 1 }
        if at(i) == 44 { i += 1 }
        while Self.isSpace(at(i)) { i += 1 }
    }
    /// Whether nothing is left, not even a separator.
    var isDone: Bool { i >= b.count }

    /// The number that starts right here, with no separator before it; `nil`,
    /// with nothing taken, when there is none.
    mutating func nextHere() -> Double? {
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
        guard let v = parseSvgNumberStrict(String(decoding: b[i..<end], as: UTF8.self)) else { return nil }
        i = end
        return v
    }

    /// Every number with at most one comma between numbers (no leading or
    /// trailing comma, ASCII SVG whitespace only), or `nil` on any fault.
    func all() -> [Double]? {
        var me = SvgNumbers(trimSvgWs(String(decoding: b[i...], as: UTF8.self)))
        var out: [Double] = []
        while !me.isDone {
            if !out.isEmpty { me.oneComma() }
            guard let v = me.nextHere() else { return nil }
            out.append(v)
        }
        return out
    }

    /// Every number of a `points` list: ASCII SVG whitespace only, at most one
    /// comma between numbers, at most one trailing comma after the last number,
    /// and NO leading comma; any fault drops the whole list.
    func pointsList() -> [Double] {
        var me = SvgNumbers(trimSvgWs(String(decoding: b[i...], as: UTF8.self)))
        var out: [Double] = []
        while !me.isDone {
            guard let v = me.nextHere() else { return [] }
            out.append(v)
            me.oneComma()
        }
        return out
    }
}

enum CalcMode {
    case length
    case angle
    case number
    case color
}

private struct CalcDim: Equatable {
    let len: Int
    let ang: Int
    let pct: Int
    static let num = CalcDim(len: 0, ang: 0, pct: 0)
    static let len = CalcDim(len: 1, ang: 0, pct: 0)
    static let ang = CalcDim(len: 0, ang: 1, pct: 0)
    static let pct = CalcDim(len: 0, ang: 0, pct: 1)
    var isCanonical: Bool { self == .num || self == .len || self == .ang || self == .pct }
}

private enum CalcFn {
    case calc
    case min
    case max
    case clamp
    case abs
    case sign
    case round
    case mod
    case rem
    case sin
    case cos
    case tan
    case asin
    case acos
    case atan
    case atan2
    case pow
    case sqrt
    case hypot
    case log
    case exp
}

private enum CalcRoundStrategy {
    case nearest
    case up
    case down
    case toZero
}

/// Blink's saturated layout max (`kMaxLayoutUnit` = 2^25 - 4); exact in f32/f64 and pt (×0.75).
private let calcMaxFinite: Double = 33_554_428.0
private let calcMaxDepth: Int = 99

private func calcIsWs(_ c: UInt8) -> Bool {
    c == 32 || c == 9 || c == 10 || c == 13 || c == 12
}

/// Skip CSS whitespace and `/* ... */` comments. Returns `(newPos, hadRealWs)`
/// (comments alone are NOT whitespace).
private func calcSkipWsAndComments(_ b: [UInt8], _ startPos: Int) -> (Int, Bool) {
    let n = b.count
    var pos = startPos
    var hadWs = false
    while pos < n {
        if calcIsWs(b[pos]) {
            hadWs = true
            pos += 1
        } else if pos + 1 < n && b[pos] == 47 && b[pos + 1] == 42 {
            pos += 2
            while pos + 1 < n && !(b[pos] == 42 && b[pos + 1] == 47) {
                pos += 1
            }
            pos = (pos + 1 < n) ? (pos + 2) : n
        } else {
            break
        }
    }
    return (pos, hadWs)
}

private func calcIsValidEscapeAt(_ b: [UInt8], _ k: Int) -> Bool {
    guard k < b.count && b[k] == 92 else { return false }
    if k + 1 >= b.count { return true }
    let nxt = b[k + 1]
    return nxt != 10 && nxt != 13 && nxt != 12
}

private func calcIsAsciiAlpha(_ c: UInt8) -> Bool {
    (c >= 65 && c <= 90) || (c >= 97 && c <= 122)
}

private func calcIsAsciiHex(_ c: UInt8) -> Bool {
    (c >= 48 && c <= 57) || (c >= 65 && c <= 70) || (c >= 97 && c <= 102)
}

private func calcHexVal(_ c: UInt8) -> UInt32 {
    if c >= 48 && c <= 57 { return UInt32(c - 48) }
    if c >= 65 && c <= 70 { return UInt32(c - 55) }
    return UInt32(c - 87)
}

private func calcIsIdentStartPlain(_ c: UInt8) -> Bool {
    calcIsAsciiAlpha(c) || c == 95 || c >= 0x80
}

private func calcIsIdentContPlain(_ c: UInt8) -> Bool {
    calcIsAsciiAlpha(c) || (c >= 48 && c <= 57) || c == 95 || c == 45 || c >= 0x80
}

private func calcAppendScalarAsciiLower(_ scalar: UInt32, _ out: inout [UInt8]) {
    if scalar >= 65 && scalar <= 90 {
        out.append(UInt8(scalar + 32))
    } else if scalar < 0x80 {
        out.append(UInt8(scalar))
    } else if let us = UnicodeScalar(scalar) {
        out.append(contentsOf: String(us).utf8)
    } else {
        out.append(contentsOf: [0xEF, 0xBF, 0xBD])
    }
}

/// Read a CSS identifier (with backslash escapes per CSS Syntax Level 3 §4.3.7)
/// starting at `pos`. Returns `(asciiLowercasedIdent, endPos)` or `nil`.
private func calcReadIdent(_ b: [UInt8], _ pos: Int, allowLeadingMinus: Bool) -> (String, Int)? {
    let n = b.count
    var i = pos
    if i >= n { return nil }
    var out: [UInt8] = []
    if b[i] == 45 {
        guard allowLeadingMinus && i + 1 < n else { return nil }
        let nxt = b[i + 1]
        if nxt == 45 {
            out.append(45); out.append(45)
            i += 2
        } else if calcIsIdentStartPlain(nxt) || calcIsValidEscapeAt(b, i + 1) {
            out.append(45)
            i += 1
        } else {
            return nil
        }
    } else if !(calcIsIdentStartPlain(b[i]) || calcIsValidEscapeAt(b, i)) {
        return nil
    }
    while i < n {
        if calcIsIdentContPlain(b[i]) {
            var c = b[i]
            if c >= 65 && c <= 90 { c += 32 }
            out.append(c)
            i += 1
        } else if calcIsValidEscapeAt(b, i) {
            i += 1
            if i >= n {
                out.append(contentsOf: [0xEF, 0xBF, 0xBD])
                break
            }
            if calcIsAsciiHex(b[i]) {
                let hend = min(n, i + 6)
                var cp: UInt32 = 0
                while i < hend && calcIsAsciiHex(b[i]) {
                    cp = (cp << 4) | calcHexVal(b[i])
                    i += 1
                }
                if i < n {
                    if b[i] == 13 && i + 1 < n && b[i + 1] == 10 {
                        i += 2
                    } else if calcIsWs(b[i]) {
                        i += 1
                    }
                }
                if cp == 0 || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF) {
                    out.append(contentsOf: [0xEF, 0xBF, 0xBD])
                } else {
                    calcAppendScalarAsciiLower(cp, &out)
                }
            } else {
                let c0 = b[i]
                if c0 < 0x80 {
                    out.append((c0 >= 65 && c0 <= 90) ? (c0 + 32) : c0)
                    i += 1
                } else {
                    // Copy one UTF-8 multi-byte sequence verbatim
                    let seqLen: Int
                    if (c0 & 0xE0) == 0xC0 { seqLen = 2 }
                    else if (c0 & 0xF0) == 0xE0 { seqLen = 3 }
                    else if (c0 & 0xF8) == 0xF0 { seqLen = 4 }
                    else { seqLen = 1 }
                    let end = min(n, i + seqLen)
                    out.append(contentsOf: b[i..<end])
                    i = end
                }
            }
        } else {
            break
        }
    }
    if out.isEmpty { return nil }
    return (String(decoding: out, as: UTF8.self), i)
}

private func matchCalcFnPrefix(_ b: [UInt8], _ pos: Int) -> (CalcFn, Int)? {
    guard let (name, end) = calcReadIdent(b, pos, allowLeadingMinus: true) else { return nil }
    guard end < b.count && b[end] == 40 else { return nil }
    let kind: CalcFn
    switch name {
    case "calc", "-webkit-calc": kind = .calc
    case "min": kind = .min
    case "max": kind = .max
    case "clamp": kind = .clamp
    case "abs": kind = .abs
    case "sign": kind = .sign
    case "round": kind = .round
    case "mod": kind = .mod
    case "rem": kind = .rem
    case "sin": kind = .sin
    case "cos": kind = .cos
    case "tan": kind = .tan
    case "asin": kind = .asin
    case "acos": kind = .acos
    case "atan": kind = .atan
    case "atan2": kind = .atan2
    case "pow": kind = .pow
    case "sqrt": kind = .sqrt
    case "hypot": kind = .hypot
    case "log": kind = .log
    case "exp": kind = .exp
    default: return nil
    }
    return (kind, end + 1)
}

private func cssCalcRound(_ strategy: CalcRoundStrategy, _ a: Double, _ b: Double) -> Double {
    if a.isNaN || b.isNaN { return .nan }
    let step = abs(b)
    if step == 0.0 { return .nan }
    if a.isInfinite && step.isInfinite { return .nan }
    if a.isInfinite { return a }
    if step.isInfinite {
        switch strategy {
        case .nearest, .toZero:
            return copysign(0.0, a)
        case .up:
            if a > 0.0 { return .infinity }
            return a == 0.0 ? a : -0.0
        case .down:
            if a < 0.0 { return -.infinity }
            return a == 0.0 ? a : 0.0
        }
    }
    let q = a / step
    if !q.isFinite { return a }
    let lo = floor(q) * step
    let hi = ceil(q) * step
    let res: Double
    switch strategy {
    case .up: res = hi
    case .down: res = lo
    case .toZero: res = trunc(q) * step
    case .nearest:
        if lo == hi {
            res = lo
        } else {
            res = (hi - a) <= (a - lo) ? hi : lo
        }
    }
    return res == 0.0 ? copysign(0.0, a) : res
}

private func cssCalcMod(_ a: Double, _ b: Double) -> Double {
    if a.isNaN || b.isNaN || a.isInfinite || b == 0.0 { return .nan }
    if b.isInfinite {
        if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) { return .nan }
        return a
    }
    let r = a - floor(a / b) * b
    return r == 0.0 ? copysign(0.0, b) : r
}

private func cssCalcRem(_ a: Double, _ b: Double) -> Double {
    if a.isNaN || b.isNaN || a.isInfinite || b == 0.0 { return .nan }
    if b.isInfinite { return a }
    return a.truncatingRemainder(dividingBy: b)
}

private func cssCalcTrig(_ kind: CalcFn, _ val: Double, _ isAngle: Bool) -> Double {
    if val.isNaN || val.isInfinite { return .nan }
    if isAngle {
        if val == 0.0 { return kind == .cos ? 1.0 : val }
        var d = val.truncatingRemainder(dividingBy: 360.0)
        if d < 0.0 { d += 360.0 }
        switch kind {
        case .sin:
            if d == 0.0 || d == 180.0 { return 0.0 }
            if d == 90.0 { return 1.0 }
            if d == 270.0 { return -1.0 }
            return Foundation.sin(d * (Double.pi / 180.0))
        case .cos:
            if d == 0.0 { return 1.0 }
            if d == 90.0 || d == 270.0 { return 0.0 }
            if d == 180.0 { return -1.0 }
            return Foundation.cos(d * (Double.pi / 180.0))
        default:
            if d == 0.0 || d == 180.0 { return 0.0 }
            if d == 90.0 { return .infinity }
            if d == 270.0 { return -.infinity }
            return Foundation.tan(d * (Double.pi / 180.0))
        }
    }
    switch kind {
    case .sin: return Foundation.sin(val)
    case .cos: return Foundation.cos(val)
    default: return Foundation.tan(val)
    }
}

func isCssCalc(_ raw: String) -> Bool {
    let s = trimSvgWs(raw)
    let b = Array(s.utf8)
    let (pos, _) = calcSkipWsAndComments(b, 0)
    return matchCalcFnPrefix(b, pos) != nil
}

private struct CssCalcParser {
    let b: [UInt8]
    var pos: Int
    let mode: CalcMode
    let whole: Double
    let font: Double
    let rootFont: Double
    let rootVw: Double
    let rootVh: Double
    let allowPct: Bool
    let pctAsNumber: Bool
    let env: [String: Double]?

    @discardableResult
    mutating func skipWs() -> Bool {
        let (newPos, hadWs) = calcSkipWsAndComments(b, pos)
        pos = newPos
        return hadWs
    }

    mutating func closeParenOrEof() -> Bool {
        skipWs()
        if pos >= b.count { return true }
        if b[pos] == 41 {
            pos += 1
            return true
        }
        return false
    }

    mutating func tryConsumeNone(expectComma: Bool) -> Bool {
        let saved = pos
        skipWs()
        if let (ident, end) = calcReadIdent(b, pos, allowLeadingMinus: false), ident == "none" {
            let (after, _) = calcSkipWsAndComments(b, end)
            if expectComma {
                if after < b.count && b[after] == 44 {
                    pos = after + 1
                    return true
                }
            } else if after >= b.count {
                pos = after
                return true
            } else if b[after] == 41 {
                pos = after + 1
                return true
            }
        }
        pos = saved
        return false
    }

    func resolveUnit(_ v: Double, _ unit: String) -> (Double, CalcDim)? {
        if unit.isEmpty { return (v, .num) }
        if unit == "%" {
            switch mode {
            case .length:
                guard allowPct && whole.isFinite else { return nil }
                let out = v * whole / 100.0
                return out.isFinite ? (out, .len) : nil
            case .number where pctAsNumber:
                let out = v / 100.0
                return out.isFinite ? (out, .num) : nil
            case .color where allowPct:
                return v.isFinite ? (v, .pct) : nil
            default:
                return nil
            }
        }
        let out: Double
        let dim: CalcDim
        switch cssAsciiLower(unit) {
        case "px": out = v; dim = .len
        case "in": out = v * 96.0; dim = .len
        case "cm": out = v * (96.0 / 2.54); dim = .len
        case "mm": out = v * (96.0 / 25.4); dim = .len
        case "q": out = v * (96.0 / 101.6); dim = .len
        case "pt": out = v * (96.0 / 72.0); dim = .len
        case "pc": out = v * 16.0; dim = .len
        case "em", "ic": out = v * font; dim = .len
        case "rem", "ric": out = v * rootFont; dim = .len
        case "ex", "ch": out = v * (font * 0.5); dim = .len
        case "rex", "rch": out = v * (rootFont * 0.5); dim = .len
        case "cap": out = v * (font * 0.7); dim = .len
        case "rcap": out = v * (rootFont * 0.7); dim = .len
        case "lh": out = v * (font * 1.2); dim = .len
        case "rlh": out = v * (rootFont * 1.2); dim = .len
        case "vw", "svw", "lvw", "dvw", "vi", "svi", "lvi", "dvi", "cqw", "cqi":
            out = v * rootVw / 100.0; dim = .len
        case "vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "cqh", "cqb":
            out = v * rootVh / 100.0; dim = .len
        case "vmin", "svmin", "lvmin", "dvmin", "cqmin":
            guard rootVw.isFinite && rootVh.isFinite else { return nil }
            out = v * min(rootVw, rootVh) / 100.0; dim = .len
        case "vmax", "svmax", "lvmax", "dvmax", "cqmax":
            guard rootVw.isFinite && rootVh.isFinite else { return nil }
            out = v * max(rootVw, rootVh) / 100.0; dim = .len
        case "deg": out = v; dim = .ang
        case "grad": out = v * 0.9; dim = .ang
        case "rad": out = v * (180.0 / Double.pi); dim = .ang
        case "turn": out = v * 360.0; dim = .ang
        default: return nil
        }
        return out.isFinite ? (out, dim) : nil
    }

    mutating func parseMathFn(_ depth: Int) -> (Double, CalcDim)? {
        if depth > calcMaxDepth { return nil }
        guard let (kind, afterLparen) = matchCalcFnPrefix(b, pos) else { return nil }
        pos = afterLparen
        let n = b.count
        switch kind {
        case .calc:
            guard let res = parseExpr(depth), closeParenOrEof() else { return nil }
            return res
        case .min, .max:
            guard var (val, dim) = parseExpr(depth), dim.isCanonical else { return nil }
            while true {
                skipWs()
                if pos < n && b[pos] == 44 {
                    pos += 1
                    guard let (v2, d2) = parseExpr(depth), d2 == dim else { return nil }
                    if val.isNaN || v2.isNaN {
                        val = .nan
                    } else if kind == .min {
                        if v2 < val { val = v2 }
                    } else if v2 > val {
                        val = v2
                    }
                } else {
                    break
                }
            }
            guard closeParenOrEof() else { return nil }
            return (val, dim)
        case .clamp:
            var lo: (Double, CalcDim)? = nil
            if !tryConsumeNone(expectComma: true) {
                guard let loV = parseExpr(depth) else { return nil }
                skipWs()
                guard pos < n && b[pos] == 44 else { return nil }
                pos += 1
                lo = loV
            }
            guard let (mid, dim) = parseExpr(depth), dim.isCanonical else { return nil }
            if let loV = lo, loV.1 != dim { return nil }
            skipWs()
            guard pos < n && b[pos] == 44 else { return nil }
            pos += 1
            var hi: Double? = nil
            if !tryConsumeNone(expectComma: false) {
                guard let (hiV, dHi) = parseExpr(depth), dHi == dim, closeParenOrEof() else { return nil }
                hi = hiV
            }
            if (lo?.0.isNaN ?? false) || mid.isNaN || (hi?.isNaN ?? false) {
                return (.nan, dim)
            }
            var val = mid
            if let h = hi, h < val { val = h }
            if let l = lo?.0, l > val { val = l }
            return (val, dim)
        case .abs:
            guard let (v, dim) = parseExpr(depth), dim.isCanonical, closeParenOrEof() else { return nil }
            return (Swift.abs(v), dim)
        case .sign:
            guard let (v, dim) = parseExpr(depth), dim.isCanonical, closeParenOrEof() else { return nil }
            let out: Double
            if v.isNaN { out = .nan }
            else if v == 0.0 { out = v }
            else { out = v > 0.0 ? 1.0 : -1.0 }
            return (out, .num)
        case .round:
            var strategy: CalcRoundStrategy = .nearest
            let saved = pos
            skipWs()
            if let (ident, end) = calcReadIdent(b, pos, allowLeadingMinus: false) {
                let strat: CalcRoundStrategy?
                switch ident {
                case "nearest": strat = .nearest
                case "up": strat = .up
                case "down": strat = .down
                case "to-zero": strat = .toZero
                default: strat = nil
                }
                if let st = strat {
                    let (after, _) = calcSkipWsAndComments(b, end)
                    if after < n && b[after] == 44 {
                        strategy = st
                        pos = after + 1
                    } else {
                        pos = saved
                    }
                } else {
                    pos = saved
                }
            } else {
                pos = saved
            }
            guard let (a, dim) = parseExpr(depth), dim.isCanonical else { return nil }
            skipWs()
            let step: Double
            if pos < n && b[pos] == 44 {
                pos += 1
                guard let (bv, dB) = parseExpr(depth), dB == dim else { return nil }
                step = bv
            } else if dim == .num {
                step = 1.0
            } else {
                return nil
            }
            guard closeParenOrEof() else { return nil }
            return (cssCalcRound(strategy, a, step), dim)
        case .mod, .rem:
            guard let (a, dim) = parseExpr(depth), dim.isCanonical else { return nil }
            skipWs()
            guard pos < n && b[pos] == 44 else { return nil }
            pos += 1
            guard let (bv, dB) = parseExpr(depth), dB == dim, closeParenOrEof() else { return nil }
            let out = (kind == .mod) ? cssCalcMod(a, bv) : cssCalcRem(a, bv)
            return (out, dim)
        case .sin, .cos, .tan:
            guard let (v, dim) = parseExpr(depth), (dim == .num || dim == .ang), closeParenOrEof() else { return nil }
            return (cssCalcTrig(kind, v, dim == .ang), .num)
        case .asin, .acos, .atan:
            guard let (v, dim) = parseExpr(depth), dim == .num, closeParenOrEof() else { return nil }
            let out: Double
            if v.isNaN { out = .nan }
            else if kind == .asin { out = Foundation.asin(v) * (180.0 / Double.pi) }
            else if kind == .acos { out = Foundation.acos(v) * (180.0 / Double.pi) }
            else { out = Foundation.atan(v) * (180.0 / Double.pi) }
            return (out, .ang)
        case .atan2:
            guard let (y, dY) = parseExpr(depth) else { return nil }
            skipWs()
            guard pos < n && b[pos] == 44 else { return nil }
            pos += 1
            guard let (x, dX) = parseExpr(depth), dX == dY, closeParenOrEof() else { return nil }
            let out = (y.isNaN || x.isNaN) ? .nan : (Foundation.atan2(y, x) * (180.0 / Double.pi))
            return (out, .ang)
        case .pow:
            guard let (a, dA) = parseExpr(depth), dA == .num else { return nil }
            skipWs()
            guard pos < n && b[pos] == 44 else { return nil }
            pos += 1
            guard let (bv, dB) = parseExpr(depth), dB == .num, closeParenOrEof() else { return nil }
            return (Foundation.pow(a, bv), .num)
        case .sqrt:
            guard let (v, dim) = parseExpr(depth), dim == .num, closeParenOrEof() else { return nil }
            return (Foundation.sqrt(v), .num)
        case .hypot:
            guard let (v0, dim) = parseExpr(depth), dim.isCanonical else { return nil }
            var vals: [Double] = [v0]
            while true {
                skipWs()
                if pos < n && b[pos] == 44 {
                    pos += 1
                    guard let (vn, dn) = parseExpr(depth), dn == dim else { return nil }
                    vals.append(vn)
                } else {
                    break
                }
            }
            guard closeParenOrEof() else { return nil }
            if vals.contains(where: { $0.isNaN }) { return (.nan, dim) }
            if vals.contains(where: { $0.isInfinite }) { return (.infinity, dim) }
            if vals.count == 1 { return (Swift.abs(vals[0]), dim) }
            var m = 0.0
            for v in vals { m = max(m, Swift.abs(v)) }
            if m == 0.0 { return (0.0, dim) }
            var sumSq = 0.0
            for v in vals { let r = v / m; sumSq += r * r }
            return (m * Foundation.sqrt(sumSq), dim)
        case .log:
            guard let (v, dV) = parseExpr(depth), dV == .num else { return nil }
            skipWs()
            var base: Double? = nil
            if pos < n && b[pos] == 44 {
                pos += 1
                guard let (bv, dB) = parseExpr(depth), dB == .num else { return nil }
                base = bv
            }
            guard closeParenOrEof() else { return nil }
            let out: Double
            if v.isNaN || v < 0.0 {
                out = .nan
            } else if let bv = base {
                if bv.isNaN || bv <= 0.0 || bv == 1.0 || bv.isInfinite {
                    out = .nan
                } else {
                    let lb = Foundation.log(bv)
                    if v == 0.0 { out = lb > 0.0 ? -.infinity : .infinity }
                    else if v.isInfinite { out = lb > 0.0 ? .infinity : -.infinity }
                    else { out = Foundation.log(v) / lb }
                }
            } else if v == 0.0 {
                out = -.infinity
            } else if v.isInfinite {
                out = .infinity
            } else {
                out = Foundation.log(v)
            }
            return (out, .num)
        case .exp:
            guard let (v, dim) = parseExpr(depth), dim == .num, closeParenOrEof() else { return nil }
            return (Foundation.exp(v), .num)
        }
    }

    mutating func parseFactor(_ depth: Int) -> (Double, CalcDim)? {
        if depth > calcMaxDepth { return nil }
        skipWs()
        let n = b.count
        if pos >= n { return nil }
        if matchCalcFnPrefix(b, pos) != nil {
            return parseMathFn(depth + 1)
        }
        if b[pos] == 40 {
            pos += 1
            guard let res = parseExpr(depth + 1), closeParenOrEof() else { return nil }
            return res
        }
        // CSS Values 4 §10.9 `<calc-constant>`: e | pi | infinity | -infinity | NaN (plus relative-color env)
        if let (kw, j) = calcReadIdent(b, pos, allowLeadingMinus: true) {
            if j < n && b[j] == 40 { return nil }
            pos = j
            if let env = env, let ev = env[kw] {
                return (ev, .num)
            }
            switch kw {
            case "pi": return (Double.pi, .num)
            case "e": return (2.71828182845904523536, .num)
            case "infinity": return (.infinity, .num)
            case "-infinity": return (-.infinity, .num)
            case "nan": return (.nan, .num)
            default: return nil
            }
        }
        let numStart = pos
        var i = numStart
        if i < n && (b[i] == 43 || b[i] == 45) { i += 1 }
        let intStart = i
        while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
        var hasDigits = i > intStart
        if i < n && b[i] == 46 {
            i += 1
            let fracStart = i
            while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
            hasDigits = hasDigits || (i > fracStart)
        }
        guard hasDigits else { return nil }
        if i < n && (b[i] == 101 || b[i] == 69) {
            var j = i + 1
            if j < n && (b[j] == 43 || b[j] == 45) { j += 1 }
            let expStart = j
            while j < n && b[j] >= 48 && b[j] <= 57 { j += 1 }
            if j > expStart { i = j }
        }
        guard let v = parseSvgNumberStrict(String(decoding: b[numStart..<i], as: UTF8.self)) else { return nil }
        let unit: String
        if i < n && b[i] == 37 {
            unit = "%"
            i += 1
        } else if let (u, end) = calcReadIdent(b, i, allowLeadingMinus: false) {
            unit = u
            i = end
        } else {
            unit = ""
        }
        pos = i
        return resolveUnit(v, unit)
    }

    mutating func parseTerm(_ depth: Int) -> (Double, CalcDim)? {
        guard var lhs = parseFactor(depth) else { return nil }
        let n = b.count
        while true {
            let saved = pos
            skipWs()
            if pos < n && (b[pos] == 42 || b[pos] == 47) {
                let op = b[pos]
                pos += 1
                guard let rhs = parseFactor(depth) else { return nil }
                let val: Double
                let dim: CalcDim
                if op == 42 {
                    dim = CalcDim(len: lhs.1.len + rhs.1.len, ang: lhs.1.ang + rhs.1.ang, pct: lhs.1.pct + rhs.1.pct)
                    if Swift.abs(dim.len) > 1000 || Swift.abs(dim.ang) > 1000 || Swift.abs(dim.pct) > 1000 { return nil }
                    val = lhs.0 * rhs.0
                } else {
                    dim = CalcDim(len: lhs.1.len - rhs.1.len, ang: lhs.1.ang - rhs.1.ang, pct: lhs.1.pct - rhs.1.pct)
                    if Swift.abs(dim.len) > 1000 || Swift.abs(dim.ang) > 1000 || Swift.abs(dim.pct) > 1000 { return nil }
                    val = lhs.0 / rhs.0
                }
                lhs = (val, dim)
            } else {
                pos = saved
                break
            }
        }
        return lhs
    }

    mutating func parseExpr(_ depth: Int) -> (Double, CalcDim)? {
        guard var lhs = parseTerm(depth) else { return nil }
        let n = b.count
        while true {
            let saved = pos
            let wsBefore = skipWs()
            if pos < n && (b[pos] == 43 || b[pos] == 45) {
                let op = b[pos]
                if !wsBefore { return nil }
                pos += 1
                let wsAfter = skipWs()
                if !wsAfter { return nil }
                guard let rhs = parseTerm(depth) else { return nil }
                guard lhs.1 == rhs.1 else { return nil }
                let val = op == 43 ? lhs.0 + rhs.0 : lhs.0 - rhs.0
                lhs = (val, lhs.1)
            } else {
                pos = saved
                break
            }
        }
        return lhs
    }
}

func evalCssCalc(
    _ raw: String,
    mode: CalcMode,
    whole: Double,
    font: Double,
    rootFont: Double,
    rootVw: Double,
    rootVh: Double,
    allowUnitless: Bool,
    allowPct: Bool,
    pctAsNumber: Bool
) -> Double? {
    let s = trimSvgWs(raw)
    let b = Array(s.utf8)
    let (startPos, _) = calcSkipWsAndComments(b, 0)
    guard matchCalcFnPrefix(b, startPos) != nil else { return nil }
    var parser = CssCalcParser(
        b: b,
        pos: startPos,
        mode: mode,
        whole: whole,
        font: font,
        rootFont: rootFont,
        rootVw: rootVw,
        rootVh: rootVh,
        allowPct: allowPct,
        pctAsNumber: pctAsNumber,
        env: nil
    )
    guard let (val, dim) = parser.parseMathFn(0) else { return nil }
    parser.skipWs()
    guard parser.pos == b.count else { return nil }
    let dimOk: Bool
    switch mode {
    case .length: dimOk = dim == .len || (dim == .num && allowUnitless)
    case .angle: dimOk = dim == .ang
    case .number: dimOk = dim == .num
    case .color: dimOk = false
    }
    guard dimOk else { return nil }
    if val.isNaN { return 0.0 }
    if mode == .angle {
        return val.isInfinite ? 0.0 : val
    }
    if mode == .length {
        if val.isInfinite { return val > 0 ? calcMaxFinite : -calcMaxFinite }
        return min(calcMaxFinite, max(-calcMaxFinite, val))
    }
    if val.isInfinite { return val > 0 ? calcMaxFinite : -calcMaxFinite }
    return val
}

/// Evaluate a CSS Values 4 math expression inside a CSS Color 4/5 channel, hue angle,
/// or `color-mix()` percentage weight. Returns `(value, wasPercent)`.
func evalCssCalcColor(
    _ raw: String,
    pctScale: Double?,
    allowAngle: Bool,
    env: [String: Double]?
) -> (Double, Bool)? {
    let s = trimSvgWs(raw)
    let b = Array(s.utf8)
    let (startPos, _) = calcSkipWsAndComments(b, 0)
    guard matchCalcFnPrefix(b, startPos) != nil else { return nil }
    var parser = CssCalcParser(
        b: b,
        pos: startPos,
        mode: .color,
        whole: 0.0,
        font: 16.0,
        rootFont: 16.0,
        rootVw: 300.0,
        rootVh: 150.0,
        allowPct: pctScale != nil,
        pctAsNumber: false,
        env: env
    )
    guard let (rawVal, dim) = parser.parseMathFn(0) else { return nil }
    parser.skipWs()
    guard parser.pos == b.count else { return nil }
    let dimOk = allowAngle ? (dim == .num || dim == .ang) : (dim == .num || dim == .pct)
    guard dimOk else { return nil }
    let isPct = dim == .pct
    var val = rawVal
    if isPct {
        guard let ps = pctScale else { return nil }
        val *= ps / 100.0
    }
    if val.isNaN { return (0.0, isPct) }
    if val.isInfinite {
        if allowAngle { return (0.0, isPct) }
        return (val > 0.0 ? 1e9 : -1e9, isPct)
    }
    return (val, isPct)
}

func rootViewportSize(_ root: XMLElement, _ rootFont: Double) -> (Double, Double) {
    let vb = viewBox(root)
    let fbW = vb?[2] ?? 300.0
    let fbH = vb?[3] ?? 150.0
    let w = root.said("width").flatMap { lengthVp($0, .nan, rootFont, rootFont, fbW, fbH) }.flatMap { $0 > 0 ? $0 : nil } ?? fbW
    let h = root.said("height").flatMap { lengthVp($0, .nan, rootFont, rootFont, fbW, fbH) }.flatMap { $0 > 0 ? $0 : nil } ?? fbH
    return (w, h)
}

/// A length in user units: a number, one with a unit, or a percentage of
/// `whole`. `nil` for a word (`auto`) and for a unit this cannot read.
func length(_ s: String, _ whole: Double, _ font: Double, _ rootFont: Double) -> Double? {
    lengthVp(s, whole, font, rootFont, .nan, .nan, clampNonNeg: false)   // no page known: `vw` cannot be read
}

func lengthVp(_ s: String, _ whole: Double, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double, clampNonNeg: Bool = false) -> Double? {
    let t = trimSvgWs(s)
    if t.isEmpty { return nil }
    if isCssCalc(t) {
        guard let out = evalCssCalc(
            t,
            mode: .length,
            whole: whole,
            font: font,
            rootFont: rootFont,
            rootVw: rootVw,
            rootVh: rootVh,
            allowUnitless: true,
            allowPct: true,
            pctAsNumber: false
        ) else { return nil }
        return clampNonNeg ? max(0.0, out) : out
    }
    let b = Array(t.utf8)
    let n = b.count
    var i = (n > 0 && (b[0] == 43 || b[0] == 45)) ? 1 : 0
    let intStart = i
    while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
    var any = i > intStart
    if i < n && b[i] == 46 {
        i += 1
        let fracStart = i
        while i < n && b[i] >= 48 && b[i] <= 57 { i += 1 }
        any = any || (i > fracStart)
    }
    guard any else { return nil }
    if i < n && (b[i] == 101 || b[i] == 69) {
        var j = i + 1
        if j < n && (b[j] == 43 || b[j] == 45) { j += 1 }
        let expStart = j
        while j < n && b[j] >= 48 && b[j] <= 57 { j += 1 }
        if j > expStart { i = j }
    }
    guard let v = parseSvgNumberStrict(String(decoding: b[0..<i], as: UTF8.self)) else { return nil }
    let rawUnit = String(decoding: b[i..<n], as: UTF8.self)
    if rawUnit == "%" {
        let out = v * whole / 100
        return out.isFinite ? out : nil
    }
    // Space before any unit (`2 px`, `50 %`) is invalid in CSS/SVG lengths (Row 702).
    if let first = rawUnit.unicodeScalars.first, isSvgWsScalar(first) { return nil }
    let unit = cssAsciiLower(rawUnit)
    let out: Double
    switch unit {
    case "", "px": out = v
    case "in": out = v * 96
    case "cm": out = v * (96 / 2.54)
    case "mm": out = v * (96 / 25.4)
    case "q": out = v * (96 / 101.6)
    case "pt": out = v * (96.0 / 72.0)
    case "pc": out = v * 16
    case "em", "ic": out = v * font
    case "rem", "ric": out = v * rootFont
    case "ex", "ch": out = v * (font * 0.5)
    case "rex", "rch": out = v * (rootFont * 0.5)
    case "cap": out = v * (font * 0.7)
    case "rcap": out = v * (rootFont * 0.7)
    case "lh": out = v * (font * 1.2)
    case "rlh": out = v * (rootFont * 1.2)
    case "vw", "svw", "lvw", "dvw", "vi", "svi", "lvi", "dvi", "cqw", "cqi": out = v * rootVw / 100.0
    case "vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "cqh", "cqb": out = v * rootVh / 100.0
    case "vmin", "svmin", "lvmin", "dvmin", "cqmin":
        guard rootVw.isFinite && rootVh.isFinite else { return nil }
        out = v * min(rootVw, rootVh) / 100.0
    case "vmax", "svmax", "lvmax", "dvmax", "cqmax":
        guard rootVw.isFinite && rootVh.isFinite else { return nil }
        out = v * max(rootVw, rootVh) / 100.0
    default: return nil
    }
    return out.isFinite ? out : nil
}

/// A font size, in user units, inside a parent's.
func fontSizeVp(_ s: String, _ parent: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double) -> Double? {
    let t = trimSvgWs(s)
    switch cssAsciiLower(t) {
    case "xx-small": return 9
    case "x-small": return 10
    case "small": return 13
    case "medium", "initial": return 16
    case "large": return 18
    case "x-large": return 24
    case "xx-large": return 32
    case "xxx-large": return 48
    case "smaller": return parent / 1.2
    case "larger": return parent * 1.2
    default:
        guard let v = lengthVp(t, parent, parent, rootFont, rootVw, rootVh, clampNonNeg: true), v >= 0 else { return nil }
        return v
    }
}

// MARK: - Uses

/// The most elements the uses of one file may open into.
private let useRoom = 100_000
/// The most uses one inside another that are opened; no deeper one is drawn.
private let deepest = 100
/// The most live copies one inside another that stay live.
private let liveDepth = 32
/// The mark on a use that was opened, until the walk has put it in its place:
/// empty, then `placed`.
let openedMark = "data-jas-opened"
let cssHiddenMark = "data-jas-css-hidden"
let clipSkipAttr = "data-jas-clip-skip"

private func isClipShapeTag(_ t: String) -> Bool {
    cssSame(t, "rect") || cssSame(t, "circle") || cssSame(t, "ellipse")
        || cssSame(t, "line") || cssSame(t, "polyline") || cssSame(t, "polygon")
        || cssSame(t, "path")
}

private func elements(_ e: XMLElement) -> [XMLElement] { (e.children ?? []).compactMap { $0 as? XMLElement } }

/// Where a path can stand and still be laid out, which is when its own transform counts
/// for a text along it. Not in a `<title>`, a `<foreignObject>` or what no browser knows.
private let pathStandsIn: Set<String> = ["path", "g", "a", "switch", "svg", "defs", "symbol", "clipPath", "mask", "pattern", "marker"]

/// Whether a reader makes an element of this one.
private func isRead(_ n: XMLElement) -> Bool {
    shapeTags.contains(n.tag) || ["g", "a", "switch", "svg", "use", "text"].contains(n.tag)
}

/// Server tags inside `<defs>` that must survive when an enclosing container
/// (such as `<g>`) is dropped as a non-master during `openUses`.
private let defsServerTags: Set<String> = [
    "mask", "clipPath", "linearGradient", "radialGradient",
    "pattern", "filter", "marker", "defs", "symbol",
]

/// Keep paint, mask, clip, and defs servers nested inside a dropped `<defs>`
/// master, preserving enclosing `<g>`/`<a>` shells (without `id`) for inherited
/// attributes while dropping shapes and non-server elements.
private func salvageDefsServers(_ root: XMLElement) -> [XMLElement] {
    enum Frame {
        case enter(XMLElement)
        case exit(XMLElement, Int)
    }
    var stack: [Frame] = [.enter(root)]
    var out: [XMLElement] = []
    while let frame = stack.popLast() {
        switch frame {
        case .enter(let node):
            if defsServerTags.contains(node.tag) {
                out.append(node)
                continue
            }
            let kids = elements(node)
            let base = out.count
            stack.append(.exit(node, base))
            for c in kids.reversed() {
                stack.append(.enter(c))
            }
        case .exit(let node, let base):
            let surviving = Array(out[base...])
            out.removeSubrange(base...)
            if surviving.isEmpty { continue }
            if node.tag == "g" || node.tag == "a" {
                node.removeAttribute(forName: "id")
                move(surviving, to: node)
                out.append(node)
            } else {
                out.append(contentsOf: surviving)
            }
        }
    }
    return out
}

/// Iteratively deep-copy an `XMLElement` tree without recursing on the call
/// stack (Foundation's `XMLNode.copy()` can recurse on deep trees). When
/// `stripIds` is true, drops `id` attributes from every copied element.
private func cloneXmlElement(_ root: XMLElement, stripIds: Bool = false) -> XMLElement {
    func copyShell(_ src: XMLElement) -> XMLElement {
        let dst = XMLElement(name: src.name ?? src.tag)
        if let nss = src.namespaces {
            for ns in nss {
                if let copyNs = ns.copy() as? XMLNode {
                    dst.addNamespace(copyNs)
                }
            }
        }
        if let attrs = src.attributes {
            for a in attrs {
                let n = a.name ?? ""
                if stripIds && (n == "id" || n == cssUseEnvAttr) { continue }
                if let attrNode = XMLNode.attribute(withName: n, stringValue: a.stringValue ?? "") as? XMLNode {
                    dst.addAttribute(attrNode)
                }
            }
        }
        return dst
    }
    let rootCopy = copyShell(root)
    var stack: [(XMLElement, XMLElement)] = [(root, rootCopy)]
    while let (src, dst) = stack.popLast() {
        guard let kids = src.children else { continue }
        for child in kids {
            if let el = child as? XMLElement {
                let elCopy = copyShell(el)
                dst.addChild(elCopy)
                stack.append((el, elCopy))
            } else if child.kind == .text {
                if let t = XMLNode.text(withStringValue: child.stringValue ?? "") as? XMLNode {
                    dst.addChild(t)
                }
            } else if let other = child.copy() as? XMLNode {
                dst.addChild(other)
            }
        }
    }
    return rootCopy
}

/// A `<use>` is this app's live reference when its target will look the same
/// there (SYMBOLS.md, F-svg-use): the document holds the target, and the target
/// says all its own paint. Any other one is opened here, before any paint is
/// handed down, as the shapes it draws. Mirrors Rust `open_uses`, which says
/// why.
private func shallowCloneXmlElement(_ src: XMLElement, stripIds: Bool = false) -> XMLElement {
    let dst = XMLElement(name: src.name ?? "")
    if let nss = src.namespaces {
        for ns in nss {
            if let copyNs = ns.copy() as? XMLNode {
                dst.addNamespace(copyNs)
            }
        }
    }
    if let attrs = src.attributes {
        for a in attrs {
            let n = a.name ?? ""
            if stripIds && n.utf8.elementsEqual("id".utf8) { continue }
            if let attrNode = XMLNode.attribute(withName: n, stringValue: a.stringValue ?? "") as? XMLNode {
                dst.addAttribute(attrNode)
            }
        }
    }
    return dst
}

private func openUses(_ root: XMLElement, _ rootAbove: Above) {
    var hasUse = false
    var hasTp = false
    var scanStack = elements(root).filter { $0.tag != undrawnTag }
    while let n = scanStack.popLast() {
        if n.tag == "use" {
            hasUse = true
        } else if n.tag == "textPath" {
            hasTp = true
        }
        if hasUse && hasTp { break }
        scanStack.append(contentsOf: elements(n))
    }
    guard hasUse || hasTp else { return }
    let source = cloneXmlElement(root)
    let opening = Opening(sourceRoot: source, rootAbove: rootAbove)
    var masters: [XMLElement] = []
    for child in elements(source) {
        opening.parentOf[ObjectIdentifier(child)] = source
        if child.tag == "defs" {
            for m in elements(child) {
                opening.parentOf[ObjectIdentifier(m)] = child
                opening.nameAll(m, true)
            }
            masters += elements(child).filter(isRead)
        } else {
            opening.nameAll(child, true)
            // A group here becomes a layer, which no live copy can draw. One
            // this app wrote as a layer was never drawn by its copy either, and
            // a paste makes it a group again, so that copy stays live.
            if !shapeTags.contains(child.tag), child.tag != "use", child.tag != "text", child.said("inkscape:groupmode") != "layer", let id = child.said("id"), opening.named[id]?.node === child { opening.named[id]?.held = false }
        }
    }
    // A master every use of which is opened is no master. The document then
    // holds nothing that was in it, and a master that draws that is none
    // either. (Opening them all is right too, and where it ends.)
    for round in 0... {
        let stays = masters.map { round < liveDepth && ($0.said("id").map { !$0.isEmpty } ?? false) && opening.paintsItself($0) }
        for (m, kept) in zip(masters, stays) where !kept { opening.letGo(m) }
        masters = zip(masters, stays).filter(\.1).map(\.0)
        if !stays.contains(false) { break }
        opening.painted = [:]
    }
    let kept = Set(masters.map(ObjectIdentifier.init))
    for (child, from) in zip(elements(root), elements(source)) where child.tag == "defs" {
        var newDefs: [XMLNode] = []
        for (m, same) in zip(elements(child), elements(from)) {
            if !isRead(m) || kept.contains(ObjectIdentifier(same)) {
                newDefs.append(m)
            } else {
                newDefs.append(contentsOf: salvageDefsServers(m))
            }
        }
        move(newDefs, to: child)
    }
    opening.walk(root)
}

/// The paint and the font a drawing must say to look the same anywhere, each a
/// bit of `above` below.
private let paintAndFont = ["fill", "stroke", "font-family", "font-size"]

/// What a drawing takes from where it stands when it does not say it itself (row
/// 796), each a bit above the four, with what it is where nobody says it: the paint
/// of a fill, of a stroke, and the letters of a text.
private let fromAbove: [(name: String, unsaid: String)] = [
    ("fill-opacity", "1"), ("fill-rule", "nonzero"),
    ("stroke-width", "1"), ("stroke-opacity", "1"), ("stroke-linecap", "butt"), ("stroke-linejoin", "miter"),
    ("stroke-miterlimit", "4"), ("stroke-dasharray", "none"), ("stroke-dashoffset", "0"),
    ("font-weight", "normal"), ("font-style", "normal"), ("font-variant", "normal"), ("text-transform", "none"),
    ("text-anchor", "start"), ("text-decoration", "none"), ("letter-spacing", "normal"), ("line-height", "normal"),
    ("dominant-baseline", "auto"), ("direction", "ltr"), ("paint-order", "normal"),
]
private let takesFill: UInt32 = 1 << 4
private let takesRule: UInt32 = 1 << 5
private let takesStroke: UInt32 = 0x7f << 6
private let takesLetters: UInt32 = 0x3ff << 13
private let takesPaintOrder: UInt32 = 1 << 23
private let saysNoFill: UInt32 = 1 << 24
private let saysNoStroke: UInt32 = 1 << 25
/// Its spaces, the size of the letters round it, and the drawing it is in.
private let takesSpaces: UInt32 = 1 << 26
private let takesSize: UInt32 = 1 << 27
private let takesBox: UInt32 = 1 << 28
/// The attributes that hold a length.
private let lengthNames = [
    "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "x1", "y1", "x2", "y2", "stroke-width",
    "stroke-dasharray", "stroke-dashoffset",
] + cssTransformPendingAttrs

private func holdsPercent(_ v: String) -> Bool { v.utf8.contains(UInt8(ascii: "%")) }

/// Whether a length goes by the size of the letters round it (`rem` goes by the root's).
private func goesByLetters(_ v: String) -> Bool { cssHasUnit(v, ["em", "ex", "ch"]) }

/// Whether a `font-size` goes by the size above it, and so says none by itself.
private func sizeGoesByAbove(_ v: String) -> Bool {
    let low = cssAsciiLower(trimSvgWs(v))
    return cssSame(low, "smaller") || cssSame(low, "larger") || holdsPercent(v) || goesByLetters(v)
}

/// What a shape or a text takes from where it stands, `said` being what it and the
/// groups round it say.
private func leafTakes(_ tag: String, _ said: UInt32) -> UInt32 {
    var takes: UInt32 = 0
    if tag != "line", said & saysNoFill == 0 {
        takes |= takesFill
        if ["path", "polyline", "polygon"].contains(tag) { takes |= takesRule }
    }
    if said & saysNoStroke == 0 { takes |= takesStroke }
    if !cssSame(tag, "line"), said & saysNoFill == 0, said & saysNoStroke == 0 { takes |= takesPaintOrder }
    if tag == "text" { takes |= takesLetters | takesSpaces }
    return takes & ~said
}

/// Take into `here` what `node` hands down to what stands in it: its named
/// properties, its letters, its transform and its drawing. Not `sized`: how large it
/// is is said elsewhere.
private func stand(_ node: XMLElement, _ here: inout Above, root: Bool = false, sized: Bool = true) {
    let node = shallowCloneXmlElement(node)
    takeNamed(node, &here)
    let parentTf = nodeInheritedTransformValue(node, here.font, here.parentTf, isRoot: root)
    if root {
        here.parentTf = parentTf
        return
    }
    if !sized {
        (here.wide, here.tall) = (.nan, .nan)
    } else if node.tag == "svg" {
        let (_, wide, tall, _) = innerSvgViewport(node, parentW: here.wide, parentH: here.tall, font: here.font, rootFont: here.rootFont, rootVw: here.rootVw, rootVh: here.rootVh)
        (here.wide, here.tall) = (wide, tall)
    }
    here.parentTf = parentTf
    if node.said("data-jas-live") != nil { here.named.removeAll() }
}

/// Whether `use` says how large the drawing `target` is; a live copy of one can not say it.
private func useSizes(_ use: XMLElement, _ target: XMLElement) -> Bool {
    target.tag == "svg" && (use.said("width") != nil || use.said("height") != nil)
}

/// Whether what a drawing takes from above, `takes`, is one thing `here` and another
/// `there`, its own place.
private func parts(_ takes: UInt32, _ here: Above, _ there: Above) -> Bool {
    let otherBox = here.wide != there.wide || here.tall != there.tall
    if (there.hidden && !here.hidden)
        || (takes & takesSpaces != 0 && here.keepSpaces != there.keepSpaces)
        || (takes & takesSize != 0 && here.font != there.font)
        || (takes & takesBox != 0 && otherBox) { return true }
    for (i, p) in fromAbove.enumerated() where takes >> UInt32(i + paintAndFont.count) & 1 == 1 {
        if p.name == "letter-spacing" {
            if here.ls != there.ls { return true }
            continue
        }
        let (a, b) = (here.named[p.name] ?? p.unsaid, there.named[p.name] ?? p.unsaid)
        if cssSame(a, b) {
            if otherBox && holdsPercent(a) { return true }
            continue
        }
        guard let na = parseSvgNumberStrict(a), let nb = parseSvgNumberStrict(b), na == nb else { return true }
    }
    return false
}

/// A value that is no more than the one above it.
private func takes(_ v: String) -> Bool { ["inherit", "unset", "revert"].contains(trimmed(v)) }

private final class Opening {
    /// An element a `<use>` can name, and whether the document will hold it
    /// under this id: it is drawn, or it is in a master (a child of the root's
    /// `<defs>`, SYMBOLS.md §5).
    var named: [String: (node: XMLElement, held: Bool)] = [:]
    /// Of a target that says all its paint, `(liveUseHops, containerDepth, what it
    /// takes from where it stands all the same)`, or `nil` when it does not (cached
    /// as `Optional` inside dictionary).
    var painted: [ObjectIdentifier: (Int, Int, UInt32)?] = [:]
    /// What each container of the source hands down, asked once.
    var stands: [ObjectIdentifier: Above] = [:]
    /// The ids being opened, so one that draws itself stops.
    var inside: [String] = []
    var room = useRoom

    let sourceRoot: XMLElement
    let rootAbove: Above
    var parentOf: [ObjectIdentifier: XMLElement] = [:]

    init(sourceRoot: XMLElement, rootAbove: Above) {
        self.sourceRoot = sourceRoot
        self.rootAbove = rootAbove
    }

    func nameAll(_ root: XMLElement, _ rootAbove: Bool) {
        var stack: [(XMLElement, Bool)] = [(root, rootAbove)]
        while let (node, above) = stack.popLast() {
            let held = above && isRead(node)
            if let id = node.said("id"), named[id] == nil { named[id] = (node, held) }
            // Of a switch, one child is drawn.
            let insideKids = elements(node)
            let drawn = node.tag == "switch" ? firstDrawn(insideKids) : nil
            for c in insideKids.reversed() {
                parentOf[ObjectIdentifier(c)] = node
                stack.append((c, held && (node.tag != "switch" || c === drawn)))
            }
        }
    }

    /// The document will not hold `node`, nor what is in it.
    func letGo(_ root: XMLElement) {
        var stack: [XMLElement] = [root]
        while let node = stack.popLast() {
            if let id = node.said("id"), named[id]?.node === node { named[id]?.held = false }
            stack.append(contentsOf: elements(node))
        }
    }

    func target(_ node: XMLElement) -> (node: XMLElement, held: Bool)? {
        guard let raw = node.svgHref(),
              let id = linkFragmentId(raw) else { return nil }
        return named[id]
    }

    func walk(_ root: XMLElement) {
        enum WFrame {
            case children(parent: XMLElement, kids: [XMLElement], idx: Int, groups: Int, inClip: Bool)
            case finalizeUse(useNode: XMLElement, copy: XMLElement)

            /// The element whose children stand in the frame, and whether a use opened it.
            var node: (XMLElement, opens: Bool) {
                switch self {
                case .children(let parent, _, _, _, _): return (parent, false)
                case .finalizeUse(let useNode, _): return (useNode, true)
                }
            }
        }

        func isContainerTag(_ t: String) -> Bool {
            t == "g" || t == "a" || t == "switch" || t == "svg"
        }

        func finishUse(_ useNode: XMLElement, _ copy: XMLElement) {
            // A copy that is still a use is a live one.
            if elements(copy).isEmpty, !shapeTags.contains(copy.tag), copy.tag != "use",
               copy.tag != "text" || svgOwnText(copy).isEmpty {
                become(useNode, nil)
                return
            }
            for p in ["href", svgXlinkHrefAttr] { useNode.removeAttribute(forName: p) }
            if copy.tag == "symbol" || copy.tag == "svg" {
                copy.removeAttribute(forName: svgUseWidthAttr)
                copy.removeAttribute(forName: svgUseHeightAttr)
                if let w = useNode.said("width") { copy.say(svgUseWidthAttr, w) }
                if let h = useNode.said("height") { copy.say(svgUseHeightAttr, h) }
                useNode.removeAttribute(forName: "width")
                useNode.removeAttribute(forName: "height")
            } else {
                for p in ["width", "height"] {
                    useNode.removeAttribute(forName: p)
                }
            }
            useNode.name = "g"
            move([copy], to: useNode)
            useNode.say(openedMark, "")
        }

        var stack: [WFrame] = [.children(parent: root, kids: elements(root), idx: 0, groups: 0, inClip: false)]
        // What the first frames hand down, as many as were asked; a frame that goes
        // takes its own along.
        var handed: [Above] = [standsIn(sourceRoot)]
        func standsHere() -> Above {
            for i in handed.count..<stack.count {
                var here = handed[i - 1]
                let (node, _) = stack[i].node
                stand(node, &here, sized: !(node.tag == "symbol" || (node.tag == "svg" && stack[i - 1].node.opens)))
                handed.append(here)
            }
            return handed[handed.count - 1]
        }
        while !stack.isEmpty {
            switch stack[stack.count - 1] {
            case .finalizeUse(let useNode, let copy):
                stack.removeLast()
                handed.removeLast(max(0, handed.count - stack.count))
                inside.removeLast()
                finishUse(useNode, copy)
            case .children(let parent, let kids, let idx, let parentGroups, let parentInClip):
                if idx >= kids.count {
                    stack.removeLast()
                    handed.removeLast(max(0, handed.count - stack.count))
                    for child in elements(parent) where child.tag == nothingTag { child.detach() }
                    continue
                }
                stack[stack.count - 1] = .children(parent: parent, kids: kids, idx: idx + 1, groups: parentGroups, inClip: parentInClip)
                var cur = kids[idx]
                var curGroups = parentGroups
                while true {
                    switch cur.tag {
                    case "use":
                        guard let (target, held) = target(cur) else { break }
                        if target.said(undrawnAttr) != nil {
                            become(cur, nil)
                            break
                        }
                        if parentInClip && !isClipShapeTag(target.tag) && !cssSame(target.tag, "text") {
                            become(cur, nil)
                            break
                        }
                        // A use of a hidden element draws nothing; a live copy of one is drawn.
                        if target.said("display").map(trimmed) == "none", target.said(cssUseVarsAttr) != "d" {
                            cur.say("display", "none")
                        }
                        // Its place waits for the walk, which knows what a percentage is of.
                        // A clip is made of its shapes' outlines alone, so a use in one is always
                        // opened: a live copy would bring the target's paint (row 868).
                        if !parentInClip, held, let (_, tg, takes) = targetPainted(target, 0), curGroups + tg <= maxGroupDepth,
                           !useSizes(cur, target), staysLive(cur, target, takes, standsHere()) { break }
                        let id = target.said("id") ?? ""
                        guard inside.count < deepest, !inside.contains(id), takeRoom(target) else {
                            become(cur, nil)
                            break
                        }
                        let copy = cloneXmlElement(target, stripIds: true)
                        inside.append(id)
                        stack.append(.finalizeUse(useNode: cur, copy: copy))
                        curGroups += 1
                        if copy.tag == "use" {
                            cur = copy
                            continue
                        }
                        stack.append(.children(parent: copy, kids: elements(copy), idx: 0,
                                               groups: curGroups + (isContainerTag(copy.tag) ? 1 : 0),
                                               inClip: false))
                    case "textPath":
                        bringPath(cur)
                    default:
                        let sub = elements(cur)
                        if !sub.isEmpty {
                            let cInClip = cssSame(cur.tag, "clipPath")
                            stack.append(.children(parent: cur, kids: sub, idx: 0,
                                                   groups: curGroups + (isContainerTag(cur.tag) ? 1 : 0),
                                                   inClip: cInClip))
                        }
                    }
                    break
                }
            }
        }
    }

    /// What `node` of the source hands down to what stands in it.
    private func standsIn(_ node: XMLElement?) -> Above {
        var chain: [XMLElement] = []
        var cur = node
        var here = rootAbove
        while let node = cur {
            if let known = stands[ObjectIdentifier(node)] {
                here = known
                break
            }
            chain.append(node)
            cur = parentOf[ObjectIdentifier(node)]
        }
        for node in chain.reversed() {
            stand(node, &here, root: node === sourceRoot)
            stands[ObjectIdentifier(node)] = here
        }
        return here
    }

    /// Whether `target` looks where a use stands, in `above`, as it does in its own place.
    private func staysLive(_ useNode: XMLElement, _ target: XMLElement, _ takes: UInt32, _ above: Above) -> Bool {
        var here = above
        stand(useNode, &here)
        return !parts(takes, here, standsIn(parentOf[ObjectIdentifier(target)]))
    }

    private func settlePathTransform(_ target: XMLElement) -> String? {
        if let disp = target.said("display") {
            let t = trimSvgWs(disp)
            if isAsciiOnly(t) && cssAsciiLower(t) == "none" { return nil }
        }
        if target.said("transform") == nil && !cssTransformPendingAttrs.contains(where: { target.said($0) != nil }) {
            return nil
        }
        var child = target
        var cur: XMLElement? = target
        while let node = cur {
            if !pathStandsIn.contains(node.tag) { return nil }
            if node.tag == "switch" && firstDrawn(elements(node)) !== child { return nil }
            child = node
            cur = parentOf[ObjectIdentifier(node)]
        }
        var here = standsIn(parentOf[ObjectIdentifier(target)])
        let pClone = shallowCloneXmlElement(target)
        takeNamed(pClone, &here)
        writeNamed(pClone, here.named, paintNames, here.diagonal, here.font, here.rootFont, here.rootVw, here.rootVh)
        settleTransform(pClone, here.wide, here.tall, here.font, here.rootFont, here.unit, here.parentTf, here.rootVw, here.rootVh)
        return pClone.said("transform")
    }

    /// Text on a path may name the path instead of holding it.
    func bringPath(_ node: XMLElement) {
        node.say(textPathTransformAttr, nil)
        node.say(textPathPathLengthAttr, nil)
        node.say(textPathExtraOffsetAttr, nil)
        if let rawP = node.said("path") {
            if trimSvgWs(rawP).isEmpty || !parsePathD(rawP).isEmpty { return }
        } else if node.said("d") != nil {
            return
        }
        if let path = target(node)?.node, let d = path.said("d") {
            node.say("path", d)
            if let tf = settlePathTransform(path) {
                node.say(textPathTransformAttr, tf)
            }
            if let rawPl = path.said("pathLength") {
                node.say(textPathPathLengthAttr, rawPl)
            }
        }
    }

    /// Whether every shape under `node` says its own paint (and a text its
    /// font), so that nothing it is drawn with comes from where it stands, AND
    /// its effective container depth across live `<use>` hops stays within
    /// `maxGroupDepth` (64).
    func paintsItself(_ node: XMLElement) -> Bool { targetPainted(node, 0) != nil }

    private func targetPainted(_ node: XMLElement, _ depth: Int) -> (Int, Int, UInt32)? {
        let asked = ObjectIdentifier(node)
        if let cached = painted[asked] { return cached }
        // One that draws itself never gets to say.
        painted[asked] = .some(nil)
        let all = allPainted(node, 0, depth)
        painted[asked] = .some(all)
        return all
    }

    private func allPainted(_ root: XMLElement, _ initAbove: UInt32, _ depth: Int) -> (Int, Int, UInt32)? {
        if inheritsTransform(root) { return nil }
        var stack: [(XMLElement, UInt32, Int)] = [(root, initAbove, 0)]
        var maxHops = 0
        var maxGroups = 0
        var taken: UInt32 = 0
        while let (node, above, relGroups) = stack.popLast() {
            if node.said(cssUseVarsAttr) != nil { return nil }
            func says(_ p: String) -> Bool {
                node.said(p).map {
                    !takes($0)
                        && !paintUsesCurrentColor($0)
                        && (!(p == "fill" || p == "stroke") || isValidSvgPaintValue($0))
                        && (p != "font-size" || !sizeGoesByAbove($0))
                } ?? false
            }
            // One that says itself whether it is seen is opened: a live copy of a
            // hidden thing is drawn.
            if let v = node.said("visibility"), !takes(v) { return nil }
            var said = above
            for (i, p) in paintAndFont.enumerated() where says(p) {
                said |= 1 << UInt32(i)
                guard i < 2 else { continue }
                let no = i == 0 ? saysNoFill : saysNoStroke
                let none = node.said(p).map { cssSame(cssAsciiLower(trimSvgWs($0)), "none") } ?? false
                said = none ? said | no : said & ~no
            }
            for (i, p) in fromAbove.enumerated() {
                // A text that says a line has those of what stands round it too.
                if p.name != lineName, let v = node.said(p.name), !takesFromAbove(p.name, v) { said |= 1 << UInt32(i + paintAndFont.count) }
            }
            let tag = node.tag
            let lengths = lengthNames.compactMap { node.said($0) }
            let originTakesBox = [cssTransformOriginAttr, "transform-origin"].compactMap { node.said($0) }.contains { raw in
                let s = trimSvgWs(raw)
                if !isAsciiOnly(s) { return false }
                let low = cssAsciiLower(s)
                return cssSame(low, "initial") || cssSame(low, "unset")
            }
            if originTakesBox || lengths.contains(where: holdsPercent) || (tag == "svg" && (node.said("width") == nil || node.said("height") == nil)) {
                taken |= takesBox
            }
            if said & 0b1000 == 0, lengths.contains(where: goesByLetters) { taken |= takesSize }
            let isContainer = tag == "g" || tag == "a" || tag == "switch" || tag == "svg"
            let g = relGroups + (isContainer ? 1 : 0)
            if g > maxGroupDepth { return nil }
            switch tag {
            case "line":
                guard said & 0b10 != 0 else { return nil }
                taken |= leafTakes(tag, said)
                if g > maxGroups { maxGroups = g }
            case "text":
                guard said & 0b1111 == 0b1111 else { return nil }
                taken |= leafTakes(tag, said)
                if g > maxGroups { maxGroups = g }
            case let t where shapeTags.contains(t):
                guard said & 0b11 == 0b11 else { return nil }
                taken |= leafTakes(tag, said)
                if g > maxGroups { maxGroups = g }
            case "use":
                // A live copy takes nothing from where it stands, so it is one only
                // where that is all the same.
                guard let t = target(node), t.node.said(undrawnAttr) == nil else {
                    if g > maxGroups { maxGroups = g }
                    continue
                }
                guard t.held, depth < liveDepth, let (subHops, subG, takes) = targetPainted(t.node, depth + 1),
                      !useSizes(node, t.node), !parts(takes, standsIn(node), standsIn(parentOf[ObjectIdentifier(t.node)])) else {
                    return nil
                }
                taken |= takes & ~(said | (said & 0b1000 != 0 ? takesSize : 0))
                let totalHops = subHops + 1
                let totalG = g + subG
                guard totalHops <= liveDepth, totalG <= maxGroupDepth else { return nil }
                if totalHops > maxHops { maxHops = totalHops }
                if totalG > maxGroups { maxGroups = totalG }
            default:
                if g > maxGroups { maxGroups = g }
                for c in elements(node).reversed() {
                    stack.append((c, said, g))
                }
            }
        }
        return (maxHops, maxGroups, taken)
    }

    /// Count what a copy will hold against the room; `false` past it.
    private func takeRoom(_ root: XMLElement) -> Bool {
        var stack: [XMLElement] = [root]
        while let node = stack.popLast() {
            room -= 1
            if room < 0 { return false }
            stack.append(contentsOf: elements(node))
        }
        return true
    }
}

/// An element that draws nothing and is not read.
private let nothingTag = "nothing"

/// Make `node` the element `other` is, or nothing.
private func become(_ node: XMLElement, _ other: XMLElement?) {
    for a in node.attributes ?? [] { if let n = a.name { node.removeAttribute(forName: n) } }
    node.setChildren(nil)
    node.name = other?.name ?? nothingTag
    if let other {
        wear(node, other)
        move(other.children ?? [], to: node)
    }
}

/// Give `node` what `other` says and it does not.
private func wear(_ node: XMLElement, _ other: XMLElement) {
    for a in other.attributes ?? [] { if let n = a.name, node.said(n) == nil { node.say(n, a.stringValue ?? "") } }
}

private func move(_ children: [XMLNode], to node: XMLElement) {
    node.setChildren(nil)
    for c in children { c.detach(); node.addChild(c) }
}

/// A use's `x` and `y` are one more step of its transform, the innermost.
private func moveToPlace(_ node: XMLElement, _ here: Above) {
    let x = node.said("x").flatMap { lengthVp($0, here.wide, here.font, here.rootFont, here.rootVw, here.rootVh) } ?? 0
    let y = node.said("y").flatMap { lengthVp($0, here.tall, here.font, here.rootFont, here.rootVw, here.rootVh) } ?? 0
    node.say("x", nil)
    node.say("y", nil)
    if (x, y) != (0, 0) {
        node.say("transform", (node.said("transform").map { $0 + " " } ?? "") + "translate(\(fmtFull(x)),\(fmtFull(y)))")
    }
}

/// Whether an inherited attribute says nothing of its own: a word that hands down,
/// the colour above by its name, or a value outside the grammar.
private func takesFromAbove(_ prop: String, _ raw: String) -> Bool {
    let s = trimSvgWs(raw)
    let low = cssAsciiLower(s)
    if cssSame(low, "initial") { return false }
    return takes(low) || (cssSame(prop, "color") && cssSame(low, "currentcolor"))
        || normalizeCssPresentationValue(prop, s, allowCssWide: false, isCss: false) == nil
}

/// Whether `node` declares `inherit` on any CSS transform property.
private func inheritsTransform(_ node: XMLElement) -> Bool {
    cssTransformPendingAttrs.contains { k in
        guard let v = node.said(k) else { return false }
        let s = trimSvgWs(v)
        return isAsciiOnly(s) && cssSame(cssAsciiLower(s), "inherit")
    }
}

/// Non-inherited presentation attributes that do not apply to a `<g>` wrapper
/// and must not copy onto its sole child on fold unless the child explicitly
/// asks for `inherit`. Mirrors Rust `NON_INHERITED_FOLD_DROP`.
private let nonInheritedFoldDrop: [String] = [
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
]

/// Inherited and wrapper attributes that an opened `<use>` wrapper may pass
/// onto its sole child on fold (item 195 / orders 378, 390). Mirrors Rust
/// `is_use_fold_keep`; `mask-mode` moves only alongside `mask` or `jas:mask`.
private let useFoldKeepBytes: Set<[UInt8]> = Set(
    (paintNames + fontNames + Array(splitGroupsOwn) + [
        "color",
        "visibility",
        "clip-rule",
        "xml:space",
        "xml:lang",
        "lang",
        "jas:mask",
        "jas:visibility",
        "jas:isolated-blending",
        "jas:knockout-group",
        "inkscape:groupmode",
        "jas:layer-color",
        openedMark,
    ]).map { Array($0.utf8) }
)

private func hasFoldMask(_ n: XMLElement) -> Bool {
    n.said("mask") != nil || n.said("jas:mask") != nil
}

private func hasFoldIso(_ n: XMLElement) -> Bool {
    n.said("isolation") != nil || n.said("jas:isolated-blending") != nil
}

/// A group round one element is that element, wearing what the group wore: a
/// letter of a chart is a shape, not a shape in two groups. Says whether it was.
/// `here` is what the group has taken.
private func foldIntoOnlyChild(_ node: XMLElement, _ here: Above) -> Bool {
    let inside = elements(node)
    /// A clip and a mask are in the group's own place. A shape that is turned or moved
    /// in it would take them along (row 641); an inner drawing has a place of its own.
    func hasAPlace(_ n: XMLElement) -> Bool {
        n.said("transform") != nil || isSvgTag(n.tag, "svg")
            || (isSvgTag(n.tag, "use") || n.said(openedMark) != nil) && (n.said("x") != nil || n.said("y") != nil)
    }
    let nodeHasMask = hasFoldMask(node)
    let nodeHasIso = hasFoldIso(node)
    let nodeHasKo = node.said("jas:knockout-group") != nil
    let nodeHasGm = node.said("inkscape:groupmode") != nil
    let nodeHasLc = node.said("jas:layer-color") != nil
    guard isSvgTag(node.tag, "g"), inside.count == 1, let only = inside.first, isRead(only),
          // Two opacities multiply, two blend modes are two steps, and a live
          // shape's attributes are its own.
          only.said("data-jas-live") == nil,
          cssTransformPendingAttrs.allSatisfy({ node.said($0) == nil && only.said($0) == nil }),
          // A child that inherits takes the group's own transform; one further down, its
          // parent's, which a fold leaves alone.
          !(node.said("transform") != nil && elements(only).contains(where: inheritsTransform)),
          !((node.said("opacity") != nil || nodeHasIso || node.said("clip-path") != nil || nodeHasMask) && only.said("mix-blend-mode") != nil),
          !((nodeHasIso || nodeHasKo || nodeHasGm || nodeHasLc)
            && !isSvgTag(only.tag, "g") && !isSvgTag(only.tag, "svg") && !isSvgTag(only.tag, "a") && !isSvgTag(only.tag, "switch")),
          ["opacity", "mix-blend-mode", "display", "clip-path"].allSatisfy({ node.said($0) == nil || only.said($0) == nil }),
          !(nodeHasMask && hasFoldMask(only)),
          !(nodeHasIso && hasFoldIso(only)),
          !(nodeHasKo && only.said("jas:knockout-group") != nil),
          !(nodeHasGm && only.said("inkscape:groupmode") != nil),
          !(nodeHasLc && only.said("jas:layer-color") != nil),
          !(node.said("color") != nil && only.said("color").map { v in
              let t = trimSvgWs(v)
              return !(isAsciiOnly(t) && cssSame(cssAsciiLower(t), "currentcolor")) && colorUsesCurrentColor(t)
          } == true),
          !(hasAPlace(only) && (node.said("clip-path") != nil || nodeHasMask)) else { return false }
    // What it takes from above, and a size in the size above, are the group's.
    for p in paintNames + fontNames + ["color", "visibility", "clip-rule"] {
        if let raw = only.said(p), takesFromAbove(p, raw) { only.say(p, nil) }
    }
    for p in nonInheritedFoldDrop {
        if let parentV = node.said(p) {
            node.say(p, nil)
            if let childV = only.said(p) {
                let s = trimSvgWs(childV)
                if isAsciiOnly(s) && cssSame(cssAsciiLower(s), "inherit") {
                    only.say(p, parentV)
                }
            }
        }
    }
    if let a = node.said(lineName), let b = only.said(lineName) {
        only.say(lineName, addLines(linesSaid(a), linesSaid(b)))
    }
    _ = plainSize(only, here.font, here.rootFont, here.rootVw, here.rootVh)
    let moved = [node.said("transform"), only.said("transform")].compactMap { $0 }
    only.say("transform", moved.isEmpty ? nil : moved.joined(separator: " "))
    node.say("transform", nil)
    if nodeHasMask {
        only.say("mask-mode", nil)
        if let mm = node.said("mask-mode") {
            only.say("mask-mode", mm)
        }
    }
    for a in node.attributes ?? [] {
        if let n = a.name, useFoldKeepBytes.contains(Array(n.utf8)), only.said(n) == nil {
            only.say(n, a.stringValue ?? "")
        }
    }
    only.detach()
    become(node, only)
    return true
}

// MARK: - The walk

private enum InheritedTransform {
    case matrix(Transform)
    case css(String, Double)
}

private enum InheritedOrigin {
    case zero
    case initial
    case css(String, Double, Bool)
}

private struct ParentTransform {
    var transform: InheritedTransform? = nil
    var origin: InheritedOrigin = .initial
    var tbox: CssTransformBox = .viewBox
    var translate: (String, Double)? = nil
    var rotate: String? = nil
    var scale: String? = nil
}

private enum LetterSpacing: Equatable {
    case normal
    case px(Double)
    case pct(Double)
}

private func lsToEm(_ ls: LetterSpacing, _ font: Double) -> String {
    guard font > 0 else { return "" }
    switch ls {
    case .normal: return ""
    case .px(let px): return svgFmt(px / font) + "em"
    case .pct(let pct): return svgFmt(pct / 100.0) + "em"
    }
}

/// What a node takes from the ones above it.
private struct Above {
    var named: [String: String] = [:]
    /// The nearest drawing's own size, which a percentage is a part of.
    var wide: Double
    var tall: Double
    var font = 16.0
    /// Document root `<svg>`'s settled font-size (what `rem` refers to).
    var rootFont = 16.0
    /// Root `<svg>` CSS viewport size (what `vw`/`vh`/`vmin`/`vmax` refer to).
    var rootVw = 300.0
    var rootVh = 150.0
    /// `xml:space="preserve"`, or a style that says the same.
    var keepSpaces = false
    /// `white-space: pre-wrap` or `break-spaces`: drop pure-whitespace text runs.
    var dropWsOnly = false
    /// Inside a `<text>` subtree (so `<a>` takes CSS `white-space`).
    var inText = false
    /// `visibility: hidden`, which something inside may take back.
    var hidden = false
    /// `opacity <= 0` on a text-part ancestor (never lifted by descendant `visibility: visible`).
    var opZero = false
    /// Points in a user unit.
    var unit: Double
    /// Parent element's computed transform properties (for CSS `inherit`).
    var parentTf: ParentTransform = ParentTransform()
    /// Computed CSS `letter-spacing` handed down by ancestors (px for lengths, % for percentages).
    var ls: LetterSpacing = .normal
    /// Inside a `<clipPath>` subtree (geometry only; never split paint-order).
    var inClip = false
    /// Inherited CSS `clip-rule` (`true` for `evenodd`, `false` for `nonzero`).
    var clipRuleEvenOdd = false
    /// Computed `overflow` clipping state for CSS `overflow: inherit`.
    var overflowClips = false
    /// Computed `isolation` state for CSS `isolation: inherit`.
    var isolated = false
    /// Computed non-inherited `alignment-baseline` on this element (`nil` for `auto`/`baseline`).
    var ab: String? = nil

    var diagonal: Double { ((wide * wide + tall * tall) / 2).squareRoot() }
}

/// Hoist `id` from a legacy `<g data-jas-live="transformed">` child onto the
/// wrapper before `openUses`, post-order so nested legacy wrappers hoist all
/// the way out and both canvas targets and `<defs>` symbol masters stay live.
/// Mirrors Python `_hoist_legacy_transformed_ids` and Rust `hoist_legacy_transformed_ids`.
private func hoistLegacyTransformedIds(_ root: XMLElement) {
    var post: [XMLElement] = []
    var stack: [XMLElement] = [root]
    while let nd = stack.popLast() {
        post.append(nd)
        stack.append(contentsOf: elements(nd))
    }
    for nd in post.reversed() {
        guard nd.tag.utf8.elementsEqual("g".utf8),
              nd.said("data-jas-live")?.utf8.elementsEqual("transformed".utf8) == true,
              nd.said("id") == nil else { continue }
        let src = elements(nd).first {
            $0.tag.utf8.elementsEqual("g".utf8)
                && $0.said("data-jas-transformed-source")?.utf8.elementsEqual("true".utf8) == true
        }
        let container = src ?? nd
        let kids = elements(container).filter {
            let t = $0.tag
            return !t.utf8.elementsEqual("title".utf8)
                && !t.utf8.elementsEqual("desc".utf8)
                && !t.utf8.elementsEqual("metadata".utf8)
        }
        if kids.count == 1, let cid = kids[0].said("id") {
            nd.say("id", cid)
            kids[0].say("id", nil)
        }
    }
}

/// Settle a whole file, its style sheet already applied.
func settleForeignSvg(_ root: XMLElement, unit: Double, useCssCtx: CssUseContext? = nil) {
    let initVp = rootViewportSize(root, 16.0)
    let rootFont = plainSize(root, 16, 16, initVp.0, initVp.1) ?? 16
    let (rootVw, rootVh) = rootViewportSize(root, rootFont)
    var here = Above(wide: 300, tall: 150, font: rootFont, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh, unit: unit)
    if let vb = viewBox(root) {
        (here.wide, here.tall) = (vb[2], vb[3])
    } else {
        here.wide = root.said("width").flatMap { lengthVp($0, 300, rootFont, rootFont, rootVw, rootVh, clampNonNeg: true) } ?? 300
        here.tall = root.said("height").flatMap { lengthVp($0, 150, rootFont, rootFont, rootVw, rootVh, clampNonNeg: true) } ?? 150
    }
    hoistLegacyTransformedIds(root)
    openUses(root, here)
    if let ctx = useCssCtx {
        reapplyCssVarsInOpenedUses(root, ctx)
    }
    boxOpenedSymbols(root)
    for child in elements(root) where child.tag == undrawnTag { child.detach() }
    if useCssCtx?.hasCtxRules == true {
        flattenDeepGroups(root)
    }
    settleGradientHrefs(root)
    settleNode(root, here, root: true)
}

func viewBox(_ node: XMLElement) -> [Double]? {
    node.said("viewBox").flatMap(parseViewBox)
}

let cssTransformAttr = "_css_transform"
let cssTransformOriginAttr = "_css_transform_origin"
let cssTransformBoxAttr = "_css_transform_box"
let cssTranslateAttr = "_css_translate"
let cssRotateAttr = "_css_rotate"
let cssScaleAttr = "_css_scale"
private let cssTransformPendingAttrs = [
    cssTransformAttr,
    cssTransformOriginAttr,
    cssTransformBoxAttr,
    cssTranslateAttr,
    cssRotateAttr,
    cssScaleAttr,
    "transform-origin",
]
let textPathTransformAttr = "_jas_path_tf"
let textPathPathLengthAttr = "_jas_path_len"
let textPathExtraOffsetAttr = "_jas_tp_offset_px"

private func isAsciiOnly(_ s: String) -> Bool {
    s.utf8.allSatisfy { $0 < 128 }
}

func splitCssNumberAndUnit(_ raw: String) -> (Double, String)? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    let bytes = Array(s.utf8)
    var i = 0
    if bytes[i] == UInt8(ascii: "+") || bytes[i] == UInt8(ascii: "-") { i += 1 }
    let intStart = i
    while i < bytes.count, bytes[i] >= UInt8(ascii: "0"), bytes[i] <= UInt8(ascii: "9") { i += 1 }
    var hasDigits = i > intStart
    if i < bytes.count, bytes[i] == UInt8(ascii: ".") {
        i += 1
        let fracStart = i
        while i < bytes.count, bytes[i] >= UInt8(ascii: "0"), bytes[i] <= UInt8(ascii: "9") { i += 1 }
        hasDigits = hasDigits || (i > fracStart)
    }
    if !hasDigits { return nil }
    if i < bytes.count, bytes[i] == UInt8(ascii: "e") || bytes[i] == UInt8(ascii: "E") {
        var j = i + 1
        if j < bytes.count, bytes[j] == UInt8(ascii: "+") || bytes[j] == UInt8(ascii: "-") { j += 1 }
        let expStart = j
        while j < bytes.count, bytes[j] >= UInt8(ascii: "0"), bytes[j] <= UInt8(ascii: "9") { j += 1 }
        if j > expStart { i = j }
    }
    let numStr = String(decoding: bytes[..<i], as: UTF8.self)
    guard let v = parseSvgNumberStrict(numStr) else { return nil }
    let unitBytes = bytes[i...]
    guard unitBytes.allSatisfy({ $0 < 128 }) else { return nil }
    let unit = String(decoding: unitBytes, as: UTF8.self)
    return (v, unit)
}

private func parseCssLengthOrPct(_ raw: String, _ whole: Double, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double, allowUnitless: Bool) -> Double? {
    let s = trimSvgWs(raw)
    if isCssCalc(s) {
        return evalCssCalc(s, mode: .length, whole: whole, font: font, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh, allowUnitless: allowUnitless, allowPct: true, pctAsNumber: false)
    }
    guard let (v, unit) = splitCssNumberAndUnit(s) else { return nil }
    if unit.isEmpty {
        return (allowUnitless || v == 0.0) ? v : nil
    }
    if unit == "%" {
        let out = v * whole / 100.0
        return out.isFinite ? out : nil
    }
    let out: Double
    switch cssAsciiLower(unit) {
    case "px": out = v
    case "in": out = v * 96.0
    case "cm": out = v * (96.0 / 2.54)
    case "mm": out = v * (96.0 / 25.4)
    case "q": out = v * (96.0 / 101.6)
    case "pt": out = v * (96.0 / 72.0)
    case "pc": out = v * 16.0
    case "em", "ic": out = v * font
    case "rem", "ric": out = v * rootFont
    case "ex", "ch": out = v * (font * 0.5)
    case "rex", "rch": out = v * (rootFont * 0.5)
    case "cap": out = v * (font * 0.7)
    case "rcap": out = v * (rootFont * 0.7)
    case "lh": out = v * (font * 1.2)
    case "rlh": out = v * (rootFont * 1.2)
    case "vw", "svw", "lvw", "dvw", "vi", "svi", "lvi", "dvi", "cqw", "cqi": out = v * rootVw / 100.0
    case "vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "cqh", "cqb": out = v * rootVh / 100.0
    case "vmin", "svmin", "lvmin", "dvmin", "cqmin":
        guard rootVw.isFinite && rootVh.isFinite else { return nil }
        out = v * min(rootVw, rootVh) / 100.0
    case "vmax", "svmax", "lvmax", "dvmax", "cqmax":
        guard rootVw.isFinite && rootVh.isFinite else { return nil }
        out = v * max(rootVw, rootVh) / 100.0
    default: return nil
    }
    return out.isFinite ? out : nil
}

private func parseCssLengthOnly(_ raw: String, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double, allowUnitless: Bool) -> Double? {
    let s = trimSvgWs(raw)
    if isCssCalc(s) {
        return evalCssCalc(s, mode: .length, whole: 0.0, font: font, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh, allowUnitless: allowUnitless, allowPct: false, pctAsNumber: false)
    }
    guard let (_, unit) = splitCssNumberAndUnit(s), unit != "%" else { return nil }
    return parseCssLengthOrPct(s, 0.0, font, rootFont, rootVw, rootVh, allowUnitless: allowUnitless)
}

func parseCssAngleDeg(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    if isCssCalc(s) {
        return evalCssCalc(s, mode: .angle, whole: 0.0, font: 16.0, rootFont: 16.0, rootVw: 300.0, rootVh: 150.0, allowUnitless: false, allowPct: false, pctAsNumber: false)
    }
    guard let (v, unit) = splitCssNumberAndUnit(s) else { return nil }
    if unit.isEmpty {
        return v == 0.0 ? 0.0 : nil
    }
    let out: Double
    switch cssAsciiLower(unit) {
    case "deg": out = v
    case "grad": out = v * 0.9
    case "rad": out = v * (180.0 / Double.pi)
    case "turn": out = v * 360.0
    default: return nil
    }
    return out.isFinite ? out : nil
}

func parseCssScaleArg(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    if isCssCalc(s) {
        return evalCssCalc(s, mode: .number, whole: 0.0, font: 16.0, rootFont: 16.0, rootVw: 300.0, rootVh: 150.0, allowUnitless: true, allowPct: false, pctAsNumber: true)
    }
    guard let (v, unit) = splitCssNumberAndUnit(s) else { return nil }
    if unit.isEmpty { return v }
    if unit == "%" {
        let out = v / 100.0
        return out.isFinite ? out : nil
    }
    return nil
}

private func parseCssNumberArg(_ raw: String) -> Double? {
    let s = trimSvgWs(raw)
    if isCssCalc(s) {
        return evalCssCalc(s, mode: .number, whole: 0.0, font: 16.0, rootFont: 16.0, rootVw: 300.0, rootVh: 150.0, allowUnitless: true, allowPct: false, pctAsNumber: false)
    }
    return parseSvgNumberStrict(s)
}

private func splitTopLevelCommas(_ s: String) -> [String]? {
    let b = Array(s.utf8)
    var out: [String] = []
    var depth = 0
    var start = 0
    for i in 0..<b.count {
        if b[i] == 40 {
            depth += 1
        } else if b[i] == 41 {
            if depth == 0 { return nil }
            depth -= 1
        } else if b[i] == 44 && depth == 0 {
            out.append(trimSvgWs(String(decoding: b[start..<i], as: UTF8.self)))
            start = i + 1
        }
    }
    if depth != 0 { return nil }
    out.append(trimSvgWs(String(decoding: b[start..<b.count], as: UTF8.self)))
    return out
}

private func splitTopLevelWs(_ s: String) -> [String]? {
    let b = Array(s.utf8)
    func isWs(_ c: UInt8) -> Bool { c == 32 || c == 9 || c == 10 || c == 13 || c == 12 }
    var out: [String] = []
    var i = 0
    while i < b.count {
        while i < b.count && isWs(b[i]) { i += 1 }
        if i >= b.count { break }
        let start = i
        var depth = 0
        while i < b.count {
            if b[i] == 40 {
                depth += 1
            } else if b[i] == 41 {
                if depth == 0 { return nil }
                depth -= 1
            } else if depth == 0 && isWs(b[i]) {
                break
            }
            i += 1
        }
        out.append(String(decoding: b[start..<i], as: UTF8.self))
    }
    return out
}

private enum CssTransformParsed {
    case clear
    case matrix(Transform)
}

private func m4Mul(_ a: [Double], _ b: [Double]) -> [Double] {
    var out = [Double](repeating: 0.0, count: 16)
    for col in 0..<4 {
        let c4 = col * 4
        let b0 = b[c4], b1 = b[c4 + 1], b2 = b[c4 + 2], b3 = b[c4 + 3]
        for row in 0..<4 {
            out[c4 + row] = a[row] * b0 + a[4 + row] * b1 + a[8 + row] * b2 + a[12 + row] * b3
        }
    }
    return out
}

private func m4Rotate3d(_ x: Double, _ y: Double, _ z: Double, _ deg: Double) -> [Double] {
    let scale = max(abs(x), max(abs(y), abs(z)))
    if scale == 0.0 || !scale.isFinite {
        return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
    }
    let nx = x / scale, ny = y / scale, nz = z / scale
    let norm = (nx * nx + ny * ny + nz * nz).squareRoot()
    let ux = nx / norm, uy = ny / norm, uz = nz / norm
    let rad = deg * (Double.pi / 180.0)
    let c = cos(rad), s = sin(rad), t = 1.0 - c
    return [
        t * ux * ux + c,
        t * ux * uy + uz * s,
        t * ux * uz - uy * s,
        0.0,
        t * ux * uy - uz * s,
        t * uy * uy + c,
        t * uy * uz + ux * s,
        0.0,
        t * ux * uz + uy * s,
        t * uy * uz - ux * s,
        t * uz * uz + c,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

private func parseCssTransformList(_ val: String, _ refW: Double, _ refH: Double, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double) -> CssTransformParsed? {
    var rest = trimSvgWs(val)
    if rest.isEmpty { return nil }
    if isAsciiOnly(rest) {
        let low = cssAsciiLower(rest)
        if low == "none" || low == "initial" || low == "unset" || low == "revert" || low == "inherit" {
            return .clear
        }
    }
    var acc: [Double]? = nil
    while !rest.isEmpty {
        guard let open = rest.firstIndex(of: "("), open > rest.startIndex else { return nil }
        let nameRaw = String(rest[..<open])
        guard isAsciiOnly(nameRaw),
              let firstB = nameRaw.utf8.first,
              (firstB >= UInt8(ascii: "a") && firstB <= UInt8(ascii: "z"))
              || (firstB >= UInt8(ascii: "A") && firstB <= UInt8(ascii: "Z")),
              nameRaw.utf8.allSatisfy({
                  ($0 >= UInt8(ascii: "a") && $0 <= UInt8(ascii: "z"))
                  || ($0 >= UInt8(ascii: "A") && $0 <= UInt8(ascii: "Z"))
                  || ($0 >= UInt8(ascii: "0") && $0 <= UInt8(ascii: "9"))
              })
        else { return nil }
        let afterOpen = rest.index(after: open)
        var depth = 1
        var closeIdx: String.Index? = nil
        var scan = afterOpen
        while scan < rest.endIndex {
            let ch = rest[scan]
            if ch == "(" {
                depth += 1
            } else if ch == ")" {
                depth -= 1
                if depth == 0 {
                    closeIdx = scan
                    break
                }
            }
            scan = rest.index(after: scan)
        }
        let inner: String
        let nextRest: String
        if let close = closeIdx {
            inner = String(rest[afterOpen..<close])
            nextRest = trimSvgWs(String(rest[rest.index(after: close)...]))
        } else {
            // CSS Syntax 3 §5.4.8: the end of the value closes every function still open,
            // a `calc(` in this one too.
            inner = String(rest[afterOpen...]) + String(repeating: ")", count: depth - 1)
            nextRest = ""
        }
        guard let parts = splitTopLevelCommas(inner), !parts.isEmpty, !parts.contains(where: { $0.isEmpty }) else { return nil }
        let name = cssAsciiLower(nameRaw)
        let m: [Double]
        switch (name, parts.count) {
        case ("matrix", 6):
            guard let a = parseCssNumberArg(parts[0]),
                  let b = parseCssNumberArg(parts[1]),
                  let c = parseCssNumberArg(parts[2]),
                  let d = parseCssNumberArg(parts[3]),
                  let e = parseCssNumberArg(parts[4]),
                  let ff = parseCssNumberArg(parts[5]) else { return nil }
            m = [a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, ff, 0, 1]
        case ("matrix3d", 16):
            var nums = [Double]()
            nums.reserveCapacity(16)
            for p in parts {
                guard let v = parseCssNumberArg(p) else { return nil }
                nums.append(v)
            }
            m = nums
        case ("translate", 1):
            guard let tx = parseCssLengthOrPct(parts[0], refW, font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
            m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, tx, 0, 0, 1]
        case ("translate", 2):
            guard let tx = parseCssLengthOrPct(parts[0], refW, font, rootFont, rootVw, rootVh, allowUnitless: false),
                  let ty = parseCssLengthOrPct(parts[1], refH, font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
            m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, tx, ty, 0, 1]
        case ("translate3d", 3):
            guard let tx = parseCssLengthOrPct(parts[0], refW, font, rootFont, rootVw, rootVh, allowUnitless: false),
                  let ty = parseCssLengthOrPct(parts[1], refH, font, rootFont, rootVw, rootVh, allowUnitless: false),
                  let tz = parseCssLengthOnly(parts[2], font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
            m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, tx, ty, tz, 1]
        case ("translatex", 1):
            guard let tx = parseCssLengthOrPct(parts[0], refW, font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
            m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, tx, 0, 0, 1]
        case ("translatey", 1):
            guard let ty = parseCssLengthOrPct(parts[0], refH, font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
            m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, ty, 0, 1]
        case ("translatez", 1):
            guard let tz = parseCssLengthOnly(parts[0], font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
            m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, tz, 1]
        case ("scale", 1):
            guard let s = parseCssScaleArg(parts[0]) else { return nil }
            m = [s, 0, 0, 0, 0, s, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("scale", 2):
            guard let sx = parseCssScaleArg(parts[0]), let sy = parseCssScaleArg(parts[1]) else { return nil }
            m = [sx, 0, 0, 0, 0, sy, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("scale3d", 3):
            guard let sx = parseCssScaleArg(parts[0]),
                  let sy = parseCssScaleArg(parts[1]),
                  let sz = parseCssScaleArg(parts[2]) else { return nil }
            m = [sx, 0, 0, 0, 0, sy, 0, 0, 0, 0, sz, 0, 0, 0, 0, 1]
        case ("scalex", 1):
            guard let sx = parseCssScaleArg(parts[0]) else { return nil }
            m = [sx, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("scaley", 1):
            guard let sy = parseCssScaleArg(parts[0]) else { return nil }
            m = [1, 0, 0, 0, 0, sy, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("scalez", 1):
            guard let sz = parseCssScaleArg(parts[0]) else { return nil }
            m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, sz, 0, 0, 0, 0, 1]
        case ("rotate", 1), ("rotatez", 1):
            guard let deg = parseCssAngleDeg(parts[0]) else { return nil }
            let rad = deg * (Double.pi / 180.0)
            let c = cos(rad), s = sin(rad)
            m = [c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("rotatex", 1):
            guard let deg = parseCssAngleDeg(parts[0]) else { return nil }
            m = m4Rotate3d(1, 0, 0, deg)
        case ("rotatey", 1):
            guard let deg = parseCssAngleDeg(parts[0]) else { return nil }
            m = m4Rotate3d(0, 1, 0, deg)
        case ("rotate3d", 4):
            guard let x = parseCssNumberArg(parts[0]),
                  let y = parseCssNumberArg(parts[1]),
                  let z = parseCssNumberArg(parts[2]),
                  let deg = parseCssAngleDeg(parts[3]) else { return nil }
            m = m4Rotate3d(x, y, z, deg)
        case ("skew", 1):
            guard let ax = parseCssAngleDeg(parts[0]) else { return nil }
            let kx = tan(ax * (Double.pi / 180.0))
            guard kx.isFinite else { return nil }
            m = [1, 0, 0, 0, kx, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("skew", 2):
            guard let ax = parseCssAngleDeg(parts[0]), let ay = parseCssAngleDeg(parts[1]) else { return nil }
            let kx = tan(ax * (Double.pi / 180.0))
            let ky = tan(ay * (Double.pi / 180.0))
            guard kx.isFinite && ky.isFinite else { return nil }
            m = [1, ky, 0, 0, kx, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("skewx", 1):
            guard let ax = parseCssAngleDeg(parts[0]) else { return nil }
            let kx = tan(ax * (Double.pi / 180.0))
            guard kx.isFinite else { return nil }
            m = [1, 0, 0, 0, kx, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        case ("skewy", 1):
            guard let ay = parseCssAngleDeg(parts[0]) else { return nil }
            let ky = tan(ay * (Double.pi / 180.0))
            guard ky.isFinite else { return nil }
            m = [1, ky, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        default:
            return nil
        }
        guard m.allSatisfy(\.isFinite) else { return nil }
        let nextAcc = acc.map { m4Mul($0, m) } ?? m
        guard nextAcc.allSatisfy(\.isFinite) else { return nil }
        acc = nextAcc
        rest = nextRest
    }
    return acc.map { .matrix(Transform(a: $0[0], b: $0[1], c: $0[4], d: $0[5], e: $0[12], f: $0[13])) }
}

private enum CssTransformBox {
    case viewBox
    case fillBox
    case strokeBox
}

private func parseCssTransformBox(_ val: String) -> CssTransformBox? {
    let s = trimSvgWs(val)
    guard isAsciiOnly(s) else { return nil }
    switch cssAsciiLower(s) {
    case "view-box", "initial", "unset", "revert": return .viewBox
    case "fill-box", "content-box": return .fillBox
    case "stroke-box", "border-box": return .strokeBox
    default: return nil
    }
}

private func parseCssTransformOrigin(
    _ val: String,
    _ refX: Double,
    _ refY: Double,
    _ refW: Double,
    _ refH: Double,
    _ font: Double,
    _ rootFont: Double,
    _ rootVw: Double,
    _ rootVh: Double,
    allowUnitless: Bool
) -> (Double, Double)? {
    let s = trimSvgWs(val)
    if s.isEmpty { return nil }
    guard let tokens = splitTopLevelWs(s), !tokens.isEmpty, tokens.count <= 3 else { return nil }
    if tokens.count == 1 && isAsciiOnly(tokens[0]) {
        let low = cssAsciiLower(tokens[0])
        if cssSame(low, "initial") || cssSame(low, "unset") {
            return (refX + 0.5 * refW, refY + 0.5 * refH)
        }
        if cssSame(low, "revert") {
            return (refX, refY)
        }
    }
    enum Kind { case h, v, c, l }
    func kindOf(_ tok: String) -> Kind {
        guard isAsciiOnly(tok) else { return .l }
        switch cssAsciiLower(tok) {
        case "left", "right": return .h
        case "top", "bottom": return .v
        case "center": return .c
        default: return .l
        }
    }
    func evalX(_ tok: String) -> Double? {
        if isAsciiOnly(tok) {
            switch cssAsciiLower(tok) {
            case "left": return 0.0
            case "center": return 0.5 * refW
            case "right": return refW
            default: break
            }
        }
        return parseCssLengthOrPct(tok, refW, font, rootFont, rootVw, rootVh, allowUnitless: allowUnitless)
    }
    func evalY(_ tok: String) -> Double? {
        if isAsciiOnly(tok) {
            switch cssAsciiLower(tok) {
            case "top": return 0.0
            case "center": return 0.5 * refH
            case "bottom": return refH
            default: break
            }
        }
        return parseCssLengthOrPct(tok, refH, font, rootFont, rootVw, rootVh, allowUnitless: allowUnitless)
    }
    if tokens.count == 1 {
        if kindOf(tokens[0]) == .v {
            guard let dy = evalY(tokens[0]) else { return nil }
            return (refX + 0.5 * refW, refY + dy)
        }
        guard let dx = evalX(tokens[0]) else { return nil }
        return (refX + dx, refY + 0.5 * refH)
    }
    if tokens.count == 3 {
        if allowUnitless && isCssCalc(tokens[2]) { return nil }
        guard parseCssLengthOnly(tokens[2], font, rootFont, rootVw, rootVh, allowUnitless: allowUnitless) != nil else { return nil }
    }
    let k0 = kindOf(tokens[0]), k1 = kindOf(tokens[1])
    let dx: Double?
    let dy: Double?
    if (k0 == .h || k0 == .c || k0 == .l) && (k1 == .v || k1 == .c || k1 == .l) {
        dx = evalX(tokens[0])
        dy = evalY(tokens[1])
    } else if (k0 == .v && (k1 == .h || k1 == .c)) || (k0 == .c && k1 == .h) {
        dx = evalX(tokens[1])
        dy = evalY(tokens[0])
    } else {
        return nil
    }
    guard let x = dx, let y = dy else { return nil }
    return (refX + x, refY + y)
}

func isValidCssTransform(_ val: String) -> Bool {
    parseCssTransformList(val, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0) != nil
}

func isValidCssTransformOrigin(_ val: String) -> Bool {
    parseCssTransformOrigin(val, 0.0, 0.0, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0, allowUnitless: false) != nil
}

func isValidCssTransformBox(_ val: String) -> Bool {
    parseCssTransformBox(val) != nil
}

private enum CssPropMatrix {
    case clear
    case matrix([Double])
}

private func parseCssTranslateProp(_ val: String, _ refW: Double, _ refH: Double, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double) -> CssPropMatrix? {
    let s = trimSvgWs(val)
    if s.isEmpty { return nil }
    if isAsciiOnly(s) {
        let low = cssAsciiLower(s)
        if low == "none" || low == "initial" || low == "unset" || low == "revert" || low == "inherit" {
            return .clear
        }
    }
    guard let toks = splitTopLevelWs(s), !toks.isEmpty, toks.count <= 3 else { return nil }
    guard let tx = parseCssLengthOrPct(toks[0], refW, font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
    let ty: Double
    if toks.count >= 2 {
        guard let v = parseCssLengthOrPct(toks[1], refH, font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
        ty = v
    } else {
        ty = 0.0
    }
    let tz: Double
    if toks.count == 3 {
        guard let v = parseCssLengthOnly(toks[2], font, rootFont, rootVw, rootVh, allowUnitless: false) else { return nil }
        tz = v
    } else {
        tz = 0.0
    }
    guard tx.isFinite && ty.isFinite && tz.isFinite else { return nil }
    return .matrix([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0])
}

/// The angle of the `rotate` property, which takes no bare 0, unlike `rotate()`.
private func parseCssTurn(_ raw: String) -> Double? {
    parseSvgNumberStrict(raw) != nil ? nil : parseCssAngleDeg(raw)
}

private func parseCssRotateProp(_ val: String) -> CssPropMatrix? {
    let s = trimSvgWs(val)
    if s.isEmpty { return nil }
    if isAsciiOnly(s) {
        let low = cssAsciiLower(s)
        if low == "none" || low == "initial" || low == "unset" || low == "revert" || low == "inherit" {
            return .clear
        }
    }
    guard let toks = splitTopLevelWs(s) else { return nil }
    switch toks.count {
    case 1:
        guard let deg = parseCssTurn(toks[0]) else { return nil }
        return .matrix(m4Rotate3d(0.0, 0.0, 1.0, deg))
    case 2:
        func axis(_ t: String) -> (Double, Double, Double)? {
            guard isAsciiOnly(t) else { return nil }
            switch cssAsciiLower(t) {
            case "x": return (1.0, 0.0, 0.0)
            case "y": return (0.0, 1.0, 0.0)
            case "z": return (0.0, 0.0, 1.0)
            default: return nil
            }
        }
        if let (ax, ay, az) = axis(toks[0]), let deg = parseCssTurn(toks[1]) {
            return .matrix(m4Rotate3d(ax, ay, az, deg))
        }
        if let (ax, ay, az) = axis(toks[1]), let deg = parseCssTurn(toks[0]) {
            return .matrix(m4Rotate3d(ax, ay, az, deg))
        }
        return nil
    case 4:
        if let deg = parseCssTurn(toks[3]),
           let rx = parseCssNumberArg(toks[0]),
           let ry = parseCssNumberArg(toks[1]),
           let rz = parseCssNumberArg(toks[2]) {
            return .matrix(m4Rotate3d(rx, ry, rz, deg))
        }
        if let deg = parseCssTurn(toks[0]),
           let rx = parseCssNumberArg(toks[1]),
           let ry = parseCssNumberArg(toks[2]),
           let rz = parseCssNumberArg(toks[3]) {
            return .matrix(m4Rotate3d(rx, ry, rz, deg))
        }
        return nil
    default:
        return nil
    }
}

private func parseCssScaleProp(_ val: String) -> CssPropMatrix? {
    let s = trimSvgWs(val)
    if s.isEmpty { return nil }
    if isAsciiOnly(s) {
        let low = cssAsciiLower(s)
        if low == "none" || low == "initial" || low == "unset" || low == "revert" || low == "inherit" {
            return .clear
        }
    }
    guard let toks = splitTopLevelWs(s), !toks.isEmpty, toks.count <= 3 else { return nil }
    guard let sx = parseCssScaleArg(toks[0]) else { return nil }
    let sy: Double
    if toks.count >= 2 {
        guard let v = parseCssScaleArg(toks[1]) else { return nil }
        sy = v
    } else {
        sy = sx
    }
    let sz: Double
    if toks.count == 3 {
        guard let v = parseCssScaleArg(toks[2]) else { return nil }
        sz = v
    } else {
        sz = 1.0
    }
    guard sx.isFinite && sy.isFinite && sz.isFinite else { return nil }
    return .matrix([sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0])
}

func isValidCssTranslate(_ val: String) -> Bool {
    parseCssTranslateProp(val, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0) != nil
}

func isValidCssRotate(_ val: String) -> Bool {
    parseCssRotateProp(val) != nil
}

func isValidCssScale(_ val: String) -> Bool {
    parseCssScaleProp(val) != nil
}

private func resolveTransformBoxVal(_ rawBox: String?, _ parentTbox: CssTransformBox) -> CssTransformBox {
    guard let raw = rawBox else { return .viewBox }
    let s = trimSvgWs(raw)
    if isAsciiOnly(s) && cssSame(cssAsciiLower(s), "inherit") { return parentTbox }
    return parseCssTransformBox(s) ?? .viewBox
}

private func resolveOriginToken(
    _ raw: String,
    _ font: Double,
    allowUnitless: Bool,
    _ parentOrigin: InheritedOrigin,
    isRoot: Bool
) -> InheritedOrigin? {
    let s = trimSvgWs(raw)
    if s.isEmpty { return nil }
    if isAsciiOnly(s) {
        let low = cssAsciiLower(s)
        if cssSame(low, "initial") || cssSame(low, "unset") { return .initial }
        if cssSame(low, "revert") { return isRoot ? .initial : .zero }
        if cssSame(low, "inherit") { return parentOrigin }
    }
    if parseCssTransformOrigin(s, 0.0, 0.0, 100.0, 100.0, 16.0, 16.0, 100.0, 100.0, allowUnitless: allowUnitless) != nil {
        return .css(s, font, allowUnitless)
    }
    return nil
}

private func resolveNodeOrigin(
    _ cssOrigin: String?,
    _ attrOrigin: String?,
    _ font: Double,
    _ parentOrigin: InheritedOrigin,
    isRoot: Bool
) -> InheritedOrigin {
    let defaultOrigin: InheritedOrigin = isRoot ? .initial : .zero
    if let co = cssOrigin, let got = resolveOriginToken(co, font, allowUnitless: false, parentOrigin, isRoot: isRoot) {
        return got
    }
    if let ao = attrOrigin, let got = resolveOriginToken(ao, font, allowUnitless: true, parentOrigin, isRoot: isRoot) {
        return got
    }
    return defaultOrigin
}

private func resolveTranslateVal(_ cssTr: String?, _ font: Double, _ parentTr: (String, Double)?) -> (String, Double)? {
    guard let raw = cssTr else { return nil }
    let s = trimSvgWs(raw)
    if isAsciiOnly(s) {
        let low = cssAsciiLower(s)
        if cssSame(low, "inherit") { return parentTr }
        if cssSame(low, "none") || cssSame(low, "initial") || cssSame(low, "unset") || cssSame(low, "revert") { return nil }
    }
    return isValidCssTranslate(s) ? (s, font) : nil
}

private func resolveRotateVal(_ cssRot: String?, _ parentRot: String?) -> String? {
    guard let raw = cssRot else { return nil }
    let s = trimSvgWs(raw)
    if isAsciiOnly(s) {
        let low = cssAsciiLower(s)
        if cssSame(low, "inherit") { return parentRot }
        if cssSame(low, "none") || cssSame(low, "initial") || cssSame(low, "unset") || cssSame(low, "revert") { return nil }
    }
    return isValidCssRotate(s) ? s : nil
}

private func resolveScaleVal(_ cssSc: String?, _ parentSc: String?) -> String? {
    guard let raw = cssSc else { return nil }
    let s = trimSvgWs(raw)
    if isAsciiOnly(s) {
        let low = cssAsciiLower(s)
        if cssSame(low, "inherit") { return parentSc }
        if cssSame(low, "none") || cssSame(low, "initial") || cssSame(low, "unset") || cssSame(low, "revert") { return nil }
    }
    return isValidCssScale(s) ? s : nil
}

private func nodeNeedsBBoxTransform(_ node: XMLElement, _ parentTf: ParentTransform) -> Bool {
    let tb = resolveTransformBoxVal(node.said(cssTransformBoxAttr), parentTf.tbox)
    return tb == .fillBox || tb == .strokeBox
}

private enum StrokeSeg {
    case line((Double, Double), (Double, Double))
    case cubic((Double, Double), (Double, Double), (Double, Double), (Double, Double))
}

private enum StrokeCapKind { case butt, round, square }
private enum StrokeJoinKind { case miter, round, bevel }

private func strokeUnitVec(_ dx: Double, _ dy: Double) -> (Double, Double)? {
    let len = hypot(dx, dy)
    return len <= 1e-12 ? nil : (dx / len, dy / len)
}

private func strokeCubicEval(_ p0: Double, _ p1: Double, _ p2: Double, _ p3: Double, _ t: Double) -> Double {
    let mt = 1.0 - t
    return mt * mt * mt * p0 + 3.0 * mt * mt * t * p1 + 3.0 * mt * t * t * p2 + t * t * t * p3
}

private func strokeCubicExtrema(_ p0: Double, _ p1: Double, _ p2: Double, _ p3: Double) -> [Double] {
    let a = 3.0 * (-p0 + 3.0 * p1 - 3.0 * p2 + p3)
    let b = 6.0 * (p0 - 2.0 * p1 + p2)
    let c = 3.0 * (p1 - p0)
    if abs(a) < 1e-12 {
        if abs(b) > 1e-12 {
            let t = -c / b
            if t > 0.0 && t < 1.0 { return [t] }
        }
        return []
    }
    let disc = b * b - 4.0 * a * c
    if disc < 0.0 { return [] }
    let s = disc.squareRoot()
    var out: [Double] = []
    let t0 = (-b - s) / (2.0 * a)
    let t1 = (-b + s) / (2.0 * a)
    if t0 > 0.0 && t0 < 1.0 { out.append(t0) }
    if t1 > 0.0 && t1 < 1.0 { out.append(t1) }
    return out
}

private func strokeSubpathsBBox(
    _ subpaths: [([StrokeSeg], Bool, (Double, Double), Bool)],
    sw: Double,
    cap: StrokeCapKind,
    join: StrokeJoinKind,
    ml: Double
) -> (Double, Double, Double, Double)? {
    let h = sw * 0.5
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    var anyPt = false

    func addPt(_ x: Double, _ y: Double) {
        if x < minX { minX = x }
        if x > maxX { maxX = x }
        if y < minY { minY = y }
        if y > maxY { maxY = y }
        anyPt = true
    }

    func addSemicircle(_ px: Double, _ py: Double, _ dx: Double, _ dy: Double) {
        let nx = -dy, ny = dx
        addPt(px + h * nx, py + h * ny)
        addPt(px - h * nx, py - h * ny)
        if dx > 0.0 { addPt(px + h, py) }
        if dx < 0.0 { addPt(px - h, py) }
        if dy > 0.0 { addPt(px, py + h) }
        if dy < 0.0 { addPt(px, py - h) }
    }

    func addCap(_ px: Double, _ py: Double, _ dx: Double, _ dy: Double) {
        let nx = -dy, ny = dx
        switch cap {
        case .square:
            let cx = px + h * dx, cy = py + h * dy
            addPt(cx + h * nx, cy + h * ny)
            addPt(cx - h * nx, cy - h * ny)
        case .round:
            addSemicircle(px, py, dx, dy)
        case .butt:
            addPt(px + h * nx, py + h * ny)
            addPt(px - h * nx, py - h * ny)
        }
    }

    func addJoin(_ px: Double, _ py: Double, _ t1: (Double, Double), _ t2: (Double, Double)) {
        let cross = t1.0 * t2.1 - t1.1 * t2.0
        let dot = t1.0 * t2.0 + t1.1 * t2.1
        if abs(cross) <= 1e-12 {
            if dot < 0.0 && join == .round {
                addSemicircle(px, py, t1.0, t1.1)
            }
            return
        }
        let side = cross > 0.0 ? -1.0 : 1.0
        let u1x = side * (-t1.1), u1y = side * t1.0
        let u2x = side * (-t2.1), u2y = side * t2.0
        switch join {
        case .miter:
            let onePlusDot = 1.0 + dot
            if onePlusDot > 1e-12 && ml >= 1.0 && (2.0 / onePlusDot).squareRoot() <= ml + 1e-12 {
                addPt(px + h * (u1x + u2x) / onePlusDot, py + h * (u1y + u2y) / onePlusDot)
            }
        case .round:
            for (cx, cy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let c1 = u1x * cy - u1y * cx
                let c2 = cx * u2y - cy * u2x
                if (cross > 0.0 && c1 >= -1e-12 && c2 >= -1e-12) || (cross < 0.0 && c1 <= 1e-12 && c2 <= 1e-12) {
                    addPt(px + h * cx, py + h * cy)
                }
            }
        case .bevel:
            break
        }
    }

    func addCubicSample(_ p0: (Double, Double), _ p1: (Double, Double), _ p2: (Double, Double), _ p3: (Double, Double), _ t: Double) {
        let mt = 1.0 - t
        let dx = 3.0 * mt * mt * (p1.0 - p0.0) + 6.0 * mt * t * (p2.0 - p1.0) + 3.0 * t * t * (p3.0 - p2.0)
        let dy = 3.0 * mt * mt * (p1.1 - p0.1) + 6.0 * mt * t * (p2.1 - p1.1) + 3.0 * t * t * (p3.1 - p2.1)
        guard let u = strokeUnitVec(dx, dy) else { return }
        let px = strokeCubicEval(p0.0, p1.0, p2.0, p3.0, t)
        let py = strokeCubicEval(p0.1, p1.1, p2.1, p3.1, t)
        let nx = -u.1, ny = u.0
        addPt(px + h * nx, py + h * ny)
        addPt(px - h * nx, py - h * ny)
    }

    for (segs, closed, anchor, hasDraw) in subpaths {
        var nz: [(StrokeSeg, (Double, Double), (Double, Double))] = []
        for seg in segs {
            switch seg {
            case .line(let p0, let p1):
                if let t = strokeUnitVec(p1.0 - p0.0, p1.1 - p0.1) {
                    nz.append((seg, t, t))
                }
            case .cubic(let p0, let p1, let p2, let p3):
                let ts = strokeUnitVec(p1.0 - p0.0, p1.1 - p0.1)
                    ?? strokeUnitVec(p2.0 - p0.0, p2.1 - p0.1)
                    ?? strokeUnitVec(p3.0 - p0.0, p3.1 - p0.1)
                let te = strokeUnitVec(p3.0 - p2.0, p3.1 - p2.1)
                    ?? strokeUnitVec(p3.0 - p1.0, p3.1 - p1.1)
                    ?? strokeUnitVec(p3.0 - p0.0, p3.1 - p0.1)
                if let ts, let te {
                    nz.append((seg, ts, te))
                }
            }
        }

        if nz.isEmpty {
            if (closed || hasDraw) && (cap == .round || cap == .square) {
                addPt(anchor.0 - h, anchor.1 - h)
                addPt(anchor.0 + h, anchor.1 + h)
            }
            continue
        }

        for (seg, ts, te) in nz {
            switch seg {
            case .line(let p0, let p1):
                let nx = -ts.1, ny = ts.0
                addPt(p0.0 + h * nx, p0.1 + h * ny)
                addPt(p0.0 - h * nx, p0.1 - h * ny)
                addPt(p1.0 + h * nx, p1.1 + h * ny)
                addPt(p1.0 - h * nx, p1.1 - h * ny)
            case .cubic(let p0, let p1, let p2, let p3):
                let n0x = -ts.1, n0y = ts.0
                let n1x = -te.1, n1y = te.0
                addPt(p0.0 + h * n0x, p0.1 + h * n0y)
                addPt(p0.0 - h * n0x, p0.1 - h * n0y)
                addPt(p3.0 + h * n1x, p3.1 + h * n1y)
                addPt(p3.0 - h * n1x, p3.1 - h * n1y)
                for t in strokeCubicExtrema(p0.0, p1.0, p2.0, p3.0) {
                    addCubicSample(p0, p1, p2, p3, t)
                }
                for t in strokeCubicExtrema(p0.1, p1.1, p2.1, p3.1) {
                    addCubicSample(p0, p1, p2, p3, t)
                }
                for k in 1..<32 {
                    addCubicSample(p0, p1, p2, p3, Double(k) / 32.0)
                }
            }
        }

        func segStart(_ seg: StrokeSeg) -> (Double, Double) {
            switch seg { case .line(let p0, _), .cubic(let p0, _, _, _): return p0 }
        }
        func segEnd(_ seg: StrokeSeg) -> (Double, Double) {
            switch seg { case .line(_, let p1), .cubic(_, _, _, let p1): return p1 }
        }

        if nz.count > 1 {
            for i in 0..<(nz.count - 1) {
                let pJoin = segEnd(nz[i].0)
                addJoin(pJoin.0, pJoin.1, nz[i].2, nz[i + 1].1)
            }
        }
        if closed {
            let pJoin = segStart(nz[0].0)
            addJoin(pJoin.0, pJoin.1, nz[nz.count - 1].2, nz[0].1)
        } else {
            let pStart = segStart(nz[0].0)
            let pEnd = segEnd(nz[nz.count - 1].0)
            let tStart = nz[0].1
            let tEnd = nz[nz.count - 1].2
            addCap(pStart.0, pStart.1, -tStart.0, -tStart.1)
            addCap(pEnd.0, pEnd.1, tEnd.0, tEnd.1)
        }
    }

    return anyPt ? (minX, minY, maxX - minX, maxY - minY) : nil
}

private func unionBBox(
    _ a: (Double, Double, Double, Double)?,
    _ b: (Double, Double, Double, Double)?
) -> (Double, Double, Double, Double)? {
    guard let a else { return b }
    guard let b else { return a }
    let x0 = min(a.0, b.0), y0 = min(a.1, b.1)
    let x1 = max(a.0 + a.2, b.0 + b.2), y1 = max(a.1 + a.3, b.1 + b.3)
    return (x0, y0, x1 - x0, y1 - y0)
}

private func pathFillAndSubpaths(
    _ cmds: [PathCommand],
    inv: Double
) -> ((Double, Double, Double, Double)?, [([StrokeSeg], Bool, (Double, Double), Bool)]) {
    var clean: [PathCommand] = []
    clean.reserveCapacity(cmds.count)
    for c in cmds {
        if case .moveTo = c, let last = clean.last, case .moveTo = last {
            clean[clean.count - 1] = c
        } else {
            clean.append(c)
        }
    }

    var subpaths: [([StrokeSeg], Bool, (Double, Double), Bool)] = []
    var segs: [StrokeSeg] = []
    var anchor: (Double, Double)? = nil
    var cur = (0.0, 0.0)
    var hasDraw = false
    var hasLine = false
    var hasCurve = false

    for cmd in clean {
        switch cmd {
        case .moveTo(let x, let y):
            if let a = anchor {
                subpaths.append((segs, false, a, hasDraw))
                segs = []
            }
            let p = (x * inv, y * inv)
            anchor = p
            cur = p
            hasDraw = false
        case .lineTo(let x, let y):
            if anchor == nil { anchor = cur }
            let p = (x * inv, y * inv)
            segs.append(.line(cur, p))
            cur = p
            hasDraw = true
            hasLine = true
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            if anchor == nil { anchor = cur }
            let p1 = (x1 * inv, y1 * inv)
            let p2 = (x2 * inv, y2 * inv)
            let p3 = (x * inv, y * inv)
            segs.append(.cubic(cur, p1, p2, p3))
            cur = p3
            hasDraw = true
            hasCurve = true
        case .quadTo(let x1, let y1, let x, let y):
            if anchor == nil { anchor = cur }
            let q1 = (x1 * inv, y1 * inv)
            let p3 = (x * inv, y * inv)
            let p1 = (cur.0 + (2.0 / 3.0) * (q1.0 - cur.0), cur.1 + (2.0 / 3.0) * (q1.1 - cur.1))
            let p2 = (p3.0 + (2.0 / 3.0) * (q1.0 - p3.0), p3.1 + (2.0 / 3.0) * (q1.1 - p3.1))
            segs.append(.cubic(cur, p1, p2, p3))
            cur = p3
            hasDraw = true
            hasCurve = true
        case .closePath:
            if let a = anchor {
                if cur.0 != a.0 || cur.1 != a.1 {
                    segs.append(.line(cur, a))
                }
                subpaths.append((segs, true, a, hasDraw))
                segs = []
                cur = a
                anchor = nil
                hasDraw = false
            }
        default:
            break
        }
    }
    if let a = anchor {
        subpaths.append((segs, false, a, hasDraw))
    }

    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    var anyF = false
    func addF(_ x: Double, _ y: Double) {
        if x < minX { minX = x }
        if x > maxX { maxX = x }
        if y < minY { minY = y }
        if y > maxY { maxY = y }
        anyF = true
    }

    for (sgs, closed, anc, hd) in subpaths {
        // Two moveTo in a row are one, so only the last can stand alone.
        let isLoneM = !closed && !hd
        if isLoneM && hasLine && !hasCurve {
            continue
        }
        addF(anc.0, anc.1)
        for seg in sgs {
            switch seg {
            case .line(let p0, let p1):
                addF(p0.0, p0.1)
                addF(p1.0, p1.1)
            case .cubic(let p0, let p1, let p2, let p3):
                addF(p0.0, p0.1)
                addF(p3.0, p3.1)
                for t in strokeCubicExtrema(p0.0, p1.0, p2.0, p3.0) {
                    addF(strokeCubicEval(p0.0, p1.0, p2.0, p3.0, t),
                         strokeCubicEval(p0.1, p1.1, p2.1, p3.1, t))
                }
                for t in strokeCubicExtrema(p0.1, p1.1, p2.1, p3.1) {
                    addF(strokeCubicEval(p0.0, p1.0, p2.0, p3.0, t),
                         strokeCubicEval(p0.1, p1.1, p2.1, p3.1, t))
                }
            }
        }
    }

    let fillBox: (Double, Double, Double, Double)? = anyF ? (minX, minY, maxX - minX, maxY - minY) : nil
    return (fillBox, subpaths)
}

private func leafRefBBox(_ node: XMLElement, includeStroke: Bool, unit: Double) -> (Double, Double, Double, Double)? {
    func get(_ k: String) -> Double { node.said(k).flatMap(parseSvgNumberStrict) ?? 0.0 }
    var sw = 0.0
    var cap: StrokeCapKind = .butt
    var join: StrokeJoinKind = .miter
    var ml = 4.0
    var activeStroke = false
    if includeStroke, let stRaw = node.said("stroke") {
        let st = trimSvgWs(stRaw)
        if !st.isEmpty && cssAsciiLower(st) != "none" {
            sw = node.said("stroke-width").flatMap(parseSvgNumberStrict) ?? 1.0
            if sw > 0.0 {
                activeStroke = true
                if let rawCap = node.said("stroke-linecap") {
                    switch cssAsciiLower(trimSvgWs(rawCap)) {
                    case "round": cap = .round
                    case "square": cap = .square
                    default: break
                    }
                }
                if let rawJoin = node.said("stroke-linejoin") {
                    switch cssAsciiLower(trimSvgWs(rawJoin)) {
                    case "round": join = .round
                    case "bevel": join = .bevel
                    default: break
                    }
                }
                if let mlV = node.said("stroke-miterlimit").flatMap(parseSvgNumberStrict) {
                    ml = mlV
                }
            }
        }
    }

    switch node.tag {
    case "rect":
        let x = get("x"), y = get("y"), w = max(0.0, get("width")), h = max(0.0, get("height"))
        if activeStroke && w > 0.0 && h > 0.0 {
            let half = sw * 0.5
            return (x - half, y - half, w + sw, h + sw)
        }
        return (x, y, w, h)
    case "circle":
        let cx = get("cx"), cy = get("cy"), r = max(0.0, get("r"))
        if activeStroke && r > 0.0 {
            let half = sw * 0.5
            return (cx - r - half, cy - r - half, 2.0 * r + sw, 2.0 * r + sw)
        }
        return (cx - r, cy - r, 2.0 * r, 2.0 * r)
    case "ellipse":
        let cx = get("cx"), cy = get("cy"), rx = max(0.0, get("rx")), ry = max(0.0, get("ry"))
        if activeStroke && rx > 0.0 && ry > 0.0 {
            let half = sw * 0.5
            return (cx - rx - half, cy - ry - half, 2.0 * rx + sw, 2.0 * ry + sw)
        }
        return (cx - rx, cy - ry, 2.0 * rx, 2.0 * ry)
    case "line":
        let x1 = get("x1"), y1 = get("y1"), x2 = get("x2"), y2 = get("y2")
        if activeStroke {
            return strokeSubpathsBBox([([.line((x1, y1), (x2, y2))], false, (x1, y1), true)], sw: sw, cap: cap, join: join, ml: ml) ?? nothingDrawn
        }
        return (min(x1, x2), min(y1, y2), abs(x2 - x1), abs(y2 - y1))
    case "polyline", "polygon":
        let nums = SvgNumbers(node.said("points") ?? "").pointsList()
        let nPts = nums.count / 2
        if nPts < 1 { return nil }
        if !activeStroke {
            var minX = Double.infinity, maxX = -Double.infinity
            var minY = Double.infinity, maxY = -Double.infinity
            var idx = 0
            while idx + 1 < nums.count {
                minX = min(minX, nums[idx]); maxX = max(maxX, nums[idx])
                minY = min(minY, nums[idx + 1]); maxY = max(maxY, nums[idx + 1])
                idx += 2
            }
            return (minX, minY, maxX - minX, maxY - minY)
        }
        let closed = node.tag == "polygon"
        if !closed && nPts < 2 { return nothingDrawn }
        var pts: [(Double, Double)] = []
        pts.reserveCapacity(nPts)
        for i in 0..<nPts { pts.append((nums[2 * i], nums[2 * i + 1])) }
        var segs: [StrokeSeg] = []
        if nPts >= 2 {
            for i in 0..<(nPts - 1) { segs.append(.line(pts[i], pts[i + 1])) }
            if closed && (pts[nPts - 1].0 != pts[0].0 || pts[nPts - 1].1 != pts[0].1) {
                segs.append(.line(pts[nPts - 1], pts[0]))
            }
        }
        return strokeSubpathsBBox([(segs, closed, pts[0], true)], sw: sw, cap: cap, join: join, ml: ml) ?? nothingDrawn
    case "path":
        let cmds = parsePathD(node.said("d") ?? "")
        if cmds.isEmpty { return nil }
        let inv = unit > 0.0 ? (1.0 / unit) : 1.0
        let (fillBox, subpaths) = pathFillAndSubpaths(cmds, inv: inv)
        if !activeStroke {
            return fillBox
        }
        if let sb = strokeSubpathsBBox(subpaths, sw: sw, cap: cap, join: join, ml: ml) {
            return unionBBox(sb, fillBox)
        }
        if let fb = fillBox, fb.2 > 0.0 || fb.3 > 0.0 {
            return fb
        }
        return nothingDrawn
    default:
        return nil
    }
}

/// The outline of a stroke that draws nothing: at 0,0 and of no size.
private let nothingDrawn = (0.0, 0.0, 0.0, 0.0)

private func useHrefIdBytes(_ node: XMLElement) -> [UInt8]? {
    guard let raw = node.svgHref(),
          let id = linkFragmentId(raw) else { return nil }
    return Array(id.utf8)
}

private func collectIdElements(_ root: XMLElement) -> [[UInt8]: XMLElement] {
    var out: [[UInt8]: XMLElement] = [:]
    var stack: [XMLElement] = [root]
    while let node = stack.popLast() {
        if let id = node.said("id") {
            let key = Array(id.utf8)
            if out[key] == nil { out[key] = node }
        }
        for c in elements(node).reversed() { stack.append(c) }
    }
    return out
}

/// The box of a node; a group's is that of its children, each level's boxed in turn, as Chrome has it.
/// Follows live `<use>` targets via `byId` (Row 866).
private func nodeRefBBox(
    _ root: XMLElement,
    includeStroke: Bool,
    unit: Double,
    byId: [[UInt8]: XMLElement]? = nil
) -> (Double, Double, Double, Double)? {
    if shapeTags.contains(root.tag) {
        return leafRefBBox(root, includeStroke: includeStroke, unit: unit)
    }
    func flat(_ b: (Double, Double, Double, Double)) -> Bool { b.2 <= 0.0 || b.3 <= 0.0 }
    // One frame a group or live `<use>`: its children still to come, last first, its transform,
    // its box so far, and the `<use>` target id entered (if any).
    typealias Frame = (left: [XMLElement], tf: Transform?, box: (Double, Double, Double, Double)?, uid: [UInt8]?)
    var activeUses: [[UInt8]] = []
    var frames: [Frame]
    if cssSame(root.tag, "use") {
        guard let tid = useHrefIdBytes(root), let target = byId?[tid] else { return nil }
        activeUses.append(tid)
        frames = [([target], nil, nil, tid)]
    } else {
        frames = [(elements(root).reversed(), nil, nil, nil)]
    }
    while true {
        let tf: Transform?
        let found: (Double, Double, Double, Double)?
        if let nd = frames[frames.count - 1].left.popLast() {
            if flattenNonVisualTags.contains(nd.tag) || cssSame(nd.tag, "symbol") { continue }
            if let disp = nd.said("display"), cssSame(cssAsciiLower(trimSvgWs(disp)), "none") { continue }
            tf = nd.said("transform").flatMap { parseTransformString($0, scaleLengths: false) }
            if cssSame(nd.tag, "use") {
                if let map = byId,
                   let tid = useHrefIdBytes(nd),
                   let target = map[tid],
                   !activeUses.contains(tid),
                   activeUses.count < 16 {
                    activeUses.append(tid)
                    frames.append(([target], tf, nil, tid))
                }
                continue
            }
            if !shapeTags.contains(nd.tag) {
                frames.append((elements(nd).reversed(), tf, nil, nil))
                continue
            }
            let area = cssSame(nd.tag, "rect") || cssSame(nd.tag, "circle") || cssSame(nd.tag, "ellipse")
            let box = leafRefBBox(nd, includeStroke: includeStroke, unit: unit)
            if area, let box, flat(box) { continue }
            found = box
        } else {
            let done = frames.removeLast()
            if done.uid != nil { activeUses.removeLast() }
            if frames.isEmpty { return done.box }
            tf = done.tf
            found = done.box
        }
        guard let found else { continue }
        let box = transformAABB(found, tf)
        let at = frames.count - 1
        // A stroke box with no area gives way to the next one, whatever that is.
        if let soFar = frames[at].box, !(includeStroke && flat(soFar)) {
            if !(includeStroke && flat(box)) { frames[at].box = unionBBox(soFar, box) }
        } else {
            frames[at].box = box
        }
    }
}

private func nodeInheritedTransformValue(
    _ node: XMLElement,
    _ font: Double,
    _ parentTf: ParentTransform,
    isRoot: Bool = false
) -> ParentTransform {
    let transform: InheritedTransform?
    if let css = node.said(cssTransformAttr) {
        let s = trimSvgWs(css)
        let low = isAsciiOnly(s) ? cssAsciiLower(s) : ""
        if cssSame(low, "inherit") {
            transform = parentTf.transform
        } else if cssSame(low, "none") || cssSame(low, "initial") || cssSame(low, "unset") || cssSame(low, "revert") {
            transform = nil
        } else if isValidCssTransform(css) {
            transform = .css(css, font)
        } else if let raw = node.said("transform"), let m = parseTransformString(raw, scaleLengths: false) {
            transform = .matrix(m)
        } else {
            transform = nil
        }
    } else if let raw = node.said("transform"), let m = parseTransformString(raw, scaleLengths: false) {
        transform = .matrix(m)
    } else {
        transform = nil
    }
    let origin = resolveNodeOrigin(node.said(cssTransformOriginAttr), node.said("transform-origin"), font, parentTf.origin, isRoot: isRoot)
    let tbox = resolveTransformBoxVal(node.said(cssTransformBoxAttr), parentTf.tbox)
    let translate = resolveTranslateVal(node.said(cssTranslateAttr), font, parentTf.translate)
    let rotate = resolveRotateVal(node.said(cssRotateAttr), parentTf.rotate)
    let scale = resolveScaleVal(node.said(cssScaleAttr), parentTf.scale)
    return ParentTransform(transform: transform, origin: origin, tbox: tbox, translate: translate, rotate: rotate, scale: scale)
}

private func settleTransform(_ node: XMLElement, _ refW: Double, _ refH: Double, _ font: Double, _ rootFont: Double, _ unit: Double, _ parentTf: ParentTransform, _ rootVw: Double, _ rootVh: Double, byId: [[UInt8]: XMLElement]? = nil) {
    guard cssTransformPendingAttrs.contains(where: { node.said($0) != nil }) else { return }
    let cssTf = node.said(cssTransformAttr); node.say(cssTransformAttr, nil)
    let cssOrigin = node.said(cssTransformOriginAttr); node.say(cssTransformOriginAttr, nil)
    let cssBox = node.said(cssTransformBoxAttr); node.say(cssTransformBoxAttr, nil)
    let cssTr = node.said(cssTranslateAttr); node.say(cssTranslateAttr, nil)
    let cssRot = node.said(cssRotateAttr); node.say(cssRotateAttr, nil)
    let cssSc = node.said(cssScaleAttr); node.say(cssScaleAttr, nil)
    let attrOrigin = node.said("transform-origin"); node.say("transform-origin", nil)

    let tbox = resolveTransformBoxVal(cssBox, parentTf.tbox)
    let (rx, ry, rw, rh): (Double, Double, Double, Double)
    switch tbox {
    case .viewBox: (rx, ry, rw, rh) = (0.0, 0.0, refW, refH)
    case .fillBox: (rx, ry, rw, rh) = nodeRefBBox(node, includeStroke: false, unit: unit, byId: byId) ?? (0.0, 0.0, 0.0, 0.0)
    case .strokeBox: (rx, ry, rw, rh) = nodeRefBBox(node, includeStroke: true, unit: unit, byId: byId) ?? (0.0, 0.0, 0.0, 0.0)
    }

    let tfOpt: Transform?
    if let css = cssTf {
        let trimmedCss = trimSvgWs(css)
        if isAsciiOnly(trimmedCss) && cssSame(cssAsciiLower(trimmedCss), "inherit") {
            switch parentTf.transform {
            case .none: tfOpt = nil
            case .some(.matrix(let m)): tfOpt = m
            case .some(.css(let val, let pfont)):
                if case .some(.matrix(let m)) = parseCssTransformList(val, rw, rh, pfont, rootFont, rootVw, rootVh) {
                    tfOpt = m
                } else {
                    tfOpt = nil
                }
            }
        } else {
            switch parseCssTransformList(css, rw, rh, font, rootFont, rootVw, rootVh) {
            case .some(.clear): tfOpt = nil
            case .some(.matrix(let m)): tfOpt = m
            case .none: tfOpt = node.said("transform").flatMap { parseTransformString($0, scaleLengths: false) }
            }
        }
    } else {
        tfOpt = node.said("transform").flatMap { parseTransformString($0, scaleLengths: false) }
    }

    // CSS Transforms 2 §4: compose translate * rotate * scale * transform in 4x4.
    var acc: [Double]? = nil
    func mulInto(_ m: [Double]) {
        if let prev = acc {
            acc = m4Mul(prev, m)
        } else {
            acc = m
        }
    }
    if let (s, tfont) = resolveTranslateVal(cssTr, font, parentTf.translate),
       case .some(.matrix(let m)) = parseCssTranslateProp(s, rw, rh, tfont, rootFont, rootVw, rootVh) {
        mulInto(m)
    }
    if let s = resolveRotateVal(cssRot, parentTf.rotate),
       case .some(.matrix(let m)) = parseCssRotateProp(s) {
        mulInto(m)
    }
    if let s = resolveScaleVal(cssSc, parentTf.scale),
       case .some(.matrix(let m)) = parseCssScaleProp(s) {
        mulInto(m)
    }
    if let t = tfOpt {
        mulInto([t.a, t.b, 0.0, 0.0, t.c, t.d, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, t.e, t.f, 0.0, 1.0])
    }

    guard let mAcc = acc else {
        node.say("transform", nil)
        return
    }
    var tf = Transform(a: mAcc[0], b: mAcc[1], c: mAcc[4], d: mAcc[5], e: mAcc[12], f: mAcc[13])
    guard tf.a.isFinite && tf.b.isFinite && tf.c.isFinite && tf.d.isFinite && tf.e.isFinite && tf.f.isFinite else {
        node.say("transform", nil)
        return
    }

    let (ox, oy): (Double, Double)
    switch resolveNodeOrigin(cssOrigin, attrOrigin, font, parentTf.origin, isRoot: false) {
    case .zero: (ox, oy) = (rx, ry)
    case .initial: (ox, oy) = (rx + 0.5 * rw, ry + 0.5 * rh)
    case .css(let val, let ofont, let allowUnitless):
        (ox, oy) = parseCssTransformOrigin(val, rx, ry, rw, rh, ofont, rootFont, rootVw, rootVh, allowUnitless: allowUnitless) ?? (rx, ry)
    }

    if ox != 0.0 || oy != 0.0 {
        tf = tf.aroundPoint(ox, oy)
    }
    node.say("transform", "matrix(\(fmtFull(tf.a)),\(fmtFull(tf.b)),\(fmtFull(tf.c)),\(fmtFull(tf.d)),\(fmtFull(tf.e)),\(fmtFull(tf.f)))")
}

private func settleNode(_ root: XMLElement, _ rootAbove: Above, root isRoot: Bool, softDepth: Int = 0) {
    enum Step {
        case enter(XMLElement, Above, Bool)
        case exit(XMLElement, Double, Double, Double, Double, Double, ParentTransform, Bool)
    }
    struct PendingBBox {
        let node: XMLElement
        let ow: Double
        let oh: Double
        let of: Double
        let orf: Double
        let ou: Double
        let opt: ParentTransform
        let moveAfter: Bool
    }
    var pendingBBox: [PendingBBox] = []
    var stack: [Step] = [.enter(root, rootAbove, isRoot)]
    while let step = stack.popLast() {
        switch step {
        case .exit(let node, let ow, let oh, let of, let orf, let ou, let opt, let moveAfter):
            pendingBBox.append(PendingBBox(node: node, ow: ow, oh: oh, of: of, orf: orf, ou: ou, opt: opt, moveAfter: moveAfter))
            continue
        case .enter(let node, let above, let nodeIsRoot):
            var here = above
            var settledLeaf = false
            var outerWide = above.wide
            var outerTall = above.tall
            var needsBBox = false
            var isUsePlace = false
            while true {
                here = above
                if node.said(clipSkipAttr) != nil { here.inClip = false }
                if here.inClip {
                    node.say("mask", nil)
                    node.say("mask-mode", nil)
                    node.say("jas:mask", nil)
                }
                takeNamed(node, &here)
                let tag = node.tag
                let ovRaw = node.said("overflow")
                let ovLow = ovRaw.map { cssAsciiLower(trimSvgWs($0)) } ?? ""
                if ovLow != "inherit" {
                    here.overflowClips = overflowClipsFromRaw(ovRaw) ?? (cssSame(tag, "svg") && !nodeIsRoot)
                }
                let isoRaw = node.said("isolation")
                let isoLow = isoRaw.map { cssAsciiLower(trimSvgWs($0)) } ?? ""
                if isoLow == "inherit" {
                    node.say("isolation", above.isolated ? "isolate" : nil)
                    here.isolated = above.isolated
                } else if isoLow == "isolate" {
                    here.isolated = true
                } else {
                    here.isolated = false
                    if isoLow == "auto" || isoLow == "initial" || isoLow == "unset" || isoLow == "revert" {
                        node.say("isolation", nil)
                    }
                }
                // Here it is known what a use's place is a part of, and what the shapes it
                // opened into take.
                let opened = node.said(openedMark)
                let nextParentTf = nodeInheritedTransformValue(node, here.font, here.parentTf, isRoot: nodeIsRoot)
                if opened == "" {
                    let kids = elements(node)
                    if kids.count == 1, kids[0].said(svgSoftVpClipAttr) != nil {
                        let copy = kids[0]
                        copy.say(svgSoftVpClipAttr, nil)
                        if softDepth < 8, here.wide > 0, here.tall > 0 {
                            let probe = cloneXmlElement(copy, stripIds: false)
                            var inside = here
                            inside.parentTf = nextParentTf
                            settleNode(probe, inside, root: false, softDepth: softDepth + 1)
                            if softSymbolCrossesViewport(probe, wide: here.wide, tall: here.tall) {
                                copy.name = "svg"
                            }
                        }
                    }
                }
                needsBBox = !nodeIsRoot && nodeNeedsBBoxTransform(node, here.parentTf)
                isUsePlace = cssSame(tag, "use") || opened == ""
                if !nodeIsRoot && !shapeTags.contains(tag) && !cssSame(tag, "text") && !cssSame(tag, "image") && !needsBBox {
                    settleTransform(node, here.wide, here.tall, here.font, here.rootFont, here.unit, here.parentTf, here.rootVw, here.rootVh)
                }
                if isUsePlace && !needsBBox { moveToPlace(node, here) }
                if opened != nil {
                    let kids = elements(node)
                    if kids.count == 1 {
                        let onlyCh = kids[0]
                        if let onlyOv = onlyCh.said("overflow"),
                           cssAsciiLower(trimSvgWs(onlyOv)) == "inherit" {
                            onlyCh.say("overflow", here.overflowClips ? "hidden" : "visible")
                        }
                        if let onlyIso = onlyCh.said("isolation"),
                           cssAsciiLower(trimSvgWs(onlyIso)) == "inherit" {
                            onlyCh.say("isolation", here.isolated ? "isolate" : "auto")
                        }
                    }
                    node.say(openedMark, "placed")
                    if foldIntoOnlyChild(node, here) { continue }
                    node.say(openedMark, nil)
                }
                // A group's `visibility` is for what is in it: here, each shape is hidden
                // or it is not.
                if here.hidden, shapeTags.contains(tag) || cssSame(tag, "use") {
                    if !isDisplayNone(node) { node.say(cssHiddenMark, "1") }
                    node.say("display", "none")
                }
                outerWide = here.wide
                outerTall = here.tall
                switch tag {
                case "a": node.name = "g"
                case "switch":
                    node.name = "g"
                    let chosen = firstDrawn((node.children ?? []).compactMap { $0 as? XMLElement })
                    for child in (node.children ?? []) where child !== chosen { child.detach() }
                case "svg" where !nodeIsRoot: openInnerDrawing(node, &here)
                case "text":
                    settleText(node, here)
                    settleTransform(node, here.wide, here.tall, here.font, here.rootFont, here.unit, here.parentTf, here.rootVw, here.rootVh)
                    applyPaintOrderText(node, inClip: here.inClip)
                    settledLeaf = true
                case "image":
                    plainLengths(node, here)
                    settleTransform(node, here.wide, here.tall, here.font, here.rootFont, here.unit, here.parentTf, here.rootVw, here.rootVh)
                    settledLeaf = true
                case _ where shapeTags.contains(tag):
                    plainLengths(node, here)
                    if tag == "rect" || tag == "ellipse" { bothCorners(node) }
                    if tag != "line", here.named["fill"] == nil { here.named["fill"] = black }
                    if here.named["stroke"] == nil { here.named["stroke"] = "none" }
                    writeNamed(node, here.named, paintNames, here.diagonal, here.font, here.rootFont, here.rootVw, here.rootVh)
                    settlePathLength(node, tag, here.unit)
                    settleTransform(node, here.wide, here.tall, here.font, here.rootFont, here.unit, here.parentTf, here.rootVw, here.rootVh)
                    if here.inClip { node.say("clip-rule", here.clipRuleEvenOdd ? "evenodd" : "nonzero") }
                    applyPaintOrderShape(node, local: tag, inClip: here.inClip)
                    settledLeaf = true
                default: break
                }
                if !settledLeaf {
                    if cssSame(tag, "clipPath") {
                        here.inClip = true
                        for ch in elements(node) {
                            let ctag = ch.tag
                            if isClipShapeTag(ctag) || cssSame(ctag, "text") || cssSame(ctag, "use") || (cssSame(ctag, "g") && ch.said(openedMark) != nil) {
                                ch.say(clipSkipAttr, nil)
                            } else {
                                ch.say(clipSkipAttr, "")
                            }
                        }
                    }
                    let placed = tag == "linearGradient" || tag == "radialGradient" || tag == "mask"
                    if placed { settlePlace(node, tag, here) }
                    // A live shape's paint is its wrapper's and goes no further.
                    if node.said("data-jas-live") != nil { here.named = [:] }
                    here.parentTf = nextParentTf
                }
                break
            }
            if !settledLeaf {
                if needsBBox {
                    stack.append(.exit(node, outerWide, outerTall, here.font, here.rootFont, here.unit, above.parentTf, isUsePlace))
                }
                if let kids = node.children {
                    for child in kids.reversed() {
                        if let sub = child as? XMLElement {
                            stack.append(.enter(sub, here, false))
                        }
                    }
                }
            }
        }
    }

    if !pendingBBox.isEmpty {
        let byId = collectIdElements(root)
        var pendingIdx: [ObjectIdentifier: Int] = [:]
        pendingIdx.reserveCapacity(pendingBBox.count)
        for (i, item) in pendingBBox.enumerated() {
            pendingIdx[ObjectIdentifier(item.node)] = i
        }
        var state = Array(repeating: UInt8(0), count: pendingBBox.count)
        for start in 0..<pendingBBox.count {
            if state[start] == 2 { continue }
            var rstack: [(Int, Bool)] = [(start, false)]
            while let (idx, ready) = rstack.popLast() {
                if state[idx] == 2 { continue }
                let item = pendingBBox[idx]
                if ready {
                    settleTransform(
                        item.node,
                        item.ow,
                        item.oh,
                        item.of,
                        item.orf,
                        item.ou,
                        item.opt,
                        rootAbove.rootVw,
                        rootAbove.rootVh,
                        byId: byId
                    )
                    if item.moveAfter {
                        let placeHere = Above(
                            wide: item.ow,
                            tall: item.oh,
                            font: item.of,
                            rootFont: item.orf,
                            rootVw: rootAbove.rootVw,
                            rootVh: rootAbove.rootVh,
                            unit: item.ou
                        )
                        moveToPlace(item.node, placeHere)
                    }
                    state[idx] = 2
                    continue
                }
                state[idx] = 1
                rstack.append((idx, true))
                var seen: Set<ObjectIdentifier> = [ObjectIdentifier(item.node)]
                var scan: [XMLElement] = []
                if cssSame(item.node.tag, "use") {
                    if let tid = useHrefIdBytes(item.node), let t = byId[tid] {
                        scan.append(t)
                    }
                } else {
                    for c in elements(item.node).reversed() { scan.append(c) }
                }
                while let cur = scan.popLast() {
                    let cid = ObjectIdentifier(cur)
                    if !seen.insert(cid).inserted { continue }
                    if flattenNonVisualTags.contains(cur.tag) || cssSame(cur.tag, "symbol") { continue }
                    if let disp = cur.said("display"), cssSame(cssAsciiLower(trimSvgWs(disp)), "none") { continue }
                    if let dep = pendingIdx[cid], state[dep] == 0 {
                        rstack.append((dep, false))
                    }
                    if cssSame(cur.tag, "use") {
                        if let tid = useHrefIdBytes(cur), let t = byId[tid] {
                            scan.append(t)
                        }
                    } else if !shapeTags.contains(cur.tag) {
                        for c in elements(cur).reversed() { scan.append(c) }
                    }
                }
            }
        }
    }
}

private let black = "rgb(0,0,0)"

private let lineName = "text-decoration"

/// The line words of `own` drawn over those of `above`: a line that an element says
/// stays under every letter inside it, whatever is said there (CSS Text Decoration 3,
/// 2.1: "propagated"), so `none` takes nothing away. Twin of Rust's `add_lines`.
private func addLines(_ above: String?, _ own: String) -> String {
    func words(_ s: String) -> [String] { s.split(separator: " ").map(String.init).filter { $0 != "none" } }
    let has = words(above ?? ""), says = words(own)
    if has.isEmpty { return own }
    if says.allSatisfy(has.contains) { return has.joined(separator: " ") }
    return Set(has + says).sorted().joined(separator: " ")
}

/// The lines this value says, `none` where it says none or nothing readable.
private func linesSaid(_ raw: String?) -> String {
    raw.flatMap { normalizeCssPresentationValue(lineName, trimSvgWs($0), allowCssWide: false, isCss: false) } ?? "none"
}

/// What a range of another program's text says of a line, as a range says it here, in
/// place of the text's: its own with all of those round it, or nothing. Twin of Rust's
/// `say_lines`.
private func sayLines(_ says: inout [String: String], _ here: Above) {
    guard let own = says.removeValue(forKey: lineName), linesSaid(own) != "none" else { return }
    says[lineName] = here.named[lineName]
}

/// Take what this node says over what is above it, each value made plain.
private func takeNamed(_ node: XMLElement, _ here: inout Above) {
    if let v = plainSize(node, here.font, here.rootFont, here.rootVw, here.rootVh) { here.font = v }
    let parentKeep = here.keepSpaces
    let parentDropWs = here.dropWsOnly
    let tagWs = node.tag
    if tagWs == "text" || tagWs == "tspan" || tagWs == "textPath" {
        here.inText = true
    }
    switch node.said("xml:space") {
    case "preserve":
        here.keepSpaces = true
        here.dropWsOnly = false
    case "default":
        here.keepSpaces = false
        here.dropWsOnly = false
    default: break
    }
    let allowCssWs = tagWs == "text" || tagWs == "tspan" || tagWs == "textPath" || (tagWs == "a" && here.inText)
    if allowCssWs, let ws = node.said("white-space") {
        switch cssAsciiLower(trimSvgWs(ws)) {
        case "pre":
            here.keepSpaces = true
            here.dropWsOnly = false
        case "pre-wrap", "break-spaces":
            here.keepSpaces = true
            here.dropWsOnly = true
        case "normal", "nowrap", "pre-line", "initial":
            here.keepSpaces = false
            here.dropWsOnly = false
        case "inherit", "unset", "revert":
            here.keepSpaces = parentKeep
            here.dropWsOnly = parentDropWs
        default: break
        }
    }
    if let vis = node.said("visibility") {
        switch cssAsciiLower(trimSvgWs(vis)) {
        case "hidden", "collapse": here.hidden = true
        case "visible", "initial": here.hidden = false
        default: break
        }
    }
    if let rawCr = node.said("clip-rule") {
        let crLow = cssAsciiLower(trimSvgWs(rawCr))
        if cssSame(crLow, "evenodd") {
            here.clipRuleEvenOdd = true
        } else if cssSame(crLow, "nonzero") || cssSame(crLow, "initial") {
            here.clipRuleEvenOdd = false
        }
    }
    // The CSS step has said it as an attribute; a style is asked only where that step did not run.
    if allowCssWs, node.said("white-space") == nil, let style = node.said("style") {
        for decl in style.split(separator: ";") {
            guard let colon = decl.firstIndex(of: ":") else { continue }
            let prop = cssAsciiLower(trimSvgWs(String(decl[..<colon])))
            guard prop == "white-space" else { continue }
            let v = cssAsciiLower(trimSvgWs(String(decl[decl.index(after: colon)...])))
            switch v {
            case "pre":
                here.keepSpaces = true
                here.dropWsOnly = false
            case "pre-wrap", "break-spaces":
                here.keepSpaces = true
                here.dropWsOnly = true
            case "normal", "nowrap", "pre-line", "initial":
                here.keepSpaces = false
                here.dropWsOnly = false
            case "inherit", "unset", "revert":
                here.keepSpaces = parentKeep
                here.dropWsOnly = parentDropWs
            default: break
            }
        }
    }
    let (font, rootFont, rootVw, rootVh) = (here.font, here.rootFont, here.rootVw, here.rootVh)
    for p in ["opacity", "fill-opacity", "stroke-opacity"] {
        if let rawOp = node.said(p) {
            let opS = trimSvgWs(rawOp)
            if !["inherit", "unset", "revert", "initial"].contains(cssAsciiLower(opS)) {
                if let v = parseCssAlpha(opS) {
                    let clamped = min(max(v, 0.0), 1.0)
                    if clamped != v || parseSvgNumberStrict(opS) == nil {
                        node.say(p, fmtFull(clamped))
                    }
                } else {
                    node.say(p, nil)
                }
            }
        }
    }
    remakeKeepPct(node, "stroke-width", font, rootFont, rootVw, rootVh, nonNegative: true)
    remakeNonNegative(node, "stroke-miterlimit") { s in
        if isCssCalc(s) {
            return parseCssNumber(s).map { max(1.0, $0) }
        }
        return parseSvgNumberStrict(s)
    }
    remakeKeepPct(node, "stroke-dashoffset", font, rootFont, rootVw, rootVh, nonNegative: false)
    if let rawDa = node.said("stroke-dasharray") {
        let daS = trimSvgWs(rawDa)
        let daLow = cssAsciiLower(daS)
        if !["inherit", "unset", "revert", "initial", "none"].contains(daLow) {
            if let words = splitCommaWsp(daS), !words.isEmpty {
                var changed = false
                var each: [String] = []
                var valid = true
                for word in words {
                    if word.hasSuffix("%") {
                        let num = String(word.dropLast())
                        guard let v = parseSvgNumberStrict(num), v >= 0 else { valid = false; break }
                        each.append(word)
                    } else if isCssCalc(word) && word.contains("%") {
                        guard evalCssCalc(word, mode: .length, whole: 100.0, font: font, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh, allowUnitless: true, allowPct: true, pctAsNumber: false) != nil else { valid = false; break }
                        each.append(word)
                    } else {
                        guard let v = lengthVp(word, .nan, font, rootFont, rootVw, rootVh, clampNonNeg: true), v >= 0 else { valid = false; break }
                        if word.contains(where: { $0.isASCII && $0.isLetter }) { changed = true }
                        each.append(fmtFull(v))
                    }
                }
                if valid {
                    if changed {
                        node.say("stroke-dasharray", each.joined(separator: " "))
                    }
                } else {
                    node.say("stroke-dasharray", nil)
                }
            } else {
                node.say("stroke-dasharray", nil)
            }
        }
    }
    if let rawBs = node.said("baseline-shift") {
        node.say("baseline-shift", normalizeCssPresentationValue("baseline-shift", rawBs, allowCssWide: false, isCss: false))
    }
    if let rawFw = node.said("font-weight") {
        let fwS = trimSvgWs(rawFw)
        let fwLow = cssAsciiLower(fwS)
        if isCssCalc(fwS) {
            node.say("font-weight", parseCssFontWeightNum(fwS))
        } else if fwLow == "bolder" || fwLow == "lighter" {
            let parentFw = trimSvgWs(here.named["font-weight"] ?? "normal")
            let pLow = cssAsciiLower(parentFw)
            let pw: Double
            if pLow == "bold" {
                pw = 700.0
            } else if pLow == "normal" || pLow.isEmpty {
                pw = 400.0
            } else if let v = parseSvgNumberStrict(parentFw), v.isFinite {
                pw = v
            } else {
                pw = 400.0
            }
            let resFw: String
            if fwLow == "bolder" {
                if pw < 350.0 {
                    resFw = "400"
                } else if pw < 550.0 {
                    resFw = "700"
                } else if pw < 900.0 {
                    resFw = "900"
                } else {
                    resFw = parentFw
                }
            } else if pw < 100.0 {
                resFw = parentFw
            } else if pw < 550.0 {
                resFw = "100"
            } else if pw < 750.0 {
                resFw = "400"
            } else {
                resFw = "700"
            }
            node.say("font-weight", resFw)
        }
    }
    if let rawAb = node.said("alignment-baseline") {
        let abLow = cssAsciiLower(trimSvgWs(rawAb))
        if cssSame(abLow, "inherit") {
            // Keep parent's computed alignment-baseline.
        } else if cssSame(abLow, "auto") || cssSame(abLow, "baseline")
            || cssSame(abLow, "initial") || cssSame(abLow, "unset") || cssSame(abLow, "revert") {
            here.ab = nil
        } else if let normAb = normalizeCssPresentationValue("alignment-baseline", rawAb, allowCssWide: false, isCss: false),
                  !cssSame(normAb, "auto") && !cssSame(normAb, "baseline") {
            here.ab = normAb
        } else {
            here.ab = nil
        }
    } else {
        here.ab = nil
    }
    for p in paintNames + fontNames + ["color"] {
        guard let v = node.said(p).map(trimSvgWs) else { continue }
        let low = cssAsciiLower(v)
        switch low {
        case "inherit", "unset", "revert": break
        case "initial": if p != lineName { here.named[p] = nil }
        default:
            if p == "color" {
                if low != "currentcolor", isValidSvgColorValue(v) {
                    if colorUsesCurrentColor(v) {
                        here.named[p] = resolveColorCurrentColor(v, here.named["color"] ?? black)
                    } else {
                        here.named[p] = v
                    }
                }
            } else if let norm = normalizeCssPresentationValue(p, v, allowCssWide: false, isCss: false) {
                here.named[p] = p == lineName ? addLines(here.named[p], norm) : norm
            }
        }
    }
    if let rawLs = node.said("letter-spacing") {
        let t = trimSvgWs(rawLs)
        let low = cssAsciiLower(t)
        switch low {
        case "inherit", "unset", "revert": break
        case "normal", "initial": here.ls = .normal
        default:
            if t.hasSuffix("%") {
                if let pct = parseSvgNumberStrict(String(t.dropLast())) {
                    here.ls = pct != 0 ? .pct(pct) : .normal
                }
            } else if let px = lengthVp(t, here.font, here.font, here.rootFont, here.rootVw, here.rootVh) {
                here.ls = px != 0 ? .px(px) : .normal
            }
        }
    }
}

/// The size of a node's letters inside `parent`'s, whose own size may not be known (NaN).
func ownSize(_ node: XMLElement, _ parent: Double, _ rootFont: Double, _ rootVw: Double = 300.0, _ rootVh: Double = 150.0) -> Double {
    node.said("font-size").flatMap { fontSizeVp($0, parent, rootFont, rootVw, rootVh) } ?? parent
}

/// Resolve non-% length units on `prop` at this node while leaving valid `%`
/// tokens intact so inherited percentages resolve against each painted
/// element's own viewport diagonal (Row 724).
private func remakeKeepPct(_ node: XMLElement, _ prop: String, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double, nonNegative: Bool) {
    if let raw = node.said(prop) {
        let s = trimSvgWs(raw)
        if ["inherit", "unset", "revert", "initial"].contains(cssAsciiLower(s)) { return }
        if s.hasSuffix("%") {
            let num = String(s.dropLast())
            if let v = parseSvgNumberStrict(num), !nonNegative || v >= 0 {
                return
            }
            node.say(prop, nil)
            return
        }
        if isCssCalc(s) && s.contains("%") {
            if evalCssCalc(s, mode: .length, whole: 100.0, font: font, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh, allowUnitless: true, allowPct: true, pctAsNumber: false) == nil {
                node.say(prop, nil)
            }
            return
        }
    }
    if nonNegative {
        remakeNonNegative(node, prop) { lengthVp($0, .nan, font, rootFont, rootVw, rootVh, clampNonNeg: true) }
    } else {
        remake(node, prop) { lengthVp($0, .nan, font, rootFont, rootVw, rootVh, clampNonNeg: false) }
    }
}

/// Resolve viewport-% tokens on stroke-width / stroke-dashoffset /
/// stroke-dasharray against the painted element's own viewport `diagonal`
/// (Row 724). Non-% values pass through unchanged.
private func resolveStrokePct(_ prop: String, _ val: String, _ diagonal: Double, _ font: Double = 16.0, _ rootFont: Double = 16.0, _ rootVw: Double = 300.0, _ rootVh: Double = 150.0) -> String {
    guard diagonal.isFinite, val.contains("%"),
          prop == "stroke-width" || prop == "stroke-dashoffset" || prop == "stroke-dasharray"
    else { return val }
    let nonNeg = prop != "stroke-dashoffset"
    if prop == "stroke-dasharray" {
        guard let toks = splitCommaWsp(val), !toks.isEmpty else { return val }
        var out: [String] = []
        out.reserveCapacity(toks.count)
        for t in toks {
            if t.contains("%") {
                guard let v = lengthVp(t, diagonal, font, rootFont, rootVw, rootVh, clampNonNeg: true) else { return val }
                out.append(fmtFull(v))
            } else {
                out.append(t)
            }
        }
        return out.joined(separator: " ")
    }
    return lengthVp(val, diagonal, font, rootFont, rootVw, rootVh, clampNonNeg: nonNeg).map(fmtFull) ?? val
}

/// What a container of deep groups hands down when it is opened: a length that goes
/// by the size of its letters, `font`, is a number, for the child may have letters of
/// another size. Where `font` is not known (NaN) the words stay. Viewport-% tokens
/// in `stroke-dasharray` stay as `%` while sibling length tokens (`1em 20%`) still
/// settle against `font` (Row 724). Mirrors Rust `foreign::carried`.
func carriedLength(_ attr: String, _ raw: String, _ font: Double, _ rootFont: Double, _ rootVw: Double = 300.0, _ rootVh: Double = 150.0) -> String {
    let words = splitCommaWsp(raw) ?? []
    if attr == "stroke-dasharray" {
        if words.isEmpty || words.allSatisfy({ parseSvgNumberStrict($0) != nil || $0.hasSuffix("%") }) {
            return raw
        }
        var out: [String] = []
        out.reserveCapacity(words.count)
        for w in words {
            if w.hasSuffix("%") {
                let num = String(w.dropLast())
                guard let v = parseSvgNumberStrict(num), v >= 0 else { return raw }
                out.append(w)
            } else if isCssCalc(w) && w.contains("%") {
                out.append(w)
            } else {
                guard let v = lengthVp(w, .nan, font, rootFont, rootVw, rootVh, clampNonNeg: true) else { return raw }
                out.append(fmtFull(v))
            }
        }
        return out.joined(separator: " ")
    }
    if words.allSatisfy({ parseSvgNumberStrict($0) != nil }) { return raw }
    let sizes: [Double?]
    switch attr {
    case "font-size": sizes = [font.isFinite ? font : nil]
    case "stroke-width", "stroke-dashoffset", "letter-spacing":
        if isCssCalc(raw) && raw.contains("%") { return raw }
        sizes = [lengthVp(raw, .nan, font, rootFont, rootVw, rootVh, clampNonNeg: attr == "stroke-width")]
    default: return raw
    }
    return sizes.contains { $0 == nil } ? raw : sizes.compactMap { $0.map(fmtFull) }.joined(separator: " ")
}

/// Make the size of a node's letters a number, inside `parent`'s.
private func plainSize(_ node: XMLElement, _ parent: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double) -> Double? {
    guard let s = node.said("font-size").map(trimSvgWs) else { return nil }
    let v = fontSizeVp(s, parent, rootFont, rootVw, rootVh)
    node.say("font-size", v.map { parseSvgNumberStrict(s) == nil ? fmtFull($0) : s })
    return v
}

/// Where a gradient or a mask stands, all of it, as numbers: parts of the box, or lengths
/// on the page it is written in, where a percentage is a part of that page. A unit is a
/// unit on the box too (`.5px` is half of it). What can not be read is as if it were not
/// said. Mirrors Rust `settle_place`.
private func settlePlace(_ node: XMLElement, _ tag: String, _ here: Above) {
    let byPage = node.said(tag == "mask" ? "maskUnits" : "gradientUnits") == "userSpaceOnUse"
    let wide = byPage ? here.wide : 1, tall = byPage ? here.tall : 1
    let round = ((wide * wide + tall * tall) / 2).squareRoot()
    let places: [(String, Double, String)]
    switch tag {
    case "mask":
        places = [("x", wide, "-10%"), ("y", tall, "-10%"), ("width", wide, "120%"), ("height", tall, "120%")]
    case "linearGradient":
        places = [("x1", wide, "0%"), ("y1", tall, "0%"), ("x2", wide, "100%"), ("y2", tall, "0%")]
    default:
        places = [("cx", wide, "50%"), ("cy", tall, "50%"), ("r", round, "50%"),
                  ("fx", wide, "50%"), ("fy", tall, "50%"), ("fr", round, "0%")]
    }
    for (p, whole, unsaid) in places {
        let said = node.said(p)
        // The focus is at the middle of the circle unless it is said.
        if said == nil && p.utf8.first == 102 { continue }
        func read(_ s: String) -> Double? { lengthVp(s, whole, here.font, here.rootFont, here.rootVw, here.rootVh) }
        node.say(p, fmtFull(said.flatMap(read) ?? read(unsaid) ?? 0))
    }
}

/// How far along its path a text begins: a length as a number, and a sum with a percentage
/// in it as a percentage, for here both its path and its units are known. With a
/// `pathLength` a length is a part of that. Where no length can be told (a `pathLength` of
/// 0, or none that can be read) the sum is a percentage only if it has no length in it.
/// Mirrors Rust `settle_start_offset`.
private func settleStartOffset(_ tp: XMLElement, _ here: Above) {
    guard let raw = tp.said("startOffset") else { return }
    func read(_ whole: Double) -> Double? { lengthVp(raw, whole, here.font, here.rootFont, here.rootVw, here.rootVh) }
    if !raw.utf8.contains(37) {
        if let v = read(0) { tp.say("startOffset", fmtFull(v)) }
        return
    }
    guard isCssCalc(raw) else { return }
    var whole = tp.said(textPathPathLengthAttr).map { parseSvgNumberStrict(trimSvgWs($0)) ?? 0 } ?? -1
    if whole < 0 { whole = pathLength(textPathCommands(tp)) / here.unit }
    if !(whole > 0 && whole.isFinite) {
        if let v = read(0), v != 0 {
            tp.say("startOffset", fmtFull(v))
            return
        }
        whole = 1
    }
    guard let v = read(whole) else { return }
    let share = v / whole * 100
    tp.say("startOffset", share.isFinite ? fmtFull(share) + "%" : fmtFull(v))
}

/// The path that a `<textPath>` runs along, with the `transform` of the path it names.
func textPathCommands(_ node: XMLElement) -> [PathCommand] {
    let d = parsePathD(node.said("path") ?? node.said("d") ?? "")
    guard !d.isEmpty, let tf = node.said(textPathTransformAttr).flatMap({ parseTransformString($0, scaleLengths: true) }),
          [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f].allSatisfy(\.isFinite) else { return d }
    return mapPathCommands(d, tf)
}

/// Give each gradient what its `href` hands down while an `em` is still an `em`: it goes by
/// the letters of the gradient that paints, not of the one that said it. Mirrors Rust
/// `settle_gradient_hrefs`.
private func settleGradientHrefs(_ root: XMLElement) {
    var found: [String: StdGradientDef] = [:]
    collectStdGradients(root, into: &found)
    if found.isEmpty { return }
    resolveStdGradientHrefs(&found)
    var stack = [root]
    while let node = stack.popLast() {
        if node.tag == "linearGradient" || node.tag == "radialGradient",
           let def = node.said("id").flatMap({ found[$0] }) {
            for k in stdGradientInherited where node.said(k) == nil {
                if let v = def.attrs[k] { node.say(k, v) }
            }
        }
        stack.append(contentsOf: elements(node))
    }
}

private func remake(_ node: XMLElement, _ p: String, _ read: (String) -> Double?) {
    remakeChecked(node, p, nonNegative: false, read)
}

private func remakeNonNegative(_ node: XMLElement, _ p: String, _ read: (String) -> Double?) {
    remakeChecked(node, p, nonNegative: true, read)
}

private func remakeChecked(_ node: XMLElement, _ p: String, nonNegative: Bool, _ read: (String) -> Double?) {
    guard let s = node.said(p).map(trimSvgWs),
          !["inherit", "unset", "revert", "initial"].contains(cssAsciiLower(s)) else { return }
    if let plain = parseSvgNumberStrict(s) {
        if nonNegative && plain < 0 { node.say(p, nil) }
        return
    }
    if let v = read(s), !nonNegative || v >= 0 {
        node.say(p, fmtFull(v))
    } else {
        node.say(p, nil)
    }
}

/// Every length a shape is placed by, in user units.
private func plainLengths(_ node: XMLElement, _ here: Above) {
    for p in ["x", "cx", "x1", "x2"] { remake(node, p) { lengthVp($0, here.wide, here.font, here.rootFont, here.rootVw, here.rootVh, clampNonNeg: false) } }
    for p in ["width", "rx"] { remake(node, p) { lengthVp($0, here.wide, here.font, here.rootFont, here.rootVw, here.rootVh, clampNonNeg: true) } }
    for p in ["y", "cy", "y1", "y2"] { remake(node, p) { lengthVp($0, here.tall, here.font, here.rootFont, here.rootVw, here.rootVh, clampNonNeg: false) } }
    for p in ["height", "ry"] { remake(node, p) { lengthVp($0, here.tall, here.font, here.rootFont, here.rootVw, here.rootVh, clampNonNeg: true) } }
    remake(node, "r") { lengthVp($0, here.diagonal, here.font, here.rootFont, here.rootVw, here.rootVh, clampNonNeg: true) }
}

/// A rectangle or ellipse that names one radius (or `auto` or a negative
/// value for the other) has both (SVG 2 §10.3/§10.5, Row 591b).
private func bothCorners(_ node: XMLElement) {
    for p in ["rx", "ry"] {
        if let s = node.said(p), let v = parseSvgNumber(s), v < 0 {
            node.removeAttribute(forName: p)
        }
    }
    switch (node.said("rx"), node.said("ry")) {
    case let (v?, nil): node.say("ry", v)
    case let (nil, v?): node.say("rx", v)
    default: break
    }
}

private func resolveColorCurrentColor(_ val: String, _ current: String) -> String {
    let t = trimSvgWs(val)
    if isAsciiOnly(t) && cssAsciiLower(t) == "currentcolor" { return current }
    if !colorUsesCurrentColor(t) { return val }
    let curCss = parseCssColor4Raw(current) ?? c4BlackCss
    if let res = parseCssColor4Raw(t, currentColor: curCss), let formatted = formatCssColor4(res) {
        return formatted
    }
    return val
}

private func paintUsesCurrentColor(_ val: String) -> Bool {
    let t = trimSvgWs(val)
    if let sp = splitPaintUrl(t) {
        return colorUsesCurrentColor(sp.rest)
    }
    return colorUsesCurrentColor(t)
}

private func resolvePaintCurrentColor(_ val: String, _ current: String) -> String {
    let t = trimSvgWs(val)
    if let sp = splitPaintUrl(t) {
        if colorUsesCurrentColor(sp.rest) {
            return "\(sp.head) \(resolveColorCurrentColor(sp.rest, current))"
        }
        return val
    }
    if colorUsesCurrentColor(t) {
        return resolveColorCurrentColor(t, current)
    }
    return val
}

/// Write on a node what it takes from above, for the properties it reads.
private func writeNamed(_ node: XMLElement, _ named: [String: String], _ which: [String], _ diagonal: Double = .nan, _ font: Double = 16.0, _ rootFont: Double = 16.0, _ rootVw: Double = 300.0, _ rootVh: Double = 150.0) {
    let current = named["color"] ?? black
    for p in which {
        guard let v = named[p] else { node.removeAttribute(forName: p); continue }
        node.say(p, paintUsesCurrentColor(v) ? resolvePaintCurrentColor(v, current) : resolveStrokePct(p, v, diagonal, font, rootFont, rootVw, rootVh))
    }
}

private func ellipsePerimeter(_ rx: Double, _ ry: Double) -> Double {
    if rx <= 0.0 || ry <= 0.0 { return 0.0 }
    if abs(rx - ry) <= 1e-12 { return 2.0 * Double.pi * rx }
    let n = 64
    let dt = (Double.pi * 0.5) / Double(n)
    var total = 0.0
    for i in 0..<n {
        let t = (Double(i) + 0.5) * dt
        total += hypot(rx * sin(t), ry * cos(t))
    }
    return 4.0 * total * dt
}

private func cubicArcLength(_ p0: (Double, Double), _ p1: (Double, Double), _ p2: (Double, Double), _ p3: (Double, Double)) -> Double {
    let n = 32
    let dt = 1.0 / Double(n)
    var total = 0.0
    for i in 0..<n {
        let t = (Double(i) + 0.5) * dt
        let mt = 1.0 - t
        let dx = 3.0 * mt * mt * (p1.0 - p0.0) + 6.0 * mt * t * (p2.0 - p1.0) + 3.0 * t * t * (p3.0 - p2.0)
        let dy = 3.0 * mt * mt * (p1.1 - p0.1) + 6.0 * mt * t * (p2.1 - p1.1) + 3.0 * t * t * (p3.1 - p2.1)
        total += hypot(dx, dy)
    }
    return total * dt
}

private func shapePathLengthUserUnits(_ node: XMLElement, _ tag: String, _ unit: Double) -> Double? {
    func get(_ k: String) -> Double {
        guard let s = node.said(k) else { return 0.0 }
        var nums = SvgNumbers(s)
        return nums.nextHere() ?? 0.0
    }
    switch tag {
    case "line":
        return hypot(get("x2") - get("x1"), get("y2") - get("y1"))
    case "rect":
        let w = max(0.0, get("width")), h = max(0.0, get("height"))
        if w <= 0.0 || h <= 0.0 { return 0.0 }
        let rx = min(max(0.0, get("rx")), w * 0.5)
        let ry = min(max(0.0, get("ry")), h * 0.5)
        if rx <= 0.0 || ry <= 0.0 { return 2.0 * (w + h) }
        return 2.0 * (w - 2.0 * rx) + 2.0 * (h - 2.0 * ry) + ellipsePerimeter(rx, ry)
    case "circle":
        return 2.0 * Double.pi * max(0.0, get("r"))
    case "ellipse":
        return ellipsePerimeter(max(0.0, get("rx")), max(0.0, get("ry")))
    case "polyline", "polygon":
        let nums = SvgNumbers(node.said("points") ?? "").pointsList()
        let nPts = nums.count / 2
        if nPts < 2 { return 0.0 }
        var total = 0.0
        for i in 0..<(nPts - 1) {
            total += hypot(nums[2 * (i + 1)] - nums[2 * i], nums[2 * (i + 1) + 1] - nums[2 * i + 1])
        }
        if tag == "polygon" {
            total += hypot(nums[0] - nums[2 * (nPts - 1)], nums[1] - nums[2 * (nPts - 1) + 1])
        }
        return total
    case "path":
        let cmds = parsePathD(node.said("d") ?? "")
        if cmds.isEmpty { return 0.0 }
        let inv = unit > 0.0 ? (1.0 / unit) : 1.0
        let (_, subpaths) = pathFillAndSubpaths(cmds, inv: inv)
        var total = 0.0
        for (segs, _, _, _) in subpaths {
            for seg in segs {
                switch seg {
                case .line(let a, let b):
                    total += hypot(b.0 - a.0, b.1 - a.1)
                case .cubic(let p0, let p1, let p2, let p3):
                    total += cubicArcLength(p0, p1, p2, p3)
                }
            }
        }
        return total
    default:
        return nil
    }
}

/// Scale the dashes by `actualLength / pathLength`. A length of nothing, which is also
/// what one that is no number says, makes the first dash endless: the line is solid.
/// One below nothing counts as not said.
private func settlePathLength(_ node: XMLElement, _ tag: String, _ unit: Double) {
    guard let rawPl = node.said("pathLength") else { return }
    guard let rawDa = node.said("stroke-dasharray") else { return }
    let daTrim = trimSvgWs(rawDa)
    if daTrim.isEmpty || (isAsciiOnly(daTrim) && cssAsciiLower(daTrim) == "none") { return }
    var sPl = trimSvgWs(rawPl)
    if sPl.hasSuffix(",") {
        sPl = trimSvgWs(String(sPl.dropLast()))
    }
    let pl = parseSvgNumberStrict(sPl) ?? 0.0
    if pl == 0.0 {
        node.say("stroke-dasharray", "none")
        return
    }
    if pl < 0.0 { return }
    guard let actual = shapePathLengthUserUnits(node, tag, unit), actual.isFinite, actual > 0.0 else { return }
    let scale = actual / pl
    guard scale.isFinite, scale > 0.0 else { return }
    if let toks = splitCommaWsp(rawDa), !toks.isEmpty {
        var scaled: [String] = []
        scaled.reserveCapacity(toks.count)
        var ok = true
        for t in toks {
            if let v = parseSvgNumberStrict(t) {
                scaled.append(fmtFull(v * scale))
            } else {
                ok = false
                break
            }
        }
        if ok && !scaled.isEmpty {
            node.say("stroke-dasharray", scaled.joined(separator: " "))
        }
    }
    if let rawDo = node.said("stroke-dashoffset"),
       let v = parseSvgNumberStrict(trimSvgWs(rawDo)) {
        node.say("stroke-dashoffset", fmtFull(v * scale))
    }
}

/// SVG `systemLanguage` conditional processing attribute (matches English locale `en` / `en-*`).
func systemLanguageOk(_ node: XMLElement) -> Bool {
    guard let raw = node.said("systemLanguage") else { return true }
    for part in raw.split(separator: ",", omittingEmptySubsequences: false) {
        let tag = cssAsciiLower(trimSvgWs(String(part)))
        if tag == "en" || tag.utf8.starts(with: "en-".utf8) {
            return true
        }
    }
    return false
}

let xhtmlNs = "http://www.w3.org/1999/xhtml"
private let conditionalTags: Set<String> = shapeTags.union([
    "image", "g", "a", "switch", "svg", "symbol", "use", "foreignObject", "text", "tspan", "textPath",
])

/// What a browser asks of an element before it draws it: a language it reads and an
/// extension it knows. Asked of what is drawn alone: a clip, a mask, a gradient, a
/// marker, a pattern and `<defs>` work whatever they say.
func conditionsMet(_ node: XMLElement) -> Bool {
    guard conditionalTags.contains(node.tag) else { return true }
    if let raw = node.said("requiredExtensions") {
        let known = [xhtmlNs, "http://www.w3.org/1998/Math/MathML"]
        let names = splitSvgWs(raw)
        if names.isEmpty || !names.allSatisfy({ n in known.contains { n.utf8.elementsEqual($0.utf8) } }) {
            return false
        }
    }
    return systemLanguageOk(node)
}

/// The child a `<switch>` draws: the first this app can read. What asks for a language
/// or an extension that is not here has been set aside (`setAsideUndrawn`).
func firstDrawn(_ children: [XMLElement]) -> XMLElement? {
    return children.first {
        shapeTags.contains($0.tag) || ["g", "a", "switch", "svg", "use", "text"].contains($0.tag)
    }
}

/// What a browser does not draw waits here, the root's first child, until the uses are opened.
let undrawnTag = "jas-undrawn"
let undrawnAttr = "data-jas-undrawn"

let svgVpClipAttr = "data-jas-vp-clip"
let svgSoftVpClipAttr = "data-jas-soft-vp-clip"
let svgUseWidthAttr = "data-jas-use-w"
let svgUseHeightAttr = "data-jas-use-h"

/// Turn opened `<use>` `<symbol>` copies into `<svg>` or `<g>` after CSS
/// shadow-tree re-resolution, post-order so inner symbols settle before outer
/// ones call `asksItsBox`.
private func boxOpenedSymbols(_ root: XMLElement) {
    var stack: [(XMLElement, Bool)] = [(root, false)]
    while let (node, done) = stack.popLast() {
        if !done {
            stack.append((node, true))
            for child in elements(node).reversed() {
                stack.append((child, false))
            }
            continue
        }
        guard node.said(openedMark) != nil else { continue }
        let kids = elements(node)
        guard kids.count == 1 else { continue }
        let copy = kids[0]
        guard copy.tag == "symbol" else { continue }
        let useW = copy.said(svgUseWidthAttr)
        let useH = copy.said(svgUseHeightAttr)
        let sized = useW != nil || useH != nil || copy.said("width") != nil || copy.said("height") != nil
        let hasBoxAttr = copy.said("viewBox") != nil || copy.said("x") != nil || copy.said("y") != nil
        let cuts = nestedSvgClips(copy)
        let softCut = !hasBoxAttr && !sized && cuts
        // A symbol with a box is a drawing in a drawing, as large as the use
        // says (Row 592a): a `viewBox`, which scales it, or a size that cuts
        // it. A size that does neither is no box: many programs write each
        // letter `width="100%" height="100%"` of a symbol that is `visible`,
        // and that letter is one shape, not a shape in a group.
        let boxed = hasBoxAttr || (sized && (cuts || asksItsBox(copy)))
        copy.name = boxed ? "svg" : "g"
        if softCut { copy.say(svgSoftVpClipAttr, "") }
        if !boxed {
            copy.removeAttribute(forName: svgUseWidthAttr)
            copy.removeAttribute(forName: svgUseHeightAttr)
        }
    }
}

/// Whether something in a symbol is measured by the symbol's own box: a
/// soft-clipped inner symbol, a viewport-dependent percentage, or a nested
/// `<svg>` whose `width` or `height` is missing or not a length.
private func asksItsBox(_ root: XMLElement) -> Bool {
    let nonVpPctAttrs: Set<String> = [
        "fill", "stroke", "opacity", "fill-opacity", "stroke-opacity",
        "stop-color", "stop-opacity", "color", "flood-color", "flood-opacity",
        "lighting-color", "style",
    ]
    var stack = elements(root)
    while let n = stack.popLast() {
        if n.said(svgSoftVpClipAttr) != nil {
            return true
        }
        if (n.attributes ?? []).contains(where: { a in
            guard let k = a.name, !nonVpPctAttrs.contains(k) else { return false }
            return (a.stringValue ?? "").contains("%")
        }) {
            return true
        }
        if n.tag == "svg"
            && [("width", svgUseWidthAttr), ("height", svgUseHeightAttr)].contains(where: { p, up in
                ![up, p].contains(where: { attr in
                    guard let s = n.said(attr),
                          let v = lengthVp(s, 1.0, 16.0, 16.0, 300.0, 150.0, clampNonNeg: true)
                    else { return false }
                    return v >= 0.0
                })
            })
        {
            return true
        }
        stack.append(contentsOf: elements(n))
    }
    return false
}

/// `(align, slices)` for `preserveAspectRatio`; values outside SVG's grammar
/// fall back to `("xMidYMid", false)`.
private func aspectWords(_ said: String?) -> (String, Bool) {
    let aligns = [
        "none",
        "xMinYMin", "xMidYMin", "xMaxYMin",
        "xMinYMid", "xMidYMid", "xMaxYMid",
        "xMinYMax", "xMidYMax", "xMaxYMax",
    ]
    guard let raw = said else { return ("xMidYMid", false) }
    func isWs(_ sc: UnicodeScalar) -> Bool {
        sc == " " || sc == "\t" || sc == "\r" || sc == "\n" || sc == "\u{000C}"
    }
    let scalars = raw.unicodeScalars
    var lo = scalars.startIndex
    while lo < scalars.endIndex && isWs(scalars[lo]) { lo = scalars.index(after: lo) }
    var hi = scalars.endIndex
    while hi > lo {
        let prev = scalars.index(before: hi)
        if isWs(scalars[prev]) { hi = prev } else { break }
    }
    let s = String(scalars[lo..<hi])
    guard let align = aligns.first(where: { s.hasPrefix($0) }) else {
        return ("xMidYMid", false)
    }
    let rest = s.dropFirst(align.count).unicodeScalars
    var rlo = rest.startIndex
    while rlo < rest.endIndex && isWs(rest[rlo]) { rlo = rest.index(after: rlo) }
    switch String(rest[rlo...]) {
    case "", "meet": return (align, false)
    case "slice": return (align, true)
    default: return ("xMidYMid", false)
    }
}

func innerSvgViewport(_ node: XMLElement, parentW: Double, parentH: Double, font: Double, rootFont: Double = 16, rootVw: Double = 300.0, rootVh: Double = 150.0) -> (tf: String?, childW: Double, childH: Double, clip: [Double]?) {
    func side(_ p: String, _ useP: String?, _ whole: Double, _ or: Double) -> Double {
        let clamp = (p == "width" || p == "height")
        for attr in [useP, p].compactMap({ $0 }) {
            if let v = node.said(attr).flatMap({ lengthVp($0, whole, font, rootFont, rootVw, rootVh, clampNonNeg: clamp) }),
               !clamp || v >= 0 {
                return v
            }
        }
        return or
    }
    let (x, y) = (side("x", nil, parentW, 0), side("y", nil, parentH, 0))
    let (w, h) = (side("width", svgUseWidthAttr, parentW, parentW), side("height", svgUseHeightAttr, parentH, parentH))
    var (sx, sy, tx, ty) = (1.0, 1.0, x, y)
    var (cw, ch) = (w, h)
    if let vb = viewBox(node) {
        (sx, sy) = (w / vb[2], h / vb[3])
        let (fit, slices) = aspectWords(node.said("preserveAspectRatio"))
        if fit != "none" {
            let s = slices ? max(sx, sy) : min(sx, sy)
            (sx, sy) = (s, s)
        }
        func share(_ lo: String, _ hi: String) -> Double { fit.contains(lo) ? 0 : fit.contains(hi) ? 1 : 0.5 }
        tx = x - vb[0] * sx + (w - vb[2] * sx) * share("xMin", "xMax")
        ty = y - vb[1] * sy + (h - vb[3] * sy) * share("YMin", "YMax")
        (cw, ch) = (vb[2], vb[3])
    }
    let tf: String? = (sx, sy, tx, ty) != (1, 1, 0, 0)
        ? "matrix(\(fmtFull(sx)),0,0,\(fmtFull(sy)),\(fmtFull(tx)),\(fmtFull(ty)))"
        : nil
    let clip: [Double]? = (w > 0 && h > 0 && sx > 0 && sy > 0)
        ? [(x - tx) / sx, (y - ty) / sy, w / sx, h / sy]
        : nil
    return (tf, cw, ch, clip)
}

/// A drawing in a drawing is a group, moved to its place, scaled so its
/// `viewBox` fits (SVG 1.1 §7.8), and clipped to its viewport edges unless
/// `overflow="visible"` (SVG 1.1 §14.3.3, Row 592a).
private func openInnerDrawing(_ node: XMLElement, _ here: inout Above) {
    let vp = innerSvgViewport(node, parentW: here.wide, parentH: here.tall, font: here.font, rootFont: here.rootFont, rootVw: here.rootVw, rootVh: here.rootVh)
    node.removeAttribute(forName: svgUseWidthAttr)
    node.removeAttribute(forName: svgUseHeightAttr)
    let clips = here.overflowClips
    node.name = "g"
    (here.wide, here.tall) = (vp.childW, vp.childH)
    if let m = vp.tf {
        let outer = node.said("transform").map { $0 + " " } ?? ""
        node.say("transform", "\(outer)\(m)")
    }
    if clips {
        if let c = vp.clip {
            node.say(svgVpClipAttr, "\(fmtFull(c[0])) \(fmtFull(c[1])) \(fmtFull(c[2])) \(fmtFull(c[3]))")
        } else {
            node.say(svgVpClipAttr, "empty")
        }
    } else {
        node.say(svgVpClipAttr, nil)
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
    var dropWsOnly: Bool = false
    var at = Place()
    var font: Double = 16.0
    var hidden: Bool = false
    var ab: String? = nil
    var rotAncestors: [Int] = []
}

/// Where a file puts the first letter after it: at a place, or a step from
/// where the letters before it end.
private struct Place {
    var x: Double?
    var y: Double?
    var dx = 0.0
    var dy = 0.0
    /// Dominant-baseline shift applied to every absolute `y` in the text.
    var dom = 0.0
}

/// Letters from one place on.
private struct PlacedRuns {
    var x: Double
    var y: Double
    var runs: [Run]
}

/// Whether a text is spelled as this app spells one, letters and all. Its words
/// are then taken as they are: the flat text of an old file does not say that
/// its double spaces and its line ends are meant.
private func isOurs(_ node: XMLElement, _ here: Above) -> Bool {
    !here.hidden
        && here.ab == nil
        && here.named["dominant-baseline"] == nil
        && here.named["direction"] == nil
        && (here.named["paint-order"].map({ !cssSame($0, "stroke") }) ?? true)
        && isOurText(node)
}

/// What `isOurs` asks of the text itself. The open notice asks it too, with
/// what stands above the text as it knows it.
func isOurText(_ node: XMLElement) -> Bool {
    if node.said("visibility") != nil || node.said("alignment-baseline") != nil { return false }
    guard paintAndFont.allSatisfy({ node.said($0) != nil }),
          paintsAsWeDo(node),
          node.said("class") == nil,
          node.said("style").map(isOurTextStyle) ?? true else { return false }
    var hasTp = false
    var stack = elements(node)
    while let c = stack.popLast() {
        let t = c.tag
        if t.utf8.elementsEqual("textPath".utf8) {
            hasTp = true
            if c.said("visibility") != nil
                || c.said("dominant-baseline") != nil
                || c.said("alignment-baseline") != nil
                || c.said("baseline-shift") != nil
                || c.said("direction") != nil
                || c.said("text-anchor") != nil {
                return false
            }
            stack.append(contentsOf: elements(c))
        } else if t.utf8.elementsEqual("tspan".utf8) || t.utf8.elementsEqual("a".utf8) {
            if c.said("visibility") != nil
                || c.said("alignment-baseline") != nil
                || c.said("direction") != nil
                || c.said("text-anchor") != nil
                || c.said("dominant-baseline") != nil
                || (t.utf8.elementsEqual("a".utf8) && c.said("baseline-shift") != nil) { return false }
            stack.append(contentsOf: elements(c))
        }
    }
    if hasTp && (node.said("x") != nil || node.said("y") != nil) { return false }
    return isNumber(node, "x", "") && isNumber(node, "y", "") && node.said("dx") == nil && node.said("dy") == nil
        && isNumber(node, "letter-spacing", "em") && isNumber(node, "line-height", "pt")
        && ourTspans(node)
}

/// Whether a text or a tspan says its paint in the form our own writer gives
/// it: no `currentColor`, no word of CSS, no unit.
private func paintsAsWeDo(_ node: XMLElement) -> Bool {
    func ourPaint(_ v: String) -> Bool {
        v == "none"
            || (v.hasPrefix("url(#") && !paintUsesCurrentColor(v))
            || (v.hasPrefix("rgb") && !v.unicodeScalars.contains { $0 == " " || $0 == "%" })
    }
    func dashes(_ v: String) -> Bool {
        v == "none" || v.split(separator: ",", omittingEmptySubsequences: false).allSatisfy { parseSvgNumberStrict(String($0)) != nil }
    }
    func oneOf(_ p: String, _ words: [String]) -> Bool { node.said(p).map { words.contains($0) } ?? true }
    let numbers = ["fill-opacity", "stroke-width", "stroke-opacity", "stroke-miterlimit", "stroke-dashoffset"]
    return ["fill", "stroke"].allSatisfy { node.said($0).map(ourPaint) ?? true }
        && numbers.allSatisfy { isNumber(node, $0, "") }
        && node.said("stroke-dasharray").map(dashes) ?? true
        && oneOf("stroke-linecap", ["butt", "round", "square"])
        && oneOf("stroke-linejoin", ["miter", "round", "bevel"])
}

/// Whether the tspans, a text's own or those along its path, say what they say
/// as this app does (TSPAN.md): one beside the other and none in another, with
/// no `style` but our own `text-transform`, and a stroke's properties only
/// beside a stroke.
private func ourTspans(_ root: XMLElement) -> Bool {
    let held = elements(root).filter { $0.tag == "textPath" }.flatMap { elements($0) }
    return (elements(root) + held).filter { $0.tag == "tspan" }.allSatisfy { c in
        guard isNumber(c, "letter-spacing", "em"), isNumber(c, "line-height", ""),
              isNumber(c, "baseline-shift", "pt") || isNumber(c, "baseline-shift", ""),
              paintsAsWeDo(c), c.said("style").map(isOurTspanStyle) ?? true, c.said("class") == nil else { return false }
        return (c.said("stroke") != nil || !strokePropNames.contains { c.said($0) != nil })
            && !elements(c).contains { $0.tag == "tspan" || $0.tag == "a" }
    }
}

/// Whether a node says nothing for `p`, or a number and then `unit`.
private func isNumber(_ node: XMLElement, _ p: String, _ unit: String) -> Bool {
    node.said(p).map { $0.hasSuffix(unit) && parseSvgNumberStrict(String($0.dropLast(unit.count))) != nil } ?? true
}

/// Half the font height of Helvetica, Times, and Courier in Chrome 159 (40->23, 80->46, 120->69).
private let bsSuperSubRatio: Double = 0.575

private func settleBsPx(_ raw: String?, _ here: Above) -> Double {
    guard let raw else { return 0.0 }
    let s = cssAsciiLower(trimSvgWs(raw))
    switch s {
    case "", "baseline", "initial", "inherit", "unset", "revert": return 0.0
    case "super": return here.font * bsSuperSubRatio
    case "sub": return -here.font * bsSuperSubRatio
    default:
        if let v = lengthVp(s, here.font, here.font, here.rootFont, here.rootVw, here.rootVh), v.isFinite {
            return v
        }
        return 0.0
    }
}

private let svgSpanLookNames: [[UInt8]] = [
    "font-family", "font-size", "font-weight", "font-style",
    "font-variant", "letter-spacing", "line-height",
    "baseline-shift", "text-decoration", "text-transform",
    "text-rendering",
].map { Array($0.utf8) }

private func isSvgTag(_ s: String, _ literal: String) -> Bool {
    s.utf8.elementsEqual(literal.utf8)
}

private func isDisplayNone(_ node: XMLElement) -> Bool {
    guard let disp = node.said("display") else { return false }
    let t = trimSvgWs(disp)
    return isAsciiOnly(t) && cssAsciiLower(t).utf8.elementsEqual("none".utf8)
}

/// Single O(N) iterative pass returning `ObjectIdentifier` for `node` and any
/// visible `<a>` descendant holding a non-display:none `<textPath>` (never
/// entering `<tspan>`).
private func textPathLinksSet(_ node: XMLElement) -> Set<ObjectIdentifier> {
    var linksWithTp: Set<ObjectIdentifier> = []
    var parentOf: [ObjectIdentifier: ObjectIdentifier] = [:]
    var stack: [XMLElement] = [node]
    while let el = stack.popLast() {
        let elId = ObjectIdentifier(el)
        for ch in elements(el) {
            if isDisplayNone(ch) { continue }
            if isSvgTag(ch.tag, "textPath") {
                var cur: ObjectIdentifier? = elId
                while let cid = cur, !linksWithTp.contains(cid) {
                    linksWithTp.insert(cid)
                    cur = parentOf[cid]
                }
            } else if isSvgTag(ch.tag, "a") {
                parentOf[ObjectIdentifier(ch)] = elId
                stack.append(ch)
            }
        }
    }
    return linksWithTp
}

/// Whether a `<text>` holding a `<textPath>` has only one direct visible
/// `<textPath>` and no sibling text, `<tspan>`, or `<a>`.
private func textIsSinglePlainTextPath(_ node: XMLElement) -> Bool {
    var tpCount = 0
    for ch in node.children ?? [] {
        if ch.kind == .text {
            let txt = (ch.stringValue ?? "").replacingOccurrences(of: svgGapMark, with: "")
            if !txt.isEmpty { return false }
        } else if let e = ch as? XMLElement {
            if isDisplayNone(e) { return false }
            if isSvgTag(e.tag, "textPath") {
                tpCount += 1
                if tpCount > 1 { return false }
            } else if isSvgTag(e.tag, "tspan") || isSvgTag(e.tag, "a") {
                return false
            }
        }
    }
    return tpCount == 1
}

private func resolveLineHeightPx(_ raw: String, _ font: Double, _ rootFont: Double, _ rootVw: Double, _ rootVh: Double) -> Double? {
    let s = trimSvgWs(raw)
    if s.isEmpty || cssSame(cssAsciiLower(s), "normal") { return nil }
    if isCssCalc(s) {
        if let num = evalCssCalc(s, mode: .number, whole: 0.0, font: font, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh, allowUnitless: false, allowPct: false, pctAsNumber: false) {
            return max(0.0, num) * font
        }
        if let px = evalCssCalc(s, mode: .length, whole: font, font: font, rootFont: rootFont, rootVw: rootVw, rootVh: rootVh, allowUnitless: false, allowPct: true, pctAsNumber: false) {
            return max(0.0, px)
        }
        return nil
    }
    if let num = parseSvgNumberStrict(s) {
        return num >= 0.0 ? num * font : nil
    }
    if let px = lengthVp(s, font, font, rootFont, rootVw, rootVh), px >= 0.0 {
        return px
    }
    return nil
}

/// What a `<tspan>` or a link says for its letters. A word that takes the value
/// from above says nothing; `initial` says the first value of the property, or
/// nothing where a span of ours has no word for it. A link says its looks alone.
private func spanSays(_ span: XMLElement, link: Bool, ours: Bool) -> [String: String] {
    var says: [String: String] = [:]
    for a in span.attributes ?? [] {
        guard let k = a.name else { continue }
        let v = a.stringValue ?? ""
        let low = cssAsciiLower(trimSvgWs(v))
        if svgSpanLookNames.contains(Array(k.utf8)) {
            if cssSame(low, "initial") {
                if cssSame(k, "font-family") {
                    says[k] = "sans-serif"
                } else if !cssSame(k, "letter-spacing"), !cssSame(k, "line-height"),
                          let row = fromAbove.first(where: { cssSame($0.name, k) }) {
                    says[k] = row.unsaid
                }
            } else if !takes(low) {
                says[k] = v
            }
        } else if link {
            if cssSame(k, "xml:lang"), !takes(low) { says[k] = v }
        } else if ours || !(cssSame(k, "direction") || cssSame(k, "text-anchor") || cssSame(k, "alignment-baseline")) {
            says[k] = v
        }
    }
    return says
}

private func mergeOuterSays(_ says: inout [String: String], _ parentOuter: [String: String]?, _ ours: Bool) {
    guard let parentOuter else { return }
    if ours {
        for (p, v) in parentOuter where says[p] == nil { says[p] = v }
        return
    }
    let pBs = parentOuter["baseline-shift"]
    let cBs = says["baseline-shift"]
    for (p, v) in parentOuter where p != "baseline-shift" && says[p] == nil {
        says[p] = v
    }
    if let pRaw = pBs, let cRaw = cBs {
        if let pv = parseSvgNumberStrict(pRaw), let cv = parseSvgNumberStrict(cRaw) {
            let comb = pv + cv
            if abs(comb) > 1e-6 {
                says["baseline-shift"] = fmtFull(comb)
            } else {
                says.removeValue(forKey: "baseline-shift")
            }
        }
    } else if let pRaw = pBs {
        says["baseline-shift"] = pRaw
    }
}

private func addRunBs(_ r: inout Run, _ deltaUp: Double) {
    if abs(deltaUp) <= 1e-6 || r.text.isEmpty { return }
    if let existing = r.attrs["baseline-shift"] {
        if let cur = parseSvgNumberStrict(existing) {
            let comb = cur + deltaUp
            if abs(comb) > 1e-6 {
                r.attrs["baseline-shift"] = fmtFull(comb)
            } else {
                r.attrs.removeValue(forKey: "baseline-shift")
            }
        }
    } else {
        r.attrs["baseline-shift"] = fmtFull(deltaUp)
        r.bare = false
    }
}

private func applyRunDomBaseline(_ runs: inout [Run], _ baseDomB: String?, _ baseDomDy: Double) {
    for i in runs.indices {
        if runs[i].text.isEmpty { continue }
        let runDomDy: Double
        if let ab = runs[i].ab {
            runDomDy = belowBaseline(ab) * runs[i].font
        } else {
            let ownDom = runs[i].named["dominant-baseline"]
            let runDomB = ownDom.flatMap { $0.utf8.elementsEqual("auto".utf8) ? nil : $0 } ?? baseDomB
            runDomDy = runDomB.map { belowBaseline($0) * runs[i].font } ?? 0.0
        }
        addRunBs(&runs[i], baseDomDy - runDomDy)
    }
}

private func takePartOpacity(_ node: XMLElement, _ here: inout Above) {
    if let rawOp = node.said("opacity"), let v = parseSvgNumberStrict(trimSvgWs(rawOp)), v <= 0.0 {
        here.opZero = true
        node.say("opacity", nil)
    }
}

private func applyTextPathHere(_ path: XMLElement, _ here: inout Above, _ ours: Bool, _ textDomB: String?) -> (Double, String?, Double) {
    path.say(textPathExtraOffsetAttr, nil)
    let tpPrevFont = here.font
    let tpOwnLs = path.said("letter-spacing").map { !takes($0) } ?? false
    let tpOwnLh = path.said("line-height").map { !takes($0) } ?? false
    takeNamed(path, &here)
    if !ours { takePartOpacity(path, &here) }
    let named = here.named.removeValue(forKey: "dominant-baseline")  // its own, or a link's round it
    if (!ours || tpOwnLs || here.font != tpPrevFont) && (here.ls != .normal || here.named["letter-spacing"] != nil) {
        here.named["letter-spacing"] = lsToEm(here.ls, here.font)
    }
    if tpOwnLh, let v = here.named["line-height"] {
        let px = resolveLineHeightPx(v, here.font, here.rootFont, here.rootVw, here.rootVh)
        here.named["line-height"] = px.map { points($0, here) } ?? ""
    }
    settleStartOffset(path, here)
    if ours { return (0.0, nil, 0.0) }
    path.say("alignment-baseline", nil)
    // `auto` is the outer `<text>`'s baseline, whatever a link between them says.
    let domB = named.flatMap { $0.utf8.elementsEqual("auto".utf8) ? nil : $0 } ?? textDomB
    let domBDy = domB.map { belowBaseline($0) * here.font } ?? 0.0
    let tpBsRaw = path.said("baseline-shift")
    path.say("baseline-shift", nil)
    let tpBsPx = settleBsPx(tpBsRaw, here)
    return (-domBDy + tpBsPx, domB, domBDy)
}

private func applyTextPathBaselineShift(_ textNode: XMLElement, _ tpShiftUp: Double, _ tpHere: Above) {
    if abs(tpShiftUp) > 1e-6 {
        let totalUp = settleBsPx(textNode.said("baseline-shift"), tpHere) + tpShiftUp
        if abs(totalUp) > 1e-6 {
            textNode.say("baseline-shift", points(totalUp, tpHere))
        } else {
            textNode.say("baseline-shift", nil)
        }
    }
}

private func applyTextPathRunsOffsets(_ tpNode: XMLElement, _ tpRuns: inout [Run], _ tpX: Double?) {
    var nowDy = 0.0
    for i in tpRuns.indices {
        nowDy += tpRuns[i].at.dy
        addRunBs(&tpRuns[i], -nowDy)
    }
    if let firstLetter = tpRuns.firstIndex(where: { !trimmed($0.text).isEmpty }), firstLetter > 0 {
        if let cut = (1...firstLetter).reversed().first(where: { !tpRuns[$0].text.isEmpty && tpRuns[$0].at.x != nil }) {
            tpRuns.removeFirst(cut)
        }
    }
    if let first = tpRuns.first(where: { !$0.text.isEmpty }) {
        let extraPx = (first.at.x ?? tpX ?? 0.0) + first.at.dx
        if abs(extraPx) > 1e-9 {
            tpNode.say(textPathExtraOffsetAttr, fmtFull(extraPx))
        }
    }
}

/// End point of a `<textPath>`'s path (after its own transform and `side`) in
/// SVG user units: where SVG places words that follow `</textPath>` without
/// `x`/`y`.
private func textPathEndUserUnits(_ tp: XMLElement, _ unit: Double) -> (Double, Double)? {
    var cmds = textPathCommands(tp)
    if cmds.isEmpty { return nil }
    if let side = tp.said("side"), side.utf8.elementsEqual("right".utf8) {
        cmds = reversePathCommands(cmds)
    }
    var cur: (Double, Double)? = nil
    var subStart: (Double, Double)? = nil
    for cmd in cmds {
        switch cmd {
        case .moveTo(let x, let y):
            cur = (x, y)
            subStart = cur
        case .lineTo(let x, let y),
             .curveTo(_, _, _, _, let x, let y),
             .smoothCurveTo(_, _, let x, let y),
             .quadTo(_, _, let x, let y),
             .smoothQuadTo(let x, let y),
             .arcTo(_, _, _, _, _, let x, let y):
            cur = (x, y)
        case .closePath:
            if let s = subStart { cur = s }
        }
    }
    guard let (ex, ey) = cur else { return nil }
    let inv = unit > 0.0 ? (1.0 / unit) : 1.0
    return (ex * inv, ey * inv)
}

private enum TextSegment {
    case text([Run])
    case textPath(node: XMLElement, here: Above, runs: [Run], endPt: (Double, Double)?, tpX: Double?, tpShiftUp: Double, tpDomB: String?, tpDomDy: Double)
}

/// The line of a whole text that the writer said round the ranges with none of
/// their own (`joinRanges`) is the text's again, and those ranges stand beside the
/// others. Anything else is left as it is: a letter outside the ranges, a range that
/// says nothing of a line, two different lines, or a line from outside. Mirrors Rust
/// `take_line_up`.
private func takeLineUp(_ node: XMLElement, _ here: inout Above) {
    let property = lineName
    func hasLetters(_ e: XMLElement) -> Bool {
        (e.children ?? []).contains {
            $0.kind == .text && !($0.stringValue ?? "").replacingOccurrences(of: svgGapMark, with: "").isEmpty
        }
    }
    let only = elements(node)
    let holder = only.count == 1 && only[0].tag == "textPath" && !hasLetters(node) ? only[0] : node
    if hasLetters(holder) || trimSvgWs(here.named[property] ?? "none") != "none" { return }
    var line: String?
    var kids: [XMLElement] = []
    for c in elements(holder) {
        guard c.tag == "tspan", let said = c.said(property) else { return }
        let inner = elements(c)
        if inner.isEmpty || (c.attributes?.count ?? 0) > 1 {
            kids.append(c)
            continue
        }
        guard !hasLetters(c), line == nil || line == said,
              inner.allSatisfy({ $0.tag == "tspan" && $0.said(property) == nil }) else { return }
        line = said
        kids += inner
    }
    guard let line else { return }
    for k in kids { k.detach() }
    holder.setChildren(kids)
    here.named[property] = line
}

private func settleText(_ node: XMLElement, _ above: Above) {
    var here = above
    // Under this app's mark the places are its own and the words the model's,
    // whatever an editor made of the rest of the text.
    let placed = node.said(svgLinesMark) != nil
    node.say(svgLinesMark, nil)
    if placed { takePlacesAway(node) }
    takeLineUp(node, &here)
    let linksWithTp = textPathLinksSet(node)
    let hasTp = linksWithTp.contains(ObjectIdentifier(node))
    // It gives letters a place only there.
    let ours = isOurs(node, here)
        && !hasPlaces(node)
        && (!hasTp || textIsSinglePlainTextPath(node))
    if !ours { node.say("alignment-baseline", nil) }
    here.keepSpaces = here.keepSpaces || ours || placed
    var start = Place()
    var domDy = 0.0
    var textDomB: String? = nil
    if !ours {
        start = takePlace(node, here, start)
        if here.ls != .normal || here.named["letter-spacing"] != nil {
            here.named["letter-spacing"] = lsToEm(here.ls, here.font)
        }
        if let v = here.named["line-height"] {
            let px = resolveLineHeightPx(v, here.font, here.rootFont, here.rootVw, here.rootVh)
            here.named["line-height"] = px.map { points($0, here) } ?? ""
        }
        textDomB = here.named.removeValue(forKey: "dominant-baseline")
    }
    let rawStartX = start.x
    let rawStartDx = start.dx
    let rawStartDy = start.dy
    if let b = textDomB {
        domDy = belowBaseline(b) * here.font
        start.dom = domDy
    }
    let (x, y) = (start.x ?? 0, (start.y ?? 0) + domDy)
    (start.x, start.y) = (nil, nil)
    let origStartDy = start.dy
    var rotLists: [[String]] = []
    let textRot: [String]? = ours ? nil : node.said("rotate").flatMap(parseRotateTokens)
    let hasMultiTextRot = (textRot?.count ?? 0) > 1
    if hasTp && ours {
        let path = elements(node).first { isSvgTag($0.tag, "textPath") }!
        _ = applyTextPathHere(path, &here, true, nil)
        var runs: [Run] = []
        gather(path, nil, here, true, &start, &runs, &rotLists)
        foldSpaces(&runs, placed, true)
        runs.removeAll { $0.bare && $0.text.isEmpty }
        writeText(node, path, here, runs, true)
        return
    }
    var runs: [Run] = []
    if hasTp {
        struct SFrame {
            let pieces: [XMLNode]
            var idx: Int
            let outer: [String: String]?
            let here: Above
            let isRoot: Bool
        }
        func takePieces(_ el: XMLElement) -> [XMLNode] {
            var pieces: [XMLNode] = []
            for child in el.children ?? [] {
                if child.kind == .text {
                    child.detach()
                    if let last = pieces.last, last.kind == .text {
                        last.stringValue = (last.stringValue ?? "") + (child.stringValue ?? "")
                    } else {
                        pieces.append(child)
                    }
                } else if child is XMLElement {
                    pieces.append(child)
                }
            }
            return pieces
        }
        func runHasLetters(_ r: Run) -> Bool {
            !trimmed(r.text).isEmpty || (r.keepSpaces && !r.text.contains("\n"))
        }
        let textFont = here.font
        var keptNonText: [XMLElement] = []
        var segments: [TextSegment] = []
        /// The last run with a letter or a space in it.
        func lastRun() -> Run? {
            for g in segments.reversed() {
                switch g {
                case .text(let rs), .textPath(_, _, let rs, _, _, _, _, _):
                    if let last = rs.last(where: { !$0.text.isEmpty }) { return last }
                }
            }
            return nil
        }
        var curRuns: [Run] = []
        var nxt = start
        var seenLetters = false
        var stack = [SFrame(pieces: takePieces(node), idx: 0, outer: nil, here: here, isRoot: true)]
        while !stack.isEmpty {
            let topIdx = stack.count - 1
            if stack[topIdx].idx >= stack[topIdx].pieces.count {
                stack.removeLast()
                continue
            }
            let child = stack[topIdx].pieces[stack[topIdx].idx]
            stack[topIdx].idx += 1
            let outer = stack[topIdx].outer
            let topHere = stack[topIdx].here
            let isRoot = stack[topIdx].isRoot
            if child.kind == .text {
                let text = (child.stringValue ?? "").replacingOccurrences(of: svgGapMark, with: "")
                if text.isEmpty { continue }
                let letters = !trimmed(text).isEmpty || (topHere.keepSpaces && !text.contains("\n"))
                if letters { seenLetters = true }
                curRuns.append(Run(
                    attrs: outer ?? [:], named: topHere.named, text: text, bare: outer == nil || text.isEmpty,
                    keepSpaces: topHere.keepSpaces, dropWsOnly: topHere.dropWsOnly, at: letters ? nxt : Place(), font: topHere.font,
                    hidden: topHere.hidden || topHere.opZero, ab: topHere.ab
                ))
                if letters { nxt = Place(dom: nxt.dom) }
            } else if let e = child as? XMLElement {
                e.detach()
                if isDisplayNone(e) { continue }
                if isSvgTag(e.tag, "textPath") {
                    if !curRuns.isEmpty {
                        segments.append(.text(curRuns))
                        curRuns = []
                    }
                    var tpHere = topHere
                    var (tpShiftUp, tpDomB, tpDomDy) = applyTextPathHere(e, &tpHere, false, textDomB)
                    if let outerBsRaw = outer?["baseline-shift"], let outerBs = parseSvgNumberStrict(outerBsRaw) {
                        tpShiftUp += outerBs
                    }
                    var tpRuns: [Run] = []
                    let tpX: Double? = seenLetters ? nil : rawStartX
                    var tpPlace = seenLetters ? Place() : Place(x: nil, y: nil, dx: rawStartDx, dy: rawStartDy)
                    gatherWithFont(e, nil, tpHere, tpHere.font, false, &tpPlace, &tpRuns, &rotLists, beforeOut: lastRun())
                    // A last blank with an `x` of its own begins a new place: it is
                    // no part of the line on the path, which would move by it.
                    while tpRuns.count > 1, let last = tpRuns.last,
                          !last.keepSpaces, last.at.x != nil, trimmed(last.text).isEmpty {
                        tpRuns.removeLast()
                    }
                    let endPt = textPathEndUserUnits(e, here.unit)
                    if tpRuns.contains(where: runHasLetters) {  // drawn or not
                        seenLetters = true
                    }
                    segments.append(.textPath(node: e, here: tpHere, runs: tpRuns, endPt: endPt, tpX: tpX, tpShiftUp: tpShiftUp, tpDomB: tpDomB, tpDomDy: tpDomDy))
                    if endPt != nil { nxt = Place(dom: domDy) }
                } else if isSvgTag(e.tag, "a") && linksWithTp.contains(ObjectIdentifier(e)) {
                    var inner = topHere
                    takeNamed(e, &inner)
                    takePartOpacity(e, &inner)
                    tspanSpacing(e, inner, topHere.font, textFont, topHere.ls)
                    var says = spanSays(e, link: true, ours: false)
                    sayLines(&says, inner)
                    let linkHasLooks = !says.isEmpty
                    mergeOuterSays(&says, outer, false)
                    let nextOuter = (linkHasLooks || outer != nil) ? says : nil
                    stack.append(SFrame(pieces: takePieces(e), idx: 0, outer: nextOuter, here: inner, isRoot: false))
                } else if isSvgTag(e.tag, "tspan") || isSvgTag(e.tag, "a") {
                    let prevLen = curRuns.count
                    let tmp = XMLElement(name: "text")
                    tmp.addChild(e)
                    gatherWithFont(tmp, outer, topHere, textFont, false, &nxt, &curRuns, &rotLists, beforeOut: lastRun())
                    if !seenLetters && curRuns[prevLen...].contains(where: runHasLetters) {
                        seenLetters = true
                    }
                } else if isRoot {
                    keptNonText.append(e)
                }
            }
        }
        if !curRuns.isEmpty {
            segments.append(.text(curRuns))
        }

        // Drop missing/empty-path <textPath> before folding when other live
        // content sits beside it, so surrounding spaces fold as if absent.
        let hasLiveOther = segments.contains { s in
            switch s {
            case .text(let rs): return rs.contains { !trimmed($0.text).isEmpty }
            case .textPath(_, _, let rs, let endPt, _, _, _, _):
                return endPt != nil && rs.contains { !$0.text.isEmpty }
            }
        }
        if hasLiveOther {
            segments.removeAll { s in
                if case .textPath(_, _, _, let endPt, _, _, _, _) = s, endPt == nil { return true }
                return false
            }
        }

        foldSpacesSegments(&segments, placed)
        for i in segments.indices {
            switch segments[i] {
            case .text(var rs):
                rs.removeAll { $0.bare && $0.text.isEmpty }
                segments[i] = .text(rs)
            case .textPath(let tpNode, let tpHere, var rs, let endPt, let tpX, let tpShiftUp, let tpDomB, let tpDomDy):
                rs.removeAll { $0.bare && $0.text.isEmpty }
                segments[i] = .textPath(node: tpNode, here: tpHere, runs: rs, endPt: endPt, tpX: tpX, tpShiftUp: tpShiftUp, tpDomB: tpDomB, tpDomDy: tpDomDy)
            }
        }

        let hasNonEmptyOther = segments.contains { s in
            switch s {
            case .text(let rs): return rs.contains { !trimmed($0.text).isEmpty }
            case .textPath(_, _, let rs, let endPt, _, _, _, _):
                return endPt != nil && rs.contains { !$0.text.isEmpty }
            }
        }
        if hasNonEmptyOther {
            var filtered: [TextSegment] = []
            for s in segments {
                switch s {
                case .textPath(_, _, let rs, let endPt, _, _, _, _)
                    where endPt == nil || !rs.contains(where: { !$0.text.isEmpty }):
                    continue
                case .text(let rs):
                    if case .text(var prev) = filtered.last {
                        filtered.removeLast()
                        prev.append(contentsOf: rs)
                        filtered.append(.text(prev))
                    } else {
                        filtered.append(.text(rs))
                    }
                default:
                    filtered.append(s)
                }
            }
            segments = filtered
        }

        let hasRemainingTp = segments.contains {
            if case .textPath = $0 { return true } else { return false }
        }
        segments.removeAll { s in
            switch s {
            case .textPath: return false
            case .text(let rs):
                return rs.isEmpty || (hasRemainingTp && !rs.contains { !trimmed($0.text).isEmpty })
            }
        }

        node.setChildren(nil)
        for k in keptNonText { node.addChild(k) }
        if segments.isEmpty {
            writeText(node, nil, here, [], false)
            return
        }
        if segments.count == 1 {
            switch segments[0] {
            case .textPath(let tpNode, let tpHere, var tpRuns, _, let tpX, let tpShiftUp, let tpDomB, let tpDomDy):
                var rotConsumed = Array(repeating: 0, count: rotLists.count)
                resolveRunRotates(&tpRuns, rotLists, &rotConsumed)
                applyRunDomBaseline(&tpRuns, tpDomB, tpDomDy)
                applyTextPathRunsOffsets(tpNode, &tpRuns, tpX)
                applyTextPathBaselineShift(node, tpShiftUp, tpHere)
                node.addChild(tpNode)
                writeText(node, tpNode, tpHere, tpRuns, false)
                return
            case .text(let rs):
                runs = rs
            }
        } else {
            let each = (node.attributes ?? []).compactMap { a in a.name.map { ($0, a.stringValue ?? "") } }.filter { !groupsKeep.contains($0.0) }
            for (p, _) in each { node.removeAttribute(forName: p) }
            node.name = "g"
            node.setChildren(nil)
            var curX = x
            var curY = y
            var ownY = y
            var appliedStartDy = false
            var afterTp = false
            var rotConsumed = Array(repeating: 0, count: rotLists.count)
            var textRotConsumed = 0
            let segCount = segments.count
            for (si, s) in segments.enumerated() {
                switch s {
                case .text(var segRuns):
                    let keepLastSpace = si + 1 < segCount
                    // Words right behind the path with no `x` of their own go on with its line.
                    var goesOn = false
                    if !afterTp {
                        appliedStartDy = true
                        for r in segRuns {
                            ownY = (r.at.y ?? ownY) + r.at.dy
                        }
                    } else {
                        var firstIdx = segRuns.firstIndex { !$0.text.isEmpty } ?? 0
                        let lettered = segRuns.firstIndex(where: runHasLetters) ?? firstIdx
                        let placedAt = [lettered, firstIdx].first { segRuns[$0].at.x != nil }
                        goesOn = placedAt == nil
                        if let placedAt {
                            segRuns.removeFirst(placedAt)
                            firstIdx = 0
                        }
                        let firstAnchored = goesOn && segRuns[firstIdx].at.y == nil
                        var firstDy = 0.0
                        if firstAnchored {
                            firstDy = segRuns[firstIdx].at.dy
                            segRuns[firstIdx].at.dx = 0.0
                            segRuns[firstIdx].at.dy = 0.0
                        }
                        var ownNow = ownY
                        var onPathChunk = goesOn
                        for ri in segRuns.indices {
                            let rDy = (firstAnchored && ri == firstIdx) ? firstDy : segRuns[ri].at.dy
                            ownNow = (segRuns[ri].at.y ?? ownNow) + rDy
                            if segRuns[ri].at.x != nil {
                                if (onPathChunk || ri == firstIdx) && segRuns[ri].at.y == nil {
                                    segRuns[ri].at.y = ownNow - segRuns[ri].at.dy
                                }
                                onPathChunk = false
                            }
                        }
                        ownY = ownNow
                    }
                    applyRunDomBaseline(&segRuns, textDomB, domDy)
                    var lines = linesOf(
                        segRuns, curX, curY, here.named,
                        keepLastSpace: keepLastSpace,
                        dropFirstAnchor: goesOn
                    )
                    for idx in lines.indices {
                        resolveRunRotates(&lines[idx].runs, rotLists, &rotConsumed)
                    }
                    var segHere = here
                    if !hasMultiTextRot, let pitch = joinLines(&lines, segHere.font, segHere.named) {
                        segHere.named["line-height"] = points(pitch, segHere)
                    }
                    for (li, line) in lines.enumerated() {
                        let t = XMLElement(name: "text")
                        for (p, v) in each { t.say(p, v) }
                        t.say("x", fmtFull(line.x))
                        t.say("y", fmtFull(line.y))
                        if hasMultiTextRot, let tr = textRot {
                            let nCh = line.runs.reduce(0) { $0 + $1.text.unicodeScalars.count }
                            t.say("rotate", sliceRotateTokens(tr, textRotConsumed, nCh))
                            textRotConsumed += nCh
                        }
                        writeText(t, nil, segHere, line.runs, false, dropAnchor: goesOn && li == 0)
                        node.addChild(t)
                    }
                case .textPath(let tpNode, let tpHere, var tpRuns, let endPt, let tpX, let tpShiftUp, let tpDomB, let tpDomDy):
                    if !appliedStartDy {
                        ownY += origStartDy
                        appliedStartDy = true
                    }
                    resolveRunRotates(&tpRuns, rotLists, &rotConsumed)
                    applyRunDomBaseline(&tpRuns, tpDomB, tpDomDy)
                    applyTextPathRunsOffsets(tpNode, &tpRuns, tpX)
                    let t = XMLElement(name: "text")
                    for (p, v) in each { t.say(p, v) }
                    if hasMultiTextRot, let tr = textRot {
                        let nCh = tpRuns.reduce(0) { $0 + $1.text.unicodeScalars.count }
                        t.say("rotate", sliceRotateTokens(tr, textRotConsumed, nCh))
                        textRotConsumed += nCh
                    }
                    applyTextPathBaselineShift(t, tpShiftUp, tpHere)
                    t.addChild(tpNode)
                    writeText(t, tpNode, tpHere, tpRuns, false)
                    node.addChild(t)
                    if let (ex, ey) = endPt {
                        curX = ex
                        curY = ey + domDy
                        afterTp = true
                    }
                }
            }
            for k in keptNonText { node.addChild(k) }
            return
        }
    } else {
        gather(node, nil, here, ours, &start, &runs, &rotLists)
        foldSpaces(&runs, placed, ours)
        runs.removeAll { $0.bare && $0.text.isEmpty }
        if ours { writeText(node, nil, here, runs, true); return }
    }
    applyRunDomBaseline(&runs, textDomB, domDy)
    var lines = linesOf(runs, x, y, here.named)
    var rotConsumed = Array(repeating: 0, count: rotLists.count)
    for idx in lines.indices {
        resolveRunRotates(&lines[idx].runs, rotLists, &rotConsumed)
    }
    if !hasMultiTextRot, let pitch = joinLines(&lines, here.font, here.named) { here.named["line-height"] = points(pitch, here) }
    if lines.count <= 1 {
        let line = lines.first ?? PlacedRuns(x: x, y: y, runs: [])
        node.say("x", fmtFull(line.x))
        node.say("y", fmtFull(line.y))
        writeText(node, nil, here, line.runs, false)
        return
    }
    // Letters in places no one text has are a text for each place.
    let rest = node.children ?? []
    let each = (node.attributes ?? []).compactMap { a in a.name.map { ($0, a.stringValue ?? "") } }.filter { !groupsKeep.contains($0.0) }
    for (p, _) in each { node.removeAttribute(forName: p) }
    node.name = "g"
    node.setChildren(nil)
    var textRotConsumed = 0
    for line in lines {
        let t = XMLElement(name: "text")
        for (p, v) in each { t.say(p, v) }
        t.say("x", fmtFull(line.x))
        t.say("y", fmtFull(line.y))
        if hasMultiTextRot, let tr = textRot {
            let nCh = line.runs.reduce(0) { $0 + $1.text.unicodeScalars.count }
            t.say("rotate", sliceRotateTokens(tr, textRotConsumed, nCh))
            textRotConsumed += nCh
        }
        writeText(t, nil, here, line.runs, false)
        node.addChild(t)
    }
    for c in rest { c.detach(); node.addChild(c) }
}

/// What a text says as an element, and not of its letters.
private let groupsOwn: Set<String> = ["id", "transform", "opacity", "mix-blend-mode", "isolation", "display", "inkscape:label", "jas:locked"]
private let groupsKeep: Set<String> = groupsOwn.union(cssTransformPendingAttrs)
/// Wrapper attributes carried onto the `<g>` when splitting stroke-before-fill (row 812).
private let splitGroupsOwn: Set<String> = ["id", "transform", "opacity", "mix-blend-mode", "isolation", "display", "clip-path", "mask", "inkscape:label", "jas:locked"]

private func hasActiveFillNode(_ node: XMLElement) -> Bool {
    guard let f = node.said("fill") else { return false }
    let low = cssAsciiLower(trimSvgWs(f))
    return !low.isEmpty && !cssSame(low, "none")
}

private func hasActiveStrokeNode(_ node: XMLElement) -> Bool {
    guard let st = node.said("stroke") else { return false }
    let low = cssAsciiLower(trimSvgWs(st))
    if low.isEmpty || cssSame(low, "none") { return false }
    if let sw = node.said("stroke-width"), let v = parseSvgNumberStrict(trimSvgWs(sw)), v <= 0.0 {
        return false
    }
    return true
}

private func applyPaintOrderShape(_ node: XMLElement, local: String, inClip: Bool) {
    let po = node.said("paint-order")
    node.say("paint-order", nil)
    guard !inClip, let po, cssSame(po, "stroke"), !cssSame(local, "line") else { return }
    guard hasActiveFillNode(node), hasActiveStrokeNode(node) else { return }
    let origName = node.name ?? local
    let each = (node.attributes ?? []).compactMap { a in a.name.map { ($0, a.stringValue ?? "") } }.filter { !splitGroupsOwn.contains($0.0) }
    for (p, _) in each { node.removeAttribute(forName: p) }
    let strokeEl = XMLElement(name: origName)
    for (p, v) in each where !cssSame(p, "fill") && !cssSame(p, "fill-opacity") && !cssSame(p, "fill-rule") {
        strokeEl.say(p, v)
    }
    strokeEl.say("fill", "none")
    let fillEl = XMLElement(name: origName)
    for (p, v) in each where !strokePropNames.contains(where: { cssSame($0, p) }) {
        fillEl.say(p, v)
    }
    fillEl.say("stroke", "none")
    node.name = "g"
    node.setChildren([strokeEl, fillEl])
}

private func splitOnePaintOrderText(_ tNode: XMLElement, inClip: Bool) {
    let po = tNode.said("paint-order")
    tNode.say("paint-order", nil)
    var hasFill = hasActiveFillNode(tNode)
    var hasStroke = hasActiveStrokeNode(tNode)
    var stack = elements(tNode)
    while let d = stack.popLast() {
        d.say("paint-order", nil)
        if hasActiveFillNode(d) { hasFill = true }
        if hasActiveStrokeNode(d) { hasStroke = true }
        stack.append(contentsOf: elements(d))
    }
    guard !inClip, let po, cssSame(po, "stroke"), hasFill, hasStroke else { return }
    let strokeT = cloneXmlElement(tNode, stripIds: false)
    let fillT = cloneXmlElement(tNode, stripIds: false)
    for p in splitGroupsOwn {
        strokeT.removeAttribute(forName: p)
        fillT.removeAttribute(forName: p)
    }
    strokeT.say("fill", "none")
    strokeT.say("fill-opacity", nil)
    strokeT.say("fill-rule", nil)
    var sStack = elements(strokeT)
    while let d = sStack.popLast() {
        d.say("fill", nil)
        d.say("fill-opacity", nil)
        d.say("fill-rule", nil)
        sStack.append(contentsOf: elements(d))
    }
    for p in strokePropNames { fillT.say(p, nil) }
    fillT.say("stroke", "none")
    var fStack = elements(fillT)
    while let d = fStack.popLast() {
        for p in strokePropNames { d.say(p, nil) }
        fStack.append(contentsOf: elements(d))
    }
    let keep = (tNode.attributes ?? []).compactMap { a in a.name.map { ($0, a.stringValue ?? "") } }.filter { splitGroupsOwn.contains($0.0) }
    tNode.name = "g"
    tNode.attributes = nil
    for (p, v) in keep { tNode.say(p, v) }
    tNode.setChildren([strokeT, fillT])
}

private func applyPaintOrderText(_ node: XMLElement, inClip: Bool) {
    if cssSame(node.tag, "text") {
        splitOnePaintOrderText(node, inClip: inClip)
    } else {
        node.say("paint-order", nil)
        for ch in elements(node) where cssSame(ch.tag, "text") {
            splitOnePaintOrderText(ch, inClip: inClip)
        }
    }
}

/// A length as this app writes a line height.
private func points(_ v: Double, _ here: Above) -> String { svgFmt(v * here.unit) + "pt" }

/// How far under a text's `y` its baseline is, in its own size. Fonts differ;
/// these are the common ones'.
private func belowBaseline(_ name: String) -> Double {
    guard isAsciiOnly(name) else { return 0 }
    switch name {
    case "middle": return 0.27
    case "central": return 0.35
    case "mathematical": return 0.5
    case "hanging": return 0.75
    case "before-edge", "text-before-edge", "text-top": return 0.9
    case "after-edge", "text-after-edge", "text-bottom", "ideographic": return -0.2
    default: return 0
    }
}

/// Take the place a text or a tspan names off it, over the one `before` it.
private func takePlace(_ node: XMLElement, _ here: Above, _ before: Place) -> Place {
    func read(_ p: String, _ whole: Double) -> Double? {
        guard let s = node.said(p) else { return nil }
        node.say(p, nil)
        // One for each letter: the first letter's is the run's.
        let first = splitCommaWsp(s)?.first
            ?? s.split(whereSeparator: { $0 == "," || isSvgWsChar($0) }).first.map(String.init)
        return first.flatMap { lengthVp($0, whole, here.font, here.rootFont, here.rootVw, here.rootVh) }
    }
    let rdx = read("dx", here.wide)
    let rdy = read("dy", here.tall)
    return Place(x: read("x", here.wide) ?? before.x,
                 y: read("y", here.tall).map { $0 + before.dom } ?? before.y,
                 dx: rdx ?? before.dx,
                 dy: rdy ?? before.dy,
                 dom: before.dom)
}

/// Part the runs wherever the file names a new `x`. A step up or down with no
/// new `x` raises or lowers the letters, as a superscript written that way. A
/// step to the side inside a line is not read: the Windows painter refuses a
/// page that holds one.
private func linesOf(
    _ runs: [Run],
    _ x: Double,
    _ y: Double,
    _ fallbackNamed: [String: String],
    keepLastSpace: Bool = false,
    dropFirstAnchor: Bool = false
) -> [PlacedRuns] {
    var lines: [PlacedRuns] = []
    var now = y
    for run in runs {
        var r = run
        now = (r.at.y ?? now) + r.at.dy
        if r.at.x == nil, let line = lines.last {
            if line.runs.allSatisfy({ $0.text.isEmpty }) {
                lines[lines.count - 1].x += r.at.dx
                lines[lines.count - 1].y = now
            } else {
                let up = line.y - now
                addRunBs(&r, up)
            }
            lines[lines.count - 1].runs.append(r)
        } else {
            lines.append(PlacedRuns(x: (r.at.x ?? x) + r.at.dx, y: now, runs: [r]))
        }
    }
    // Drop lines that hold only collapsible whitespace (e.g. a blank span with
    // its own `x` followed by another placed span, row 824 / row 867).
    lines.removeAll { l in
        !l.runs.allSatisfy { $0.text.isEmpty }
            && l.runs.allSatisfy { $0.text.isEmpty || !$0.keepSpaces && trimmed($0.text).isEmpty }
    }
    // The space between one line and the next is neither's — except the last
    // line immediately before a `<textPath>`, a line followed by another line
    // whose anchor keeps it (row 824), and RTL lines where edge spaces swap
    // sides once `direction="rtl"` is settled to LTR (row 867).
    let lastIdx = lines.count - 1
    // The side of an edge space goes by the direction of the TEXT; a span's own
    // direction moves the line's anchor alone (`visualTextAnchor`).
    let isRtl = fallbackNamed["direction"].map { cssSame($0, "rtl") } ?? false
    for i in lines.indices {
        while lines[i].runs.count > 1,
              let last = lines[i].runs.last, last.text.isEmpty, !(last.keepSpaces && !isRtl) {
            lines[i].runs.removeLast()
        }
        while lines[i].runs.count > 1, isRtl, let first = lines[i].runs.first, first.text.isEmpty {
            lines[i].runs.removeFirst()
        }
        // Trailing blanks from a run with its own `y` on are a chunk of their own
        // that draws nothing: they go, so that they never stick to the chunk
        // before them (row 824 / row 867).
        while let own = lines[i].runs.lastIndex(where: { $0.at.y != nil }), own > 0,
              lines[i].runs[own...].allSatisfy({ trimmed($0.text).isEmpty }) {
            lines[i].runs.removeSubrange(own...)
        }
        let va = visualTextAnchor(lines[i].runs, fallbackNamed)
        // Words right behind a `<textPath>` with no place of their own go on with
        // its line: there is no edge before them, so no space changes sides.
        let goesOn = dropFirstAnchor && i == 0
        if !isRtl || goesOn {
            let keep = i == lastIdx ? keepLastSpace : !goesOn && (cssSame(va, "middle") || cssSame(va, "end"))
            if keep { continue }
            while let last = lines[i].runs.last, !last.keepSpaces {
                var b = Array(last.text.utf8)
                while b.last == 0x20 { b.removeLast() }
                let s = String(decoding: b, as: UTF8.self)
                lines[i].runs[lines[i].runs.count - 1].text = s
                if !s.isEmpty || lines[i].runs.count == 1 { break }
                lines[i].runs.removeLast()
            }
        } else if lines[i].runs.contains(where: { !trimmed($0.text).isEmpty }) {
            // The letter that the line has ends both loops.
            let keepTrail = i == lastIdx || va.isEmpty || cssSame(va, "middle")
            let keepLead = cssSame(va, "middle") || cssSame(va, "end")
            var trail = 0, lead = 0
            while let last = lines[i].runs.last {
                let b = Array(last.text.utf8)
                let n = b.reversed().prefix { $0 == 0x20 }.count
                if keepTrail || last.keepSpaces { trail += n }
                lines[i].runs[lines[i].runs.count - 1].text = String(decoding: b.dropLast(n), as: UTF8.self)
                if n < b.count { break }
                lines[i].runs.removeLast()
            }
            while let first = lines[i].runs.first {
                let b = Array(first.text.utf8)
                let n = b.prefix { $0 == 0x20 }.count
                if keepLead || first.keepSpaces { lead += n }
                lines[i].runs[0].text = String(decoding: b.dropFirst(n), as: UTF8.self)
                if n < b.count { break }
                lines[i].runs.removeFirst()
            }
            if let end = lines[i].runs.indices.last {
                lines[i].runs[0].text = String(repeating: " ", count: trail) + lines[i].runs[0].text
                lines[i].runs[end].text += String(repeating: " ", count: lead)
            }
        }
    }
    return lines
}

/// Lines closer together than this part of their letters' size are letters over
/// letters, and one further on than this many lines is a text of its own. (A
/// file may put two lines a hair apart and the next far down: that many line
/// ends would fill the memory.)
private let closest = 0.25
private let farthest = 10.0

/// Effective visual `text-anchor` (`""`, `"middle"`, or `"end"`) for a text
/// chunk (SVG 2 §11.5): determined by the first non-empty run (or `fallback`),
/// with `direction: rtl` swapping `start` and `end`.
private func visualTextAnchor(_ runs: [Run], _ fallback: [String: String]) -> String {
    let src = runs.first(where: { !$0.text.isEmpty })?.named ?? fallback
    let anchor = src["text-anchor"] ?? ""
    if let dir = src["direction"], cssSame(dir, "rtl") {
        if cssSame(anchor, "end") { return "" }
        if !cssSame(anchor, "middle") { return "end" }
    }
    return (cssSame(anchor, "middle") || cssSame(anchor, "end")) ? anchor : ""
}

/// Lines under one another, evenly apart and in one paint, are one text with
/// line ends in it. Answers the distance from one to the next.
private func joinLines(_ lines: inout [PlacedRuns], _ font: Double, _ fallbackNamed: [String: String]) -> Double? {
    guard lines.count >= 2 else { return nil }
    let firstAnchor = visualTextAnchor(lines[0].runs, fallbackNamed)
    guard lines.dropFirst().allSatisfy({ cssSame(visualTextAnchor($0.runs, fallbackNamed), firstAnchor) }) else { return nil }
    let steps = zip(lines.dropFirst(), lines).map { $0.y - $1.y }
    guard let pitch = steps.min(), pitch > 0, pitch >= closest * font,
          steps.allSatisfy({ let n = ($0 / pitch).rounded(); return n <= farthest && abs($0 - n * pitch) <= 0.02 * pitch + 0.01 }),
          zip(lines.dropFirst(), lines).allSatisfy({ abs($0.x - $1.x) <= 0.5 }) else { return nil }
    let paints = lines.flatMap(\.runs).filter { !trimmed($0.text).isEmpty }.map { ($0.hidden, paintOf($0.named)) }
    guard paints.allSatisfy({ $0.0 == paints[0].0 && $0.1 == paints[0].1 }) else { return nil }
    var all = lines[0]
    for (next, step) in zip(lines.dropFirst(), steps) {
        if let last = all.runs.indices.last {
            let ends = Int((step / pitch).rounded())
            let has = all.runs[last].text.unicodeScalars.reversed().prefix { $0 == "\n" }.count
            all.runs[last].text += String(repeating: "\n", count: max(0, ends - has))
        }
        all.runs += next.runs
    }
    lines = [all]
    return pitch
}

private let strokePropNames = [
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
]

private let strokeInitialValues: [String: String] = [
    "stroke-width": "1",
    "stroke-opacity": "1",
    "stroke-linecap": "butt",
    "stroke-linejoin": "miter",
    "stroke-miterlimit": "4",
    "stroke-dasharray": "none",
    "stroke-dashoffset": "0",
]

private func fillKey(_ paint: [String: String]) -> [[UInt8]?]? {
    let f = paint["fill"]
    if let f, cssAsciiLower(trimSvgWs(f)) == "none" { return nil }
    return [f.map { Array($0.utf8) }, paint["fill-opacity"].map { Array($0.utf8) }]
}

private func strokeKey(_ paint: [String: String]) -> [String?]? {
    guard let st = paint["stroke"] else { return nil }
    let low = cssAsciiLower(trimSvgWs(st))
    guard low != "none" else { return nil }
    return strokePropNames.map { paint[$0] }
}

/// Write the runs and everything they take from above as this app writes a text.
private func writeText(_ node: XMLElement, _ path: XMLElement?, _ here: Above, _ runs: [Run], _ ours: Bool, dropAnchor: Bool = false) {
    let diagonal = here.diagonal
    var named = here.named
    var runs = runs
    if !ours {
        let dispIsNone = node.said("display").map { isAsciiOnly($0) && cssAsciiLower(trimSvgWs($0)) == "none" } ?? false
        if !dispIsNone {
            let hasNonEmpty = runs.contains { !$0.text.isEmpty }
            let allHidden = !hasNonEmpty ? (here.hidden || here.opZero) : runs.filter { !$0.text.isEmpty }.allSatisfy { $0.hidden }
            if allHidden {
                node.say(cssHiddenMark, "1")
                node.say("display", "none")
            } else if runs.contains(where: { $0.hidden }) {
                let td = named["text-decoration"]
                let pushTd = td.map {
                    let low = cssAsciiLower(trimSvgWs($0))
                    return !low.isEmpty && low != "none"
                } ?? false
                if pushTd {
                    named.removeValue(forKey: "text-decoration")
                    node.say("text-decoration", nil)
                }
                for i in runs.indices {
                    if runs[i].hidden {
                        runs[i].named["fill"] = "none"
                        runs[i].named.removeValue(forKey: "fill-opacity")
                        for p in strokePropNames { runs[i].named.removeValue(forKey: p) }
                        runs[i].named["stroke"] = "none"
                        runs[i].attrs.removeValue(forKey: "text-decoration")
                    } else if pushTd, runs[i].attrs["text-decoration"] == nil, let td {
                        runs[i].attrs["text-decoration"] = td
                        runs[i].bare = false
                    }
                }
            }
        }
    }
    let lined: Bool = {
        guard let td = named["text-decoration"] else { return false }
        return cssAsciiLower(td)
            .split(whereSeparator: { $0 == "," || $0 == " " || $0 == "\t" || $0 == "\n" || $0 == "\r" || $0 == "\u{0C}" })
            .contains { $0 == "underline" || $0 == "overline" || $0 == "line-through" }
    }()
    if !ours && !lined {
        let paints = runs.filter { !trimmed($0.text).isEmpty }.map { paintOf($0.named, diagonal, $0.font, here.rootFont, here.rootVw, here.rootVh) }
        if let first = paints.first {
            if paints.dropFirst().allSatisfy({ $0 == first }) {
                for p in paintNames + ["color"] { named[p] = first[p] }
            } else {
                let fk0 = fillKey(first)
                if paints.dropFirst().allSatisfy({ fillKey($0) == fk0 }) {
                    for p in ["fill", "fill-opacity", "fill-rule"] { named[p] = first[p] }
                }
                let sk0 = strokeKey(first)
                if paints.dropFirst().allSatisfy({ strokeKey($0) == sk0 }) {
                    if sk0 == nil {
                        for p in strokePropNames { named.removeValue(forKey: p) }
                    } else {
                        for p in strokePropNames { named[p] = first[p] }
                    }
                }
            }
        }
    }
    if !ours {
        let nonBlankPo = runs.filter { !$0.hidden && !trimmed($0.text).isEmpty }.map { $0.named["paint-order"] ?? "normal" }
        if let firstPo = nonBlankPo.first, nonBlankPo.dropFirst().allSatisfy({ $0 == firstPo }) {
            if firstPo == "stroke" {
                named["paint-order"] = "stroke"
            } else if named["paint-order"] == "stroke" {
                named["paint-order"] = "normal"
            }
        }
    }
    if named["fill"] == nil { named["fill"] = black }
    if named["stroke"] == nil { named["stroke"] = "none" }
    if !ours {
        let textPaint = paintOf(named, diagonal, here.font, here.rootFont, here.rootVw, here.rootVh)
        let textFk = fillKey(textPaint)
        let textSk = strokeKey(textPaint)
        for i in runs.indices {
            let rp = paintOf(runs[i].named, diagonal, runs[i].font, here.rootFont, here.rootVw, here.rootVh)
            let rFk = fillKey(rp)
            if rFk == textFk {
                runs[i].attrs.removeValue(forKey: "fill")
                runs[i].attrs.removeValue(forKey: "fill-opacity")
            } else {
                if let f = rp["fill"] {
                    runs[i].attrs["fill"] = f
                }
                if let op = rp["fill-opacity"], rFk != nil {
                    runs[i].attrs["fill-opacity"] = op
                } else {
                    runs[i].attrs.removeValue(forKey: "fill-opacity")
                }
                runs[i].bare = false
            }
            let rSk = strokeKey(rp)
            if rSk == textSk {
                for p in strokePropNames { runs[i].attrs.removeValue(forKey: p) }
            } else if rSk == nil {
                for p in strokePropNames { runs[i].attrs.removeValue(forKey: p) }
                runs[i].attrs["stroke"] = "none"
                runs[i].bare = false
            } else {
                for p in strokePropNames {
                    if let v = rp[p] {
                        runs[i].attrs[p] = v
                    } else if textPaint[p] != nil, let initVal = strokeInitialValues[p] {
                        runs[i].attrs[p] = initVal
                    } else {
                        runs[i].attrs.removeValue(forKey: p)
                    }
                }
                runs[i].bare = false
            }
        }
    }
    let holder = path ?? node
    if runs.contains(where: { !$0.bare }) {
        for r in runs {
            let t = XMLElement(name: "tspan", stringValue: r.text)
            for (p, v) in r.attrs { t.say(p, v) }
            holder.addChild(t)
        }
    } else {
        holder.addChild(XMLNode.text(withStringValue: runs.map(\.text).joined()) as! XMLNode)
    }
    if !ours {
        named.removeValue(forKey: "direction")
        let va = dropAnchor ? "" : visualTextAnchor(runs, here.named)
        if !va.isEmpty {
            named["text-anchor"] = va
        } else {
            named.removeValue(forKey: "text-anchor")
        }
    }
    writeNamed(node, named, paintNames, diagonal, here.font, here.rootFont, here.rootVw, here.rootVh)
    writeNamed(node, named, fontNames, .nan, here.font, here.rootFont, here.rootVw, here.rootVh)
}

/// The paint a run of letters is drawn with, `currentColor` settled.
private func paintOf(_ named: [String: String], _ diagonal: Double = .nan, _ font: Double = 16.0, _ rootFont: Double = 16.0, _ rootVw: Double = 300.0, _ rootVh: Double = 150.0) -> [String: String] {
    var paint: [String: String] = [:]
    let current = named["color"] ?? black
    for p in paintNames {
        if let v = named[p] {
            paint[p] = paintUsesCurrentColor(v) ? resolvePaintCurrentColor(v, current) : resolveStrokePct(p, v, diagonal, font, rootFont, rootVw, rootVh)
        }
    }
    if paint["fill"] == nil { paint["fill"] = black }
    return paint
}

/// Take every run of letters out of `node`, in order. `outer` is what the tspan
/// they are in says; `nil` for the text itself. `next` is the place waiting for
/// the next letters.
private func parseRotateTokens(_ raw: String) -> [String]? {
    guard let vals = parseSvgNumberList(raw), !vals.isEmpty else { return nil }
    return vals.map { svgFmt($0) }
}

private func sliceRotateTokens(_ tokens: [String], _ start: Int, _ count: Int) -> String {
    if start >= tokens.count - 1 { return tokens[tokens.count - 1] }
    if count <= 0 { return tokens[start] }
    let end = min(tokens.count, start + count)
    return tokens[start..<end].joined(separator: " ")
}

private func resolveRunRotates(_ runs: inout [Run], _ rotLists: [[String]], _ consumed: inout [Int]) {
    guard !rotLists.isEmpty else { return }
    for i in runs.indices {
        let ancs = runs[i].rotAncestors
        guard !ancs.isEmpty else { continue }
        let n = runs[i].text.unicodeScalars.count
        if n > 0 {
            let active = ancs[ancs.count - 1]
            runs[i].attrs["rotate"] = sliceRotateTokens(rotLists[active], consumed[active], n)
            runs[i].bare = false
            for aid in ancs {
                consumed[aid] += n
            }
        }
    }
}

private func gather(_ root: XMLElement, _ rootOuter: [String: String]?, _ rootHere: Above, _ ours: Bool, _ next: inout Place, _ out: inout [Run], _ rotLists: inout [[String]]) {
    gatherWithFont(root, rootOuter, rootHere, rootHere.font, ours, &next, &out, &rotLists)
}

/// Whether a space that collapses vanishes right behind `text`. Behind a
/// space, a tab or a line end that is kept as it is, it stays (CSS Text 3, 4.1.1).
private func endsInSpace(_ text: String, _ keepSpaces: Bool) -> Bool {
    guard !keepSpaces, let b = text.utf8.last else { return false }
    return b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D
}

private func gatherWithFont(_ root: XMLElement, _ rootOuter: [String: String]?, _ rootHere: Above, _ textFont: Double, _ ours: Bool, _ next: inout Place, _ out: inout [Run], _ rotLists: inout [[String]], beforeOut: Run? = nil) {
    struct GFrame {
        let pieces: [XMLNode]
        var idx: Int
        let outer: [String: String]?
        let here: Above
        let beforeLen: Int
        /// The place that waited for a letter when this span began.
        let placeBefore: Place
        var emitEmpty: Bool
        let saysIfEmpty: [String: String]
        let rotAncestors: [Int]
    }
    func takePieces(_ node: XMLElement) -> [XMLNode] {
        var pieces: [XMLNode] = []
        // Letters a comment splits are one piece, as Rust reads them.
        for child in node.children ?? [] {
            if child.kind == .text {
                child.detach()
                if let last = pieces.last, last.kind == .text {
                    last.stringValue = (last.stringValue ?? "") + (child.stringValue ?? "")
                } else {
                    pieces.append(child)
                }
            } else if child is XMLElement {
                pieces.append(child)
            }
        }
        return pieces
    }
    var afterSpace: Bool = {
        guard let prev = out.last(where: { !$0.text.isEmpty }) ?? beforeOut else { return true }
        return endsInSpace(prev.text, prev.keepSpaces)
    }()
    var stack = [GFrame(
        pieces: takePieces(root), idx: 0, outer: rootOuter, here: rootHere,
        beforeLen: out.count, placeBefore: next, emitEmpty: false, saysIfEmpty: [:], rotAncestors: []
    )]
    while !stack.isEmpty {
        let topIdx = stack.count - 1
        if stack[topIdx].idx >= stack[topIdx].pieces.count {
            let done = stack.removeLast()
            // A span with no letter names no place for the next one.
            if !stack.isEmpty && out.count == done.beforeLen { next = done.placeBefore }
            // An empty tspan of the text's own: a paragraph mark.
            if done.emitEmpty && out.count == done.beforeLen {
                out.append(Run(attrs: done.saysIfEmpty, named: done.here.named, text: "", bare: false, keepSpaces: done.here.keepSpaces, dropWsOnly: done.here.dropWsOnly, font: done.here.font, hidden: done.here.hidden || done.here.opZero))
            }
            continue
        }
        let child = stack[topIdx].pieces[stack[topIdx].idx]
        stack[topIdx].idx += 1
        let outer = stack[topIdx].outer
        let here = stack[topIdx].here
        let topRot = stack[topIdx].rotAncestors
        if child.kind == .text {
            let text = (child.stringValue ?? "").replacingOccurrences(of: svgGapMark, with: "")
            if text.isEmpty { continue }
            if !ours && !here.keepSpaces && afterSpace && trimmed(text).isEmpty {
                // A collapsible blank after a space (or at start) vanishes:
                // it takes no place and emits no empty tspan at any enclosing
                // span frame (row 867).
                for idx in stack.indices { stack[idx].emitEmpty = false }
                continue
            }
            afterSpace = endsInSpace(text, here.keepSpaces)
            // What stays takes the place that waits, a blank too.
            out.append(Run(attrs: outer ?? [:], named: here.named, text: text, bare: outer == nil, keepSpaces: here.keepSpaces,
                           dropWsOnly: here.dropWsOnly, at: next, font: here.font, hidden: here.hidden || here.opZero, ab: ours ? nil : here.ab, rotAncestors: topRot))
            next = Place(dom: next.dom)
        } else if let e = child as? XMLElement {
            if let disp = e.said("display"), isAsciiOnly(disp) && cssAsciiLower(trimSvgWs(disp)) == "none" {
                // Preserve jas's own `<tspan display="none">&#10;</tspan>` line-end marker
                // (SvgLines.swift) when an external editor stripped `jas:lines="placed"`.
                let txt = svgOwnText(e)          // its own letters: a run of white space alone has the gap mark before it
                let hasElemChild = (e.children ?? []).contains { $0 is XMLElement }
                let isLineEndMark = e.tag == "tspan"
                    && (e.attributes?.count ?? 0) == 1
                    && !hasElemChild
                    && !txt.isEmpty
                    && txt.utf8.allSatisfy { $0 == 10 }
                if !isLineEndMark {
                    e.detach()
                    continue
                }
            }
            let link = e.tag == "a"
            guard link || e.tag == "tspan" else { continue }
            e.detach()
            let placeBefore = next
            var inner = here
            takeNamed(e, &inner)
            if !ours {
                takePartOpacity(e, &inner)
                tspanSpacing(e, inner, here.font, textFont, here.ls)
                if !link {
                    next = takePlace(e, inner, next)
                }
            }
            var says = spanSays(e, link: link, ours: ours)
            if !ours { sayLines(&says, inner) }
            var childRot = topRot
            if !ours && !link, let rawRot = says["rotate"], let ownRot = parseRotateTokens(rawRot) {
                let rid = rotLists.count
                rotLists.append(ownRot)
                childRot.append(rid)
            }
            let linkHasLooks = link && !says.isEmpty
            mergeOuterSays(&says, outer, ours)
            let nextOuter = (!link || linkHasLooks || outer != nil) ? says : nil
            let emitEmpty = (outer == nil && !link)
            stack.append(GFrame(
                pieces: takePieces(e), idx: 0, outer: nextOuter, here: inner,
                beforeLen: out.count, placeBefore: placeBefore, emitEmpty: emitEmpty,
                saysIfEmpty: emitEmpty ? says : [:], rotAncestors: childRot
            ))
        }
    }
}

/// A tspan's letter spacing is in em here, its line height a multiple of its
/// size and its shift a number (TSPAN.md); a file may say each in any unit, and
/// a shift in a word.
private func tspanSpacing(_ node: XMLElement, _ here: Above, _ around: Double, _ textFont: Double, _ aroundLs: LetterSpacing) {
    if let v = node.said("letter-spacing") {
        node.say("letter-spacing", nil)
        let low = cssAsciiLower(trimSvgWs(v))
        if low == "normal" || low == "initial" {
            if aroundLs != .normal {
                node.say("letter-spacing", "0em")
            }
        } else if let px = lengthVp(v, here.font, here.font, here.rootFont, here.rootVw, here.rootVh), here.font > 0 {
            node.say("letter-spacing", svgFmt(px / here.font) + "em")
        }
    }
    if node.said("letter-spacing") == nil, here.font > 0 {
        switch here.ls {
        case .px(let px) where here.font != textFont || here.font != around:
            node.say("letter-spacing", svgFmt(px / here.font) + "em")
        case .pct(let pct) where here.font != textFont:
            node.say("letter-spacing", svgFmt(pct / 100.0) + "em")
        default: break
        }
    }
    remake(node, "line-height") {
        guard here.font > 0 else { return nil }
        return resolveLineHeightPx($0, here.font, here.rootFont, here.rootVw, here.rootVh).map { $0 / here.font }
    }
    remake(node, "baseline-shift") {
        switch $0 {
        case "super": return here.font * bsSuperSubRatio
        case "sub": return -here.font * bsSuperSubRatio
        default: return lengthVp($0, here.font, here.font, here.rootFont, here.rootVw, here.rootVh).flatMap { $0 != 0 ? $0 : nil }
        }
    }
}

/// Fold the file's own layout: a run of spaces, tabs and line ends is one
/// space, and none at either end of the text. A run that was all layout is left
/// empty and `bare`, which is to say gone. Where the file says to keep its
/// spaces they are kept, but for the indentation between two tspans; that of a
/// `placed` text is gone already.
private func runHasDecor(_ run: Run) -> Bool {
    guard let td = run.named["text-decoration"] else { return false }
    return cssAsciiLower(td)
        .split(whereSeparator: { $0 == "," || $0 == " " || $0 == "\t" || $0 == "\n" || $0 == "\r" || $0 == "\u{0C}" })
        .contains { $0 == "underline" || $0 == "overline" || $0 == "line-through" }
}

private func foldSpacesRun(
    _ run: inout Run,
    _ alone: Bool,
    _ placed: Bool,
    _ ours: Bool,
    _ hasPlaced: Bool,
    _ isTrailingBareWs: Bool,
    _ afterSpace: inout Bool
) {
    if run.keepSpaces {
        if !ours && run.dropWsOnly && !run.text.isEmpty && trimmed(run.text).isEmpty {
            run.text = ""
        } else if run.bare, !alone, !placed, run.text.contains("\n"), trimmed(run.text).isEmpty {
            if ours || hasPlaced || (isTrailingBareWs && !runHasDecor(run)) {
                run.text = ""
            } else {
                var replaced = String.UnicodeScalarView()
                for c in run.text.unicodeScalars {
                    replaced.append((c == "\n" || c == "\r" || c == "\t") ? " " : c)
                }
                run.text = String(replaced)
            }
        }
        if !run.text.isEmpty { afterSpace = false }
        return
    }
    var folded = String.UnicodeScalarView()
    for c in run.text.unicodeScalars {
        let space = c == " " || c == "\t" || c == "\n" || c == "\r"
        if !(space && afterSpace) { folded.append(space ? " " : c) }
        afterSpace = space
    }
    if folded.isEmpty, !run.text.isEmpty { run.bare = true }
    run.text = String(folded)
}

private func foldSpacesSegments(_ segments: inout [TextSegment], _ placed: Bool) {
    var afterSpace = true
    var total = 0
    var hasPlaced = false
    var lastNonBareWs = -1
    var flatIdx = 0
    for s in segments {
        let rs: [Run]
        switch s {
        case .text(let a), .textPath(_, _, let a, _, _, _, _, _): rs = a
        }
        total += rs.count
        for r in rs {
            if r.at.x != nil || r.at.y != nil || r.at.dy != 0.0 { hasPlaced = true }
            if !(r.bare && r.text.contains("\n") && trimmed(r.text).isEmpty) { lastNonBareWs = flatIdx }
            flatIdx += 1
        }
    }
    let alone = total == 1
    var idx = 0
    for i in segments.indices {
        switch segments[i] {
        case .text(var rs):
            for j in rs.indices {
                foldSpacesRun(&rs[j], alone, placed, false, hasPlaced, idx > lastNonBareWs, &afterSpace)
                idx += 1
            }
            segments[i] = .text(rs)
        case .textPath(let tpNode, let tpHere, var rs, let endPt, let tpX, let tpShiftUp, let tpDomB, let tpDomDy):
            for j in rs.indices {
                foldSpacesRun(&rs[j], alone, placed, false, hasPlaced, idx > lastNonBareWs, &afterSpace)
                idx += 1
            }
            segments[i] = .textPath(node: tpNode, here: tpHere, runs: rs, endPt: endPt, tpX: tpX, tpShiftUp: tpShiftUp, tpDomB: tpDomB, tpDomDy: tpDomDy)
        }
    }
    for i in segments.indices.reversed() {
        switch segments[i] {
        case .text(var rs):
            if let j = rs.lastIndex(where: { !$0.text.isEmpty }) {
                if !rs[j].keepSpaces, rs[j].text.hasSuffix(" ") {
                    rs[j].text.removeLast()
                    if rs[j].text.isEmpty { rs[j].bare = true }
                }
                segments[i] = .text(rs)
                return
            }
        case .textPath(let tpNode, let tpHere, var rs, let endPt, let tpX, let tpShiftUp, let tpDomB, let tpDomDy):
            if let j = rs.lastIndex(where: { !$0.text.isEmpty }) {
                if !rs[j].keepSpaces, rs[j].text.hasSuffix(" ") {
                    rs[j].text.removeLast()
                    if rs[j].text.isEmpty { rs[j].bare = true }
                }
                segments[i] = .textPath(node: tpNode, here: tpHere, runs: rs, endPt: endPt, tpX: tpX, tpShiftUp: tpShiftUp, tpDomB: tpDomB, tpDomDy: tpDomDy)
                return
            }
        }
    }
}

private func foldSpaces(_ runs: inout [Run], _ placed: Bool, _ ours: Bool) {
    var afterSpace = true
    let alone = runs.count == 1
    let hasPlaced = runs.contains { $0.at.x != nil || $0.at.y != nil || $0.at.dy != 0.0 }
    var lastNonBareWs = -1
    for i in runs.indices {
        if !(runs[i].bare && runs[i].text.contains("\n") && trimmed(runs[i].text).isEmpty) {
            lastNonBareWs = i
        }
    }
    for i in runs.indices {
        foldSpacesRun(&runs[i], alone, placed, ours, hasPlaced, i > lastNonBareWs, &afterSpace)
    }
    if let i = runs.lastIndex(where: { !$0.text.isEmpty }), !runs[i].keepSpaces, runs[i].text.hasSuffix(" ") {
        runs[i].text.removeLast()
        if runs[i].text.isEmpty { runs[i].bare = true }
    }
}
