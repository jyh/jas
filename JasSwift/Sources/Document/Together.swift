import Foundation

// An original and its live copies, moved together. Mirrors Rust
// `document/together.rs`, whose header is the full statement (SYMBOLS.md §7,
// Move): a live copy goes along when its original moves, so one that is moved as
// well gives back what the original brings it, and everything goes exactly as
// far as it was asked to. The copy's transform T becomes `c · T · d⁻¹`.

/// How far each named thing goes, as its own parent sees it. Empty where no moved
/// thing is, or holds, a live copy: there is nothing to give back.
struct Moves {
    private var by: [String: (dx: Double, dy: Double)] = [:]

    /// The moves of whole elements, each with how far it goes as its parent sees
    /// it.
    init(_ moved: [(Element, (Double, Double))]) {
        var copies = false
        for (e, _) in moved { e.forEachPart { if case .live(.reference) = $0 { copies = true } } }
        if copies { for (e, v) in moved { note(e, v) } }
    }

    /// The moves of the elements at `paths`, each with how far it goes on the
    /// PAGE.
    init(onPage doc: Document, _ moved: [(ElementPath, (Double, Double))]) {
        let moved = moved.compactMap { path, v in
            doc.tryGetElement(path).map { ($0, Self.inside(accumulatedTransform(doc, path, includeOwn: false), v)) }
        }
        self.init(moved)
        if by.isEmpty { return }
        var copies: [ReferenceElem] = []
        for (e, _) in moved { e.forEachPart { if case .live(.reference(let r)) = $0 { copies.append(r) } } }
        let here = rebuildIdIndex(doc)
        for r in copies {
            var seen: Set<String> = []
            _ = follow(r.target.id, here, &seen)
        }
    }

    /// How far `name` goes. A copy that is not moved itself goes along with its
    /// original, so a copy of that one has that to give back.
    private mutating func follow(_ name: String, _ here: IdIndex, _ seen: inout Set<String>) -> (dx: Double, dy: Double)? {
        if let known = by[name] { return known }
        guard seen.insert(name).inserted, var cur = here[name] else { return nil }
        var wrappers: [TransformedElem] = []
        while case .live(.transformed(let t)) = cur {
            wrappers.append(t)
            cur = t.child
        }
        guard case .live(.reference(let r)) = cur, let v = follow(r.target.id, here, &seen) else { return nil }
        var delta = Self.brings(r, v.dx, v.dy)
        for w in wrappers.reversed() {
            let m = w.matrix
            delta = (dx: m.a * delta.dx + m.c * delta.dy, dy: m.b * delta.dx + m.d * delta.dy)
            if let own = w.transform {
                delta = (dx: own.a * delta.dx + own.c * delta.dy, dy: own.b * delta.dx + own.d * delta.dy)
            }
        }
        by[name] = delta
        return delta
    }

    /// How far a copy goes when its original goes by (dx, dy): as its own
    /// transform, and the instance's, turn that.
    private static func brings(_ r: ReferenceElem, _ dx: Double, _ dy: Double) -> (dx: Double, dy: Double) {
        let own = r.transform ?? .identity, all = r.instanceTransform.map { own.multiply($0) } ?? own
        return (all.a * dx + all.c * dy, all.b * dx + all.d * dy)
    }

    /// A vector of the parent's, inside `frame`; as it is where there is no
    /// inverse, as the movers take it.
    private static func inside(_ frame: Transform?, _ v: (Double, Double)) -> (Double, Double) {
        guard let inv = frame?.inverse() else { return v }
        return (inv.a * v.0 + inv.c * v.1, inv.b * v.0 + inv.d * v.1)
    }

    /// What a live copy can name and what is moved: the element and, in a
    /// container or a compound shape, what is in it. The child of a transformed
    /// element stays where it is: its matrix is moved.
    private mutating func note(_ e: Element, _ v: (Double, Double)) {
        if let id = e.id, by[id] == nil { by[id] = v }
        let children: [Element]
        switch e {
        case .group(let g): children = g.children
        case .layer(let l): children = l.children
        case .live(.compoundShape(let cs)): children = cs.operands
        default: return
        }
        let v = Self.inside(e.transform, v)
        for c in children { note(c, v) }
    }

    /// Give back, in every live copy that `e`, already moved, is or holds, what
    /// its original brings it.
    func settle(_ e: Element) -> Element {
        if by.isEmpty { return e }
        return e.mapParts { part in
            guard case .live(.reference(var r)) = part, let (dx, dy) = by[r.target.id] else { return part }
            let v = Self.brings(r, dx, dy), back = (r.transform ?? .identity).translated(-v.dx, -v.dy)
            r.transform = back == .identity ? nil : back
            return .live(.reference(r))
        }
    }
}
