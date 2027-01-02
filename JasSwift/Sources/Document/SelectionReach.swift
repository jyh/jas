// What the tools that choose single points take hold of in a transformed
// element. The box with handles (specification/BOX.md) leaves one round every
// shape it pulls, and the points are the drawn shape's. Twin of the end of Rust
// `document/selection_geometry.rs`.

/// Where the squares of `elem` stand, in its own coordinates: its control
/// points, and for a transformed element round a drawn shape the shape's, so that
/// a shape that was pulled keeps its marks on its points.
func markPoints(_ elem: Element, _ resolver: ElementResolver) -> [(Double, Double)] {
    var shape = elem, through = Transform()
    while case .live(.transformed(let t)) = shape, reachesIn(t) {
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
    guard (t.transform ?? Transform()).multiply(t.matrix).inverse() != nil else { return false }
    switch t.child {
    case .live(.transformed(let inner)): return reachesIn(inner)
    case .live: return false
    default: return true
    }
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

/// `selection` for a Shift press or marquee that met the elements at `met`: an
/// entry of a transformed element that holds one of them becomes that one's, so
/// that its points can be toggled. All other entries stay as they are.
func pointsReached(_ doc: Document, _ selection: Selection, met: [ElementPath]) -> Selection {
    selection.map { es in
        let path = drawnPath(doc, es.path)
        return met.contains(path) ? ElementSelection(path: path, kind: es.kind) : es
    }
}

/// The other way: the outermost transformed element whose drawn shape stands at
/// `path`, or `path` itself.
func wrapperPath(_ doc: Document, _ path: ElementPath) -> ElementPath {
    var at = path
    while at.count > 1, case .live(.transformed)? = doc.tryGetElement(Array(at.dropLast())) { at.removeLast() }
    return at
}
