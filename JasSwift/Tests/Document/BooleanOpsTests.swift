import Foundation
import Testing
@testable import JasLib

// Tests of the nine operations and of making a compound shape, by the examples
// and tables of specification/BOOLEAN.md: twins of those in the Rust app's
// `boolean_ops_tests.rs`. Where the outlines run has its own tests in
// `OutlineBooleanTests.swift`.

private let red = Color(r: 1, g: 0, b: 0), blue = Color(r: 0, g: 0, b: 1)

private func with(_ e: Element, _ set: (inout CommonWorn) -> Void) -> Element {
    var c = CommonWorn(of: e)
    set(&c)
    return c.on(e)
}
private func rect(_ x: Double, _ y: Double, _ w: Double, _ h: Double, rx: Double = 0, ry: Double = 0, stroke: Stroke? = nil) -> Element {
    .rect(Rect(x: x, y: y, width: w, height: h, rx: rx, ry: ry, fill: Fill(color: red), stroke: stroke))
}
private func disc(_ cx: Double, _ cy: Double, _ r: Double) -> Element {
    .ellipse(Ellipse(cx: cx, cy: cy, rx: r, ry: r, fill: Fill(color: blue)))
}
private func polygon(_ points: [Pt]) -> Element { .polygon(Polygon(points: points, fill: Fill(color: red))) }
private func polyline(_ points: [Pt]) -> Element { .polyline(Polyline(points: points, fill: Fill(color: red))) }
private func line(_ x1: Double, _ y1: Double, _ x2: Double, _ y2: Double) -> Element {
    .line(Line(x1: x1, y1: y1, x2: x2, y2: y2, stroke: Stroke(color: red, width: 2)))
}
private func text() -> Element {
    .text(Text(x: 0, y: 0, tspans: [Tspan(id: 0, content: "hello")], fontSize: 12, fill: Fill(color: red)))
}
/// A path without a fill, with a stroke.
private func pen(_ d: [PathCommand]) -> Element { pathOf(d, nil) }
private func pathOf(_ d: [PathCommand], _ fill: Fill? = Fill(color: red)) -> Element {
    .path(Path(d: d, fill: fill, stroke: Stroke(color: blue, width: 1), fillRule: .nonzero))
}
private func m(_ x: Double, _ y: Double) -> PathCommand { .moveTo(x, y) }
private func l(_ x: Double, _ y: Double) -> PathCommand { .lineTo(x, y) }
private func c(_ x1: Double, _ y1: Double, _ x2: Double, _ y2: Double, _ x: Double, _ y: Double) -> PathCommand {
    .curveTo(x1: x1, y1: y1, x2: x2, y2: y2, x: x, y: y)
}
private func group(_ children: [Element]) -> Element { .group(Group(children: children)) }
private func id(_ e: Element, _ id: String) -> Element { with(e) { $0.id = id } }
private func locked(_ e: Element) -> Element { with(e) { $0.locked = true } }
private func under(_ e: Element, _ a: Double, _ d: Double, _ x: Double, _ y: Double) -> Element {
    with(e) { $0.transform = Transform(a: a, b: 0, c: 0, d: d, e: x, f: y) }
}
private func bare(_ e: Element) -> Element { withFill(e, fill: nil) }
private func instance(_ target: String) -> Element {
    .live(.reference(ReferenceElem(target: ElementRef(target), name: nil, id: "i")))
}
private func doc(_ children: [Element], _ chosen: [Int], symbols: [Element] = []) -> Document {
    Document(layers: [Layer(children: children)], symbols: symbols, selection: selectionOf(chosen.map { [0, $0] }))
}
private func selectionOf(_ paths: [[Int]]) -> Selection { Selection(paths.map { ElementSelection.all($0) }) }
private func kids(_ d: Document) -> [Element] { d.layers[0].children }

/// A number with at most four digits after the point.
private func n(_ x: Double) -> String {
    let x = (x * 1e4).rounded() / 1e4
    return x == x.rounded() && abs(x) < 1e15 ? "\(Int(x))" : "\(x)"
}
private func pt(_ p: Pt) -> String { "\(n(p.0)),\(n(p.1))" }
private func showD(_ d: [PathCommand]) -> String {
    d.map { c in
        switch c {
        case .moveTo(let x, let y): return "M\(pt((x, y)))"
        case .lineTo(let x, let y): return "L\(pt((x, y)))"
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y): return "C\(pt((x1, y1))) \(pt((x2, y2))) \(pt((x, y)))"
        case .closePath: return "Z"
        default: return "\(c)"
        }
    }.joined(separator: " ")
}
/// An element in short: its type and numbers, then `#id` when it has one.
private func show(_ e: Element) -> String {
    let what: String
    switch e {
    case .rect(let r): what = "rect \(pt((r.x, r.y))) \(n(r.width))x\(n(r.height))"
    case .ellipse(let e): what = "disc \(pt((e.cx, e.cy))) \(n(e.rx))"
    case .line(let l): what = "line \(pt((l.x1, l.y1))) \(pt((l.x2, l.y2)))"
    case .polygon(let p): what = "polygon " + p.points.map(pt).joined(separator: " ")
    case .polyline(let p): what = "polyline " + p.points.map(pt).joined(separator: " ")
    case .path(let p): what = "path " + showD(p.d)
    case .text: what = "text"
    case .group(let g): what = "(" + g.children.map(show).joined(separator: "; ") + ")"
    case .live(.compoundShape(let c)): what = "compound(" + c.operands.map(show).joined(separator: "; ") + ")"
    case .live(.reference(let r)): what = "instance of \(r.target.id)"
    default: what = "\(e)"
    }
    return e.id.map { "\(what) #\($0)" } ?? what
}

private struct After {
    var doc: Document
    var changed: Bool
    var told: BooleanTold?
    var shown: [String] { kids(doc).map(show) }
    var chosen: [Int] { doc.selection.map { $0.path[1] } }
    var only: Element {
        #expect(shown.count == 1, "\(shown)")
        return kids(doc)[0]
    }
}

private func runDoc(_ d: Document, _ op: String, _ options: BooleanOptions = BooleanOptions()) -> After {
    var count = 0
    let out = booleanOperate(d, op, options, mint: { count += 1; return "new\(count)" })
    return After(doc: out.edit?.0 ?? d, changed: out.edit != nil, told: out.told)
}
/// The operation on these elements, all of them selected.
private func run(_ op: String, _ children: [Element], _ options: BooleanOptions = BooleanOptions()) -> After {
    runDoc(doc(children, Array(children.indices)), op, options)
}
private let noIdle = BooleanOptions(removeRedundantPoints: true)
private let noUnpainted = BooleanOptions(divideRemoveUnpainted: true)

/// The anchors of the outline of a path or polygon.
private func anchors(_ e: Element) -> [Pt] {
    switch e {
    case .path(let p): return Outline(path: p.d, rule: BoolFillRule(p.fillRule)).sides.map(\.a)
    case .polygon(let p): return Outline(points: p.points, rule: .evenodd).sides.map(\.a)
    default: Issue.record("\(show(e))"); return []
    }
}
private func hasAnchors(_ e: Element, _ want: [Pt]) -> Bool {
    let got = anchors(e)
    func has(_ all: [Pt], _ p: Pt) -> Bool { all.contains { ptDist(p, $0) < 1e-4 } }
    return got.count == want.count && got.allSatisfy { has(want, $0) } && want.allSatisfy { has(got, $0) }
}

private let shapeOps = ["union", "intersection", "exclude", "subtract_front", "subtract_back", "crop", "divide", "trim", "merge"]

// MARK: - Which elements take part

@Test func nothingHappensWithoutTwoElementsOfOneParent() {
    let pair = [rect(0, 0, 10, 10), group([rect(5, 5, 10, 10)])]
    var cases = [doc(pair, []), doc(pair, [0]), doc(pair, [0, 7])]
    // Different parents; a group with its own member; the layers themselves.
    for paths in [[[0, 0], [0, 1, 0]], [[0, 1], [0, 1, 0]], [[0], [1]]] {
        cases.append(Document(layers: [Layer(children: pair), Layer(children: pair)], selection: selectionOf(paths)))
    }
    for op in shapeOps {
        for d in cases {
            let a = runDoc(d, op)
            #expect(!a.changed && a.told == nil, "\(op)")
        }
    }
    #expect(!run("outline", [rect(0, 0, 10, 10), rect(5, 5, 10, 10)]).changed, "an unknown operation")
}

@Test func theTableOfWhatCountsAsWhat() {
    // Under each a big disc; Subtract Back takes a shape away whole, leaves
    // nothing of a line inside, and passes over all else.
    let open = [m(0, 0), l(10, 0), l(10, 10)]
    let three: [Pt] = [(0, 0), (10, 0), (10, 10)]
    func stroked(_ points: [Pt], _ fill: Fill?) -> Element {
        .polyline(Polyline(points: points, fill: fill, stroke: Stroke(color: red, width: 1)))
    }
    let cases: [(Element, String)] = [
        (rect(0, 0, 5, 5), "shape"),
        (disc(0, 0, 5), "shape"),
        (pathOf(open), "shape"),
        (pen(open + [.closePath]), "shape"),
        (pen(open + [l(0.005, 0)]), "shape"),
        (pen(open + [l(0.02, 0)]), "line"),
        (pen(open), "line"),
        (pen(open + [.closePath] + open), "line"),
        (pen([m(0, 0), l(10, 0), .closePath]), "line"),
        (stroked(three, Fill(color: red)), "shape"),
        (stroked(three, nil), "line"),
        (stroked(three + [(0, 0.009)], nil), "shape"),
        (stroked(three + [(0, 0.02)], nil), "line"),
        (line(0, 0, 5, 5), "line"),
        (text(), "text"),
        (locked(rect(0, 0, 5, 5)), "locked"),
        (rect(0, 0, 0, 5), "nothing"),
        (group([]), "nothing"),
        (group([rect(0, 0, 5, 5), text()]), "shape"),
        (group([line(0, 0, 5, 5)]), "line"),
    ]
    for (e, what) in cases {
        // As the cutter it says itself what it is.
        var a = run("subtract_front", [disc(0, 0, 50), e])
        var told = a.told
        if case .texts = told { told = nil }
        #expect(a.changed == (what == "shape") && told == (what == "shape" ? nil : .cannotCut(what)), "\(what): \(show(e))")
        // Under a big disc it goes, unless it takes no part.
        a = run("subtract_back", [disc(0, 0, 50), e])
        let gone = what == "shape" || what == "line"
        #expect(a.changed == gone, "\(what): \(show(e))")
        // The text of the group that is used up stays in it.
        let left = show(e).contains("; text") ? 1 : 0
        #expect(a.shown.count == (gone ? left : 2), "\(what): \(a.shown)")
    }
}

@Test func anOpenPathWithAFillIsClosedByAStraightSide() {
    let a = run("intersection", [pathOf([m(0, 0), l(20, 0), l(20, 20)]), rect(0, 0, 20, 10)])
    #expect(a.shown == ["polygon 0,0 20,0 20,10 10,10"])
}

@Test func aTextAboveChangesNeitherPaintNorNameAndIsTold() {
    var a = run("union", [rect(0, 0, 10, 10), rect(5, 0, 10, 10).withName("B"), text().withName("T")])
    #expect(a.shown.count == 2 && a.told == .texts(1))
    #expect(kids(a.doc)[0].name == "B")
    #expect(a.chosen == [0, 1], "the result and what took no part")
    // Told too when too little is left, and with several in a group.
    a = run("union", [rect(0, 0, 10, 10), group([text(), group([text()])])])
    #expect(!a.changed && a.told == .texts(2))
}

/// A million points is as far as an operation goes. What reaches farther stays
/// as it is, and jas says so.
@Test func whatReachesTooFarTakesNoPartAndIsTold() {
    let a = rect(0, 0, 10, 10), b = rect(5, 0, 10, 10)
    func sheared(_ k: Double) -> Element {
        with(disc(0, 0, 5)) { $0.transform = Transform(a: 1, b: 0, c: k, d: 1, e: 0, f: 0) }
    }
    for far in [sheared(1e9), rect(0, 0, 2e6, 5), rect(1e17, 0, 5e16, 5), rect(0, 0, 1e300, 1e300)] {
        for op in ["union", "intersection", "exclude", "divide", "trim", "merge"] {
            let r = run(op, [a, b, far])
            #expect(r.changed && r.told == .far(1), "\(op)")
            #expect(kids(r.doc).contains(far), "\(op)")
        }
        var r = run("union", [a, far])
        #expect(!r.changed && r.told == .far(1))
        r = run("subtract_front", [a, far])
        #expect(!r.changed && r.told == .cannotCut("far"))
    }
    // A line is a line first: Union never speaks of one, and it cannot cut.
    let farLine = line(0, 5, 2e6, 5)
    for (op, told) in [("divide", BooleanTold.far(1)), ("union", nil)] {
        let r = run(op, [a, b, farLine])
        #expect(r.changed && r.told == told, "\(op)")
    }
    let r = run("subtract_front", [a, farLine])
    #expect(!r.changed && r.told == .cannotCut("line"))
    // Up to there it is like any other.
    for near in [sheared(1e5), rect(0, 0, 9e5, 5)] {
        let r = run("union", [a, near])
        #expect(r.changed && r.told == nil)
    }
}

@Test func aLineThatUnionLeavesAloneIsNotTold() {
    let a = run("union", [rect(0, 0, 10, 10), line(0, 5, 90, 5), rect(5, 0, 10, 10)])
    #expect(a.told == nil)
    #expect(a.shown == ["polygon 0,0 5,0 10,0 15,0 15,10 10,10 5,10 0,10", "line 0,5 90,5"])
}

@Test func theReasonOfAGroupThatCannotCutIsItsUndermostMembers() {
    func told(_ members: [Element]) -> BooleanTold? {
        run("subtract_front", [rect(0, 0, 9, 9), rect(5, 0, 9, 9), group(members)]).told
    }
    #expect(told([line(0, 0, 9, 9), text()]) == .cannotCut("line"))
    #expect(told([text(), line(0, 0, 9, 9)]) == .cannotCut("text"))
    #expect(told([group([locked(rect(0, 0, 9, 9))])]) == .cannotCut("locked"))
    #expect(told([]) == .cannotCut("nothing"))
}

@Test func whatStandsInALockedGroupIsLocked() {
    var d = doc([locked(group([rect(0, 0, 9, 9), rect(5, 0, 9, 9)]))], [])
    d = Document(layers: d.layers, selection: selectionOf([[0, 0, 0], [0, 0, 1]]))
    for op in shapeOps { #expect(!runDoc(d, op).changed, "\(op)") }
    #expect(runDoc(d, "crop").told == .cannotCut("locked"))
}

@Test func aShapeWithANumberThatIsNotFiniteTakesNoPart() {
    for op in shapeOps {
        #expect(!run(op, [rect(0, 0, .nan, 9), rect(5, 0, 9, 9)]).changed, "\(op)")
        let a = run(op, [rect(0, 0, .infinity, 9), rect(5, 0, 9, 9), rect(0, 0, 9, 9)])
        #expect(kids(a.doc)[0] == rect(0, 0, .infinity, 9), "\(op): \(a.shown)")
    }
}

// MARK: - Groups

@Test func aGroupOfARectAndATextCutByADisc() {
    let a = run("subtract_front", [id(group([rect(0, 0, 10, 10), text()]), "g"), disc(10, 10, 4)])
    // The text lay on the rect and lies on what is left of it.
    #expect(a.shown.count == 2 && a.shown[1] == "(text) #g" && a.shown[0].hasPrefix("path"), "\(a.shown)")
    #expect(hasAnchors(kids(a.doc)[0], [(0, 0), (10, 0), (10, 6), (6, 10), (0, 10)]))
    #expect(a.chosen == [0, 1] && a.told == .texts(1))
}

@Test func theLinesOfAGroupAreCutEachByItselfAndStayInIt() {
    var a = run("subtract_front", [group([rect(20, 0, 10, 10), line(0, 5, 40, 5), group([line(0, 7, 8, 7)])]), rect(0, 0, 10, 10)])
    // The rect of the group is not touched, so it stays where it is; its own
    // group's line is cut, and the inner group emptied.
    #expect(a.shown == ["(rect 20,0 10x10; line 10,5 40,5)"])
    // A cutter group's shapes are gone, its lines stay whole.
    a = run("subtract_front", [rect(15, 0, 10, 10), group([rect(20, 0, 10, 10), line(0, 5, 40, 5)])])
    #expect(a.shown == ["polygon 15,0 20,0 20,10 15,10", "(line 0,5 40,5)"])
}

@Test func aGroupIsTheUnionOfItsShapes() {
    let a = run("intersection", [group([rect(0, 0, 20, 10), rect(10, 0, 20, 10)]), rect(5, 0, 20, 10)])
    // Its own seams at 10 and 20 are anchors of leaves that lie on the outline.
    #expect(hasAnchors(a.only, [(5, 0), (10, 0), (20, 0), (25, 0), (25, 10), (20, 10), (10, 10), (5, 10)]), "\(a.shown)")
}

// MARK: - The results and their order

@Test func aRectATextAndADiscTrimmed() {
    let a = run("trim", [rect(0, 0, 10, 10), text(), disc(10, 10, 4)])
    #expect(a.shown[0].hasPrefix("path") && a.shown.dropFirst() == ["text", "disc 10,10 4"], "\(a.shown)")
    #expect(a.chosen == [0, 1, 2])
}

@Test func theResultsStandWhereTheUndermostStoodAndAllElseKeepsItsOrder() {
    let a = runDoc(doc([rect(50, 0, 1, 1), rect(0, 0, 10, 10), rect(60, 0, 1, 1), rect(5, 0, 10, 10), rect(70, 0, 1, 1)], [3, 1]), "union")
    #expect(a.shown == ["rect 50,0 1x1", "polygon 0,0 5,0 10,0 15,0 15,10 10,10 5,10 0,10", "rect 60,0 1x1", "rect 70,0 1x1"])
    #expect(a.chosen == [1])
}

@Test func theOrderOfTheSelectionSaysNothing() {
    let all = [id(rect(0, 0, 10, 10), "a"), line(-5, 3, 40, 3), disc(10, 10, 7), rect(3, 3, 20, 2)]
    for op in shapeOps {
        let one = runDoc(doc(all, [0, 1, 2, 3]), op)
        for order in [[3, 2, 1, 0], [2, 0, 3, 1]] {
            let other = runDoc(doc(all, order), op)
            #expect(kids(one.doc) == kids(other.doc) && one.chosen == other.chosen, "\(op)")
        }
    }
}

@Test func eachOperationOnTwoRectsAndTheStripTheyShare() {
    func of(_ op: String) -> [String] { run(op, [id(rect(0, 0, 30, 10), "a"), id(rect(20, 0, 30, 10), "b")]).shown }
    #expect(of("union") == ["polygon 0,0 20,0 30,0 50,0 50,10 30,10 20,10 0,10 #new1"])
    #expect(of("intersection") == ["polygon 20,0 30,0 30,10 20,10 #new1"])
    #expect(of("exclude") == ["path M0,0 L20,0 L20,10 L0,10 Z M30,0 L50,0 L50,10 L30,10 Z #new1"])
    #expect(of("subtract_front") == ["polygon 0,0 20,0 20,10 0,10 #a"])
    #expect(of("subtract_back") == ["polygon 30,0 50,0 50,10 30,10 #b"])
    #expect(of("crop") == ["polygon 20,0 30,0 30,10 20,10 #a"])
    #expect(of("trim") == ["polygon 0,0 20,0 20,10 0,10 #a", "rect 20,0 30x10 #b"])
    #expect(of("merge") == ["polygon 0,0 20,0 30,0 50,0 50,10 30,10 20,10 0,10 #new1"])
    // A ∩ B is B's, A − B is A's, B − A is B's: B has two regions, A one. Each
    // stands where its operand stood.
    #expect(of("divide") == ["polygon 0,0 20,0 20,10 0,10 #a", "polygon 20,0 30,0 30,10 20,10 #new1", "polygon 30,0 50,0 50,10 30,10 #new2"])
}

@Test func excludeIsAnOddNumber() {
    let r = rect(0, 0, 10, 10)
    #expect(run("exclude", [r, r, r]).shown == ["rect 0,0 10x10"])
    let a = run("exclude", [r, r])
    #expect(a.changed && a.shown.isEmpty, "both are gone and nothing is left")
}

@Test func anEmptyResultIsLeftOut() {
    let a = run("intersection", [rect(0, 0, 10, 10), rect(20, 0, 10, 10)])
    #expect(a.changed && a.shown.isEmpty && a.chosen.isEmpty)
    #expect(run("trim", [rect(2, 2, 5, 5), rect(0, 0, 10, 10)]).shown == ["rect 0,0 10x10"])
}

@Test func aShapeInFrontOfAllLeavesAHole() {
    let a = run("subtract_front", [rect(0, 0, 30, 30), rect(10, 10, 10, 10)])
    #expect(a.shown == ["path M0,0 L30,0 L30,30 L0,30 Z M10,10 L20,10 L20,20 L10,20 Z"])
    if case .path(let p) = a.only { #expect(p.fillRule == .evenodd) }
}

// MARK: - Merge

@Test func mergeUnitesThoseOfOneFillThoughTheyDoNotTouch() {
    let top = Element.rect(Rect(x: 40, y: 0, width: 10, height: 10, fill: Fill(color: red, opacity: 0.5), stroke: Stroke(color: blue, width: 3)))
    let a = run("merge", [rect(0, 0, 10, 10), disc(30, 5, 4), top, line(0, 50, 9, 50)])
    #expect(a.shown == ["path M0,0 L10,0 L10,10 L0,10 Z M40,0 L50,0 L50,10 L40,10 Z", "disc 30,5 4", "line 0,50 9,50"])
    #expect(kids(a.doc)[0].fill?.opacity == 1, "the undermost's fill with its opacity")
    #expect(kids(a.doc)[0].stroke?.width == 3, "the topmost's stroke")
}

@Test func whatHasNoFillJoinsNothingInMerge() {
    #expect(run("merge", [bare(rect(0, 0, 10, 10)), bare(rect(20, 0, 10, 10))]).shown == ["rect 0,0 10x10", "rect 20,0 10x10"])
}

// MARK: - Divide

@Test func divideGivesTheListInItsOrderAndNewIdsWhereAnOperandHasSeveral() {
    // B lies in A: B is whole, and what is left of A is one region in two parts.
    #expect(run("divide", [rect(0, 0, 30, 10), rect(10, 0, 10, 10)]).shown
            == ["path M0,0 L10,0 L10,10 L0,10 Z M20,0 L30,0 L30,10 L20,10 Z", "rect 10,0 10x10"])
    #expect(run("divide", [rect(0, 0, 10, 30), rect(0, 10, 20, 10)]).shown
            == ["path M0,0 L10,0 L10,10 L0,10 Z M0,20 L10,20 L10,30 L0,30 Z",
                "polygon 0,10 10,10 10,20 0,20 #new1", "polygon 10,10 20,10 20,20 10,20 #new2"])
}

@Test func divideGivesThePartsOfALine() {
    var a = run("divide", [rect(0, 0, 10, 10), line(-5, 5, 15, 5)])
    #expect(a.shown == ["rect 0,0 10x10", "path M-5,5 L0,5 M10,5 L15,5 #new1", "line 0,5 10,5 #new2"])
    #expect(a.chosen == [0, 1, 2])
    // A shape above it takes what it covers.
    a = run("divide", [rect(0, 0, 10, 10), line(-5, 5, 15, 5), rect(-9, 0, 14, 10)])
    #expect(a.shown.contains { $0.hasPrefix("line 5,5 10,5") } && a.shown.contains { $0.hasPrefix("line 10,5 15,5") }, "\(a.shown)")
}

@Test func divideLeavesOutTheUnpaintedWhenAsked() {
    let pair = [rect(0, 0, 10, 10), bare(rect(5, 0, 10, 10))]
    #expect(run("divide", pair).shown.count == 3)
    #expect(run("divide", pair, noUnpainted).shown == ["polygon 0,0 5,0 5,10 0,10"])
}

@Test func theOptionTakesAGroupOnlyWhenNothingInItHasPaint() {
    let empty = bare(rect(0, 0, 10, 10))
    func of(_ kids: [Element]) -> After { run("divide", [group(kids), rect(100, 0, 10, 10)], noUnpainted) }
    #expect(!of([empty, rect(5, 5, 10, 10)]).changed)
    #expect(!of([empty, text()]).changed)
    #expect(of([empty, empty]).shown == ["rect 100,0 10x10"])
}

// MARK: - Lines

@Test func theLineOverTheDisc() {
    func on(_ op: String, _ l: Element) -> After { run(op, [l, disc(50, 50, 20)]) }
    let a = on("subtract_front", line(0, 50, 100, 50))
    #expect(a.shown == ["path M0,50 L30,50 M70,50 L100,50"])
    #expect(a.only.fill == nil && a.only.stroke != nil)
    #expect(on("crop", line(0, 50, 100, 50)).shown == ["line 30,50 70,50"])
    let want = [m(0, 60), c(9.391821, 41.216359, 19.763711, 40.073976, 30.502029, 45.527284),
                m(59.283656, 67.719379), c(73.619953, 78.901546, 87.656440, 84.687119, 100, 60)]
    #expect(on("subtract_front", pen([m(0, 60), c(30, 0, 70, 120, 100, 60)])).shown == ["path \(showD(want))"])
}

@Test func whatEachOperationLeavesOfALine() {
    // Two rects above it, sharing 20 to 30; the line runs from -10 to 60.
    func of(_ op: String) -> [String] {
        kids(run(op, [line(-10, 5, 60, 5), rect(0, 0, 30, 10), rect(20, 0, 30, 10)]).doc).filter { $0.fill == nil }.map(show)
    }
    #expect(of("union") == ["line -10,5 60,5"])
    #expect(of("intersection") == ["line 20,5 30,5"])
    #expect(of("exclude") == ["path M-10,5 L0,5 M20,5 L30,5 M50,5 L60,5"])
    #expect(of("subtract_front") == ["path M-10,5 L20,5 M50,5 L60,5"])
    #expect(of("crop") == ["line 20,5 50,5"])
    for op in ["divide", "trim", "merge"] { #expect(of(op) == ["path M-10,5 L0,5 M50,5 L60,5"], "\(op)") }
    #expect(run("subtract_back", [rect(0, 0, 30, 10), line(-10, 5, 60, 5)]).shown == ["path M-10,5 L0,5 M30,5 L60,5"])
}

@Test func aLineThatIsNotCutStaysTheElementItIs() {
    // Along the rect's upper side, and touching a disc.
    let l = id(line(-5, 0, 15, 0), "l")
    for top in [rect(0, 0, 10, 10), disc(5, 5, 5)] {
        for op in ["subtract_front", "trim", "merge", "divide"] {
            #expect(kids(run(op, [l, top]).doc)[0] == l, "\(op)")
        }
    }
}

// MARK: - The type of a result

@Test func anOperandThatIsNotChangedStaysWithEverythingItWears() {
    let green = withFill(rect(0, 0, 6, 6), fill: Fill(color: Color(r: 0, g: 1, b: 0)))
    for e in [id(rect(0, 0, 10, 10, rx: 3, ry: 3), "r"), id(group([rect(0, 0, 10, 10), text()]), "g"), id(under(disc(5, 5, 3), 2, 1, 0, 0), "d")] {
        // Beside the cutter, touching it, and in the cutter with Crop.
        for (op, cutter) in [("subtract_front", rect(50, 0, 9, 9)), ("subtract_front", rect(16, 0, 9, 9)), ("crop", rect(-5, -5, 90, 90))] {
            #expect(kids(run(op, [e, cutter]).doc) == [e], "\(op)")
        }
        for op in ["trim", "merge"] {
            #expect(kids(run(op, [green, e]).doc).last?.id == e.id, "\(op)")
        }
    }
}

@Test func aResultWithTheOutlineOfALeafIsOfItsType() {
    #expect(run("union", [disc(10, 10, 5), disc(10, 10, 5)]).shown == ["disc 10,10 5"])
    #expect(run("union", [disc(12, 10, 5), disc(10, 10, 50)]).shown == ["disc 10,10 50"])
    // Not so where a transform lies between, unless the result wears it.
    func twice(_ e: Element) -> Element { under(e, 2, 2, 0, 0) }
    #expect(run("union", [twice(disc(5, 5, 2.5)), disc(10, 10, 2)]).shown[0].hasPrefix("path"))
    var a = run("union", [twice(disc(5, 5, 2.5)), twice(disc(5, 5, 1))])
    #expect(a.shown == ["disc 5,5 2.5"] && a.only.transform?.a == 2)
    // A disc cropped by a smaller one is a path of four curves.
    a = run("crop", [disc(0, 0, 20), disc(0, 0, 10)])
    guard case .path(let p) = a.only else { Issue.record("\(a.shown)"); return }
    #expect(p.d.filter { if case .curveTo = $0 { return true } else { return false } }.count == 4)
    #expect(hasAnchors(a.only, [(0, -10), (10, 0), (0, 10), (-10, 0)]))
}

@Test func twoDiscsUnitedAreEightCurves() {
    let a = run("union", [disc(100, 100, 40), disc(150, 100, 40)])
    #expect(hasAnchors(a.only, [(100, 60), (60, 100), (100, 140), (150, 60), (190, 100), (150, 140), (125, 68.773145), (125, 131.226855)]))
    guard case .path(let p) = a.only else { Issue.record("\(a.shown)"); return }
    #expect(p.fillRule == .evenodd)
    #expect(!p.d.contains { if case .lineTo = $0 { return true } else { return false } }, "\(showD(p.d))")
}

@Test func threeDiscsHaveNoAnchorWhereTheThirdCoversACrossing() {
    let a = run("union", [disc(100, 100, 40), disc(150, 100, 40), disc(125, 68, 20)])
    #expect(!anchors(a.only).contains { ptDist($0, (125, 68.773145)) < 1 })
}

@Test func aRectWithOneRadiusHasFourAnchors() {
    #expect(run("union", [rect(0, 0, 40, 20, rx: 5), rect(20, 10, 40, 30)]).shown == ["polygon 0,0 40,0 40,10 60,10 60,40 20,40 20,20 0,20"])
}

// MARK: - What the results wear

@Test func namesIdsAndOpacityOfAUnion() {
    let a = rect(0, 0, 10, 10), b = rect(5, 0, 10, 10)
    func name(_ x: Element, _ y: Element) -> String? { run("union", [x, y]).only.name }
    #expect(name(a, b.withName("B")) == "B")
    #expect(name(a.withName("A"), b.withName("B")) == nil)
    #expect(name(a.withName("A"), b.withName("A")) == "A")
    func half(_ e: Element) -> Element { with(e) { $0.opacity = 0.5 } }
    let r = run("union", [a, half(group([half(b)]))]).only
    #expect(r.opacity == 0.25 && r.id == nil)
    // An id of an operand or a leaf wants a new one; one of a group inside not.
    func new(_ e: Element) -> Bool { run("union", [a, e]).only.id != nil }
    #expect(new(id(b, "b")) && new(group([id(b, "b")])) && new(id(group([b]), "g")))
    #expect(!new(group([id(group([b]), "inner")])))
}

@Test func aUnionWearsTheTopmostPaintAndWhatAllLeavesShare() {
    func hidden(_ e: Element) -> Element { with(e) { $0.visibility = .outline; $0.blendMode = .multiply } }
    var r = run("union", [hidden(rect(0, 0, 10, 10)), hidden(disc(10, 5, 5))]).only
    #expect(r.visibility == .outline && r.blendMode == .multiply && r.fill?.color == blue)
    r = run("union", [rect(0, 0, 10, 10), hidden(disc(10, 5, 5))]).only
    #expect(r.visibility == .preview && r.blendMode == .multiply)
}

@Test func aGroupWithOneLeafGivesTheLeafsFieldsAndTheGroupsMode() {
    let leaf = with(rect(0, 0, 10, 10)) { $0.name = "leaf"; $0.id = "leaf"; $0.opacity = 0.5 }
    let g = with(group([leaf])) { $0.name = "group"; $0.id = "group"; $0.opacity = 0.5; $0.blendMode = .screen }
    let r = run("subtract_front", [g, rect(5, 0, 10, 10)]).only
    #expect(r.name == "leaf" && r.id == "leaf" && r.opacity == 0.25 && r.blendMode == .screen)
}

@Test func aTransformThatTheResultWearsIsTakenOutOfItsNumbers() {
    let a = run("subtract_front", [under(rect(0, 0, 12, 12), 2, 2, 0, 0), rect(0, 0, 30, 6)])
    #expect(a.shown == ["polygon 0,3 12,3 12,12 0,12"])
    #expect(a.only.transform == Transform(a: 2, b: 0, c: 0, d: 2, e: 0, f: 0))
}

@Test func aGroupThatStaysKeepsItsIdAndNoIdStandsTwice() {
    func two(_ more: [Element]) -> Element { id(group([id(rect(0, 0, 20, 20), "a"), rect(10, 10, 20, 20)] + more), "g") }
    let over = rect(25, 25, 20, 20)
    let a = run("divide", [two([text()]), over])
    #expect(a.shown[1] == "(text) #g" && !a.shown[0].contains("#"), "\(a.shown)")
    // Nothing stays of this one, so its one region passes on the id.
    #expect(run("divide", [two([]), over]).shown[0].hasSuffix(" #g"))
    // In the other operations a group of several leaves has none.
    #expect(!run("trim", [two([]), over]).shown[0].contains("#"))
}

// MARK: - Width points and brushes

private func wide(_ d: [PathCommand], _ points: [(Double, Double)]) -> Element {
    withWidthPoints(pen(d), widthPoints: points.map { StrokeWidthPoint(t: $0.0, widthLeft: $0.1, widthRight: $0.1) })
}

@Test func aLineWithWidthPointsBecomesOneElementForEachStretch() {
    let l0 = id(wide([m(0, 50), l(100, 50)], [(0, 0), (0.5, 2), (1, 0)]), "w")
    let a = run("subtract_front", [l0, disc(50, 50, 20)])
    #expect(a.shown == ["path M0,50 L30,50 #w", "path M70,50 L100,50 #new1"])
    guard case .path(let old) = l0, case .path(let one) = kids(a.doc)[0], case .path(let two) = kids(a.doc)[1] else { return }
    for (p, from, to) in [(one, 0.0, 1.296), (two, 1.296, 0.0)] {
        #expect(p.widthPoints.first?.t == 0 && p.widthPoints.last?.t == 1)
        #expect(abs(p.widthPoints.first!.widthLeft - from) < 1e-6 && abs(p.widthPoints.last!.widthLeft - to) < 1e-6)
    }
    // In between it is as wide as it was, to a twentieth of the greatest.
    for i in 0...100 {
        let s = Double(i) / 100
        #expect(abs(evaluateWidthAt(old.widthPoints, 0.3 * s).0 - evaluateWidthAt(one.widthPoints, s).0) <= 0.1, "at \(s)")
    }
}

@Test func aCutPathKeepsItsBrushAndADividedOneDoesNot() {
    let square = pathOf([m(0, 0), l(20, 0), l(20, 20), l(0, 20), .closePath])
    let brushed = withStrokeBrushOverrides(withStrokeBrush(square, strokeBrush: "b"), overrides: "{}")
    func brush(_ e: Element) -> String? { if case .path(let p) = e { return p.strokeBrush } else { return nil } }
    for op in ["subtract_front", "crop", "trim"] {
        let a = run(op, [brushed, rect(10, 0, 30, 20)])
        #expect(brush(kids(a.doc)[0]) == "b", "\(op)")
        #expect(a.shown[0].hasPrefix("path"), "a polygon has no brush")
    }
    // The rect below divides it into two regions; both lose the brush.
    #expect(kids(run("divide", [rect(10, 0, 30, 20), brushed]).doc).allSatisfy { brush($0) == nil })
    #expect(brush(run("union", [rect(10, 0, 30, 20), brushed]).only) == nil)
}

/// None of the old line is left, so there is no width to keep.
@Test func aCropInsideAPathWithWidthsIsAPolygon() {
    let old = wide([m(0, 0), l(40, 0), l(40, 40), l(0, 40), .closePath], [(0, 1), (1, 5)])
    #expect(run("crop", [old, rect(10, 10, 10, 10)]).shown[0].hasPrefix("polygon"))
}

/// The first anchor of the new ring, its leftmost, goes with the option: the
/// widths stay at their places.
@Test func widthsStayAtTheirPlacesWhenTheFirstAnchorIsIdle() {
    // The left side is one curve, cut in its middle at 0,20, where the path begins.
    let bow = OutlineSide.curve((40, 40), (-40.0 / 3, 40), (-40.0 / 3, 0), (40, 0))
    let (u, v) = bow.split(0.5)
    func command(_ s: OutlineSide) -> PathCommand { c(s.h!.0.0, s.h!.0.1, s.h!.1.0, s.h!.1.1, s.b.0, s.b.1) }
    let old = wide([m(0, 20), command(v), l(40, 40), command(u), .closePath], [(0, 1), (0.5, 5), (1, 1)])
    func cut(_ options: BooleanOptions) -> Path? {
        if case .path(let q) = run("subtract_front", [old, rect(30, 10, 40, 20)], options).only { return q } else { return nil }
    }
    // The width where the outline is nearest to `p`.
    func at(_ q: Path, _ p: Pt) -> Double {
        var before = 0.0, best = (Double.greatestFiniteMagnitude, 0.0)
        for s in Outline(path: q.d, rule: .nonzero).rings[0] {
            for k in 0...200 {
                let t = Double(k) / 200, d = ptDist(s.at(t), p)
                if d < best.0 { best = (d, before + sideLength(s, 0, t)) }
            }
            before += sideLength(s, 0, 1)
        }
        return evaluateWidthAt(q.widthPoints, best.1 / before).0
    }
    guard let kept = cut(BooleanOptions()), let tidied = cut(noIdle) else { Issue.record("no path"); return }
    #expect(kept.d[0] != tidied.d[0], "the first anchor went")
    for p in [(40, 5), (40, 35), bow.at(0.2), bow.at(0.4), bow.at(0.7)] {
        #expect(abs(at(kept, p) - at(tidied, p)) < 0.1, "\(p)")
    }
}

// MARK: - The option Remove Redundant Points

@Test func idleAnchorsGoWithTheOptionAndTheTypeIsToldBefore() {
    // The page's own example has the smaller rect's two free corners idle.
    let pair = [rect(0, 0, 30, 20), rect(10, 5, 20, 15)]
    #expect(run("union", pair).shown == ["polygon 0,0 30,0 30,5 30,20 10,20 0,20"])
    #expect(run("union", pair, noIdle).shown == ["polygon 0,0 30,0 30,20 0,20"])
    // An operand that stays keeps all its points.
    let a = run("trim", [polygon([(0, 0), (5, 0), (10, 0), (10, 10)]), rect(50, 0, 9, 9)], noIdle)
    #expect(a.shown[0] == "polygon 0,0 5,0 10,0 10,10")
}

/// A result that keeps its type: a polygon, a polyline open and closed by its
/// first point, a path open and closed.
@Test func everyTypeLosesItsIdleAnchorsAlike() {
    // One idle anchor in the middle, then the first point itself idle.
    let cases: [([Pt], String)] = [
        ([(0, 0), (10, 0), (20, 0), (20, 20), (0, 20)], "0,0 20,0 20,20 0,20"),
        ([(10, 0), (20, 0), (20, 20), (0, 20), (0, 0)], "20,0 20,20 0,20 0,0"),
    ]
    for (points, left) in cases {
        let first = left.split(separator: " ")[0]
        for op in ["union", "intersection", "merge"] {
            // Merge leaves the upper of two equal ones as it is, so there a
            // small one lies in the large one.
            func two(_ e: Element) -> [String] { run(op, [e, op == "merge" ? rect(5, 5, 5, 5) : e], noIdle).shown }
            #expect(two(polygon(points)) == ["polygon \(left)"], "\(op)")
            for p in [points, points + [points[0]]] { #expect(two(polyline(p)) == ["polyline \(left) \(first)"], "\(op)") }
            let lines = [m(points[0].0, points[0].1)] + points.dropFirst().map { l($0.0, $0.1) }
            let d = "path M" + left.replacingOccurrences(of: " ", with: " L") + " Z"
            for end in [[], [PathCommand.closePath]] { #expect(two(pathOf(lines + end)) == [d], "\(op)") }
        }
    }
    // Without the option each keeps them.
    let whole = polyline(cases[0].0)
    #expect(run("union", [whole, whole]).shown == ["polyline 0,0 10,0 20,0 20,20 0,20 0,0"])
}

/// The 0.001 pt of an idle anchor are those of the operands' parent, not of
/// the numbers under the transform that they all wear.
@Test func anIdleAnchorIsMeasuredInTheParent() {
    for (by, beside, count) in [(100.0, 0.0005, 5), (0.01, 0.05, 4)] {
        let points: [Pt] = [(0, 0), (10, beside), (20, 0), (20, 20), (0, 20)]
        let lines = [m(0, 0)] + points.dropFirst().map { l($0.0, $0.1) } + [.closePath]
        for e in [polygon(points), polyline(points), pathOf(lines)] {
            let e = under(e, by, by, 0, 0)
            let a = run("union", [e, e], noIdle).only
            var got = 0
            if case .polyline(let p) = a { got = p.points.count - 1 } else { got = anchors(a).count }
            #expect(got == count, "\(by): \(show(a))")
        }
    }
}

@Test func aQuarterDiscLeavesItsAnchorUntilTheOptionTakesIt() {
    let quarter = pathOf([m(0, 0), l(50, 0), c(50, 13.807119, 44.403559, 26.307119, 35.355339, 35.355339),
                          c(26.307119, 44.403559, 13.807119, 50, 0, 50), .closePath])
    #expect(anchors(run("union", [disc(0, 0, 50), quarter]).only).count == 5)
    #expect(hasAnchors(run("union", [disc(0, 0, 50), quarter], noIdle).only, [(0, -50), (50, 0), (0, 50), (-50, 0)]))
}

/// A transform without an inverse: the numbers stay the line's own.
@Test func aFlatLineKeepsItsOwnNumbersWhenIdleAnchorsGo() {
    let flat = under(pen([m(0, 0), l(10, 0), l(20, 0), l(50, 0)]), 2, 0, 0, 5)
    let a = run("subtract_front", [flat, rect(60, 0, 90, 10)], noIdle)
    guard case .path(let p) = a.only, case .lineTo(let x, _)? = p.d.last else { Issue.record("\(a.shown)"); return }
    #expect(abs(x - 30) < 1e-6, "\(a.shown)")
}

// MARK: - Nearness

@Test func theTableOfTwoSquaresSideBySide() {
    func at(_ x: Double) -> [String] { run("divide", [rect(0, 0, 10, 10), rect(x, 0, 10, 10)]).shown }
    #expect(at(9.995) == ["rect 0,0 10x10", "rect 9.995,0 10x10"])
    #expect(at(9.98).count == 3)
}

/// BOOLEAN.md, *How near is touching*: a shape that is thin all over is not cut
/// and stays where the points on it stay.
@Test func divideKeepsAThinShapeThatNothingCovers() {
    let thin = rect(50, 0, 0.005, 10)
    let a = run("divide", [rect(0, 0, 10, 10), rect(5, 0, 10, 10), thin])
    #expect(a.shown.count == 4 && a.shown.last == "rect 50,0 0.005x10", "\(a.shown)")
    #expect(!run("divide", [rect(0, 0, 10, 10), thin]).changed)
    // Under a shape that covers it, it goes.
    #expect(run("divide", [rect(5, 1, 0.005, 5), rect(0, 0, 10, 10)]).shown == ["rect 0,0 10x10"])
}

// MARK: - Instances and live shapes

@Test func anInstanceCountsAsWhatDetachWouldLeave() {
    let original = [id(rect(0, 0, 10, 10), "m")]
    #expect(runDoc(doc([instance("m"), rect(5, 0, 10, 10)], [0, 1], symbols: original), "subtract_front").shown
            == ["polygon 0,0 5,0 5,10 0,10 #i"])
    let pair = [instance("m"), rect(50, 0, 10, 10)]
    #expect(!runDoc(doc(pair, [0, 1]), "trim").changed, "its original is missing: it shows nothing")
    // Not changed, it stays an instance.
    #expect(runDoc(doc(pair, [0, 1], symbols: original), "trim").shown[0] == "instance of m #i")
}

@Test func anInstanceOfAGroupPassesOnItsIdOnce() {
    func of(_ original: [Element]) -> [String] {
        runDoc(doc([instance("m"), rect(10, 0, 20, 20)], [0, 1], symbols: [id(group(original), "m")]), "subtract_front").shown
    }
    let r = id(rect(0, 0, 20, 20), "a")
    #expect(of([r]) == ["polygon 0,0 10,0 10,20 0,20 #i"])
    #expect(of([r, rect(0, 0, 5, 5)]) == ["polygon 0,0 5,0 10,0 10,20 0,20 0,5 #i"])
    #expect(of([r, text()]) == ["polygon 0,0 10,0 10,20 0,20", "(text) #i"])
}

@Test func makeTakesShapesOnlyAndSaysWhatItLeft() {
    let d = doc([rect(0, 0, 9, 9), text(), line(0, 0, 9, 9), group([disc(5, 5, 3), text()]), locked(rect(0, 0, 9, 9))], [0, 1, 2, 3, 4])
    let out = booleanMakeCompound(d, .union)
    guard let made = out.edit?.0 else { Issue.record("two shapes went in"); return }
    #expect(kids(made).map(show) == ["compound(rect 0,0 9x9; (disc 5,5 3; text))", "text", "line 0,0 9,9", "rect 0,0 9x9"])
    #expect(made.selection.map(\.path) == [[0, 0], [0, 1], [0, 2], [0, 3]])
    if case .texts? = out.told {} else { Issue.record("\(String(describing: out.told))") }
    // The topmost cannot go in: Subtract Front does nothing.
    #expect(booleanMakeCompound(d, .subtractFront).edit == nil)
}

@Test func linesAreToldOnlyWhereTheOperationIsNotUnion() {
    let d = doc([rect(0, 0, 9, 9), line(0, 0, 9, 9), rect(5, 0, 9, 9)], [0, 1, 2])
    #expect(booleanMakeCompound(d, .union).told == nil)
    #expect(booleanMakeCompound(d, .exclude).told == .lines(1))
}

@Test func aCompoundTakesThePaintOfTheFirstLeafWithAnAreaInIt() {
    func half(_ e: Element) -> Element { with(e) { $0.opacity = 0.5 } }
    func made(_ inside: [Element]) -> (Color?, Color?, Double) {
        let d = doc([rect(0, 0, 9, 9), half(group(inside))], [0, 1])
        guard let e = booleanMakeCompound(d, .union).edit?.0, case .live(.compoundShape(let c)) = kids(e)[0] else { return (nil, nil, -1) }
        return (c.fill?.color, c.stroke?.color, c.opacity)
    }
    let shape = half(disc(5, 5, 3))
    #expect(made([text(), line(0, 0, 9, 9), shape]) == (blue, nil, 0.25))
    #expect(made([text(), pen([m(0, 0), l(9, 0), l(9, 9)]), shape]) == (nil, blue, 0.5), "an open path has an area there")
    #expect(made([locked(rect(0, 0, 3, 3)), shape]) == (red, nil, 0.5), "and so has a locked rect")
}

private func expanded(_ op: CompoundOperation, _ pair: [Element]) -> [String] {
    let model = Model(document: doc(pair, [0, 1]))
    Controller(model: model).makeCompoundShape(operation: op)
    #expect(kids(model.document).count == 1)
    Controller(model: model).expandCompoundShape()
    return kids(model.document).map(show)
}

@Test func expandMakesWhatTheOperationMakes() {
    let d = disc(0, 0, 20)
    for (op, live) in [("union", .union), ("intersection", .intersection), ("exclude", .exclude), ("subtract_front", .subtractFront)] as [(String, CompoundOperation)] {
        for pair in [[rect(0, 0, 20, 10), rect(10, 5, 20, 10)], [d, disc(25, 0, 20)], [d, disc(0, 0, 5)], [d, d]] {
            #expect(expanded(live, pair) == run(op, pair).shown, "\(op)")
        }
    }
    // A bow tie crosses itself; a shape that nothing is taken from keeps its four points.
    let tie = polygon([(0, 0), (20, 20), (20, 0), (0, 20)])
    for cutter in [disc(60, 10, 5), rect(20, 0, 9, 20)] {
        #expect(expanded(.subtractFront, [tie, cutter]) == run("subtract_front", [tie, cutter]).shown)
    }
}

/// The page's own example: the anchors of both stay on the common line.
@Test func expandKeepsTheCuttersAnchorsOnACommonLine() {
    let pair = [rect(0, 0, 10, 10), rect(10, 2, 10, 6)]
    #expect(expanded(.subtractFront, pair) == ["polygon 0,0 10,0 10,2 10,8 10,10 0,10"])
    #expect(run("subtract_front", pair).shown == ["rect 0,0 10x10"])
    // A shape too thin for any region is not there when the cutter covers it.
    #expect(expanded(.subtractFront, [rect(5, 0, 0.005, 10), rect(0, -5, 20, 20)]) == [])
}

@Test func aLockedCompoundIsNeitherReleasedNorExpanded() {
    let model = Model(document: doc([rect(0, 0, 9, 9), rect(5, 0, 9, 9)], [0, 1]))
    Controller(model: model).makeCompoundShape()
    let d = model.document.replaceElement([0, 0], with: locked(kids(model.document)[0]))
    let again = Model(document: d)
    Controller(model: again).releaseCompoundShape()
    Controller(model: again).expandCompoundShape()
    #expect(kids(again.document) == kids(d))
}

@Test func anOperationIsOneUndoStepAndNoneWhenNothingHappens() {
    let pair = [rect(0, 0, 9, 9), rect(5, 0, 9, 9)]
    var model = Model(document: doc(pair, [0, 1]))
    model.withTxn { Controller(model: model).applyDestructiveBoolean("union") }
    #expect(model.canUndo)
    model.undo()
    #expect(kids(model.document) == pair)
    model = Model(document: doc([rect(0, 0, 9, 9), text()], [0, 1]))
    model.withTxn { Controller(model: model).applyDestructiveBoolean("union") }
    #expect(!model.canUndo)
}

// MARK: - Nothing jumps

@Test func whatComesOutOfAShapeStandsWhereItStood() {
    let a = id(rect(0, 0, 20, 20), "a"), b = id(rect(10, 0, 20, 20), "b")
    let cut = "polygon 0,0 10,0 10,20 0,20 #a", whole = "rect 10,0 20x20 #b"
    #expect(run("trim", [a, text(), b]).shown == [cut, "text", whole])
    let d = run("divide", [a, text(), b])
    #expect(d.shown == [cut, "text", "polygon 10,0 20,0 20,20 10,20 #new1", "polygon 20,0 30,0 30,20 20,20 #new2"])
    #expect(d.chosen == [0, 1, 2, 3])
    let u = run("union", [a, text(), b])
    #expect(u.shown == ["polygon 0,0 10,0 20,0 30,0 30,20 20,20 10,20 0,20 #new1", "text"] && u.chosen == [0, 1])
    // What was not selected keeps its place too, and is not selected afterwards.
    let s = runDoc(doc([line(0, 10, 40, 10), text(), a, rect(100, 0, 9, 9), b], [0, 2, 4]), "subtract_front")
    #expect(s.shown == ["path M0,10 L10,10 M30,10 L40,10", "text", cut, "rect 100,0 9x9"] && s.chosen == [0, 2])
    // A shape taken away wholly leaves those above it one place lower.
    #expect(run("trim", [rect(2, 2, 2, 2), text(), a, b]).shown == ["text", cut, whole])
}

@Test func aResultOfSeveralLiesBelowALineThatLayOnItsUndermostShape() {
    #expect(run("intersection", [rect(0, 0, 20, 20), line(5, 10, 40, 10), rect(10, 0, 20, 20)]).shown
            == ["polygon 10,0 20,0 20,20 10,20", "line 10,10 20,10"])
    // United ones of Merge stand where their undermost stood, not at the bottom.
    #expect(run("merge", [disc(0, 50, 5), rect(0, 0, 10, 10), text(), rect(5, 0, 10, 10)]).shown
            == ["disc 0,50 5", "polygon 0,0 5,0 10,0 15,0 15,10 10,10 5,10 0,10", "text"])
}

@Test func aGroupThatStaysLiesOnTheResultUnlessAllInItLayBelowItsShape() {
    let r = id(rect(0, 0, 20, 20), "a"), over = rect(10, 0, 20, 20), cut = "polygon 0,0 10,0 10,20 0,20 #a"
    func of(_ kids: [Element]) -> After { run("subtract_front", [id(group(kids), "g"), over]) }
    #expect(of([r, text()]).shown == [cut, "(text) #g"])
    #expect(of([text(), r]).shown == ["(text) #g", cut])
    #expect(of([text(), r, text()]).shown == [cut, "(text; text) #g"])
    // A line above the shape that is cut away wholly is not left.
    #expect(of([text(), r, line(12, 5, 18, 5)]).shown == ["(text) #g", cut])
    #expect(of([text(), r]).chosen == [0, 1])
    // A group of lines keeps its place between two shapes.
    #expect(run("trim", [r, id(group([line(0, 10, 40, 10)]), "g"), over]).shown == [cut, "(path M0,10 L10,10 M30,10 L40,10) #g", "rect 10,0 20x20"])
}

@Test func whenNoElementChangesNothingHasHappened() {
    for op in ["trim", "divide", "merge"] {
        let d = doc([rect(0, 0, 10, 10), text(), disc(50, 0, 5)] + (op == "merge" ? [line(0, 90, 9, 90)] : []), [2, 0, 1])
        let a = runDoc(d, op)
        #expect(!a.changed, "\(op): \(a.shown)")
        #expect(a.doc.selection == d.selection, "\(op): its order stays")
    }
}

// MARK: - Gradients stay where they were

private func redToBlue(_ set: (inout Gradient) -> Void = { _ in }) -> Gradient {
    var g = Gradient(stops: [GradientStop(color: "#ff0000", location: 0), GradientStop(color: "#0000ff", location: 100)])
    set(&g)
    return g
}
private func shaded(_ e: Element, _ g: Gradient = redToBlue()) -> Element { withFillGradient(e, fillGradient: g) }
/// The places of the stops and their red and blue, of 255.
private func row(_ g: Gradient?) -> String {
    (g?.stops ?? []).map { s in
        let v = Int(s.color.dropFirst(), radix: 16) ?? -1
        return "\(n(s.location)):\(v >> 16),\(v & 255)"
    }.joined(separator: " ")
}

@Test func aLinearGradientKeepsItsColoursOnThePage() {
    var a = run("subtract_front", [shaded(rect(0, 0, 60, 80)), rect(30, -10, 40, 100)])
    #expect(row(kids(a.doc)[0].fillGradient) == "0:255,0 9.0356:255,0 100:57,198")
    // A union is larger than the shape its paint comes from.
    a = run("union", [rect(0, 0, 100, 60), shaded(rect(20, 20, 30, 40))])
    #expect(row(kids(a.doc)[0].fillGradient) == "0:255,0 15.7003:255,0 58.5749:0,255 100:0,255")
    // A hole changes no box, so no number either.
    let g = redToBlue { $0.angle = 30 }
    a = run("subtract_front", [shaded(rect(0, 0, 30, 30), g), rect(10, 10, 10, 10)])
    #expect(kids(a.doc)[0].fillGradient == g)
}

@Test func aLineKeepsTheGradientOfItsStrokeInPlace() {
    let l = Element.line(Line(x1: 0, y1: 0, x2: 100, y2: 0, stroke: Stroke(color: red, width: 0)))
    let a = run("crop", [withStrokeGradient(l, strokeGradient: redToBlue()), rect(30, -10, 40, 20)])
    #expect(row(a.only.strokeGradient) == "0:179,77 100:77,179")
}

@Test func aGradientGoesThroughTransformsThatTheResultDoesNotWear() {
    func of(_ set: (inout Gradient) -> Void) -> Gradient {
        let top = under(shaded(rect(0, 0, 20, 20), redToBlue(set)), 2, 1, 0, 0)
        return run("union", [rect(0, 0, 60, 20), top]).only.fillGradient ?? Gradient()
    }
    let g = of { $0.angle = 45 }
    #expect(n(g.angle) == "63.4349" && row(g) == "0:255,0 14.6447:255,0 71.2132:0,255 100:0,255", "\(row(g))")
    func round(_ g: Gradient) -> String { [g.centerX, g.centerY, g.radius, g.aspectRatio, g.angle].map(n).joined(separator: " ") }
    #expect(round(of { $0.type = .radial }) == "0.3333 0.5 66.6667 50 0")
    #expect(round(of { $0.type = .radial; $0.aspectRatio = 50; $0.angle = 45 }) == "0.3333 0.5 55.4084 36.1914 19.3299")
}

@Test func aGradientThatGoesOnKeepsItsLength() {
    let g = redToBlue {
        $0.stops = [GradientStop(color: "#ff0000", location: 40), GradientStop(color: "#0000ff", location: 60)]
        $0.spreadMethod = .repeat
    }
    var made = run("crop", [shaded(rect(0, 0, 60, 80), g), rect(0, 0, 30, 80)]).only.fillGradient
    #expect(row(made) == "55.8521:255,0 79.2603:0,255" && made?.spreadMethod == .repeat, "\(row(made))")
    made = run("crop", [shaded(rect(0, 0, 120, 160), g), rect(0, 0, 15, 20)]).only.fillGradient
    #expect(row(made) == "0:32,223 20:0,255 20:255,0 100:128,128" && made?.spreadMethod == .pad, "\(row(made))")
}

@Test func mergeUnitesOneGradientOnlyAtOnePlace() {
    func r(_ x: Double) -> Element { shaded(rect(x, 0, 10, 10)) }
    #expect(!run("merge", [r(0), r(10)]).changed)
    #expect(run("merge", [r(0), r(0.009)]).shown.count == 1, "the corners are nearer than 0.01")
    // Two shapes on one box: the lower one's own place.
    let a = run("merge", [shaded(polygon([(0, 0), (20, 0), (0, 20)])), shaded(polygon([(20, 0), (20, 20), (0, 20)]))])
    #expect(a.shown == ["polygon 0,0 20,0 20,20 0,20"])
    #expect(a.only.fillGradient == redToBlue())
}

// MARK: - The notice

/// What stands in a locked group is told as it is when it is locked itself.
@Test func theNoticeInALockedGroupNamesALineAndLooksIntoNoGroup() {
    func within(_ members: [Element], _ op: String) -> BooleanTold? {
        let d = Document(layers: [Layer(children: [locked(group(members))])], selection: selectionOf(members.indices.map { [0, 0, $0] }))
        return runDoc(d, op).told
    }
    #expect(within([rect(0, 0, 9, 9), line(0, 5, 90, 5)], "crop") == .cannotCut("line"))
    #expect(within([rect(0, 0, 9, 9), group([text()])], "union") == nil)
    #expect(within([rect(0, 0, 9, 9), text()], "union") == .texts(1))
}

/// What reaches too far has its sentences too.
@Test func aBooleanThatLeavesWhatReachesTooFarOpensTheNotice() {
    let far = rect(0, 0, 2e6, 5), near = [rect(0, 0, 10, 10), rect(5, 0, 10, 10)]
    let left = "What reaches farther than a million points cannot be joined or cut. "
    for (action, shapes, detail) in [
        ("boolean_union", near + [far], left + "One element was left as it was."),
        ("boolean_union", near + [far, far], left + "Several elements were left as they were."),
        ("boolean_subtract_front", near + [far], "Nothing was changed: an element that reaches farther than a million points cannot cut."),
    ] {
        let model = Model(document: doc(shapes, Array(shapes.indices)))
        LayersPanel.dispatchYamlAction(action, model: model)
        #expect(yamlDialogStateFromStore(model.stateStore)?.state["detail"] as? String == detail, "\(action)")
    }
}

/// A text among the operands is left as it is and the notice says so; the
/// operation is done all the same. A text on top cannot cut.
@Test func aBooleanThatLeavesATextOpensTheNotice() {
    for (action, left, detail) in [("boolean_union", 2, "A text cannot be joined or cut. It was left as it was."),
                                   ("boolean_subtract_front", 3, "Nothing was changed: a text cannot cut.")] {
        let model = Model(document: doc([rect(0, 0, 10, 10), rect(5, 0, 10, 10), text()], [0, 1, 2]))
        LayersPanel.dispatchYamlAction(action, model: model)
        #expect(kids(model.document).count == left, "\(action)")
        let dialog = yamlDialogStateFromStore(model.stateStore)
        #expect(dialog?.id == "boolean_left_out_notice", "\(action)")
        #expect(dialog?.state["detail"] as? String == detail, "\(action)")
    }
}
