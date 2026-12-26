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

@Test func row901PasteAndInsertCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let url = root.appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/row901_paste_and_insert.json")
    let data = try Data(contentsOf: url)
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let payload = try #require(fixture["a_copy_and_original_payload_svg"] as? String)
    let copyOffset = try #require(fixture["a_expected_copy_offset_pt"] as? [NSNumber])
    let wantCopyPage = Transform(
        a: 1.0, b: 0.0, c: 0.0, d: 1.0,
        e: copyOffset[0].doubleValue, f: copyOffset[1].doubleValue
    )
    let plainText = try #require(fixture["b_plain_text"] as? String)
    let offset = try #require((fixture["b_offset"] as? NSNumber)?.doubleValue)
    let layerTransforms = try #require(fixture["layer_transforms"] as? [[String: Any]])

    func approxTf(_ a: Transform, _ b: Transform, tol: Double = 1e-6) -> Bool {
        abs(a.a - b.a) <= tol && abs(a.b - b.b) <= tol
            && abs(a.c - b.c) <= tol && abs(a.d - b.d) <= tol
            && abs(a.e - b.e) <= tol && abs(a.f - b.f) <= tol
    }

    // (a) Live copy pasted WITH its original into transformed layers.
    for entry in layerTransforms {
        let name = try #require(entry["name"] as? String)
        let m = try #require(entry["matrix"] as? [NSNumber])
        let ltf = Transform(
            a: m[0].doubleValue, b: m[1].doubleValue, c: m[2].doubleValue,
            d: m[3].doubleValue, e: m[4].doubleValue, f: m[5].doubleValue
        )
        let dst = Document(layers: [Layer(name: "L", children: [], transform: ltf)])
        let pasted = try #require(pasteClipboardTextInto(dst, text: payload, offset: offset, preserveLayers: false))
        let kids = pasted.layers[0].children
        #expect(kids.count == 2, "901(a) \(name): expected 2 children")
        if case .rect(let origRect) = kids[0] {
            #expect(origRect.id == "orig", "901(a) \(name): orig id")
        } else {
            Issue.record("901(a) \(name): expected Rect orig")
        }
        guard case .live(.reference(let copyRef)) = kids[1] else {
            Issue.record("901(a) \(name): copy must stay ReferenceElem")
            continue
        }
        #expect(copyRef.target.id == "orig", "901(a) \(name): copy target")
        let tOrig = kids[0].transform ?? .identity
        let tCopy = copyRef.transform ?? .identity
        let iCopy = copyRef.instanceTransform ?? .identity
        let origPage = ltf.multiply(tOrig)
        let copyPage = ltf.multiply(tCopy).multiply(iCopy).multiply(tOrig)
        #expect(approxTf(origPage, .identity), "901(a) \(name): origPage=\(origPage)")
        #expect(approxTf(copyPage, wantCopyPage), "901(a) \(name): copyPage=\(copyPage)")
    }

    // (b) Plain text pasted into plain layer (control) vs transformed layers.
    let plainDst = Document(layers: [Layer(name: "L", children: [])])
    let pPlain = try #require(pasteClipboardTextInto(plainDst, text: plainText, offset: offset, preserveLayers: false))
    if case .text(let tPlain) = pPlain.layers[0].children[0] {
        #expect(tPlain.transform == nil)
    } else {
        Issue.record("901(b) plain control: expected Text")
    }

    for entry in layerTransforms {
        let name = try #require(entry["name"] as? String)
        let m = try #require(entry["matrix"] as? [NSNumber])
        let ltf = Transform(
            a: m[0].doubleValue, b: m[1].doubleValue, c: m[2].doubleValue,
            d: m[3].doubleValue, e: m[4].doubleValue, f: m[5].doubleValue
        )
        let dst = Document(layers: [Layer(name: "L", children: [], transform: ltf)])
        let pasted = try #require(pasteClipboardTextInto(dst, text: plainText, offset: offset, preserveLayers: false))
        guard case .text(let tElem) = pasted.layers[0].children[0] else {
            Issue.record("901(b) \(name): expected Text")
            continue
        }
        let tf = try #require(tElem.transform, "901(b) \(name): plain text in transformed layer has nil transform")
        #expect(approxTf(ltf.multiply(tf), .identity), "901(b) \(name): page tf != identity")
    }

    // (d) applyInsertElementAt into a scale wrapper leaves selection and wrapper untouched;
    // control: inserting into a normal Group shifts selection [0,0,0] -> [0,0,1].
    let extra: Element = .rect(Rect(x: 5.0, y: 5.0, width: 5.0, height: 5.0, id: "extra"))
    let wBase = svgToDocument(try #require(fixture["d_insert_into_wrapper_svg"] as? String))
    let wModel = Model(document: wBase.replacing(selection: [ElementSelection.all([0, 0, 0])]))
    _ = applyInsertElementAt(wModel, [0, 0], 0, extra)
    #expect(wModel.document.selection.map(\.path) == [[0, 0, 0]], "901(d) wrapper selection shifted")
    if case .live(.transformed(let tw)) = wModel.document.layers[0].children[0] {
        #expect(tw.child.id == "inner")
    } else {
        Issue.record("901(d): expected TransformedElem")
    }

    let gBase = svgToDocument(try #require(fixture["d_insert_into_group_svg"] as? String))
    let gModel = Model(document: gBase.replacing(selection: [ElementSelection.all([0, 0, 0])]))
    _ = applyInsertElementAt(gModel, [0, 0], 0, extra)
    #expect(gModel.document.selection.map(\.path) == [[0, 0, 1]], "901(d) group control selection")
    if case .group(let grp) = gModel.document.layers[0].children[0] {
        #expect(grp.children[0].id == "extra")
    } else {
        Issue.record("901(d): expected Group")
    }
}
