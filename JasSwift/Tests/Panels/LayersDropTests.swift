import Foundation
import Testing
@testable import JasLib

// The Layers panel's drag-and-drop (row 310): where dragged rows would land
// (`LayersPanel.landing`), the line that says so, and the drop. What a move does
// to the drawing and to the selection is `operations/move_elements.json`.

private func r(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 1, height: 1)) }
private func g(_ children: [Element]) -> Element { .group(Group(children: children)) }

/// Block B of the sitting's fixture (m9-street.svg), each leaf told apart by
/// its x: [0,0] Block B = [Wall B (x 100), Windows B [B1 (1), B2 (2), B3 (3)],
/// Door B (200)].
private func blockB(selecting paths: [ElementPath]) -> Document {
    Document(layers: [Layer(children: [g([r(100), g([r(1), r(2), r(3)]), r(200)])])],
             selection: paths.map { ElementSelection.all($0) })
}

@Test func aDropIsOneJournalledMoveAndTellsWhereTheRowsAre() throws {
    let model = Model(document: blockB(selecting: [[0, 0, 1, 0]]))
    let steps = model.journal.count
    let rows: Set<ElementPath> = [[0, 0, 1, 1], [0, 0, 2]]
    let to = try #require(LayersPanel.landing(model.document, rows, over: [0, 0, 0], at: 0.9, filtering: false))
    #expect(LayersPanel.drop(rows, to: to, model: model) == [[0, 0, 0], [0, 0, 1]])
    #expect(model.journal.count == steps + 1)
    #expect(model.journal.last?.ops.map(\.op) == ["move_elements"])
    #expect(model.document.selectedPaths == [[0, 0, 3, 0]], "Window B1 stays the selected one")
}

@Test func aDropThatIsRefusedChangesNothing() throws {
    let model = Model(document: blockB(selecting: []))
    let (before, steps) = (model.document, model.journal.count)
    for (row, at, filtering): (ElementPath, Double, Bool) in [([0], 0.1, false), ([0, 0, 1, 0], 0.1, false), ([0, 0, 0], 0.1, true)] {
        let to = try #require(LayersPanel.landing(before, [[0, 0, 1]], over: row, at: at, filtering: filtering))
        #expect(to.refused != nil, "\(row)")
        #expect(LayersPanel.drop([[0, 0, 1]], to: to, model: model) == nil, "\(row)")
    }
    #expect(model.document.layers == before.layers)
    #expect(model.journal.count == steps)
}

@Test func theDropLineIsDrawnWhereTheRowsWouldLand() throws {
    let doc = blockB(selecting: [])
    // Block B, Door B, Windows B, B3, B2, B1, Wall B, as drawn.
    let rows: [ElementPath] = [[0], [0, 0], [0, 0, 2], [0, 0, 1], [0, 0, 1, 2], [0, 0, 1, 1], [0, 0, 1, 0], [0, 0, 0]]
    func line(_ row: ElementPath, _ at: Double) throws -> ElementPath? {
        let to = try #require(LayersPanel.landing(doc, [[0, 0, 2]], over: row, at: at, filtering: false))
        return LayersPanel.DropMark(over: row, landing: to).lineAt(rows)
    }
    #expect(try line([0, 0, 1], 0.1) == [0, 0, 1])
    #expect(try line([0, 0, 1], 0.5) == nil, "into: an outline, no line")
    #expect(try line([0, 0, 1], 0.9) == [0, 0, 1, 0], "under everything that Windows B holds")
    #expect(try line([0, 0, 0], 0.9) == [0, 0, 0])
    #expect(try line([0], 0.1) == nil, "a shape may not stand at the top level")
}

/// No operation of the shared corpus selects single points, so `moved` is
/// asked for them here. Twin: Rust
/// `an_element_with_some_points_selected_keeps_them_through_a_move`.
@Test func anElementWithSomePointsSelectedKeepsThemThroughAMove() throws {
    let before = blockB(selecting: []).replacing(selection: [.partial([0, 0, 1, 1], [1, 2])])
    guard case .moved(let out, let landed) = LayersPanel.moved(before, [[0, 0, 1, 1]], under: [0, 0], at: 0) else {
        Issue.record("it may move")
        return
    }
    #expect(landed == [[0, 0, 0]])
    #expect(out.selection.map(\.path) == [[0, 0, 0]])
    #expect(out.selection.map(\.kind) == [.partial(SortedCps([1, 2]))])
}

/// The drawing in one line, bottom first: a layer by its name, any other
/// element by its id, and what a layer or a group holds in brackets. A scaled
/// group is told as one element.
private func outline(_ elements: [Element]) -> String {
    elements.map { e in
        switch e {
        case .layer(let l): return "\(l.name ?? "")(\(outline(l.children)))"
        case .group(let g): return "\(g.id ?? "")(\(outline(g.children)))"
        case .live(.transformed(let t)): return e.id ?? t.child.id ?? ""
        default: return e.id ?? ""
        }
    }.joined(separator: " ")
}

@Test func everyLandingOfTheSharedCorpus() throws {
    let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
    let data = try Data(contentsOf: fixtures.appendingPathComponent("algorithms/layers_drop_landing.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let setup = try #require(corpus["setup_svg"] as? String)
    let svg = try String(contentsOf: fixtures.appendingPathComponent("svg/\(setup)"), encoding: .utf8)
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 48)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let model = Model(document: svgToDocument(svg))
        func run(_ op: [String: Any]) {
            model.withTxn { _ = opApply(model, Controller(model: model), op) }
        }
        for op in c["ops"] as? [[String: Any]] ?? [] { run(op) }
        let before = outline(model.document.layers.map { .layer($0) })
        let dragged = try #require(c["dragged"] as? [[Int]])
        let got = LayersPanel.landing(model.document, Set(dragged), over: try #require(c["row"] as? [Int]),
                                      at: try #require(c["at"] as? Double),
                                      filtering: c["filtering"] as? Bool ?? false)
        guard let want = c["want"] as? [String: Any] else {
            #expect(got == nil, "\(name)")
            continue
        }
        let landing = try #require(got, "\(name)")
        let zone = switch landing.zone { case .before: "before"; case .into: "into"; case .after: "after" }
        let refused: String? = switch landing.refused {
        case nil: nil
        case .intoItselfOrDescendant?: "into_itself_or_descendant"
        case .lockedParent?: "locked_parent"
        case .wrongParentKind?: "wrong_parent_kind"
        case .filterActive?: "filter_active"
        }
        #expect(zone == want["zone"] as? String, "\(name)")
        #expect(landing.parent == want["parent"] as? [Int], "\(name)")
        #expect(landing.index == want["index"] as? Int, "\(name)")
        #expect(refused == want["refused"] as? String, "\(name)")
        // A search is the panel's own rule: the operation knows none.
        if refused == "filter_active" { continue }
        run(["op": "move_elements", "paths": dragged, "parent": landing.parent, "index": landing.index])
        #expect(outline(model.document.layers.map { .layer($0) }) == c["after"] as? String ?? before, "\(name)")
    }
}
