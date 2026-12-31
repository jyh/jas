import Foundation

// What a file keeps of an element beyond its shape and its paint: how it
// blends, whether it is hidden, and the live elements SVG has no word for.
//
// Where SVG can say a thing it is said in SVG's own words, so every other
// program shows it and the same thing is read from their files: a blend mode is
// `mix-blend-mode`, a hidden element is `display="none"`. The rest is in the
// app's own attributes.
//
// A live element another program cannot draw (a concept, a recipe, a live copy
// with a colour of its own) is a group that says what it is and HOLDS THE
// SHAPES IT DRAWS. Another program shows the shapes; this one makes the element
// again from what the group says and does not read them.
//
// Mirrors Rust's `geometry/svg/kept.rs`; the shared vectors are
// `test_fixtures/svg/kept_*.svg`.

// MARK: - Blending and hiding

/// The attributes every kind of element says these in, put right after the
/// tag's name: nothing for an element that is shown and blends normally.
func keptAttrs(_ elem: Element) -> String {
    switch elem.visibility {
    case .invisible: return " display=\"none\""
    case .outline: return " jas:visibility=\"outline\""
    case .preview: return ""
    }
}

/// `out`, its first tag blending/isolating as `elem` does. Both have no attribute
/// in SVG, only a place in `style`, after what is there.
func sayBlend(_ elem: Element, _ out: String, nameEnd: String.Index) -> String {
    let mode = elem.blendMode
    let iso = containerBlendFlags(elem).isolatedBlending
    var parts: [String] = []
    if mode != .normal {
        parts.append("mix-blend-mode: \(mode.rawValue.replacingOccurrences(of: "_", with: "-"))")
    }
    if iso {
        parts.append("isolation: isolate")
    }
    if parts.isEmpty { return out }
    let said = parts.joined(separator: "; ")
    let tagEnd = out.firstIndex(of: ">") ?? out.endIndex
    if let style = out.range(of: " style=\"", range: out.startIndex..<tagEnd),
       let end = out[style.upperBound..<tagEnd].firstIndex(of: "\"") {
        let existing = trimSvgWs(String(out[style.upperBound..<end]))
        let sep = (existing.isEmpty || existing.hasSuffix(";")) ? " " : "; "
        return out[..<end] + sep + said + out[end...]
    }
    return out[..<nameEnd] + " style=\"" + said + "\"" + out[nameEnd...]
}

private func isOurTextTransform(_ v: String) -> Bool {
    if cssSame(v, "none") { return true }
    let toks = splitSvgWs(v)
    if toks.isEmpty || toks.count > 3 { return false }
    var nCase = 0, nFw = 0, nFsk = 0
    for t in toks {
        if cssSame(t, "uppercase") || cssSame(t, "lowercase") || cssSame(t, "capitalize") {
            nCase += 1
            if nCase > 1 { return false }
        } else if cssSame(t, "full-width") {
            nFw += 1
            if nFw > 1 { return false }
        } else if cssSame(t, "full-size-kana") {
            nFsk += 1
            if nFsk > 1 { return false }
        } else {
            return false
        }
    }
    return true
}

/// Whether a `style` is one this app writes on a text: an area text's width and
/// its wrapping, a `text-transform`, and a blend mode, and no more.
func isOurTextStyle(_ style: String) -> Bool {
    style.split(separator: ";").allSatisfy { said in
        let halves = said.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false).map { trimSvgWs(String($0)) }
        let p = halves[0]
        if p.isEmpty || cssSame(p, "inline-size") || cssSame(p, "mix-blend-mode") { return true }
        if cssSame(p, "text-transform") { return halves.count == 2 && isOurTextTransform(halves[1]) }
        return cssSame(p, "white-space") && halves.count == 2 && cssSame(halves[1], "pre-wrap")
    }
}

/// Whether a `style` is one this app writes on a tspan: only `text-transform`.
func isOurTspanStyle(_ style: String) -> Bool {
    var saw = false
    for said in style.split(separator: ";") {
        let halves = said.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false).map { trimSvgWs(String($0)) }
        let p = halves[0]
        if p.isEmpty { continue }
        if !cssSame(p, "text-transform") || halves.count != 2 || !isOurTextTransform(halves[1]) { return false }
        saw = true
    }
    return saw
}

/// `elem` blending and hidden as its node says.
func wearKept(_ node: XMLElement, _ elem: Element) -> Element {
    func says(_ p: String, _ v: String) -> Bool { node.said(p).map(trimSvgWs) == v }
    var out = elem
    if let said = node.said("mix-blend-mode").map(trimSvgWs),
       let mode = BlendMode(rawValue: said.replacingOccurrences(of: "-", with: "_")), mode != .normal {
        out = out.withCommon(blendMode: mode)
    }
    if says("display", "none") { out = out.withVisibility(.invisible) }
    else if says("jas:visibility", "outline") { out = out.withVisibility(.outline) }
    return out
}

// MARK: - Live elements, written

/// What the document being written can look up by name. Nothing outside an
/// export, so an element written alone says what it is and holds no shape it
/// would have to look up.
final class SvgOriginals: ElementResolver, @unchecked Sendable {
    @TaskLocal static var current: SvgOriginals?
    /// True while emitting the static drawn fallback of a Scale Strokes OFF
    /// TransformedElem: inner OFF wrappers emit their drawn geometry alone
    /// without nested hidden source groups. Mirrors Rust `IN_DRAWN_FALLBACK`.
    @TaskLocal static var inDrawnFallback = false
    private let doc: DocResolver?
    /// Those whose copies no `<use>` can say: the hidden ones, wherever they
    /// stand, for the index does not know them all, and the children that keep
    /// a name of their own inside a transformed element.
    let copied: Set<String>
    /// The originals being written, so one that holds its own copy ends.
    var inside: [ElementRef] = []
    init(_ doc: Document?) {
        self.doc = doc.map(DocResolver.init)
        var copied = Set<String>()
        var left: [Element] = (doc?.layers ?? []).map { .layer($0) } + (doc?.symbols ?? [])
        while let e = left.popLast() {
            if e.visibility == .invisible, let id = e.id { copied.insert(id) }
            switch e {
            case .group(let g): left += g.children
            case .layer(let l): left += l.children
            case .live(.compoundShape(let cs)): left += cs.operands
            case .live(.transformed(let t)):
                if childKeepsId(t), let id = t.child.id { copied.insert(id) }
                left.append(t.child)
            default: break
            }
        }
        self.copied = copied
    }
    func resolve(_ id: ElementRef) -> Element? { inside.contains(id) ? nil : doc?.resolve(id) }
    func resolveConcept(_ conceptId: String) -> ConceptDef? { conceptDefFromRegistry(conceptId) }
}

/// What `elem` draws inside the `<g>` that wears its mask: a live copy its
/// original and a scaled shape its child, which `bounds` alone does not follow.
/// Mirrors Rust `kept::drawn_inside` and Python `_drawn_inside`.
func drawnInside(_ elem: Element) -> Element {
    switch elem {
    case .live(.transformed(let t)):
        let child: Element
        if t.scaleStrokes {
            child = drawnUnder(t.child)
        } else if !keepsItsOperation(t.child) {
            child = drawnUnder(mapElementGeometry(t.child, t.matrix))
        } else {
            child = .group(Group(children: [drawnUnder(t.child)], transform: t.matrix))
        }
        return .group(Group(children: [child]))
    case .live(.reference(let r)):
        guard let names = SvgOriginals.current, let drawn = r.drawn(names) else {
            return elem
        }
        names.inside.append(r.target)
        let inner = drawnUnder(drawn)
        names.inside.removeLast()
        return .group(Group(children: [inner]))
    case .group(var g):
        g.children = g.children.map(drawnUnder)
        return .group(g)
    case .layer(var l):
        l.children = l.children.map(drawnUnder)
        return .layer(l)
    default:
        return elem
    }
}

/// `drawnInside(elem)` under the transform that its `<g>` wears.
private func drawnUnder(_ elem: Element) -> Element {
    let inside = drawnInside(elem)
    switch elem {
    case .live(.transformed(let t)):
        let tf: Transform?
        if t.scaleStrokes {
            tf = t.transform.map { $0.multiply(t.matrix) } ?? t.matrix
        } else {
            tf = t.transform
        }
        if case .group(var g) = inside {
            g.transform = tf
            return .group(g)
        }
        return inside
    case .live(.reference(let r)):
        if case .group(var g) = inside {
            g.transform = r.transform
            return .group(g)
        }
        return inside
    case .group, .layer:
        return inside
    default:
        return inside
    }
}

/// The static/mapped element that `t` (with `scaleStrokes == false`) draws for
/// foreign SVG viewers, with its ids cleared so it never collides with the
/// hidden source child. `nil` when `t.child` resolves to nothing (dangling or
/// cyclic live copy, empty evaluated rings). Mirrors Rust `drawn_for_transformed_off`.
private func drawnForTransformedOff(_ t: TransformedElem, _ names: SvgOriginals) -> Element? {
    // What stands for a live copy carries what the copy says of itself, each by
    // its setter, so that no list of fields has to be kept here.
    func standing(_ elem: Element) -> Element {
        let copy = t.child
        return withMask(
            elem.withCommon(opacity: copy.opacity, blendMode: copy.blendMode)
                .withTransformOpt(copy.transform)
                .withLocked(copy.isLocked)
                .withVisibility(copy.visibility)
                .withName(copy.name),
            mask: copy.mask)
    }
    func outline(_ rings: BoolPolygonSet, _ fill: Fill?, _ stroke: Stroke?) -> Element? {
        let d: [PathCommand] = rings.filter { $0.count >= 2 }.flatMap { ring in
            [.moveTo(ring[0].0, ring[0].1)] + ring.dropFirst().map { .lineTo($0.0, $0.1) } + [.closePath]
        }
        if d.isEmpty || (fill == nil && stroke == nil) { return nil }
        return standing(.path(Path(d: d, fill: fill, stroke: stroke, fillRule: FillRule(boolResultFillRule))))
    }
    var visiting = VisitSet()
    let shown: Element?
    switch t.child {
    case .live(.reference(let copy)):
        shown = copy.drawn(names).map { standing(.group(Group(children: [$0]))) }
    case .live(.recorded(let rec)):
        shown = outline(rec.evaluateWith(precision: DEFAULT_PRECISION, resolver: names, visiting: &visiting), rec.fill, rec.stroke)
    case .live(.generated(let gen)):
        shown = outline(gen.evaluateWith(precision: DEFAULT_PRECISION, resolver: names, visiting: &visiting), gen.fill, gen.stroke)
    default:
        shown = t.child
    }
    return shown.map { mapElementGeometry($0, t.matrix).clearingIds() }
}

/// The attribute of a transformed element without an id whose child has one.
/// Files from before it say such an id for the transformed element itself.
/// Mirrors Rust `kept::CHILD_KEEPS_ID`.
let svgChildKeepsId = "data-jas-child-keeps-id"

private func childKeepsId(_ t: TransformedElem) -> Bool { t.id == nil && t.child.id != nil }

/// `svgChildKeepsId` where it is needed.
func childIdAttr(_ t: TransformedElem) -> String { childKeepsId(t) ? " \(svgChildKeepsId)=\"true\"" : "" }

/// Emit a Scale Strokes OFF `TransformedElem` (Row 594): the outer `<g>` holds
/// ONLY the wrapper's own transform `W` (never `M`), the visible mapped child
/// as drawn, and a hidden `<g display="none" data-jas-transformed-source="true">`
/// holding `t.child` intact. Mirrors Rust `kept::transformed_off`.
func transformedOffSvg(_ t: TransformedElem, common: String, indent: String) -> String {
    let names = SvgOriginals.current ?? SvgOriginals(nil)
    let drawnIndent = indent + "  "
    func emitDrawn(_ innerIndent: String) -> String? {
        SvgOriginals.$inDrawnFallback.withValue(true) {
            guard let drawn = drawnForTransformedOff(t, names) else { return nil }
            if case .live(.reference(let copy)) = t.child {
                names.inside.append(copy.target)
                defer { names.inside.removeLast() }
                return elementSvg(drawn, indent: innerIndent)
            }
            return elementSvg(drawn, indent: innerIndent)
        }
    }
    if SvgOriginals.inDrawnFallback {
        if let d = emitDrawn(drawnIndent) {
            return "\(indent)<g\(common)>\n\(d)\n\(indent)</g>"
        }
        return "\(indent)<g\(common)></g>"
    }
    let own = t.transform.map { " data-jas-own-transform=\"\(matrixValue($0))\"" } ?? ""
    var lines = ["\(indent)<g data-jas-live=\"transformed\" data-jas-scale-strokes=\"false\" data-jas-matrix=\"\(matrixValue(t.matrix))\"\(own)\(childIdAttr(t))\(common)>"]
    if let d = emitDrawn(drawnIndent) {
        lines.append(d)
    }
    lines.append("\(drawnIndent)<g display=\"none\" data-jas-transformed-source=\"true\">")
    lines.append(elementSvg(t.child, indent: indent + "    "))
    lines.append("\(drawnIndent)</g>")
    lines.append("\(indent)</g>")
    return lines.joined(separator: "\n")
}

/// A live copy no `<use>` can say, or nil for any other: it has a paint of its
/// own, an instance transform (a `<use>` cannot carry a second transform in
/// foreign viewers; row 579), or its original is hidden (a `<use>` of a hidden
/// element draws nothing, and a live copy of one is drawn) or the child of a
/// transformed element, which stands in a hidden group there.
func paintedCopySvg(_ r: ReferenceElem, common: String, indent: String) -> String? {
    let names = SvgOriginals.current ?? SvgOriginals(nil)
    if r.fill == nil, r.stroke == nil, r.instanceTransform == nil, names.resolve(r.target)?.visibility != .invisible,
       !names.copied.contains(r.target.id) { return nil }
    var said = "reference\" data-jas-target=\"\(escapeXml(r.target.id))\""
    if r.fill != nil { said += " data-jas-own-fill=\"\(escapeXml(canonicalFill(r.fill)))\"" }
    if r.stroke != nil { said += " data-jas-own-stroke=\"\(escapeXml(canonicalStroke(r.stroke)))\"" }
    said += instanceTransformAttr(r.instanceTransform)
    // The names are the original's.
    let drawn = r.drawn(names).map { original -> String in
        names.inside.append(r.target)
        defer { names.inside.removeLast() }
        return elementSvg(original.clearingIds(), indent: indent + "  ")
    }
    return liveGroup(said, common, drawn, indent)
}

func recordedSvg(_ rec: RecordedElem, common: String, indent: String) -> String {
    let said = "recorded\" data-jas-inputs=\"\(escapeXml(rec.inputs.map { $0.id }.joined(separator: ",")))\""
        + " data-jas-ops=\"\(escapeXml(recordedOpsCanonical(rec.ops)))\"" + ownPaint(rec.fill, rec.stroke)
    var visiting = VisitSet()
    let rings = rec.evaluateWith(precision: DEFAULT_PRECISION, resolver: SvgOriginals.current ?? SvgOriginals(nil), visiting: &visiting)
    return liveGroup(said, common, ringsSvg(rings, rec.fill, rec.stroke, indent), indent)
}

func generatedSvg(_ gen: GeneratedElem, common: String, indent: String) -> String {
    let said = "generated\" data-jas-concept=\"\(escapeXml(gen.conceptId))\""
        + " data-jas-params=\"\(escapeXml(canonicalRecordedValue(gen.params)))\"" + ownPaint(gen.fill, gen.stroke)
    var visiting = VisitSet()
    let rings = gen.evaluateWith(precision: DEFAULT_PRECISION, resolver: SvgOriginals.current ?? SvgOriginals(nil), visiting: &visiting)
    return liveGroup(said, common, ringsSvg(rings, gen.fill, gen.stroke, indent), indent)
}

private func liveGroup(_ said: String, _ common: String, _ drawn: String?, _ indent: String) -> String {
    let open = "\(indent)<g data-jas-live=\"\(said)\(common)>"
    return drawn.map { "\(open)\n\($0)\n\(indent)</g>" } ?? "\(open)</g>"
}

/// The paint a live element says on its own group, only what it has.
private func ownPaint(_ fill: Fill?, _ stroke: Stroke?) -> String {
    (fill == nil ? "" : fillAttrs(fill)) + (stroke == nil ? "" : strokeAttrs(stroke))
}

/// The evaluated rings as the one path the canvas draws. Nothing when there is
/// nothing to see.
private func ringsSvg(_ rings: BoolPolygonSet, _ fill: Fill?, _ stroke: Stroke?, _ indent: String) -> String? {
    var d: [PathCommand] = []
    for ring in rings where ring.count >= 2 {
        d.append(.moveTo(ring[0].0, ring[0].1))
        d += ring.dropFirst().map { .lineTo($0.0, $0.1) }
        d.append(.closePath)
    }
    if d.isEmpty || (fill == nil && stroke == nil) { return nil }
    return elementSvg(.path(Path(d: d, fill: fill, stroke: stroke, fillRule: FillRule(boolResultFillRule))), indent: indent + "  ")
}

// MARK: - Live elements, read

/// Whether a group's shapes are there for other programs only.
private func holdsWhatItDraws(_ node: XMLElement) -> Bool {
    guard node.tag == "g" else { return false }
    switch node.said("data-jas-live") {
    case "reference": return node.said("data-jas-target") != nil
    case "generated": return node.said("data-jas-concept") != nil
    // A file saved before 2026-12-18 holds no recipe, and no shape.
    case "recorded": return node.said("data-jas-ops") != nil
    default: return false
    }
}

/// The live element a group says it is, or nil for any other group; its shapes
/// are not read. What every element has (`name` to `opacity`) was read by the
/// caller.
func keptLive(_ node: XMLElement, name: String?, id: String?, transform: Transform?, opacity: Double,
              fill: Fill?, stroke: Stroke?) -> Element? {
    guard holdsWhatItDraws(node) else { return nil }
    func json(_ p: String) -> Any? {
        node.said(p).flatMap { $0.data(using: .utf8) }.flatMap { try? JSONSerialization.jsonObject(with: $0) }
    }
    switch node.said("data-jas-live") {
    case "reference":
        return .live(.reference(ReferenceElem(
            target: ElementRef(node.said("data-jas-target") ?? ""), name: name, id: id, transform: transform,
            instanceTransform: parseMatrixAttr(node, "data-jas-instance-transform"),
            fill: fillFromCanonical(json("data-jas-own-fill")), stroke: strokeFromCanonical(json("data-jas-own-stroke")),
            opacity: opacity)))
    case "generated":
        return .live(.generated(GeneratedElem(
            conceptId: node.said("data-jas-concept") ?? "", params: json("data-jas-params") as? [String: Any] ?? [:],
            name: name, fill: fill, stroke: stroke, id: id, transform: transform, opacity: opacity)))
    default:
        let inputs = (node.said("data-jas-inputs") ?? "").split(separator: ",").map { ElementRef(String($0)) }
        return .live(.recorded(RecordedElem(
            ops: recordedOps(fromCanonical: json("data-jas-ops")), inputs: inputs,
            name: name, fill: fill, stroke: stroke, id: id, transform: transform, opacity: opacity)))
    }
}
