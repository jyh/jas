import Testing
import Foundation
@testable import JasLib

private func reparentFixtureURL() -> URL {
    URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/reparent_compose_transform.json")
}

private func indexById(_ doc: Document) -> [[UInt8]: (Element, Transform)] {
    var out: [[UInt8]: (Element, Transform)] = [:]
    func walk(_ elem: Element, _ frame: Transform) {
        if let eid = elem.id {
            out[Array(eid.utf8)] = (elem, frame)
        }
        let childFrame = elem.transform.map { frame.multiply($0) } ?? frame
        switch elem {
        case .group(let g):
            for c in g.children { walk(c, childFrame) }
        case .layer(let l):
            for c in l.children { walk(c, childFrame) }
        case .live(.compoundShape(let cs)):
            for op in cs.operands { walk(op, childFrame) }
        case .live(.transformed(let t)):
            walk(t.child, childFrame)
        default:
            break
        }
        if let mask = elem.mask {
            let mFrame = mask.linked ? childFrame : frame.multiply(mask.unlinkTransform ?? .identity)
            walk(mask.subtreeElement, mFrame)
        }
    }
    for layer in doc.layers {
        walk(.layer(layer), .identity)
    }
    for sym in doc.symbols {
        walk(sym, .identity)
    }
    return out
}

private func drawnChainTransform(
    _ byId: [[UInt8]: (Element, Transform)],
    _ key: [UInt8],
    _ seen: inout Set<[UInt8]>
) throws -> Transform {
    #expect(seen.insert(key).inserted)
    let (elem, _) = try #require(byId[key])
    let own = elem.transform ?? .identity
    if case .live(.reference(let r)) = elem {
        let inst = r.instanceTransform ?? .identity
        let sub = try drawnChainTransform(byId, Array(r.target.id.utf8), &seen)
        return own.multiply(inst).multiply(sub)
    }
    return own
}

private func effectivePageTransform(
    _ byId: [[UInt8]: (Element, Transform)],
    _ eid: String
) throws -> Transform {
    let key = Array(eid.utf8)
    var seen: Set<[UInt8]> = [key]
    let (elem, frame) = try #require(byId[key])
    let own = elem.transform ?? .identity
    let cur = frame.multiply(own)
    if case .live(.reference(let r)) = elem {
        let inst = r.instanceTransform ?? .identity
        let sub = try drawnChainTransform(byId, Array(r.target.id.utf8), &seen)
        return cur.multiply(inst).multiply(sub)
    }
    return cur
}

private func assertTfClose(_ got: Transform?, _ want: Any, _ label: String) throws {
    if want is NSNull {
        #expect(got == nil, "\(label): expected nil, got \(String(describing: got))")
        return
    }
    let g = try #require(got, "\(label): expected \(want), got nil")
    let arr = try #require(want as? [Double] ?? (want as? [NSNumber])?.map(\.doubleValue))
    let gvals = [g.a, g.b, g.c, g.d, g.e, g.f]
    for i in 0..<6 {
        let w = arr[i]
        #expect(
            abs(gvals[i] - w) <= 1e-6 * max(1.0, abs(w)),
            "\(label): field[\(i)] got \(gvals[i]), want \(w) (full got=\(gvals), want=\(arr))"
        )
    }
}

@Test func reparentComposeTransformCorpus() throws {
    let data = try Data(contentsOf: reparentFixtureURL())
    let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(root["cases"] as? [[String: Any]])
    #expect(!cases.isEmpty)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let docData = try JSONSerialization.data(withJSONObject: try #require(c["doc"]))
        let docJson = try #require(String(data: docData, encoding: .utf8))
        let docBefore = testJsonToDocument(docJson)
        let beforeIdx = indexById(docBefore)

        let model = Model(document: docBefore)
        let ctrl = Controller(model: model)
        let opDict = try #require(c["op"] as? [String: Any])
        model.beginTxn()
        let err = opApply(model, ctrl, opDict)
        model.commitTxn()
        #expect(err == nil, "\(name): opApply error \(String(describing: err))")

        let afterIdx = indexById(model.document)
        let expectTfs = try #require(c["expect_transforms"] as? [String: Any])
        for (eid, wantTf) in expectTfs {
            let entry = try #require(afterIdx[Array(eid.utf8)], "\(name): missing \(eid)")
            try assertTfClose(entry.0.transform, wantTf, "\(name):\(eid).transform")
        }
        if let expectUnlinks = c["expect_unlink_transforms"] as? [String: Any] {
            for (eid, wantUt) in expectUnlinks {
                let entry = try #require(afterIdx[Array(eid.utf8)], "\(name): missing \(eid)")
                let mask = try #require(entry.0.mask, "\(name):\(eid) missing mask")
                try assertTfClose(mask.unlinkTransform, wantUt, "\(name):\(eid).mask.unlinkTransform")
            }
        }
        if let invIds = c["check_page_invariance"] as? [String] {
            for eid in invIds {
                let pb = try effectivePageTransform(beforeIdx, eid)
                let pa = try effectivePageTransform(afterIdx, eid)
                let want: [Double] = [pb.a, pb.b, pb.c, pb.d, pb.e, pb.f]
                try assertTfClose(pa, want, "\(name):\(eid) page invariance")
            }
        }
    }
}

@Test func selectionClipboardPayloadPreservesAncestorTransform() throws {
    let rot = Transform(a: 0, b: 1, c: -1, d: 0, e: 100, f: 20)
    let rect = Element.rect(Rect(x: 10, y: 20, width: 30, height: 20, id: "a"))
    let group = Element.group(Group(children: [rect], transform: rot, id: "g"))
    let doc = Document(
        layers: [Layer(children: [group])],
        selection: [ElementSelection.all([0, 0, 0])]
    )
    let svg = try #require(EditClipboard.selectionPayload(doc))
    let parsed = svgToDocument(svg)
    let copied = try #require(parsed.tryGetElement([0, 0]))
    let tf = try #require(copied.transform)
    #expect(abs(tf.a - rot.a) <= 1e-9)
    #expect(abs(tf.b - rot.b) <= 1e-9)
    #expect(abs(tf.c - rot.c) <= 1e-9)
    #expect(abs(tf.d - rot.d) <= 1e-9)
    #expect(abs(tf.e - rot.e) <= 1e-3)
    #expect(abs(tf.f - rot.f) <= 1e-3)
}
