import Foundation

// The artwork on an artboard: which elements move or are copied with it, and
// the copying (transcripts/ARTBOARD_TOOL.md §Move/Copy Artwork,
// transcripts/ARTBOARDS.md §Menu). Used by the artboard tool's drags and by
// Duplicate Artboards. Twin of Rust `document/artboard_artwork.rs`.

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

/// The paths of the elements for whose box on the page `holds` says yes. A
/// group or an inner layer that it takes is one path; else its members are
/// asked, at every depth, unless a mask cuts it.
private func carried(_ doc: Document, _ holds: (BBox) -> Bool) -> Set<[Int]> {
    var out = Set<[Int]>()
    func walk(_ path: [Int], _ elem: Element) {
        if holds(boxOnPage(doc, path, elem)) {
            out.insert(path)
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

/// What a drag of the artboards `ids` carries: the elements that lie wholly in
/// one of them and in no other artboard.
func artworkCarriedByDrag(_ doc: Document, ids: [String]) -> Set<[Int]> {
    carried(doc) { box in
        let on = doc.artboards.filter { contains($0, box) }
        return on.count == 1 && ids.contains(on[0].id)
    }
}

/// What Duplicate Artboards copies with the artboard `id`: the elements that
/// lie wholly in it, whatever other artboard they lie in too.
func artworkOnArtboard(_ doc: Document, id: String) -> Set<[Int]> {
    guard let artboard = doc.artboards.first(where: { $0.id == id }) else { return [] }
    return carried(doc) { contains(artboard, $0) }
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
