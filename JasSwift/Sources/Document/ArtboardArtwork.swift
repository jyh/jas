import Foundation

// The artwork on an artboard: which elements move or are copied with it, and
// the copying (transcripts/ARTBOARD_TOOL.md §Move/Copy Artwork,
// transcripts/ARTBOARDS.md §Menu). Used by the artboard tool's drags and by
// Duplicate Artboards, and by Rearrange and Convert to Artboards. Twin of Rust `document/artboard_artwork.rs`.

/// Whether `box`, the box of an element on the page, lies wholly in `artboard`.
/// One that touches the edge does.
private func contains(_ artboard: Artboard, _ box: BBox) -> Bool {
    box.x >= artboard.x && box.y >= artboard.y
        && box.x + box.width <= artboard.x + artboard.width
        && box.y + box.height <= artboard.y + artboard.height
}

/// The box of the element at `path` ON THE PAGE, where the artboards are: its
/// corners through its own transform and every ancestor's, boxed.
private func boxOnPage(_ doc: Document, _ path: [Int], _ elem: Element) -> BBox {
    guard let t = accumulatedTransform(doc, path, includeOwn: true) else { return elem.bounds }
    return aabbThrough(elem.bounds, t)
}

/// The element at `path` moved by `(dx, dy)` ON THE PAGE: the offset is turned
/// back through its whole chain of ancestors. `elem` answers a path that does
/// not resolve, which these callers never pass.
func movedOnPage(_ doc: Document, _ path: [Int], _ elem: Element, dx: Double, dy: Double) -> Element {
    elementMovedOnPage(doc, path, dx: dx, dy: dy) ?? elem.translated(dx: dx, dy: dy)
}

/// Whether a mask cuts `elem`. Such a group is one thing to an artboard: its
/// leaves taken out of it would leave the mask behind, which would hide them.
private func isMasked(_ elem: Element) -> Bool { elem.mask.map { !$0.disabled } ?? false }

/// The paths of the elements for whose box on the page `takes` has an answer,
/// each with it. A group or an inner layer that it takes is one path; else its
/// members are asked, at every depth, unless a mask cuts it.
private func carried<T>(_ doc: Document, _ takes: (BBox) -> T?) -> [[Int]: T] {
    var out: [[Int]: T] = [:]
    func walk(_ path: [Int], _ elem: Element) {
        if let answer = takes(boxOnPage(doc, path, elem)) {
            out[path] = answer
            return
        }
        if isMasked(elem) { return }
        let children: [Element]
        switch elem {
        case .group(let g): children = g.children
        case .layer(let l): children = l.children
        default: return
        }
        for (i, child) in children.enumerated() { walk(path + [i], child) }
    }
    for (li, layer) in doc.layers.enumerated() {
        for (ci, child) in layer.children.enumerated() { walk([li, ci], child) }
    }
    return out
}

/// What the artboards that `by` gives an answer for carry, when they are moved:
/// the elements that lie wholly in one of them and in no other artboard.
private func carriedWith<T>(_ doc: Document, _ by: (String) -> T?) -> [[Int]: T] {
    carried(doc) { box in
        let on = doc.artboards.filter { contains($0, box) }
        return on.count == 1 ? by(on[0].id) : nil
    }
}

/// What a drag of the artboards `ids` carries.
func artworkCarriedByDrag(_ doc: Document, ids: [String]) -> Set<[Int]> {
    Set(carriedWith(doc) { ids.contains($0) ? true : nil }.keys)
}

/// The document with each artboard that `by` names moved so far, and with
/// `artwork` the elements that it carries. Which these are is asked before
/// anything moves. Rust's `with_artboards_moved`.
func withArtboardsMoved(_ doc: Document, by: [String: (Double, Double)], artwork: Bool) -> Document {
    var layers = doc.layers
    if artwork {
        let carried: [[Int]: (Double, Double)] = carriedWith(doc) { id in by[id].flatMap { $0 == (0, 0) ? nil : $0 } }
        let moves = Moves(onPage: doc, carried.map { ($0.key, $0.value) })
        func moved(_ path: [Int], _ elem: Element) -> Element {
            if let (dx, dy) = carried[path] { return moves.settle(movedOnPage(doc, path, elem, dx: dx, dy: dy)) }
            func inside(_ children: [Element]) -> [Element] { children.enumerated().map { moved(path + [$0], $1) } }
            switch elem {
            case .group(let g): return .group(g.withChildren(inside(g.children)))
            case .layer(let l): return .layer(l.withChildren(inside(l.children)))
            default: return elem
            }
        }
        layers = doc.layers.enumerated().map { li, layer in
            layer.withChildren(layer.children.enumerated().map { moved([li, $0], $1) })
        }
    }
    return doc.replacing(layers: layers, artboards: doc.artboards.map { ab in
        by[ab.id].map { ab.with(x: ab.x + $0.0, y: ab.y + $0.1) } ?? ab
    })
}

/// What Convert to Artboards turns into artboards, from the undermost up, each
/// with its painted box on the page: the selected elements that stand in no
/// other selected one. Passed over are layers, what is locked, itself or by what
/// it stands in, and what has no width or no height. Rust's `convertible`.
func convertibleToArtboards(_ doc: Document) -> [(path: [Int], box: BBox)] {
    let all = Set(doc.selection.filter { pathIsValid(doc, $0.path) }.map { doc.deletionTarget($0.path) }.filter {
        if case .layer = doc.getElement($0) { return false }
        return true
    })
    var out: [(path: [Int], box: BBox)] = []
    for p in all.sorted(by: { $0.lexicographicallyPrecedes($1) }) {
        let above = (1..<p.count).map { Array(p[..<$0]) }
        if above.contains(where: { all.contains($0) }) { continue }
        if (above + [p]).contains(where: { doc.getElement($0).isLocked }) { continue }
        let box = boxOnPage(doc, p, doc.getElement(p))
        if box.width > 0 && box.height > 0 { out.append((p, box)) }
    }
    return out
}

/// What Duplicate Artboards copies with the artboard `id`: the elements that
/// lie wholly in it, whatever other artboard they lie in too.
func artworkOnArtboard(_ doc: Document, id: String) -> Set<[Int]> {
    guard let artboard = doc.artboards.first(where: { $0.id == id }) else { return [] }
    return Set(carried(doc) { contains(artboard, $0) ? true : nil }.keys)
}

/// What lies wholly on any of the artboards `ids`, each element once: one whose
/// group is taken whole is in that group and is not named beside it.
func artworkOnArtboards(_ doc: Document, ids: [String]) -> Set<[Int]> {
    let all = ids.reduce(into: Set<[Int]>()) { $0.formUnion(artworkOnArtboard(doc, id: $1)) }
    return all.filter { p in !p.indices.dropFirst().contains { all.contains(Array(p[..<$0])) } }
}

/// The layers with a copy of each element at `paths`, moved by `(dx, dy)` on
/// the page. The copies go to the end of the top-level layer they come from,
/// in their order, and have no ids: a copy may not wear the identity that is
/// still live on the original (REFERENCE_GRAPH.md §2.5). A container that is
/// not named, but holds one that is, is copied with those members alone.
func layersWithCopies(_ doc: Document, _ paths: Set<[Int]>, dx: Double, dy: Double) -> [Layer] {
    func copy(_ path: [Int], _ elem: Element) -> Element? {
        if paths.contains(path) {
            return (dx == 0 && dy == 0 ? elem : movedOnPage(doc, path, elem, dx: dx, dy: dy)).clearingIds()
        }
        func members(_ children: [Element]) -> [Element]? {
            let out = children.enumerated().compactMap { copy(path + [$0], $1) }
            return out.isEmpty ? nil : out
        }
        switch elem {
        case .group(let g): return members(g.children).map { Element.group(g.withChildren($0)).clearingIds() }
        case .layer(let l): return members(l.children).map { Element.layer(l.withChildren($0)).clearingIds() }
        default: return nil
        }
    }
    return doc.layers.enumerated().map { li, layer in
        layer.withChildren(layer.children + layer.children.enumerated().compactMap { copy([li, $0], $1) })
    }
}
