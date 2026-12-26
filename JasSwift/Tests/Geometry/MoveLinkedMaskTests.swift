import Testing
import Foundation
@testable import JasLib

private func moveLinkedMaskFixtureURL() -> URL {
    URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("algorithms/move_linked_mask.json")
}

@Test func moveLinkedMaskCorpus() throws {
    let data = try Data(contentsOf: moveLinkedMaskFixtureURL())
    let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(root["cases"] as? [[String: Any]])
    #expect(!cases.isEmpty)

    for c in cases {
        let name = try #require(c["name"] as? String)
        let docData = try JSONSerialization.data(withJSONObject: try #require(c["doc"]))
        let docJson = try #require(String(data: docData, encoding: .utf8))
        let doc = testJsonToDocument(docJson)

        let expData = try JSONSerialization.data(withJSONObject: try #require(c["expected"]))
        let expJson = try #require(String(data: expData, encoding: .utf8))
        let want = documentToTestJson(testJsonToDocument(expJson))

        let opDict = try #require(c["op"] as? [String: Any])

        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        model.beginTxn()
        let err = opApply(model, ctrl, opDict)
        model.commitTxn()
        #expect(err == nil, "\(name): opApply error \(String(describing: err))")

        let got = documentToTestJson(model.document)
        #expect(got == want, "\(name): document mismatch")
    }
}

@Test func polylineControlPointCountAndPositions() {
    let pts5: [(Double, Double)] = [(0, 0), (10, 7), (20, 0), (30, 7), (40, 0)]
    let pl5 = Element.polyline(Polyline(points: pts5))
    #expect(pl5.controlPointCount == 5)
    #expect(pl5.controlPointPositions.count == 5)
    for (got, want) in zip(pl5.controlPointPositions, pts5) {
        #expect(got.0 == want.0 && got.1 == want.1)
    }

    let pts3: [(Double, Double)] = [(1, 2), (5, 9), (12, 3)]
    let pl3 = Element.polyline(Polyline(points: pts3))
    #expect(pl3.controlPointCount == 3)
    #expect(pl3.controlPointPositions.count == 3)
    for (got, want) in zip(pl3.controlPointPositions, pts3) {
        #expect(got.0 == want.0 && got.1 == want.1)
    }
}
