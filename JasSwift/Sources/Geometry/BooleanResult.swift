import Foundation

// Of which type an element is that a boolean operation makes, or Expand
// (specification/BOOLEAN.md, *The type of a result*). What it wears is the
// caller's. The twin of Rust's geometry/boolean_result.rs.

/// What an element wears beside its paint: Rust's `CommonProps`. In this app
/// `toolOrigin` is a field of `Path` alone, so on any other type it is dropped.
struct CommonWorn {
    var name: String?
    var id: String?
    var opacity: Double = 1.0
    var transform: Transform?
    var locked: Bool = false
    var visibility: Visibility = .preview
    var blendMode: BlendMode = .normal
    var mask: Mask?
    var toolOrigin: String?

    init() {}
    init(of e: Element) {
        name = e.name
        id = e.id
        opacity = e.opacity
        transform = e.transform
        locked = e.isLocked
        visibility = e.visibility
        blendMode = e.blendMode
        mask = e.mask
        if case .path(let p) = e { toolOrigin = p.toolOrigin }
    }

    /// `e` wearing all this and nothing else.
    func on(_ e: Element) -> Element {
        var e = withMask(
            e.withCommon(opacity: opacity, blendMode: blendMode).withTransformOpt(transform)
                .withLocked(locked).withVisibility(visibility).withName(name).withId(id),
            mask: mask)
        if case .path(var p) = e {
            p.toolOrigin = toolOrigin
            e = .path(p)
        }
        return e
    }
}

/// The outline of a result as an element without paint: one ring of straight
/// sides a `polygon`, all else one `path`, read even-odd. `asPath` is for one
/// that keeps width points or a brush. nil when there is nothing.
func resultOfOutline(_ outline: Outline, asPath: Bool) -> Element? {
    if outline.isEmpty { return nil }
    if outline.rings.count == 1 && outline.isStraight && !asPath {
        return .polygon(Polygon(points: outline.rings[0].map(\.a)))
    }
    return .path(Path(d: outline.toPath(), fillRule: FillRule(boolResultFillRule)))
}

/// A result of several operands, in the coordinates that `wears` leads out of:
/// the transform that the result will wear. One whose outline is just that of a
/// leaf has the leaf's type and numbers.
func resultOfSeveral(_ region: ResultRegion, _ operands: [[Leaf]], wears: Transform?, removeIdle: Bool) -> Element? {
    if region.isEmpty { return nil }
    var leaf: Element?
    for (i, o) in operands.enumerated() where leaf == nil {
        // Of each operand the first that is it, even when it has no numbers.
        if let k = o.indices.first(where: { o[$0].frame == wears && region.isLeaf(i, $0, o[$0].outline) }) {
            leaf = bareLeaf(o[k].elem)
        }
    }
    func tidied(_ o: Outline) -> Outline { removeIdle ? tidyOutline(o) : o }
    // A leaf's own numbers without its idle anchors, which are told in the
    // parent's lengths.
    func own(_ o: Outline) -> Outline {
        let there = tidyOutline(wears.map(o.mapped) ?? o)
        return there.sides.count == o.sides.count ? o : outlineBack(there, wears)
    }
    func corners(_ points: [Pt]) -> [Pt] { own(Outline(points: points, rule: .nonzero)).anchors[0] }
    switch leaf {
    case .polygon(var p)? where removeIdle:
        p.points = corners(p.points)
        return .polygon(p)
    // Closed by its first point once more.
    case .polyline(var p)? where removeIdle:
        p.points = corners(p.points)
        p.points.append(p.points[0])
        return .polyline(p)
    case .path(var p)? where removeIdle:
        p.d = own(Outline(path: p.d, rule: BoolFillRule(p.fillRule))).toPath()
        return .path(p)
    case let e?:
        return e
    case nil:
        guard let made = resultOfOutline(outlineBack(region.outline, wears), asPath: false) else { return nil }
        let kept = outlineBack(tidied(region.outline), wears)
        if case .polygon(var p) = made {
            p.points = kept.anchors[0]
            return .polygon(p)
        }
        return .path(Path(d: kept.toPath(), fillRule: FillRule(boolResultFillRule)))
    }
}

/// A leaf as it is, without what it wears: its type and its numbers where
/// nothing lies between them and the result, else its own outline.
func resultOfLeaf(_ leaf: Leaf) -> Element? {
    if leaf.frame == nil, let own = bareLeaf(leaf.elem) { return own }
    let rule = leaf.outline.rule
    // A polygon is read by the nonzero rule.
    if rule == .nonzero, let e = resultOfOutline(leaf.outline, asPath: false), case .polygon = e { return e }
    return .path(Path(d: leaf.outline.toPath(), fillRule: FillRule(rule)))
}

/// Without idle anchors.
func tidyOutline(_ outline: Outline) -> Outline {
    Outline(outline.rings.map(withoutIdle), rule: outline.rule)
}

/// From the parent's coordinates into those of an element that wears `t`,
/// which has an inverse.
func outlineBack(_ outline: Outline, _ t: Transform?) -> Outline {
    guard let inverse = t?.inverse() else { return outline }
    return outline.mapped(inverse)
}

/// The numbers of a leaf without what it wears; nil for a kind that has no
/// numbers of its own. An open one is closed.
private func bareLeaf(_ elem: Element) -> Element? {
    var e = elem
    switch elem {
    case .rect, .ellipse, .polygon: break
    // A polyline is closed by its first point once more.
    case .polyline(var p):
        if let first = p.points.first, let last = p.points.last, first != last {
            p.points.append(first)
        }
        e = .polyline(p)
    case .path(var p):
        p.d = everyPieceClosed(p.d)
        (p.widthPoints, p.strokeBrush, p.strokeBrushOverrides) = ([], nil, nil)
        e = .path(p)
    default: return nil
    }
    e = CommonWorn().on(e)
    return withFill(withFillGradient(withStroke(withStrokeGradient(e, strokeGradient: nil), stroke: nil), fillGradient: nil), fill: nil)
}

/// `d` with a `Z` behind every piece that has none.
private func everyPieceClosed(_ d: [PathCommand]) -> [PathCommand] {
    var out: [PathCommand] = []
    func open() -> Bool {
        switch out.last {
        case nil, .closePath?, .moveTo?: return false
        default: return true
        }
    }
    for c in d {
        if case .moveTo = c, open() { out.append(.closePath) }
        out.append(c)
    }
    if open() { out.append(.closePath) }
    return out
}
