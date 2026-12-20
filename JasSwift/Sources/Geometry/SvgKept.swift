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

/// `out`, its first tag blending as `elem` does. A blend mode has no attribute
/// in SVG, only a place in `style`, after what is there.
func sayBlend(_ elem: Element, _ out: String, nameEnd: String.Index) -> String {
    let mode = elem.blendMode
    if mode == .normal { return out }
    let said = "mix-blend-mode: \(mode.rawValue.replacingOccurrences(of: "_", with: "-"))"
    let tagEnd = out.firstIndex(of: ">") ?? out.endIndex
    if let style = out.range(of: " style=\"", range: out.startIndex..<tagEnd),
       let end = out[style.upperBound..<tagEnd].firstIndex(of: "\"") {
        return out[..<end] + " " + said + out[end...]
    }
    return out[..<nameEnd] + " style=\"" + said + "\"" + out[nameEnd...]
}

/// Whether a `style` is one this app writes on a text: an area text's width and
/// its wrapping, and a blend mode, and no more.
func isOurTextStyle(_ style: String) -> Bool {
    style.split(separator: ";").allSatisfy { said in
        let halves = said.split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false).map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        switch halves[0] {
        case "", "inline-size", "mix-blend-mode": return true
        case "white-space": return halves.last == "pre-wrap"
        default: return false
        }
    }
}

/// `elem` blending and hidden as its node says.
func wearKept(_ node: XMLElement, _ elem: Element) -> Element {
    func says(_ p: String, _ v: String) -> Bool { node.said(p)?.trimmingCharacters(in: .whitespacesAndNewlines) == v }
    var out = elem
    if let said = node.said("mix-blend-mode")?.trimmingCharacters(in: .whitespacesAndNewlines),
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
    private let doc: DocResolver?
    /// The originals being written, so one that holds its own copy ends.
    var inside: [ElementRef] = []
    init(_ doc: Document?) { self.doc = doc.map(DocResolver.init) }
    func resolve(_ id: ElementRef) -> Element? { inside.contains(id) ? nil : doc?.resolve(id) }
    func resolveConcept(_ conceptId: String) -> ConceptDef? { conceptDefFromRegistry(conceptId) }
}

/// A live copy no `<use>` can say, or nil for any other: it has a paint of its
/// own, an instance transform (a `<use>` cannot carry a second transform in
/// foreign viewers; row 579), or its original is hidden (a `<use>` of a hidden
/// element draws nothing, and a live copy of one is drawn).
func paintedCopySvg(_ r: ReferenceElem, common: String, indent: String) -> String? {
    let names = SvgOriginals.current ?? SvgOriginals(nil)
    if r.fill == nil, r.stroke == nil, r.instanceTransform == nil, names.resolve(r.target)?.visibility != .invisible { return nil }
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
