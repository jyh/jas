import Foundation
import Testing
@testable import JasLib

// STATUS-jas item 20: Ungroup splices a group's members into the group's OWN
// parent at its index (MENU.md), and the selection's offset is per parent.
// The same cases, in the same text, as Rust's `ungroup_*` arms in
// controller.rs and the reference's test_doc_op.py.

/// `r<x>` for a rect at x, `G[..]` for a group, one `L[..]` per layer.
private func shape(_ doc: Document) -> String {
    func walk(_ e: Element) -> String {
        switch e {
        case .rect(let r): return "r\(Int(r.x))"
        case .group(let g): return "G[" + g.children.map(walk).joined(separator: " ") + "]"
        default: return "?"
        }
    }
    return doc.layers.map { "L[" + $0.children.map(walk).joined(separator: " ") + "]" }
        .joined(separator: " ")
}

private func r(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 1, height: 1)) }
private func g(_ cs: Element...) -> Element { .group(Group(children: cs)) }

private func ungroup(_ layers: [[Element]], _ selected: [ElementPath]) -> (String, [ElementPath]) {
    let doc = Document(layers: layers.enumerated().map { Layer(name: "L\($0.offset)", children: $0.element) })
    let ctrl = Controller(model: Model(document: doc))
    ctrl.setSelection(selected.map { ElementSelection.all($0) })
    ctrl.ungroupSelection()
    let sel = ctrl.document.selection.map(\.path).sorted { $0.lexicographicallyPrecedes($1) }
    return (shape(ctrl.document), sel)
}

@Test func ungroupNestedGroupKeepsMembersInItsParent() {
    let (s, sel) = ungroup([[r(0), g(g(r(1), r(2)), r(3)), r(4)]], [[0, 1, 0]])
    #expect(s == "L[r0 G[r1 r2 r3] r4]")
    #expect(sel == [[0, 1, 0], [0, 1, 1]])
}

@Test func ungroupInTwoLayersSelectsEachLayersMembers() {
    let (s, sel) = ungroup([[r(0), g(r(1), r(2), r(3))], [g(r(5), r(6)), r(7)]], [[0, 1], [1, 0]])
    #expect(s == "L[r0 r1 r2 r3] L[r5 r6 r7]")
    #expect(sel == [[0, 1], [0, 2], [0, 3], [1, 0], [1, 1]])
}

@Test func ungroupTwoGroupsInOneParent() {
    let (s, sel) = ungroup([[g(r(0), r(1)), r(2), g(r(3), r(4))]], [[0, 0], [0, 2]])
    #expect(s == "L[r0 r1 r2 r3 r4]")
    #expect(sel == [[0, 0], [0, 1], [0, 3], [0, 4]])
}

/// The outer one stands for both (§16.4), so it alone dissolves.
@Test func ungroupGroupAndItsAncestorDissolvesTheOuter() {
    let (s, sel) = ungroup([[r(0), g(g(r(1), r(2)), r(3)), r(4)]], [[0, 1], [0, 1, 0]])
    #expect(s == "L[r0 G[r1 r2] r3 r4]")
    #expect(sel == [[0, 1], [0, 2]])
}

@Test func ungroupEmptyGroupBeforeAnother() {
    let (s, sel) = ungroup([[g(), r(1), g(r(2), r(3))]], [[0, 0], [0, 2]])
    #expect(s == "L[r1 r2 r3]")
    #expect(sel == [[0, 1], [0, 2]])
}

@Test func ungroupMixedDepthsInTwoParents() {
    let (s, sel) = ungroup([[r(0), g(g(r(1), r(2)), r(3)), g(r(4), r(5))]], [[0, 1, 0], [0, 2]])
    #expect(s == "L[r0 G[r1 r2 r3] r4 r5]")
    #expect(sel == [[0, 1, 0], [0, 1, 1], [0, 2], [0, 3]])
}

@Test func wrappedGroupUnpackFocusAndSelectionRemap() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let url = root.appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/wrapped_child_ops.json")
    let data = try Data(contentsOf: url)
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let focusCases = try #require(corpus["focus_cases"] as? [[String: Any]])

    func mkMask(_ mid: String) -> Mask {
        let mc: Element = .rect(Rect(x: 0, y: 0, width: 5, height: 5, id: mid))
        return Mask(subtreeElement: .group(Group(children: [mc])))
    }

    func parsePath(_ raw: Any?) -> ElementPath? {
        guard let arr = raw as? [NSNumber] else { return nil }
        return arr.map { $0.intValue }
    }

    for tc in focusCases {
        let name = try #require(tc["name"] as? String)
        let op = try #require(tc["op"] as? [String: Any])
        let a: Element = .rect(Rect(x: 10, y: 0, width: 10, height: 10, mask: mkMask("ma"), id: "a"))
        let b: Element = .rect(Rect(x: 30, y: 0, width: 10, height: 10, id: "b"))
        let grp: Element = .group(Group(children: [a, b], mask: mkMask("mg"), id: "g"))
        let w: Element = .live(.transformed(TransformedElem(
            child: grp, matrix: Transform.scale(2.0, 2.0), scaleStrokes: true, id: "w"
        )))
        let before: Element = .rect(Rect(x: 500, y: 0, width: 10, height: 10, id: "before"))
        let after: Element = .rect(Rect(x: 900, y: 0, width: 10, height: 10, mask: mkMask("maf"), id: "after"))
        let rawSel = try #require(tc["initial_selection"] as? [[NSNumber]])
        let initSel = rawSel.map { ElementSelection.all($0.map { $0.intValue }) }
        let doc = Document(
            layers: [Layer(name: "L", children: [before, w, after])],
            selectedLayer: 0,
            selection: initSel
        )
        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        let initFocus = try #require(parsePath(tc["initial_mask_focus"]))
        model.editingTarget = .mask(initFocus)
        model.maskIsolationPath = initFocus

        model.beginTxn()
        let err = opApply(model, ctrl, op)
        #expect(err == nil, "\(name): opApply failed: \(String(describing: err))")
        model.commitTxn()

        let gotSel = model.document.selection.map(\.path).sorted { $0.lexicographicallyPrecedes($1) }
        let rawWantSel = try #require(tc["expect_selection"] as? [[NSNumber]])
        let wantSel = rawWantSel.map { $0.map { $0.intValue } }.sorted { $0.lexicographicallyPrecedes($1) }
        #expect(gotSel == wantSel, "\(name): selection \(gotSel) != \(wantSel)")

        let wantFocus = parsePath(tc["expect_mask_focus"])
        let wantEt: EditingTarget = wantFocus.map { .mask($0) } ?? .content
        #expect(model.editingTarget == wantEt, "\(name): editingTarget")
        #expect(model.maskIsolationPath == wantFocus, "\(name): maskIsolationPath")

        #expect(model.canUndo, "\(name): expected undoable")
        model.undo()
        let undoSel = model.document.selection.map(\.path).sorted { $0.lexicographicallyPrecedes($1) }
        let rawWantUndoSel = try #require(tc["expect_undo_selection"] as? [[NSNumber]])
        let wantUndoSel = rawWantUndoSel.map { $0.map { $0.intValue } }.sorted { $0.lexicographicallyPrecedes($1) }
        #expect(undoSel == wantUndoSel, "\(name): undo selection")

        let wantUndoFocus = parsePath(tc["expect_undo_mask_focus"])
        let wantUndoEt: EditingTarget = wantUndoFocus.map { .mask($0) } ?? .content
        #expect(model.editingTarget == wantUndoEt, "\(name): undo editingTarget")
        #expect(model.maskIsolationPath == wantUndoFocus, "\(name): undo maskIsolationPath")

        if wantFocus != nil {
            model.redo()
            #expect(model.editingTarget == wantEt, "\(name): redo editingTarget")
            #expect(model.maskIsolationPath == wantFocus, "\(name): redo maskIsolationPath")
        }
    }
}
