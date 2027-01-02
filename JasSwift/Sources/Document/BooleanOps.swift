import Foundation

// The nine boolean operations on the selected elements, and which of them a
// compound shape is made of (specification/BOOLEAN.md). Where the new
// outlines run is OutlineBoolean.swift's, how a line is cut LineCut.swift's;
// here is told who takes part, what the results wear, and where they stand.
// The twin of Rust's document/boolean_ops.rs.

/// The two settings of the Boolean Options dialog.
public struct BooleanOptions: Equatable {
    /// Takes idle anchors out of the results.
    public let removeRedundantPoints: Bool
    /// Divide leaves out results with neither fill nor stroke.
    public let divideRemoveUnpainted: Bool

    public init(removeRedundantPoints: Bool = false, divideRemoveUnpainted: Bool = false) {
        self.removeRedundantPoints = removeRedundantPoints
        self.divideRemoveUnpainted = divideRemoveUnpainted
    }
}

/// What a command makes of the document, and what it tells the artist.
struct BooleanOutcome {
    var edit: (Document, PathRemap)?
    var told: BooleanTold?
}

// MARK: - Which elements take part

/// Why an element takes no part.
private enum Why {
    case text, line, locked
    /// It reaches farther than the operations can tell places apart.
    case far
    case nothing
}

/// A selected element, or a member of a selected group.
private indirect enum Node {
    /// The number of the shape among the operand's, and the element that stands
    /// in the document.
    case shape(Int, Element)
    case line(Int, Element)
    case rest(Element, Why)
    /// `elem` is the group as it counts: that which `detached` would leave of an
    /// instance.
    case group(was: Element, elem: Element, members: [Node])
}

/// A shape that takes part.
private struct ShapePart {
    var leaf: Leaf
    /// The product of the opacities from the operand down to it.
    var opacity: Double
    /// Whether it is the child of a transformed element.
    var transformed: Bool
    var paint: Paint
    /// That of the instance whose only shape it is, else its own.
    var id: String?
}

private struct LinePart {
    /// The element as it counts.
    var elem: Element
    var frame: Transform?
    /// In its own numbers, and in those of the operands' parent.
    var own: [LinePiece]
    var pieces: [LinePiece]
    /// How many sides of each piece are painted: all but a closing one that no
    /// `Z` draws.
    var painted: [Int]
}

private struct Paint {
    var fill: Fill?
    var fillGradient: Gradient?
    var stroke: Stroke?
    var strokeGradient: Gradient?
    var place: Place

    /// The paint of a leaf under `over`.
    init(of leaf: Element, under over: Transform?) {
        fill = leaf.fill
        fillGradient = leaf.fillGradient
        stroke = leaf.stroke
        strokeGradient = leaf.strokeGradient
        place = Place(bbox: gradientBBox(leaf), frame: composedFrames(over, leaf.transform))
    }

    var isNone: Bool {
        fill == nil && fillGradient == nil && stroke == nil && strokeGradient == nil
    }

    /// What Merge calls the same fill. A gradient is the same only where it is.
    func sameFill(_ other: Paint) -> Bool {
        fill?.color == other.fill?.color && fillGradient == other.fillGradient
            && (fillGradient == nil || place.isAt(other.place))
    }
}

/// Where a gradient lies: on the box of the leaf that wears it, and what leads
/// from the leaf's numbers into those of the operands' parent.
private struct Place {
    var bbox: GradientBBox
    var frame: Transform?

    func isAt(_ other: Place) -> Bool {
        func corners(_ p: Place) -> [Pt] {
            let (x, y, w, h) = p.bbox
            return [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map { c in p.frame.map { $0.applyPoint(c.0, c.1) } ?? c }
        }
        return zip(corners(self), corners(other)).allSatisfy { ptDist($0, $1) <= touching }
    }

    /// The gradient of this place on `e`, so that no colour moves.
    func on(_ g: Gradient?, _ e: Element) -> Gradient? {
        guard let g else { return nil }
        let worn = e.transform
        let through: Transform?
        if frame == worn {
            // Without an inverse nothing can be told.
            if let worn, worn.inverse() == nil { return g }
            through = nil
        } else {
            guard let back = worn.map({ $0.inverse() }) ?? .identity else { return g }
            through = frame.map { back.multiply($0) } ?? back
        }
        return keptInPlace(g, old: bbox, new: gradientBBox(e), through: through)
    }
}

/// One selected element, with what of it takes part.
private struct Entry {
    var path: ElementPath
    var node: Node
    var shapes: [ShapePart] = []
    var lines: [LinePart] = []
    var texts = 0
    /// The shapes that reach too far, and the lines.
    var far = 0
    var farLines = 0

    init(path: ElementPath, elem: Element, resolver: ElementResolver) {
        self.path = path
        node = .rest(elem, .nothing)
        node = collect(elem, Around(over: nil, opacity: 1.0, transformed: false), resolver)
    }

    /// One that stands in a locked group or layer.
    init(withinLocked e: Entry) {
        path = e.path
        node = .rest(e.elem, .locked)
        node = locked(e.elem, e.elem, nil)
    }

    private mutating func collect(_ was: Element, _ around: Around, _ resolver: ElementResolver) -> Node {
        was.isLocked ? locked(was, was, around.over) : counted(was, was, around, resolver)
    }

    /// A locked element, which counts as `elem`. For the notice a text is a text
    /// all the same and a line a line; into a group nobody looks.
    private mutating func locked(_ was: Element, _ elem: Element, _ over: Transform?) -> Node {
        switch elem {
        case .text, .textPath:
            texts += 1
            return .rest(was, .text)
        default:
            return .rest(was, isLine(elem, over) ? .line : .locked)
        }
    }

    /// `elem` is what `was` counts as.
    private mutating func counted(_ was: Element, _ elem: Element, _ around: Around, _ resolver: ElementResolver) -> Node {
        func members(_ children: [Element], _ e: inout Entry) -> Node {
            let around = around.within(elem)
            var out: [Node] = []
            for c in children { out.append(e.collect(c, around, resolver)) }
            return .group(was: was, elem: elem, members: out)
        }
        switch elem {
        case .text, .textPath:
            texts += 1
            return .rest(was, .text)
        case .group(let g): return members(g.children, &self)
        case .layer(let l): return members(l.children, &self)
        case .live(.reference(let r)):
            // What it draws is read without itself, or one that draws
            // itself would never end.
            guard let plain = r.detached(resolver) else { return .rest(was, .nothing) }
            let before = shapes.count
            let node = counted(was, plain.clearingIds().withId(r.id), around, Within(outside: resolver, original: r.target))
            // One element that comes of it has the instance's id.
            if shapes.count == before + 1 { shapes[before].id = r.id }
            return node
        case .live(.transformed(let t)):
            let child = t.released()
            if case .live(.transformed(let same)) = child, same == t { return shape(was, elem, around, resolver) }
            if child.isLocked { return locked(was, child, around.over) }
            var around = around
            around.transformed = true
            return counted(was, child, around, resolver)
        case _ where isLine(elem, around.over):
            let frame = composedFrames(around.over, elem.transform)
            let (own, painted) = piecesOf(elem, frame)
            let pieces = own.map { LinePiece(sides: placedSides($0.sides, frame), closed: $0.closed) }
            let sides = pieces.flatMap(\.sides)
            if sides.isEmpty { return .rest(was, .line) }
            if !sides.allSatisfy(\.isInReach) {
                farLines += 1
                return .rest(was, .line)
            }
            lines.append(LinePart(elem: elem, frame: frame, own: own, pieces: pieces, painted: painted))
            return .line(lines.count - 1, was)
        default:
            return shape(was, elem, around, resolver)
        }
    }

    private mutating func shape(_ was: Element, _ elem: Element, _ around: Around, _ resolver: ElementResolver) -> Node {
        var visiting = VisitSet()
        let found = leaves(elem, around.over, resolver, &visiting)
        var isTransformed = false
        if case .live(.transformed) = elem { isTransformed = true }
        let leaf: Leaf
        switch found.count {
        case 0: return .rest(was, .nothing)
        case 1 where !isTransformed: leaf = found[0]
        // As it is shown.
        default: leaf = Leaf(elem: elem, frame: composedFrames(around.over, elem.transform), outline: unitedLeaves(found))
        }
        guard outlineHasArea([leaf.outline]) else {
            if leaf.outline.isInReach { return .rest(was, .nothing) }
            far += 1
            return .rest(was, .far)
        }
        shapes.append(ShapePart(leaf: leaf, opacity: around.opacity * elem.opacity, transformed: around.transformed,
                                paint: shownPaint(elem, around.over, resolver), id: elem.id))
        return .shape(shapes.count - 1, was)
    }

    var isGroup: Bool {
        if case .group = node { return true }
        return false
    }

    var elem: Element {
        switch node {
        case .shape(_, let e), .line(_, let e), .rest(let e, _), .group(let e, _, _): return e
        }
    }

    /// The element as it counts.
    var countsAs: Element {
        switch node {
        case .shape(let i, _): return shapes[i].leaf.elem
        case .line(let i, _): return lines[i].elem
        case .rest(let e, _): return e
        case .group(_, let elem, _): return elem
        }
    }

    var hadId: Bool {
        elem.id != nil || countsAs.id != nil || shapes.contains { $0.leaf.elem.id != nil }
    }
}

private struct Around {
    var over: Transform?
    var opacity: Double
    var transformed: Bool

    func within(_ group: Element) -> Around {
        Around(over: composedFrames(over, group.transform), opacity: opacity * group.opacity, transformed: transformed)
    }
}

private func placedSides(_ sides: [OutlineSide], _ frame: Transform?) -> [OutlineSide] {
    guard let t = frame else { return sides }
    return sides.map { $0.mapped(t) }
}

/// The pieces of a line in its own numbers, and how many sides of each are
/// painted. One without a side is none here.
private func piecesOf(_ elem: Element, _ frame: Transform?) -> ([LinePiece], [Int]) {
    func open(_ sides: [OutlineSide]) -> ([LinePiece], [Int]) { ([LinePiece(sides: sides, closed: false)], [sides.count]) }
    switch elem {
    case .line(let l): return open([.line((l.x1, l.y1), (l.x2, l.y2))])
    case .polyline(let p): return open(zip(p.points, p.points.dropFirst()).filter { $0 != $1 }.map { .line($0, $1) })
    case .path(let p):
        var out: ([LinePiece], [Int]) = ([], [])
        for piece in pathPieces(p.d) {
            let (sides, z) = pieceSides(piece)
            if sides.isEmpty { continue }
            let closed = isClosedPiece(sides, z, frame)
            let all = closed ? closedRing(sides) : sides
            out.0.append(LinePiece(sides: all, closed: closed))
            out.1.append(z ? all.count : sides.count)
        }
        return out
    default: return ([], [])
    }
}

/// Whether a piece ends where it began, seen in the operands' parent.
private func isClosedPiece(_ sides: [OutlineSide], _ z: Bool, _ frame: Transform?) -> Bool {
    guard !z, let first = sides.first, let last = sides.last else { return true }
    return isNear(first.a, last.b, frame)
}

private func isNear(_ a: Pt, _ b: Pt, _ frame: Transform?) -> Bool {
    func to(_ p: Pt) -> Pt { frame.map { $0.applyPoint(p.0, p.1) } ?? p }
    return ptDist(to(a), to(b)) < touching
}

/// Whether an element is cut like a line: BOOLEAN.md, the table of *Which
/// elements take part*. The lengths are those of the operands' parent.
private func isLine(_ elem: Element, _ over: Transform?) -> Bool {
    let frame = composedFrames(over, elem.transform)
    switch elem {
    case .line: return true
    case .polyline(let p):
        guard p.fill == nil && p.fillGradient == nil else { return false }
        guard let first = p.points.first, let last = p.points.last else { return true }
        return !isNear(first, last, frame)
    case .path(let p) where p.fill == nil && p.fillGradient == nil:
        let closed = pathPieces(p.d).allSatisfy { piece in
            let (sides, z) = pieceSides(piece)
            return isClosedPiece(sides, z, frame)
        }
        if !closed { return true }
        let outline = Outline(path: p.d, rule: BoolFillRule(p.fillRule))
        return !outlineHasArea([frame.map(outline.mapped) ?? outline])
    default: return false
    }
}

/// The paint of a shape as the drawing shows it, under `over`.
private func shownPaint(_ elem: Element, _ over: Transform?, _ resolver: ElementResolver) -> Paint {
    firstWithArea(elem, over, 1.0, resolver)?.0 ?? Paint(of: elem, under: over)
}

/// The paint of the first leaf that has an area where all counts, as in a
/// compound shape, and the product of the opacities from `elem` down to it.
private func firstWithArea(_ elem: Element, _ over: Transform?, _ above: Double, _ resolver: ElementResolver) -> (Paint, Double)? {
    func inMembers(_ children: [Element]) -> (Paint, Double)? {
        let (over, above) = (composedFrames(over, elem.transform), above * elem.opacity)
        for c in children {
            if let found = firstWithArea(c, over, above, resolver) { return found }
        }
        return nil
    }
    switch elem {
    case .group(let g): return inMembers(g.children)
    case .layer(let l): return inMembers(l.children)
    case .live(.reference(let r)):
        guard let plain = r.detached(resolver) else { return nil }
        return firstWithArea(plain, over, above, Within(outside: resolver, original: r.target))
    case .live(.transformed(let t)):
        let released = t.released()
        guard case .live(.transformed(let same)) = released, same == t else {
            return firstWithArea(released, over, above, resolver)
        }
        // As it is drawn: what is under the operation, mapped.
        let (over, above) = (composedFrames(over, elem.transform), above * elem.opacity)
        if case .live(.reference(let r)) = t.child {
            guard let drawn = r.drawn(resolver) else { return nil }
            var worn = CommonWorn(of: t.child)
            worn.id = nil
            let around = worn.on(.group(Group(children: [drawn])))
            return firstWithArea(mapElementGeometry(around, t.matrix), over, above,
                                 Within(outside: resolver, original: r.target))
        }
        return (Paint(of: t.child, under: composedFrames(over, t.matrix)), above * t.child.opacity)
    default:
        var visiting = VisitSet()
        let outlines = leaves(elem, over, resolver, &visiting).map(\.outline)
        return outlineHasArea(outlines) ? (Paint(of: elem, under: over), above * elem.opacity) : nil
    }
}

/// The selected elements in the order of the document, when there are two or
/// more with the same parent; `depth` is the least length of their paths.
private func selectedEntries(_ doc: Document, depth: Int) -> [Entry]? {
    let paths = Set(doc.selection.map(\.path)).sorted { $0.lexicographicallyPrecedes($1) }
    guard let first = paths.first, !first.isEmpty, paths.count >= 2, first.count >= depth,
          paths.allSatisfy({ !$0.isEmpty && $0.dropLast() == first.dropLast() }) else { return nil }
    let resolver = DocResolver(doc)
    var out: [Entry] = []
    for p in paths {
        guard let elem = doc.tryGetElement(p) else { return nil }
        out.append(Entry(path: p, elem: elem, resolver: resolver))
    }
    // What stands in a locked group or layer is locked too.
    let withinLocked = (1..<first.count).contains { doc.tryGetElement(Array(first[..<$0]))?.isLocked ?? false }
    return withinLocked ? out.map(Entry.init(withinLocked:)) : out
}

// MARK: - What is told

/// Why an element without a shape cannot cut: a group for its undermost
/// member's reason.
private func reason(_ node: Node) -> Why {
    switch node {
    case .line: return .line
    case .rest(_, let why): return why
    case .group(_, _, let members): return members.first.map(reason) ?? .nothing
    case .shape: return .nothing
    }
}

/// What the notice `boolean_left_out_notice` tells. Its sentences are in the
/// YAML, one for each of these.
public enum BooleanTold: Equatable {
    /// The cutter cannot cut: "text", "line", "locked", "far", "nothing".
    case cannotCut(String)
    case texts(Int)
    /// So many reach too far.
    case far(Int)
    case lines(Int)

    /// The parameters of the notice.
    public var params: [String: Any] {
        switch self {
        case .cannotCut(let who): return ["what": "cutter_\(who)", "many": false]
        case .texts(let n): return ["what": "texts", "many": n > 1]
        case .far(let n): return ["what": "far", "many": n > 1]
        case .lines(let n): return ["what": "lines", "many": n > 1]
        }
    }
}

private func cannotCut(_ node: Node) -> BooleanTold {
    switch reason(node) {
    case .text: return .cannotCut("text")
    case .line: return .cannotCut("line")
    case .locked: return .cannotCut("locked")
    case .far: return .cannotCut("far")
    case .nothing: return .cannotCut("nothing")
    }
}

/// The texts of what takes no part, else what reaches too far; of lines only
/// `withLines`, where a line would have taken part.
private func textsOrFar(_ left: [Entry], withLines: Bool) -> BooleanTold? {
    let texts = left.reduce(0) { $0 + $1.texts }
    let far = left.reduce(0) { $0 + $1.far + (withLines ? $1.farLines : 0) }
    return texts > 0 ? .texts(texts) : far > 0 ? .far(far) : nil
}

private func linesLeft(_ n: Int) -> BooleanTold? { n > 0 ? .lines(n) : nil }

// MARK: - The nine operations

/// What becomes of the shapes of one operand.
private enum Made {
    /// The operation takes nothing of it.
    case same
    /// These are its results; none when nothing is left.
    case parts([ResultRegion])
}

/// One of the nine operations on what is selected. An unknown name does
/// nothing. `mint` gives new ids.
func booleanOperate(_ doc: Document, _ op: String, _ options: BooleanOptions, mint: @escaping () -> String) -> BooleanOutcome {
    guard let entries = selectedEntries(doc, depth: 2) else { return BooleanOutcome() }
    let cutter: Int?
    switch op {
    case "subtract_front", "crop": cutter = entries.count - 1
    case "subtract_back": cutter = 0
    case "union", "intersection", "exclude", "divide", "trim", "merge": cutter = nil
    default: return BooleanOutcome()
    }
    if let c = cutter, entries[c].shapes.isEmpty {
        return BooleanOutcome(told: cannotCut(entries[c].node))
    }
    let told = textsOrFar(entries, withLines: op != "union")
    // In Union every line takes no part.
    let operands = entries.indices.filter { !entries[$0].shapes.isEmpty || op != "union" && !entries[$0].lines.isEmpty }
    let shapes = entries.indices.filter { !entries[$0].shapes.isEmpty }
    let ofAll = ["union", "intersection", "exclude"].contains(op)
    guard ofAll ? shapes.count >= 2 : operands.count >= 2 && !shapes.isEmpty else {
        return BooleanOutcome(told: told)
    }
    let work = Work(doc: doc, op: op, options: options, entries: entries, operands: operands, shapes: shapes,
                    cutter: cutter, mint: mint)
    let done = ofAll ? work.oneOfAll() : op == "divide" ? work.divided() : work.oneOfEach()
    return BooleanOutcome(edit: done.flatMap(work.placed), told: told)
}

/// What stands where an operand stood.
private struct Slot {
    var results: [Element] = []
    /// The operand itself where it is as it was, or the group that stays of it.
    var stays: Element?
    /// Whether what stays is the very operand. Rust asks whether both are one
    /// allocation; an element here has no address, so it is told.
    var isAsItWas = false
    /// Whether the results lie above what stays.
    var above = false

    var count: Int { results.count + (stays == nil ? 0 : 1) }
}

/// For each line of an entry what is left of it, nil where it is not cut.
private typealias Cut = [[Element]?]

private final class Work {
    let doc: Document
    let op: String
    let options: BooleanOptions
    let entries: [Entry]
    /// The entries that take part, and those of them with a shape.
    let operands: [Int]
    let shapes: [Int]
    let cutter: Int?
    var ids: Set<String>
    let mint: () -> String

    init(doc: Document, op: String, options: BooleanOptions, entries: [Entry], operands: [Int], shapes: [Int],
         cutter: Int?, mint: @escaping () -> String) {
        self.doc = doc
        self.op = op
        self.options = options
        self.entries = entries
        self.operands = operands
        self.shapes = shapes
        self.cutter = cutter
        self.ids = doc.elementIds
        self.mint = mint
    }

    func newId() -> String? {
        mintUniqueIds(1, existing: &ids, mint: mint)?.last
    }

    func outlines() -> [[Outline]] {
        shapes.map { entries[$0].shapes.map(\.leaf.outline) }
    }

    /// What leads into the operands' own numbers when all shapes wear one and
    /// the same transform and no group around them has one: there their rings
    /// begin where they always did.
    func home() -> Transform? {
        let all = shapes.flatMap { entries[$0].shapes }
        guard let one = all.first?.leaf.frame else { return nil }
        return all.allSatisfy { $0.leaf.frame == one && $0.leaf.elem.transform == one } ? one.inverse() : nil
    }

    /// Union, Intersection and Exclude.
    func oneOfAll() -> [Slot]? {
        let op = self.op
        func keep(_ c: [Bool]) -> Bool {
            switch op {
            case "union": return c.contains(true)
            case "intersection": return !c.contains(false)
            default: return c.filter { $0 }.count % 2 == 1
            }
        }
        guard let region = withNet(home: home(), outlines(), { $0.region(keep, .all) }) else { return nil }
        let made = united(region, shapes, nil)
        func line(_ covers: [LineCover]) -> Bool {
            if op == "intersection" { return !covers.contains(.outside) }
            return covers.contains(.on) || covers.filter { $0 == .inside }.count % 2 == 0
        }
        var done = nothingYet()
        if let made { done[shapes[0]].results.append(made) }
        for i in operands {
            let cut: Cut = op == "union" ? Array(repeating: nil, count: entries[i].lines.count) : cutLines(i, line)
            restOf(i, cut, &done)
        }
        return done
    }

    /// Subtract Front and Back, Crop, Trim and Merge.
    func oneOfEach() -> [Slot]? {
        let op = self.op
        let cutterAt = cutter.flatMap { c in shapes.firstIndex(of: c) }
        // Whether the operation takes what these shapes cover from shape i.
        func takes(_ i: Int, _ c: [Bool]) -> Bool {
            if let k = cutterAt { return c[k] != (op == "crop") }
            return c[(i + 1)...].contains(true)
        }
        let outlines = self.outlines()
        let found = withNet(home: home(), outlines) { net -> ([Made?], [([Int], ResultRegion)])? in
            var made: [Made?] = []
            for i in outlines.indices {
                if i == cutterAt {
                    made.append(nil)
                } else {
                    guard let m = trimmed(net, outlines, i, { takes(i, $0) }) else { return nil }
                    made.append(m)
                }
            }
            var merged: [([Int], ResultRegion)] = []
            for group in op == "merge" ? self.sameFill(made) : [] {
                guard let region = net.region({ c in c.lastIndex(of: true).map(group.contains) ?? false }, .all) else { return nil }
                merged.append((group, region))
            }
            return (made, merged)
        }
        guard let (made, merged) = found else { return nil }
        var done = nothingYet()
        for i in operands {
            if i == cutter {
                restOf(i, Array(repeating: nil, count: entries[i].lines.count), &done)
                continue
            }
            // The numbers of the covers are those of the shapes.
            let above = shapes.indices.filter { shapes[$0] > i }
            let cut = cutLines(i) { c in
                if let k = cutterAt { return op == "crop" ? c[k] != .outside : c[k] != .inside }
                return above.allSatisfy { c[$0] != .inside }
            }
            guard let at = shapes.firstIndex(of: i) else {
                restOf(i, cut, &done)
                continue
            }
            if let (g, region) = merged.first(where: { $0.0.contains(at) }) {
                restOf(i, cut, &done)
                if g[0] == at, let one = united(region, g.map { shapes[$0] }, entries[i].shapes[0].paint) {
                    done[i].results.append(one)
                }
                continue
            }
            switch made[at] {
            case .same?: unchanged(i, cut, &done)
            case .parts(let parts)?:
                restOf(i, cut, &done)
                for r in parts where !r.isEmpty {
                    if let one = single(i, at, r, nil, done) { done[i].results.append(one) }
                }
            case nil: break
            }
        }
        return done
    }

    /// The groups of results that Merge unites, by the numbers of their shapes.
    func sameFill(_ made: [Made?]) -> [[Int]] {
        func paint(_ k: Int) -> Paint { entries[shapes[k]].shapes[0].paint }
        func filled(_ k: Int) -> Bool { paint(k).fill != nil || paint(k).fillGradient != nil }
        func left(_ k: Int) -> Bool {
            switch made[k] {
            case .same?: return true
            case .parts(let p)?: return p.contains { !$0.isEmpty }
            case nil: return false
            }
        }
        var groups: [[Int]] = []
        for k in made.indices where left(k) && filled(k) {
            if let g = groups.firstIndex(where: { paint($0[0]).sameFill(paint(k)) }) {
                groups[g].append(k)
            } else {
                groups.append([k])
            }
        }
        return groups.filter { $0.count > 1 }
    }

    func divided() -> [Slot]? {
        let outlines = self.outlines()
        let found = withNet(home: home(), outlines) { net -> ([([Bool], ResultRegion)], [Bool])? in
            var out: [([Bool], ResultRegion)] = []
            for set in net.covers() {
                guard let top = set.lastIndex(of: true), let region = net.region({ $0 == set }, .one(top)) else { return nil }
                if !region.isEmpty { out.append((set, region)) }
            }
            // One so thin that no circle fits into it has no region. It stays as
            // it is, unless what lies above covers it.
            var thin: [Bool] = []
            for k in outlines.indices {
                var none = !out.contains { $0.0[k] }
                if none {
                    guard let alone = net.region({ $0[k] }, .one(k)) else { return nil }
                    none = alone.isEmpty
                }
                thin.append(none && !liesInWhatGoes(outlines, k) { $0[(k + 1)...].contains(true) })
            }
            return (out, thin)
        }
        guard let (regions, thin) = found else { return nil }
        // The list, built operand by operand. An entry is the set of the shapes
        // so far that cover it, or what is left of a line.
        enum Item {
            case region([Bool])
            /// (entry, line, what is left of it).
            case line(Int, Int, LineLeft)
        }
        var list: [Item] = []
        // The parts of each line, by entry and line.
        var parts: [[[LineLeft]]] = entries.map { Array(repeating: [], count: $0.lines.count) }
        var n = 0
        for i in operands {
            let entry = entries[i]
            let above = entry.shapes.isEmpty ? n : n + 1
            for (k, line) in entry.lines.enumerated() {
                let sets = list.compactMap { item -> [Bool]? in
                    if case .region(let s) = item { return s }
                    return nil
                }
                for left in dividedLine(line, outlines, sets, n, above) {
                    if !entry.isGroup { list.append(.line(i, k, left)) }
                    parts[i][k].append(left)
                }
            }
            if entry.shapes.isEmpty { continue }
            func there(_ set: [Bool]) -> Bool { regions.contains { $0.0.starts(with: set) } }
            var next: [Item] = []
            for item in list {
                if case .region(let s) = item {
                    next += [s + [true], s + [false]].filter(there).map(Item.region)
                } else {
                    next.append(item)
                }
            }
            let new = Array(repeating: false, count: n) + [true]
            if there(new) { next.append(.region(new)) }
            list = next
            n += 1
        }

        func owner(_ set: [Bool]) -> Int { set.lastIndex(of: true) ?? 0 }
        // How many regions belong to a shape, and whether it is as it was.
        func own(_ k: Int) -> Int { regions.filter { owner($0.0) == k }.count }
        func same(_ k: Int) -> Bool { thin[k] || own(k) == 1 && regions.filter { $0.0[k] }.count == 1 }
        var done = nothingYet()
        for i in operands {
            var cut: Cut = []
            for (k, lefts) in parts[i].enumerated() { cut.append(lineParts(i, k, lefts)) }
            if let k = shapes.firstIndex(of: i) {
                if !same(k) {
                    restOf(i, cut, &done)
                } else if !(options.divideRemoveUnpainted && holdsOnlyUnpainted(entries[i].node, entries[i])) {
                    unchanged(i, cut, &done)
                }
            } else if entries[i].isGroup {
                restOf(i, cut, &done)
            }
        }
        for item in list {
            switch item {
            case .region(let set):
                let k = owner(set)
                let i = shapes[k]
                let unpainted = options.divideRemoveUnpainted && entries[i].shapes[0].paint.isNone
                if same(k) || unpainted { continue }
                guard let region = regions.first(where: { $0.0 == set })?.1 else { continue }
                let id: String?? = own(k) > 1 ? .some(newId()) : nil
                if let made = single(i, k, region, id, done) { done[i].results.append(made) }
            case .line(let i, let k, let left):
                let line = entries[i].lines[k]
                if options.divideRemoveUnpainted && line.elem.stroke == nil && line.elem.strokeGradient == nil { continue }
                if parts[i][k].count == 1 && left.isWhole(line.pieces) {
                    done[i].stays = entries[i].elem
                    done[i].isAsItWas = true
                    continue
                }
                done[i].results += ofLine(i, k, left, several: parts[i][k].count > 1, divide: true)
            }
        }
        return done
    }

    /// Whether nothing is in an operand but shapes without paint.
    func holdsOnlyUnpainted(_ node: Node, _ e: Entry) -> Bool {
        switch node {
        case .shape(let k, _): return e.shapes[k].paint.isNone
        case .group(_, _, let members): return members.allSatisfy { holdsOnlyUnpainted($0, e) }
        case .line, .rest: return false
        }
    }

    /// The elements of a line of a group in Divide; nil when it is not cut.
    func lineParts(_ i: Int, _ k: Int, _ lefts: [LineLeft]) -> [Element]? {
        if lefts.count == 1 && lefts[0].isWhole(entries[i].lines[k].pieces) { return nil }
        if !entries[i].isGroup { return nil }
        return lefts.flatMap { ofLine(i, k, $0, several: lefts.count > 1, divide: true) }
    }

    // MARK: where things go

    func nothingYet() -> [Slot] {
        entries.map { _ in Slot() }
    }

    /// An operand whose shapes stay as they are.
    func unchanged(_ i: Int, _ cut: Cut, _ done: inout [Slot]) {
        let (left, changed) = rebuilt(entries[i].node, used: false, cut)
        done[i].stays = left.last
        done[i].isAsItWas = !changed
    }

    /// An operand whose shapes are used up: a group stays with what else is in
    /// it, a line leaves its stretches. The results of a group lie directly
    /// below what stays of it, so that a text on a shape still lies on it;
    /// above only when all that is left lay below the shapes.
    func restOf(_ i: Int, _ cut: Cut, _ done: inout [Slot]) {
        let e = entries[i]
        let (left, changed) = rebuilt(e.node, used: true, cut)
        if e.isGroup || !changed {
            done[i].stays = left.last
            done[i].isAsItWas = !changed
            done[i].above = allLeftLiesBelow(e.node, cut)
        } else {
            done[i].results += left
        }
    }

    /// The document with what each operand leaves in its place; nil when that
    /// is each operand itself.
    func placed(_ done: [Slot]) -> (Document, PathRemap)? {
        var done = done
        for i in done.indices { done[i].results = Element.keepingMaskIdsOnce(done[i].results) }
        func isAsItWas(_ i: Int) -> Bool {
            done[i].results.isEmpty && stood(i)
        }
        func stood(_ i: Int) -> Bool {
            guard let e = done[i].stays else { return false }
            return done[i].isAsItWas || e == entries[i].elem
        }
        if operands.allSatisfy(isAsItWas) { return nil }
        guard let first = entries.first?.path, !first.isEmpty else { return nil }
        let parent = Array(first.dropLast())
        var doc = self.doc
        var steps: [PathRemap] = []
        for i in operands.reversed() {
            let (path, slot) = (entries[i].path, done[i])
            if let e = slot.stays {
                if !stood(i) { doc = doc.replaceElement(path, with: e) }
            } else {
                doc = doc.deleteElement(path)
                steps.append(.delete(delPath: path))
            }
            let start = path[parent.count] + (slot.stays != nil && slot.above ? 1 : 0)
            if !slot.results.isEmpty { doc = doc.insertElements(slot.results, at: parent + [start]) }
            for k in slot.results.indices { steps.append(.insert(parent: parent, index: start + k)) }
        }
        // All that comes out is selected, and what was and took no part.
        var chosen: [ElementSelection] = []
        var (more, fewer) = (0, 0)
        for (i, e) in entries.enumerated() {
            let now = e.path[parent.count] + more - fewer
            let n = operands.contains(i) ? done[i].count : 1
            chosen += (now..<now + n).map { ElementSelection.all(parent + [$0]) }
            (more, fewer) = (more + n, fewer + 1)
        }
        return (doc.replacing(selection: chosen), .sequence(steps))
    }

    // MARK: what the results wear

    /// A result of several operands, and of a group with several leaves.
    func wornBySeveral(_ of: [Int]) -> CommonWorn {
        let elems = of.flatMap { entries[$0].shapes }.map(\.leaf.elem)
        func commonToAll<T: Equatable>(_ all: [CommonWorn], _ get: (CommonWorn) -> T, _ plain: T) -> T {
            guard let first = all.first.map(get) else { return plain }
            return all.dropFirst().allSatisfy { get($0) == first } ? first : plain
        }
        let all = elems.map(CommonWorn.init(of:))
        let top = entries[of[of.count - 1]]
        var out = CommonWorn()
        out.opacity = top.shapes[0].opacity
        out.blendMode = top.countsAs.blendMode
        let worn = commonToAll(all, { $0.transform }, nil)
        out.transform = worn?.inverse() == nil ? nil : worn
        out.visibility = commonToAll(all, { $0.visibility }, out.visibility)
        out.mask = commonToAll(all, { $0.mask }, nil)
        out.toolOrigin = commonToAll(all, { $0.toolOrigin }, nil)
        out.name = commonToAll(all.filter { $0.name != nil }, { $0.name }, nil)
        return out
    }

    /// The result of several operands. `under` is the paint of the undermost,
    /// whose fill a united one of Merge has.
    func united(_ region: ResultRegion, _ of: [Int], _ under: Paint?) -> Element? {
        var common = wornBySeveral(of)
        let leaves = shapes.map { of.contains($0) ? entries[$0].shapes.map(\.leaf) : [] }
        guard let made = resultOfSeveral(region, leaves, wears: common.transform, removeIdle: options.removeRedundantPoints)
        else { return nil }
        if of.contains(where: { entries[$0].hadId }) { common.id = newId() }
        let top = entries[of[of.count - 1]].shapes[0].paint
        return dressed(made, under ?? top, top, common)
    }

    /// The result of one operand. `at` is its number among the shapes, `id` a
    /// new id in the place of its own. What stays of a group is in `done`: it
    /// keeps an id that it has.
    func single(_ i: Int, _ at: Int, _ region: ResultRegion, _ id: String??, _ done: [Slot]) -> Element? {
        let e = entries[i]
        let first = e.shapes[0]
        var common = e.shapes.count > 1 ? wornBySeveral([i]) : CommonWorn(of: first.leaf.elem)
        if e.isGroup && e.shapes.count == 1 {
            common.opacity = first.opacity
            common.blendMode = e.countsAs.blendMode
        }
        if common.transform?.inverse() == nil { common.transform = nil }
        if let id {
            common.id = id
        } else {
            var isInstance = false
            if case .live(.reference) = e.elem { isInstance = true }
            let own = e.shapes.count == 1 ? first.id : isInstance || op == "divide" ? e.elem.id : nil
            common.id = own.flatMap { id in done[i].stays.map { hasId($0, id) } == true ? nil : id }
        }
        let whole = region.outline
        let kept = options.removeRedundantPoints ? tidyOutline(whole) : whole
        // Width points and a brush stay with a path that is cut but not divided.
        var profile: Path?
        if case .path(let p) = first.leaf.elem, id == nil, !first.transformed { profile = p }
        var widths: [StrokeWidthPoint] = []
        if let p = profile, !p.widthPoints.isEmpty, region.rings.count == 1 {
            // Where nothing of the old line is left there is no width to keep.
            widths = closedShare(p, region, at, common.transform, kept.rings.first?.first?.a)
        }
        let brush = profile?.strokeBrush
        guard var made = resultOfOutline(outlineBack(kept, common.transform), asPath: !widths.isEmpty || brush != nil)
        else { return nil }
        if case .path(var p) = made {
            p.widthPoints = widths
            p.strokeBrushOverrides = brush == nil ? nil : profile?.strokeBrushOverrides
            p.strokeBrush = brush
            made = .path(p)
        }
        return dressed(made, first.paint, first.paint, common)
    }

    // MARK: lines

    /// What is left of each line of an entry. `keep` gets the way a stretch lies
    /// to each of the shapes.
    func cutLines(_ i: Int, _ keep: ([LineCover]) -> Bool) -> Cut {
        let entry = entries[i]
        if entry.lines.isEmpty { return [] }
        var others = outlines()
        // An own shape of its group says nothing to a line: it is out of it.
        let own = shapes.firstIndex(of: i)
        if let own { others[own] = [] }
        let isInside = op == "intersection"
        return entry.lines.enumerated().map { k, line in
            let left = keptOfLine(line.pieces, lineStretches(line.pieces, others)) { c in
                var c = c
                if let own, isInside { c[own] = .inside }
                return keep(c)
            }
            return left.isWhole(line.pieces) ? nil : ofLine(i, k, left, several: false, divide: false)
        }
    }

    /// The elements for what is left of a line. In Divide those of a line with
    /// several entries get new ids, and so do the several elements that width
    /// points make of one entry.
    func ofLine(_ i: Int, _ k: Int, _ left: LineLeft, several: Bool, divide: Bool) -> [Element] {
        let line = entries[i].lines[k]
        let widths: [StrokeWidthPoint]
        switch line.elem {
        case .line(let l): widths = l.widthPoints
        case .path(let p): widths = p.widthPoints
        default: widths = []
        }
        let each = widths.isEmpty ? (left.stretches.isEmpty ? [] : [left.stretches]) : left.stretches.map { [$0] }
        let place = Place(bbox: gradientBBox(line.elem), frame: line.elem.transform)
        let made = each.map { inPlace(lineOf(line, $0, widths, removeIdle: options.removeRedundantPoints), place, place) }
        return made.enumerated().map { n, e in
            several || made.count > 1 && (divide || n > 0) ? e.withId(newId()) : e
        }
    }
}

/// An element in its paint and with what it wears.
private func dressed(_ e: Element, _ fill: Paint, _ stroke: Paint, _ common: CommonWorn) -> Element {
    var e = common.on(e)
    e = withFillGradient(withFill(e, fill: fill.fill), fillGradient: fill.fillGradient)
    e = withStrokeGradient(withStroke(e, stroke: stroke.stroke), strokeGradient: stroke.strokeGradient)
    return inPlace(e, fill.place, stroke.place)
}

/// `e` with its gradients, which are those of the places given, told anew for
/// its own box (BOOLEAN.md, *Gradients*).
private func inPlace(_ e: Element, _ fill: Place, _ stroke: Place) -> Element {
    if e.fillGradient == nil && e.strokeGradient == nil { return e }
    return withStrokeGradient(withFillGradient(e, fillGradient: fill.on(e.fillGradient, e)), strokeGradient: stroke.on(e.strokeGradient, e))
}

/// Whether an element or one in it has this id.
private func hasId(_ e: Element, _ id: String) -> Bool {
    if e.id == id { return true }
    switch e {
    case .group(let g): return g.children.contains { hasId($0, id) }
    case .layer(let l): return l.children.contains { hasId($0, id) }
    default: return false
    }
}

/// Whether all that is left in a group lay below the undermost of its shapes.
private func allLeftLiesBelow(_ node: Node, _ cut: Cut) -> Bool {
    func above(_ node: Node, _ shapeBelow: inout Bool) -> Bool {
        switch node {
        case .shape:
            shapeBelow = true
            return false
        case .line(let k, _):
            let isGone = k < cut.count && cut[k]?.isEmpty == true
            return shapeBelow && !isGone
        case .rest: return shapeBelow
        case .group(_, _, let members):
            if members.isEmpty { return shapeBelow }
            for m in members where above(m, &shapeBelow) { return true }
            return false
        }
    }
    var shapeBelow = false
    return !above(node, &shapeBelow)
}

/// Shape `i` without what the operation takes, or that it takes nothing.
private func trimmed(_ net: OutlineNet, _ outlines: [[Outline]], _ i: Int, _ takes: ([Bool]) -> Bool) -> Made? {
    guard let lost = net.region({ $0[i] && takes($0) }, .one(i)) else { return nil }
    if lost.isEmpty {
        // One so thin that no circle fits into it has no region at all.
        guard let alone = net.region({ $0[i] }, .one(i)) else { return nil }
        return alone.isEmpty && liesInWhatGoes(outlines, i, takes) ? .parts([]) : .same
    }
    return net.region({ $0[i] && !takes($0) }, .one(i)).map { .parts([$0]) }
}

/// Whether most places on a thin shape are among what the operation takes.
private func liesInWhatGoes(_ outlines: [[Outline]], _ i: Int, _ takes: ([Bool]) -> Bool) -> Bool {
    let places = outlines[i].flatMap { $0.sides }.flatMap { s in [0.21, 0.5, 0.83].map { s.at($0) } }
    let taken = places.filter { takes(coversAt(outlines, $0)) }.count
    return 2 * taken > places.count
}

/// Which shapes cover a point.
private func coversAt(_ outlines: [[Outline]], _ p: Pt) -> [Bool] {
    outlines.map { s in s.contains { ruleSaysInside($0.rule, ringWinding($0.rings, p, down: false)) } }
}

/// The entries of a line in Divide, in their order. `sets` are the regions so
/// far, by which of the first `n` shapes cover them; the shapes from `above`
/// on stand above the line and cover it.
private func dividedLine(_ line: LinePart, _ outlines: [[Outline]], _ sets: [[Bool]], _ n: Int, _ above: Int) -> [LineLeft] {
    let stretches = lineStretches(line.pieces, outlines)
    let outside = sets.count
    func region(_ s: LineStretch) -> Int {
        let below = s.covers[..<n]
        if !below.contains(.on) {
            return sets.firstIndex(of: below.map { $0 == .inside }) ?? outside
        }
        // Along a border: what lies on its two sides.
        let piece = line.pieces[s.piece]
        let mid = 0.5 * (s.from + s.to)
        let i = min(max(saturatingInt(mid.rounded(.down)), 0), piece.sides.count - 1)
        let (p, v) = (piece.sides[i].at(mid - Double(i)), piece.sides[i].speed(mid - Double(i)))
        let l = fmax((v.0 * v.0 + v.1 * v.1).squareRoot(), .leastNormalMagnitude)
        let off = 2.0 * touching / l
        return [1.0, -1.0].compactMap { way -> Int? in
            let at = coversAt(Array(outlines[..<n]), (p.0 - way * off * v.1, p.1 + way * off * v.0))
            return sets.firstIndex(of: zip(below, at).map { c, a in c == .inside || c == .on && a })
        }.min() ?? outside
    }
    var order: [Int] = []
    for s in stretches {
        let r = region(s)
        if !order.contains(r) { order.append(r) }
    }
    let kept = joinedStretches(line.pieces, stretches) { s in s.covers[above...].contains(.inside) ? nil : region(s) }
    // Swift does not promise that its sort keeps equals in their order; the
    // number behind settles it.
    func at(_ r: Int) -> Int { order.firstIndex(of: r) ?? -1 }
    return kept.enumerated().sorted { (at($0.element.0), $0.offset) < (at($1.element.0), $1.offset) }.map(\.element.1)
}

/// A node after the operation, and whether anything of it is changed: without
/// its shapes when they are `used`, its lines as `cut`. A group that is emptied
/// goes; one of which nothing took part stays.
private func rebuilt(_ node: Node, used: Bool, _ cut: Cut) -> ([Element], Bool) {
    switch node {
    case .rest(let e, _): return ([e], false)
    case .shape(_, let e): return used ? ([], true) : ([e], false)
    case .line(let k, let e):
        if k < cut.count, let parts = cut[k] { return (parts, true) }
        return ([e], false)
    case .group(let was, let elem, let members):
        let each = members.map { rebuilt($0, used: used, cut) }
        if !each.contains(where: \.1) { return ([was], false) }
        let children = each.flatMap(\.0)
        if children.isEmpty { return ([], true) }
        switch elem {
        case .layer(var l):
            l.children = children
            return ([.layer(l)], true)
        case .group(var g):
            g.children = children
            return ([.group(g)], true)
        default: return ([was], false)
        }
    }
}

// MARK: - Lines and width points

/// One element for these stretches of a line, with everything it wore.
private func lineOf(_ line: LinePart, _ stretches: [(Int, Double, Double)], _ widths: [StrokeWidthPoint], removeIdle: Bool) -> Element {
    // Each stretch as sides in the line's own numbers.
    let sides = stretches.map { s -> ([OutlineSide], Bool) in
        let whole = line.own[s.0].closed && isWholePiece(line.own[s.0], s)
        let own = sidesBetween(line.own[s.0], s.1, s.2)
        if !removeIdle { return (own, whole) }
        let there = sidesBetween(line.pieces[s.0], s.1, s.2)
        let tidied = whole ? withoutIdle(there) : openWithoutIdle(there)
        // Without an inverse nothing leads back into the line's own numbers.
        let same = tidied.count == there.count || line.frame.map { $0.inverse() == nil } ?? false
        return (same ? own : placedSides(tidied, line.frame?.inverse()), whole)
    }
    var share = widths
    if !widths.isEmpty && stretches.count == 1 {
        let one = stretches[0]
        let own = line.own[one.0]
        share = widthShare(widths, lineRuns(own, one, Shares(Array(own.sides[..<line.painted[one.0]]))))
    }
    if sides.count == 1, !sides[0].1 {
        let s = sides[0].0
        let (a, b) = (s[0].a, s[s.count - 1].b)
        switch line.elem {
        case .line(var l):
            (l.x1, l.y1, l.x2, l.y2, l.widthPoints) = (a.0, a.1, b.0, b.1, share)
            return .line(l)
        case .polyline(var p):
            p.points = s.map(\.a) + [b]
            return .polyline(p)
        default: break
        }
    }
    var d: [PathCommand] = []
    for (s, whole) in sides {
        d.append(.moveTo(s[0].a.0, s[0].a.1))
        for (k, side) in s.enumerated() where !(whole && k + 1 == s.count && side.isStraight) {
            d.append(side.command)
        }
        if whole { d.append(.closePath) }
    }
    if case .path(var p) = line.elem {
        (p.d, p.widthPoints) = (d, share)
        return .path(p)
    }
    var made = Path(d: d, fillRule: .nonzero)
    (made.stroke, made.strokeGradient, made.widthPoints) = (line.elem.stroke, line.elem.strokeGradient, share)
    return CommonWorn(of: line.elem).on(.path(made))
}

/// Where the places of a piece lie along it, as shares of its length.
private struct Shares {
    var sides: [OutlineSide]
    var before: [Double] = []
    var total = 0.0

    init(_ sides: [OutlineSide]) {
        self.sides = sides
        for s in sides {
            before.append(total)
            total += sideLength(s, 0.0, 1.0)
        }
    }
    /// The share at `t` of the side `i`; nil for a side that is not painted.
    func at(_ i: Int, _ t: Double) -> Double? {
        guard i < sides.count, total > 0.0 else { return nil }
        return i + 1 == sides.count && t == 1.0 ? 1.0 : (before[i] + sideLength(sides[i], 0.0, t)) / total
    }
}

/// A part of a new line: how long it is, and from where to where it was on the
/// old one, as shares of that; nil for what was not on it.
private struct Run {
    var length: Double
    var was: (Double, Double)?
}

private func both(_ a: Double?, _ b: Double?) -> (Double, Double)? {
    guard let a, let b else { return nil }
    return (a, b)
}

private func lineRuns(_ piece: LinePiece, _ s: (Int, Double, Double), _ places: Shares) -> [Run] {
    let n = piece.sides.count
    var runs: [Run] = []
    var at = s.1
    while at < s.2 {
        let i = at.rounded(.down)
        let end = fmin(s.2, i + 1.0)
        let k = max(saturatingInt(i), 0) % n
        runs.append(Run(length: sideLength(piece.sides[k], at - i, end - i), was: both(places.at(k, at - i), places.at(k, end - i))))
        at = end
    }
    return runs
}

/// The width points of a cut path on the one new ring of its result, which
/// will begin at the anchor `first`.
private func closedShare(_ old: Path, _ region: ResultRegion, _ at: Int, _ worn: Transform?, _ first: Pt?) -> [StrokeWidthPoint] {
    let rings = pathPieces(old.d).map(pieceSides).filter { !$0.0.isEmpty }
        .map { sides, z in Shares(z ? closedRing(sides) : sides) }
    let home = worn?.inverse()
    let new = region.rings[0]
    let begin = new.firstIndex { s in first.map { s.side.a == $0 } ?? false } ?? 0
    let runs = (new[begin...] + new[..<begin]).map { s -> Run in
        let side = home.map(s.side.mapped) ?? s.side
        var was: (Double, Double)?
        if let o = s.sources.first(where: { $0.operand == at && $0.leaf == 0 }), o.ring < rings.count {
            was = both(rings[o.ring].at(o.index, o.t0), rings[o.ring].at(o.index, o.t1))
        }
        return Run(length: sideLength(side, 0.0, 1.0), was: was)
    }
    return widthShare(old.widthPoints, runs)
}

/// The width points of a new line, so that it is everywhere as wide as the old
/// one was there.
private func widthShare(_ old: [StrokeWidthPoint], _ runs: [Run]) -> [StrokeWidthPoint] {
    // Parts that follow one another on the old line too are one.
    var joined: [Run] = []
    for r in runs {
        if let last = joined.last, let was = last.was, let next = r.was,
           abs(was.1 - next.0) < 1e-12, (was.1 > was.0) == (next.1 > next.0) {
            joined[joined.count - 1] = Run(length: last.length + r.length, was: (was.0, next.1))
        } else {
            joined.append(r)
        }
    }
    let total = sumOf(joined.map(\.length))
    var out: [StrokeWidthPoint] = []
    var before = 0.0
    for r in joined {
        if let (from, to) = r.was {
            let (lo, hi) = (fmin(from, to), fmax(from, to))
            func between(_ t: Double) -> Bool { t > lo && t < hi }
            var ts = [lo, hi] + old.map(\.t).filter(between)
            // Between two old points of which one is cut away the width does
            // not run evenly: some more points in between.
            for (p, q) in zip(old, old.dropFirst()) {
                let (a, b) = (p.t, q.t)
                if b > lo && a < hi && !(a >= lo && b <= hi) {
                    ts += (1..<8).map { a + (b - a) * Double($0) / 8.0 }.filter(between)
                }
            }
            ts.sort { $0.totalOrder($1) < 0 }
            var apart: [Double] = []
            for t in ts where !(apart.last.map { abs(t - $0) < 1e-9 } ?? false) { apart.append(t) }
            if from > to { apart.reverse() }
            for t in apart {
                let along = hi > lo ? (t - from) / (to - from) : 0.0
                let (left, right) = evaluateWidthAt(old, t)
                // The other way along it the two sides change places.
                let place = total > 0.0 ? ((before + along * r.length) / total).held(0.0, 1.0) : 0.0
                let point = from > to ? StrokeWidthPoint(t: place, widthLeft: right, widthRight: left)
                    : StrokeWidthPoint(t: place, widthLeft: left, widthRight: right)
                if out.last != point { out.append(point) }
            }
        }
        before += r.length
    }
    return out
}

// MARK: - Compound shapes

/// A compound shape of what is selected and can go in (BOOLEAN.md, *Compound
/// shapes from the panel*).
func booleanMakeCompound(_ doc: Document, _ operation: CompoundOperation) -> BooleanOutcome {
    guard let entries = selectedEntries(doc, depth: 1), let last = entries.last else { return BooleanOutcome() }
    if operation == .subtractFront && last.shapes.isEmpty {
        return BooleanOutcome(told: cannotCut(last.node))
    }
    let left = entries.filter { $0.shapes.isEmpty }
    let told = textsOrFar(left, withLines: false)
        ?? (operation == .union ? nil : linesLeft(left.reduce(0) { $0 + linesIn($1.node) }))
    let operands = entries.filter { !$0.shapes.isEmpty }
    guard operands.count >= 2, let top = operands.last else { return BooleanOutcome(told: told) }
    // In a compound more has an area than the shapes: LIVE.md, *Compound shapes*.
    let (paint, opacity) = firstWithArea(top.countsAs, nil, 1.0, DocResolver(doc)) ?? (top.shapes[0].paint, top.shapes[0].opacity)
    let compound = Element.live(.compoundShape(CompoundShape(
        operation: operation, operands: operands.map(\.elem), name: nil, fill: paint.fill, stroke: paint.stroke,
        opacity: opacity, blendMode: top.countsAs.blendMode)))
    var new = doc
    var steps: [PathRemap] = []
    for e in operands.reversed() {
        new = new.deleteElement(e.path)
        steps.append(.delete(delPath: e.path))
    }
    let at = operands[0].path
    new = new.insertElements([compound], at: at)
    let (parent, index) = (Array(at.dropLast()), at[at.count - 1])
    steps.append(.insert(parent: parent, index: index))
    var chosen = [index]
    for e in left {
        let was = e.path[parent.count]
        let gone = operands.filter { $0.path[parent.count] < was }.count
        chosen.append(was > index ? was - gone + 1 : was)
    }
    chosen.sort()
    return BooleanOutcome(edit: (new.replacing(selection: chosen.map { .all(parent + [$0]) }), .sequence(steps)), told: told)
}

/// The lines in what does not go in, themselves or in a group.
private func linesIn(_ node: Node) -> Int {
    switch node {
    case .line, .rest(_, .line): return 1
    case .group(_, _, let members): return members.reduce(0) { $0 + linesIn($1) }
    default: return 0
    }
}
