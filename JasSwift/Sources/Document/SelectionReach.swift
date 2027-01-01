// What the tools that choose single points take hold of in a transformed
// element. The box with handles (specification/BOX.md) leaves one round every
// shape it pulls, and the points are the drawn shape's. Twin of the end of Rust
// `document/selection_geometry.rs`.

/// Where the squares of `elem` stand, in its own coordinates: its control
/// points, and for a transformed element round a drawn shape the shape's, so that
/// a shape that was pulled keeps its marks on its points.
func markPoints(_ elem: Element, _ resolver: ElementResolver) -> [(Double, Double)] {
    var shape = elem, through = Transform()
    while case .live(.transformed(let t)) = shape {
        through = through.multiply(t.childToWrapper)
        shape = t.child
    }
    switch shape {
    case .line, .rect, .ellipse, .polyline, .polygon, .path:
        return shape.controlPointPositions.map { through.applyPoint($0.0, $0.1) }
    default:
        return elem.controlPointPositions(resolvedBy: resolver)
    }
}

/// Whether the tools that choose single points go through `t` to what it holds:
/// when that is a drawn shape, a text or a group, and a move can be turned back
/// through it. Round an instance or another live element, and pressed flat, it
/// is one element with the four corners of its box.
func reachesIn(_ t: TransformedElem) -> Bool {
    var shape = t.child
    while case .live(.transformed(let inner)) = shape { shape = inner.child }
    if case .live = shape { return false }
    return (t.transform ?? Transform()).multiply(t.matrix).inverse() != nil
}

/// The path of what the transformed elements at `path` hold: the first thing
/// down from there that is none, or `path` itself. It stops where the tools do
/// not go through (`reachesIn`).
func drawnPath(_ doc: Document, _ path: ElementPath) -> ElementPath {
    var at = path, elem = doc.tryGetElement(path)
    while case .live(.transformed(let t))? = elem, reachesIn(t) {
        at.append(0)
        elem = t.child
    }
    return at
}

/// `selection` with each transformed element replaced by what it holds, for the
/// tools that choose single points.
func pointsReached(_ doc: Document, _ selection: Selection) -> Selection {
    selection.map { ElementSelection(path: drawnPath(doc, $0.path), kind: $0.kind) }
}

/// The other way: the outermost transformed element whose drawn shape stands at
/// `path`, or `path` itself.
func wrapperPath(_ doc: Document, _ path: ElementPath) -> ElementPath {
    var at = path
    while at.count > 1, case .live(.transformed)? = doc.tryGetElement(Array(at.dropLast())) { at.removeLast() }
    return at
}
